use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Bucket {
    at: u64,
    download: f64,
    #[serde(default)]
    uploads: BTreeMap<String, f64>,
    count: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Speeds {
    day: Vec<Bucket>,
    week: Vec<Bucket>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Line {
    pub download: Vec<Option<f64>>,
    pub uploads: BTreeMap<String, Vec<Option<f64>>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct View {
    pub trackers: Vec<String>,
    pub day: Line,
    pub week: Line,
}

const DAY: (u64, u64) = (900, 96);
const WEEK: (u64, u64) = (3600, 168);

fn add(
    buckets: &mut Vec<Bucket>,
    (span, points): (u64, u64),
    now: u64,
    download: f64,
    uploads: &[(String, f64)],
) -> bool {
    let at = now / span * span;
    let opened = match buckets.last_mut() {
        Some(last) if last.at == at => {
            let count = f64::from(last.count);
            let mean = |before: f64, sample: f64| (before * count + sample) / (count + 1.0);
            last.download = mean(last.download, download);
            for (tracker, before) in &mut last.uploads {
                let sample = uploads
                    .iter()
                    .find(|(name, _)| name == tracker)
                    .map_or(0.0, |(_, speed)| *speed);
                *before = mean(*before, sample);
            }
            for (tracker, speed) in uploads {
                if !last.uploads.contains_key(tracker) {
                    last.uploads.insert(tracker.clone(), mean(0.0, *speed));
                }
            }
            last.count += 1;
            false
        }
        _ => {
            buckets.push(Bucket {
                at,
                download,
                uploads: uploads.iter().cloned().collect(),
                count: 1,
            });
            true
        }
    };
    let oldest = at.saturating_sub((points - 1) * span);
    buckets.retain(|bucket| bucket.at >= oldest && bucket.at <= at);
    opened
}

fn line(buckets: &[Bucket], (span, points): (u64, u64), now: u64, trackers: &[String]) -> Line {
    let current = now / span * span;
    let slots: Vec<Option<&Bucket>> = (0..points)
        .rev()
        .map(|back| current.checked_sub(back * span))
        .map(|at| at.and_then(|at| buckets.iter().find(|bucket| bucket.at == at)))
        .collect();
    Line {
        download: slots
            .iter()
            .map(|slot| slot.map(|bucket| bucket.download))
            .collect(),
        uploads: trackers
            .iter()
            .map(|tracker| {
                let line = slots
                    .iter()
                    .map(|slot| slot.and_then(|bucket| bucket.uploads.get(tracker).copied()))
                    .collect();
                (tracker.clone(), line)
            })
            .collect(),
    }
}

impl Speeds {
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = fs::read(path) else {
            return Speeds::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            eprintln!("Cannot read the saved qBittorrent speeds, they start over: {error}");
            Speeds::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let written = path.with_extension("tmp");
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        fs::write(&written, bytes)
            .and_then(|()| fs::rename(&written, path))
            .map_err(|error| error.to_string())
    }

    pub fn record(&mut self, now: u64, download: f64, uploads: &[(String, f64)]) -> bool {
        add(&mut self.week, WEEK, now, download, uploads);
        add(&mut self.day, DAY, now, download, uploads)
    }

    pub fn view(&self, now: u64, trackers: &[String]) -> View {
        View {
            trackers: trackers.to_vec(),
            day: line(&self.day, DAY, now, trackers),
            week: line(&self.week, WEEK, now, trackers),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000;

    fn alpha(speed: f64) -> Vec<(String, f64)> {
        vec![("alpha".to_string(), speed)]
    }

    fn shown() -> Vec<String> {
        vec!["alpha".to_string()]
    }

    fn known(line: &[Option<f64>]) -> Vec<f64> {
        line.iter().flatten().copied().collect()
    }

    #[test]
    fn samples_of_one_quarter_hour_make_one_point_of_the_day_at_their_average() {
        let mut speeds = Speeds::default();
        speeds.record(START, 100.0, &alpha(10.0));
        speeds.record(START + 20, 300.0, &alpha(30.0));
        let view = speeds.view(START + 40, &shown());
        assert_eq!(96, view.day.download.len());
        assert_eq!(Some(200.0), *view.day.download.last().unwrap());
        assert_eq!(Some(20.0), *view.day.uploads["alpha"].last().unwrap());
        assert_eq!(vec![200.0], known(&view.day.download));
    }

    #[test]
    fn the_week_keeps_one_point_per_hour_over_seven_days() {
        let mut speeds = Speeds::default();
        let hour = START / 3600 * 3600;
        speeds.record(hour, 60.0, &alpha(6.0));
        speeds.record(hour + 1800, 120.0, &alpha(12.0));
        speeds.record(hour + 3600, 30.0, &alpha(3.0));
        let view = speeds.view(hour + 3600, &shown());
        assert_eq!(168, view.week.download.len());
        assert_eq!(vec![90.0, 30.0], known(&view.week.download));
        assert_eq!(vec![60.0, 120.0, 30.0], known(&view.day.download));
    }

    #[test]
    fn a_quarter_hour_without_samples_is_a_gap() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        speeds.record(quarter, 5.0, &alpha(1.0));
        speeds.record(quarter + 1800, 7.0, &alpha(1.0));
        let line = speeds.view(quarter + 1800, &shown()).day.download;
        assert_eq!(&[Some(5.0), None, Some(7.0)], &line[93..]);
    }

    #[test]
    fn points_older_than_their_window_are_dropped() {
        let mut speeds = Speeds::default();
        speeds.record(START, 5.0, &alpha(1.0));
        speeds.record(START + 86_400, 7.0, &alpha(1.0));
        assert_eq!(
            vec![7.0],
            known(&speeds.view(START + 86_400, &shown()).day.download)
        );
        assert_eq!(1, speeds.day.len());
        assert_eq!(2, speeds.week.len());
    }

    #[test]
    fn opening_a_new_quarter_hour_asks_for_a_save() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        assert!(speeds.record(quarter, 1.0, &alpha(1.0)));
        assert!(!speeds.record(quarter + 20, 1.0, &alpha(1.0)));
        assert!(speeds.record(quarter + 900, 1.0, &alpha(1.0)));
    }

    #[test]
    fn saved_speeds_load_back_and_a_missing_file_loads_empty() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("speeds.json");
        assert_eq!(Speeds::default(), Speeds::load(&path));
        let mut speeds = Speeds::default();
        speeds.record(START, 4.0, &alpha(2.0));
        speeds.save(&path).unwrap();
        assert_eq!(speeds, Speeds::load(&path));
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Speeds::default(), Speeds::load(&path));
    }

    #[test]
    fn each_tracker_keeps_its_own_upload_line() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        let both =
            |alpha: f64, beta: f64| vec![("alpha".to_string(), alpha), ("beta".to_string(), beta)];
        speeds.record(quarter, 10.0, &both(4.0, 8.0));
        speeds.record(quarter + 20, 10.0, &both(2.0, 0.0));
        let trackers = vec!["beta".to_string(), "alpha".to_string()];
        let view = speeds.view(quarter + 40, &trackers);
        assert_eq!(
            vec!["alpha", "beta"],
            view.day.uploads.keys().collect::<Vec<_>>()
        );
        assert_eq!(vec![3.0], known(&view.day.uploads["alpha"]));
        assert_eq!(vec![4.0], known(&view.day.uploads["beta"]));
    }

    #[test]
    fn a_tracker_missing_from_a_sample_uploads_nothing_in_it() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        speeds.record(quarter, 1.0, &alpha(6.0));
        speeds.record(quarter + 20, 1.0, &[]);
        speeds.record(quarter + 40, 1.0, &[("beta".to_string(), 9.0)]);
        let trackers = vec!["alpha".to_string(), "beta".to_string()];
        let view = speeds.view(quarter + 40, &trackers);
        assert_eq!(vec![2.0], known(&view.day.uploads["alpha"]));
        assert_eq!(vec![3.0], known(&view.day.uploads["beta"]));
    }

    #[test]
    fn a_tracker_gone_from_the_env_is_not_shown() {
        let mut speeds = Speeds::default();
        speeds.record(START, 1.0, &alpha(6.0));
        assert!(speeds.view(START, &[]).day.uploads.is_empty());
    }

    #[test]
    fn speeds_saved_before_the_trackers_load_with_their_download() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("speeds.json");
        let quarter = START / 900 * 900;
        let old = format!(
            r#"{{"day":[{{"at":{quarter},"download":5.0,"upload":1.0,"count":1}}],"week":[]}}"#
        );
        std::fs::write(&path, old).unwrap();
        let view = Speeds::load(&path).view(quarter, &shown());
        assert_eq!(vec![5.0], known(&view.day.download));
        assert!(known(&view.day.uploads["alpha"]).is_empty());
    }
}
