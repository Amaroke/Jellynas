use crate::clients::{Account, Fail, Indexers};
use crate::state::{GB, Standing};
use crate::trackers::Site;

pub const FIRST: i64 = 25;
pub const LAST: i64 = 50;

pub fn score(account: Option<&Account>, floor: f64) -> Option<f64> {
    let a = account?;
    Some((a.uploaded as f64 / floor - a.downloaded as f64) / GB)
}

pub fn priorities(scores: &[Option<f64>]) -> Vec<i64> {
    let mut ranked: Vec<usize> = (0..scores.len())
        .filter(|&i| scores[i].is_some_and(|s| s >= 0.0))
        .collect();
    ranked.sort_by(|&a, &b| {
        let of = |i: usize| scores[i].unwrap_or_default();
        of(b).total_cmp(&of(a)).then(a.cmp(&b))
    });
    let mut found = vec![LAST; scores.len()];
    for (rank, &i) in ranked.iter().enumerate() {
        found[i] = FIRST + rank as i64;
    }
    found
}

pub fn rank(
    prowlarr: &dyn Indexers,
    site: &Site,
    standing: &mut Standing,
    wanted: i64,
) -> Result<(), Fail> {
    let known = standing.priority == Some(wanted) && standing.ranked == site.indexers;
    if known || site.indexers.is_empty() {
        return Ok(());
    }
    for indexer in &site.indexers {
        match prowlarr.rank(indexer, wanted) {
            Ok(()) => {}
            Err(throttled @ Fail::Throttled { .. }) => {
                standing.priority = None;
                return Err(throttled);
            }
            Err(error) => {
                standing.priority = None;
                println!(
                    "Cannot set the priority of {} in Prowlarr: {error}",
                    site.display
                );
                return Ok(());
            }
        }
    }
    standing.priority = Some(wanted);
    standing.ranked = site.indexers.clone();
    println!(
        "{} now has priority {wanted} in Prowlarr, Radarr and Sonarr",
        site.display
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::farm::fakes::FakeProwlarr;

    fn account(uploaded_gb: f64, downloaded_gb: f64) -> Account {
        Account {
            uploaded: (uploaded_gb * GB) as i64,
            downloaded: (downloaded_gb * GB) as i64,
            ..Account::default()
        }
    }

    #[test]
    fn the_score_is_the_download_left_above_the_floor() {
        assert_eq!(Some(50.0), score(Some(&account(120.0, 50.0)), 1.2));
        assert_eq!(Some(-20.0), score(Some(&account(60.0, 70.0)), 1.2));
        assert_eq!(None, score(None, 1.2));
    }

    #[test]
    fn the_tracker_with_the_most_room_comes_first() {
        assert_eq!(
            vec![FIRST + 1, FIRST, FIRST + 2],
            priorities(&[Some(10.0), Some(300.0), Some(0.5)])
        );
    }

    #[test]
    fn a_tracker_under_its_floor_or_unknown_goes_last() {
        assert_eq!(
            vec![LAST, FIRST, LAST, FIRST + 1],
            priorities(&[Some(-4.0), Some(2.0), None, Some(0.0)])
        );
    }

    #[test]
    fn equal_scores_keep_the_order_of_the_env() {
        assert_eq!(vec![FIRST, FIRST + 1], priorities(&[Some(5.0), Some(5.0)]));
    }

    #[test]
    fn prowlarr_hears_only_a_new_priority() {
        let prowlarr = FakeProwlarr::default();
        let mut site = crate::state::fakes::site("alpha");
        site.indexers = vec!["3".into(), "4".into()];
        let mut standing = Standing::default();
        rank(&prowlarr, &site, &mut standing, 2).unwrap();
        rank(&prowlarr, &site, &mut standing, 2).unwrap();
        rank(&prowlarr, &site, &mut standing, 1).unwrap();
        assert_eq!(
            vec![
                ("3".to_string(), 2),
                ("4".to_string(), 2),
                ("3".to_string(), 1),
                ("4".to_string(), 1)
            ],
            *prowlarr.ranks.borrow()
        );
        assert_eq!(Some(1), standing.priority);
        site.indexers.push("5".into());
        rank(&prowlarr, &site, &mut standing, 1).unwrap();
        assert_eq!(7, prowlarr.ranks.borrow().len());
    }

    #[test]
    fn a_failed_write_forgets_the_priority() {
        let prowlarr = FakeProwlarr {
            refuse: true,
            ..FakeProwlarr::default()
        };
        let mut site = crate::state::fakes::site("alpha");
        site.indexers = vec!["3".into()];
        let mut standing = Standing {
            priority: Some(26),
            ranked: site.indexers.clone(),
            ..Standing::default()
        };
        rank(&prowlarr, &site, &mut standing, 25).unwrap();
        assert_eq!(None, standing.priority);
    }

    #[test]
    fn a_throttled_prowlarr_is_asked_again_next_pass() {
        let prowlarr = FakeProwlarr {
            throttle: true,
            ..FakeProwlarr::default()
        };
        let mut site = crate::state::fakes::site("alpha");
        site.indexers = vec!["3".into()];
        let mut standing = Standing::default();
        assert!(rank(&prowlarr, &site, &mut standing, 1).is_err());
        assert_eq!(None, standing.priority);
    }
}
