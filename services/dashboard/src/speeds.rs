use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Bucket {
    at: u64,
    download: f64,
    upload: f64,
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
    pub upload: Vec<Option<f64>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct View {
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
    upload: f64,
) -> bool {
    let at = now / span * span;
    let opened = match buckets.last_mut() {
        Some(last) if last.at == at => {
            let count = f64::from(last.count);
            last.download = (last.download * count + download) / (count + 1.0);
            last.upload = (last.upload * count + upload) / (count + 1.0);
            last.count += 1;
            false
        }
        _ => {
            buckets.push(Bucket {
                at,
                download,
                upload,
                count: 1,
            });
            true
        }
    };
    let oldest = at.saturating_sub((points - 1) * span);
    buckets.retain(|bucket| bucket.at >= oldest && bucket.at <= at);
    opened
}

fn line(buckets: &[Bucket], (span, points): (u64, u64), now: u64) -> Line {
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
        upload: slots
            .iter()
            .map(|slot| slot.map(|bucket| bucket.upload))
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

    pub fn record(&mut self, now: u64, download: f64, upload: f64) -> bool {
        add(&mut self.week, WEEK, now, download, upload);
        add(&mut self.day, DAY, now, download, upload)
    }

    pub fn view(&self, now: u64) -> View {
        View {
            day: line(&self.day, DAY, now),
            week: line(&self.week, WEEK, now),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000;

    fn known(line: &[Option<f64>]) -> Vec<f64> {
        line.iter().flatten().copied().collect()
    }

    #[test]
    fn samples_of_one_quarter_hour_make_one_point_of_the_day_at_their_average() {
        let mut speeds = Speeds::default();
        speeds.record(START, 100.0, 10.0);
        speeds.record(START + 20, 300.0, 30.0);
        let view = speeds.view(START + 40);
        assert_eq!(96, view.day.download.len());
        assert_eq!(Some(200.0), *view.day.download.last().unwrap());
        assert_eq!(Some(20.0), *view.day.upload.last().unwrap());
        assert_eq!(vec![200.0], known(&view.day.download));
    }

    #[test]
    fn the_week_keeps_one_point_per_hour_over_seven_days() {
        let mut speeds = Speeds::default();
        let hour = START / 3600 * 3600;
        speeds.record(hour, 60.0, 6.0);
        speeds.record(hour + 1800, 120.0, 12.0);
        speeds.record(hour + 3600, 30.0, 3.0);
        let view = speeds.view(hour + 3600);
        assert_eq!(168, view.week.download.len());
        assert_eq!(vec![90.0, 30.0], known(&view.week.download));
        assert_eq!(vec![60.0, 120.0, 30.0], known(&view.day.download));
    }

    #[test]
    fn a_quarter_hour_without_samples_is_a_gap() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        speeds.record(quarter, 5.0, 1.0);
        speeds.record(quarter + 1800, 7.0, 1.0);
        let line = speeds.view(quarter + 1800).day.download;
        assert_eq!(&[Some(5.0), None, Some(7.0)], &line[93..]);
    }

    #[test]
    fn points_older_than_their_window_are_dropped() {
        let mut speeds = Speeds::default();
        speeds.record(START, 5.0, 1.0);
        speeds.record(START + 86_400, 7.0, 1.0);
        assert_eq!(vec![7.0], known(&speeds.view(START + 86_400).day.download));
        assert_eq!(1, speeds.day.len());
        assert_eq!(2, speeds.week.len());
    }

    #[test]
    fn opening_a_new_quarter_hour_asks_for_a_save() {
        let mut speeds = Speeds::default();
        let quarter = START / 900 * 900;
        assert!(speeds.record(quarter, 1.0, 1.0));
        assert!(!speeds.record(quarter + 20, 1.0, 1.0));
        assert!(speeds.record(quarter + 900, 1.0, 1.0));
    }

    #[test]
    fn saved_speeds_load_back_and_a_missing_file_loads_empty() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("speeds.json");
        assert_eq!(Speeds::default(), Speeds::load(&path));
        let mut speeds = Speeds::default();
        speeds.record(START, 4.0, 2.0);
        speeds.save(&path).unwrap();
        assert_eq!(speeds, Speeds::load(&path));
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(Speeds::default(), Speeds::load(&path));
    }
}
