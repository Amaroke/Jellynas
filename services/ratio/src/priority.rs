use crate::clients::{Account, Fail, Indexers};
use crate::state::Standing;
use crate::trackers::Site;

pub const NYAA: i64 = 1;
pub const AT_RATIO_ONE: f64 = 25.0;
pub const LAST: i64 = 50;

const STEADY: f64 = 0.75;

pub fn of(account: Option<&Account>, floor: f64, current: Option<i64>) -> i64 {
    let Some(a) = account.filter(|a| a.downloaded > 0) else {
        return LAST;
    };
    let ratio = a.uploaded as f64 / a.downloaded as f64;
    if ratio < floor {
        return LAST;
    }
    let exact = AT_RATIO_ONE / ratio;
    if let Some(kept) = current.filter(|kept| (exact - *kept as f64).abs() < STEADY) {
        return kept;
    }
    (exact.round() as i64).clamp(NYAA + 1, LAST)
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

    fn account(uploaded: i64, downloaded: i64) -> Account {
        Account {
            uploaded,
            downloaded,
            ..Account::default()
        }
    }

    #[test]
    fn the_priority_falls_as_the_ratio_grows() {
        assert_eq!(21, of(Some(&account(120, 100)), 1.2, None));
        assert_eq!(13, of(Some(&account(200, 100)), 1.2, None));
        assert_eq!(5, of(Some(&account(500, 100)), 1.2, None));
    }

    #[test]
    fn a_ratio_on_a_rounding_edge_keeps_its_priority() {
        assert_eq!(12, of(Some(&account(200, 100)), 1.2, Some(12)));
        assert_eq!(13, of(Some(&account(200, 100)), 1.2, Some(13)));
        assert_eq!(13, of(Some(&account(200, 100)), 1.2, Some(15)));
        assert_eq!(LAST, of(Some(&account(110, 100)), 1.2, Some(13)));
    }

    #[test]
    fn nyaa_alone_keeps_the_top_priority() {
        assert_eq!(NYAA + 1, of(Some(&account(10_000, 100)), 1.2, None));
    }

    #[test]
    fn a_tracker_under_its_floor_or_unknown_goes_last() {
        assert_eq!(LAST, of(Some(&account(110, 100)), 1.2, None));
        assert_eq!(LAST, of(None, 1.2, None));
        assert_eq!(LAST, of(Some(&account(100, 0)), 1.2, None));
    }

    #[test]
    fn prowlarr_hears_only_a_new_priority() {
        let prowlarr = FakeProwlarr::default();
        let mut site = crate::state::fakes::site("alpha");
        site.indexers = vec!["3".into(), "4".into()];
        let mut standing = Standing::default();
        rank(&prowlarr, &site, &mut standing, 21).unwrap();
        rank(&prowlarr, &site, &mut standing, 21).unwrap();
        rank(&prowlarr, &site, &mut standing, 13).unwrap();
        assert_eq!(
            vec![
                ("3".to_string(), 21),
                ("4".to_string(), 21),
                ("3".to_string(), 13),
                ("4".to_string(), 13)
            ],
            *prowlarr.ranks.borrow()
        );
        assert_eq!(Some(13), standing.priority);
        site.indexers.push("5".into());
        rank(&prowlarr, &site, &mut standing, 13).unwrap();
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
            priority: Some(21),
            ranked: site.indexers.clone(),
            ..Standing::default()
        };
        rank(&prowlarr, &site, &mut standing, 13).unwrap();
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
        assert!(rank(&prowlarr, &site, &mut standing, 21).is_err());
        assert_eq!(None, standing.priority);
    }
}
