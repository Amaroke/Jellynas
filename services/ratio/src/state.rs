use crate::trackers::Site;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const GB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Day {
    pub day: String,
    pub floor: f64,
    pub ratio: Option<f64>,
    pub left_gb: Option<f64>,
    pub uploaded_gb: Option<f64>,
    pub uploaded_day_gb: Option<f64>,
    pub downloaded_gb: Option<f64>,
    pub downloaded_day_gb: Option<f64>,
    pub seeds: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Report {
    pub at: f64,
    pub origins: Vec<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Totals {
    pub uploaded_gb: f64,
    pub downloaded_gb: f64,
    pub at: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Tally {
    pub since: f64,
    pub uploaded: i64,
    pub downloaded: i64,
    pub seen: BTreeMap<String, (i64, i64, i64)>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Standing {
    pub paused: bool,
    pub held: Option<bool>,
    pub restore: BTreeMap<String, i64>,
    pub account: Vec<(f64, i64, i64)>,
    pub received: Vec<(f64, f64)>,
    pub uploaded: Vec<(f64, f64)>,
    pub daily: Vec<Day>,
    pub shown_account: Option<crate::clients::Account>,
    pub priority: Option<i64>,
    pub ranked: Vec<String>,
    pub tally: Option<Tally>,
}

const STANDING: [&str; 7] = [
    "paused",
    "held",
    "restore",
    "account",
    "received",
    "daily",
    "shown_account",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct State {
    pub transfers: BTreeMap<String, (i64, i64)>,
    pub free: BTreeMap<String, f64>,
    pub filed_at: f64,
    pub origins: BTreeMap<String, (String, String)>,
    pub history: BTreeMap<String, Vec<(f64, i64, i64)>>,
    pub zen: BTreeMap<String, (i64, i64)>,
    pub report: Report,
    pub trackers: BTreeMap<String, Standing>,
    pub farm_disk: BTreeMap<String, f64>,
    pub credit: crate::credit::Credit,
}

fn adopt_single_tracker(saved: &mut Value, first: Option<&str>) {
    let (Some(first), Some(object)) = (first, saved.as_object_mut()) else {
        return;
    };
    if object.contains_key("trackers") {
        return;
    }
    let moved: Map<String, Value> = STANDING
        .iter()
        .filter_map(|name| object.remove(*name).map(|value| (name.to_string(), value)))
        .collect();
    if !moved.is_empty() {
        object.insert("trackers".into(), json!({ first: moved }));
    }
}

fn drop_zen(saved: &mut Value) {
    let Some(trackers) = saved["trackers"].as_object_mut() else {
        return;
    };
    for standing in trackers.values_mut() {
        if let Some(readings) = standing["account"].as_array_mut() {
            for reading in readings {
                if let Some(fields) = reading.as_array_mut() {
                    fields.truncate(3);
                }
            }
        }
    }
}

pub fn load_state(path: &Path, first: Option<&str>) -> Result<State, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(State::default());
        }
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    let broken = |error: serde_json::Error| format!("Cannot read {}: {error}", path.display());
    let mut saved: Value = serde_json::from_slice(&bytes).map_err(broken)?;
    adopt_single_tracker(&mut saved, first);
    drop_zen(&mut saved);
    serde_json::from_value(saved).map_err(broken)
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    fs::write(&temporary, bytes)
        .and_then(|_| fs::rename(&temporary, path))
        .map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Number {
    pub unit: f64,
    pub low: f64,
    pub high: f64,
}

pub const SWITCHES: [(&str, bool); 1] = [("clean_public", true)];

pub const TRACKER_SWITCHES: [(&str, bool); 1] = [("hold", true)];

pub const NUMBERS: [(&str, Number); 1] = [(
    "farm_size_gb",
    Number {
        unit: GB,
        low: 1.0,
        high: 100000.0,
    },
)];

pub const TRACKER_NUMBERS: [(&str, Number); 4] = [
    (
        "blocked",
        Number {
            unit: 1.0,
            low: 0.1,
            high: 5.0,
        },
    ),
    (
        "even",
        Number {
            unit: 1.0,
            low: 0.1,
            high: 5.0,
        },
    ),
    (
        "floor",
        Number {
            unit: 1.0,
            low: 0.5,
            high: 5.0,
        },
    ),
    (
        "goal",
        Number {
            unit: 1.0,
            low: 0.5,
            high: 20.0,
        },
    ),
];

const MOST_GB: f64 = 1e9;

fn totals_of(value: &Value) -> Option<Totals> {
    let total = |side: &str| {
        value[side]
            .as_f64()
            .filter(|found| (0.0..=MOST_GB).contains(found))
    };
    Some(Totals {
        uploaded_gb: total("uploaded_gb")?,
        downloaded_gb: total("downloaded_gb")?,
        at: crate::now().floor(),
    })
}

pub fn of_tracker(control: &str, tracker: &str) -> String {
    format!("{control}:{tracker}")
}

struct Known {
    switches: Vec<(String, bool)>,
    numbers: Vec<(String, Number)>,
    totals: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub sites: Vec<Site>,
    pub cross_seed_key: String,
    pub farm_size: f64,
}

impl Settings {
    pub fn site(&self, name: &str) -> Option<&Site> {
        self.sites.iter().find(|site| site.name == name)
    }

    pub fn number(&self, name: &str) -> f64 {
        if name == "farm_size_gb" {
            return self.farm_size;
        }
        match name.split_once(':') {
            Some(("blocked", tracker)) => self.site(tracker).map_or(0.0, |site| site.blocked),
            Some(("even", tracker)) => self.site(tracker).map_or(0.0, |site| site.even),
            Some(("floor", tracker)) => self.site(tracker).map_or(0.0, |site| site.floor),
            Some(("goal", tracker)) => self.site(tracker).map_or(0.0, |site| site.goal),
            _ => 0.0,
        }
    }

    pub fn with(&self, controls: &Snapshot) -> Settings {
        let mut found = self.clone();
        let value = |name: &str, unit: f64| controls.numbers.get(name).map(|value| value * unit);
        if let Some(size) = value("farm_size_gb", GB) {
            found.farm_size = size;
        }
        for site in &mut found.sites {
            if let Some(blocked) = value(&of_tracker("blocked", &site.name), 1.0) {
                site.blocked = blocked;
            }
            if let Some(even) = value(&of_tracker("even", &site.name), 1.0) {
                site.even = even;
            }
            if let Some(floor) = value(&of_tracker("floor", &site.name), 1.0) {
                site.floor = floor;
            }
            if let Some(goal) = value(&of_tracker("goal", &site.name), 1.0) {
                site.goal = goal;
            }
        }
        found
    }

    fn known(&self) -> Known {
        let mut switches: Vec<(String, bool)> = SWITCHES
            .iter()
            .map(|(name, on)| (name.to_string(), *on))
            .collect();
        let mut numbers: Vec<(String, Number)> = NUMBERS
            .iter()
            .map(|(name, number)| (name.to_string(), *number))
            .collect();
        for site in &self.sites {
            switches.extend(
                TRACKER_SWITCHES
                    .iter()
                    .map(|(name, on)| (of_tracker(name, &site.name), *on)),
            );
            numbers.extend(
                TRACKER_NUMBERS
                    .iter()
                    .map(|(name, number)| (of_tracker(name, &site.name), *number)),
            );
        }
        let totals = self
            .sites
            .iter()
            .filter(|site| site.by_hand())
            .map(|site| of_tracker("totals", &site.name))
            .collect();
        Known {
            switches,
            numbers,
            totals,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub switches: BTreeMap<String, bool>,
    pub numbers: BTreeMap<String, f64>,
    pub totals: BTreeMap<String, Totals>,
    pub weights: BTreeMap<String, f64>,
}

impl Snapshot {
    pub fn on(&self, name: &str) -> bool {
        self.switches.get(name).copied().unwrap_or(false)
    }
}

#[derive(Clone, Serialize)]
struct Chosen {
    switches: Map<String, Value>,
    numbers: Map<String, Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    totals: BTreeMap<String, Totals>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    weights: BTreeMap<String, f64>,
}

pub struct Controls {
    path: PathBuf,
    chosen: Chosen,
    known: Known,
}

fn kept<'a, T: DeserializeOwned, C: FromIterator<(String, T)>>(
    saved: &Value,
    group: &str,
    known: impl Iterator<Item = &'a String> + Clone,
) -> C {
    saved[group]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, _)| known.clone().any(|found| found == *name))
        .filter_map(|(name, value)| Some((name.clone(), T::deserialize(value).ok()?)))
        .collect()
}

fn adopt_single_tracker_controls(saved: &mut Value, first: Option<&str>) {
    let Some(first) = first else {
        return;
    };
    let groups = [("switches", ["hold"]), ("numbers", ["floor"])];
    for (group, names) in groups {
        let Some(found) = saved.get_mut(group).and_then(Value::as_object_mut) else {
            continue;
        };
        for name in names {
            if let Some(value) = found.remove(name) {
                found.entry(of_tracker(name, first)).or_insert(value);
            }
        }
    }
}

impl Controls {
    pub fn load(path: &Path, settings: &Settings) -> Controls {
        let saved: Value = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let mut adopted = saved.clone();
        adopt_single_tracker_controls(
            &mut adopted,
            settings.sites.first().map(|site| site.name.as_str()),
        );
        let known = settings.known();
        let chosen = Chosen {
            switches: kept(
                &adopted,
                "switches",
                known.switches.iter().map(|(name, _)| name),
            ),
            numbers: kept(
                &adopted,
                "numbers",
                known.numbers.iter().map(|(name, _)| name),
            ),
            totals: kept(&adopted, "totals", known.totals.iter()),
            weights: BTreeMap::deserialize(&adopted["weights"]).unwrap_or_default(),
        };
        let controls = Controls {
            path: path.into(),
            chosen,
            known,
        };
        if !saved.is_null() && saved != json!(controls.chosen) {
            match write_json(path, &controls.chosen) {
                Ok(()) => println!("ratio dropped or moved the controls it no longer knows"),
                Err(error) => println!("{error}"),
            }
        }
        controls
    }

    pub fn snapshot(&self, settings: &Settings) -> Snapshot {
        let switches = self
            .known
            .switches
            .iter()
            .map(|(name, on)| {
                let value = self
                    .chosen
                    .switches
                    .get(name)
                    .and_then(Value::as_bool)
                    .unwrap_or(*on);
                (name.clone(), value)
            })
            .collect();
        let numbers = self
            .known
            .numbers
            .iter()
            .map(|(name, number)| {
                let fallback = (settings.number(name) / number.unit * 100.0).round() / 100.0;
                let value = self
                    .chosen
                    .numbers
                    .get(name)
                    .and_then(Value::as_f64)
                    .unwrap_or(fallback);
                (name.clone(), value)
            })
            .collect();
        Snapshot {
            switches,
            numbers,
            totals: self.chosen.totals.clone(),
            weights: self.chosen.weights.clone(),
        }
    }

    pub fn change(&mut self, name: &str, value: &Value) -> Result<(), String> {
        let mut chosen = self.chosen.clone();
        if self.known.switches.iter().any(|(known, _)| known == name) {
            if !value.is_boolean() {
                return Err(format!("{name} takes true or false"));
            }
            chosen.switches.insert(name.into(), value.clone());
        } else if let Some((_, number)) = self.known.numbers.iter().find(|(known, _)| known == name)
        {
            match value.as_f64() {
                Some(found)
                    if !value.is_boolean() && (number.low..=number.high).contains(&found) =>
                {
                    chosen.numbers.insert(name.into(), value.clone());
                }
                _ => {
                    return Err(format!(
                        "{name} takes a number from {} to {}",
                        number.low, number.high
                    ));
                }
            }
        } else if self.known.totals.iter().any(|known| known == name) {
            let totals = totals_of(value).ok_or_else(|| {
                format!("{name} takes uploaded_gb and downloaded_gb, from 0 to {MOST_GB}")
            })?;
            chosen.totals.insert(name.into(), totals);
        } else if let Some(account) = name.strip_prefix("weight:").filter(|id| !id.is_empty()) {
            let weight = value
                .as_f64()
                .filter(|weight| *weight >= 0.0)
                .ok_or_else(|| format!("{name} takes a number from 0 up"))?;
            chosen.weights.insert(account.into(), weight);
        } else {
            return Err(format!("{name} is not a control"));
        }
        write_json(&self.path, &chosen)?;
        self.chosen = chosen;
        Ok(())
    }
}

#[cfg(test)]
pub mod fakes {
    use super::*;

    pub fn site(name: &str) -> Site {
        Site {
            name: name.into(),
            display: name.to_uppercase(),
            announce: name.into(),
            url: format!("https://{name}.example"),
            key: "key".into(),
            indexers: vec![],
            floor: 2.0,
            blocked: 0.8,
            even: 1.0,
            goal: 3.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fakes::site;
    use super::*;

    fn settings() -> Settings {
        Settings {
            sites: vec![site("alpha"), site("beta")],
            cross_seed_key: String::new(),
            farm_size: 100.0 * GB,
        }
    }

    #[test]
    fn a_single_tracker_state_moves_under_the_first_tracker() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        fs::write(
            &path,
            r#"{"transfers": {"a": [10, 20]}, "hunted": {"b": [1.5, 3]}, "twins": {"n": ["c", "farm", 1700000000.5, ""]},
            "origins": {"a": ["farm", "alpha"]}, "history": {"a": [[1700000000.25, 0, 0]]}, "zen": {"a": [5, 6]},
            "report": {"at": 1.0, "origins": [{"origin": "farm"}]}, "account": [[1.0, 2, 3, 4]], "paused": true,
            "received": [[1.0, 2]], "sent": [[1.0, 2.5]], "held": null, "stuck": {"n": [1, 2.0]},
            "restore": {"3": 1}, "daily": [{"day": "2026-11-20", "floor": 1.2, "ratio": 1.4, "sources": {}}], "tier": 2}"#,
        )
        .unwrap();
        let state = load_state(&path, Some("alpha")).unwrap();
        assert_eq!((10, 20), state.transfers["a"]);
        let alpha = &state.trackers["alpha"];
        assert_eq!(Some(1.4), alpha.daily[0].ratio);
        assert_eq!(1, alpha.restore["3"]);
        assert!(alpha.paused);
        assert_eq!(1, state.trackers.len());
    }

    #[test]
    fn a_state_with_trackers_loads_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        let mut state = State::default();
        state.trackers.insert(
            "beta".into(),
            Standing {
                paused: true,
                ..Standing::default()
            },
        );
        write_json(&path, &state).unwrap();
        assert_eq!(state, load_state(&path, Some("alpha")).unwrap());
    }

    #[test]
    fn a_state_with_zen_in_its_readings_loads_without_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        fs::write(
            &path,
            r#"{"trackers": {"alpha": {"account": [[1700000000.0, 300, 100, 1500.0]], "daily": [{"day": "2026-12-01", "zen": 1500.0, "zen_paid": 3.0}]}}}"#,
        )
        .unwrap();
        let state = load_state(&path, None).unwrap();
        assert_eq!(
            vec![(1_700_000_000.0, 300, 100)],
            state.trackers["alpha"].account
        );
        assert_eq!("2026-12-01", state.trackers["alpha"].daily[0].day);
    }

    #[test]
    fn a_missing_state_starts_empty() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(
            State::default(),
            load_state(&folder.path().join("none.json"), None).unwrap()
        );
    }

    #[test]
    fn a_broken_state_stops_ratio_instead_of_wiping_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        fs::write(&path, "{broken").unwrap();
        assert!(load_state(&path, None).is_err());
    }

    #[test]
    fn dead_controls_are_dropped_and_single_tracker_ones_move_to_the_first() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("controls.json");
        fs::write(
            &path,
            r#"{"switches": {"hold": false, "free": true, "adopt": true, "twins": true, "paid": true, "volume:gps": false, "quantity_seed": false}, "numbers": {"floor": 1.0, "daily_gb": 5, "free_max_gb": 0.5}}"#,
        )
        .unwrap();
        let controls = Controls::load(&path, &settings());
        let snapshot = controls.snapshot(&settings());
        assert!(!snapshot.on("hold:alpha"));
        assert!(snapshot.on("hold:beta"));
        assert!(snapshot.on("clean_public"));
        assert!(!snapshot.switches.contains_key("hold"));
        assert!(!snapshot.switches.contains_key("free"));
        assert_eq!(1.0, snapshot.numbers["floor:alpha"]);
        assert_eq!(2.0, snapshot.numbers["floor:beta"]);
        assert_eq!(100.0, snapshot.numbers["farm_size_gb"]);
        assert!(!snapshot.numbers.contains_key("free_max_gb"));
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            json!({"switches": {"hold:alpha": false}, "numbers": {"floor:alpha": 1.0}}),
            saved
        );
    }

    #[test]
    fn a_control_out_of_range_or_unknown_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut controls = Controls::load(&folder.path().join("controls.json"), &settings());
        assert!(controls.change("floor:alpha", &json!(9)).is_err());
        assert!(controls.change("floor:alpha", &json!(true)).is_err());
        assert!(controls.change("hold:alpha", &json!(1)).is_err());
        assert!(controls.change("floor", &json!(2.5)).is_err());
        assert!(controls.change("floor:gamma", &json!(2.5)).is_err());
        assert!(controls.change("free", &json!(true)).is_err());
        assert!(controls.change("floor:beta", &json!(2.5)).is_ok());
        assert_eq!(2.5, controls.snapshot(&settings()).numbers["floor:beta"]);
    }

    #[test]
    fn totals_entered_by_hand_survive_a_restart_for_a_tracker_without_a_key_only() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("controls.json");
        let mut settings = settings();
        settings.sites[1].key.clear();
        let mut controls = Controls::load(&path, &settings);
        let entry = json!({"uploaded_gb": 300.5, "downloaded_gb": 100});
        assert!(controls.change("totals:alpha", &entry).is_err());
        assert!(
            controls
                .change("totals:beta", &json!({"uploaded_gb": 3}))
                .is_err()
        );
        let negative = json!({"uploaded_gb": 3, "downloaded_gb": -1});
        assert!(controls.change("totals:beta", &negative).is_err());
        controls.change("totals:beta", &entry).unwrap();
        let entered = controls.snapshot(&settings).totals;
        assert_eq!(300.5, entered["totals:beta"].uploaded_gb);
        let restarted = Controls::load(&path, &settings);
        assert_eq!(entered, restarted.snapshot(&settings).totals);
        settings.sites[1].key = "key".into();
        let keyed = Controls::load(&path, &settings);
        assert!(keyed.snapshot(&settings).totals.is_empty());
    }

    #[test]
    fn a_weight_takes_a_number_from_zero_up_and_survives_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("controls.json");
        let mut controls = Controls::load(&path, &settings());
        for refused in [json!(-0.1), json!("2"), json!(true), Value::Null] {
            assert!(controls.change("weight:renee", &refused).is_err());
        }
        assert!(controls.change("weight:", &json!(1)).is_err());
        controls.change("weight:renee", &json!(0)).unwrap();
        controls.change("weight:otto", &json!(2.5)).unwrap();
        let weights = Controls::load(&path, &settings())
            .snapshot(&settings())
            .weights;
        assert_eq!(0.0, weights["renee"]);
        assert_eq!(2.5, weights["otto"]);
    }

    #[test]
    fn a_control_that_cannot_be_saved_does_not_take_effect() {
        let folder = tempfile::tempdir().unwrap();
        let mut controls = Controls::load(
            &folder.path().join("missing").join("controls.json"),
            &settings(),
        );
        assert!(controls.change("hold:alpha", &json!(false)).is_err());
        assert!(controls.snapshot(&settings()).on("hold:alpha"));
    }

    #[test]
    fn the_numbers_of_the_controls_override_the_settings() {
        let folder = tempfile::tempdir().unwrap();
        let mut controls = Controls::load(&folder.path().join("controls.json"), &settings());
        controls.change("farm_size_gb", &json!(150)).unwrap();
        controls.change("floor:beta", &json!(1.5)).unwrap();
        let effective = settings().with(&controls.snapshot(&settings()));
        assert_eq!(150.0 * GB, effective.farm_size);
        assert_eq!(2.0, effective.sites[0].floor);
        assert_eq!(1.5, effective.sites[1].floor);
    }
}
