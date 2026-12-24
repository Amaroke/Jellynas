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
    pub received: Vec<(f64, f64)>,
    pub uploaded: Vec<(f64, f64)>,
    pub daily: Vec<Day>,
    pub shown_account: Option<crate::clients::Account>,
    pub priority: Option<i64>,
    pub ranked: Vec<String>,
    pub tally: Option<Tally>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct State {
    pub transfers: BTreeMap<String, (i64, i64)>,
    pub free: BTreeMap<String, f64>,
    pub filed_at: f64,
    pub origins: BTreeMap<String, (String, String)>,
    pub history: BTreeMap<String, Vec<(f64, i64, i64)>>,
    #[serde(rename = "zen")]
    pub farm_time: BTreeMap<String, (i64, i64)>,
    pub report: Report,
    pub trackers: BTreeMap<String, Standing>,
    pub credit: crate::credit::Credit,
}

pub fn load_state(path: &Path) -> Result<State, String> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(State::default());
        }
        Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
    };
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    common::files::replace(path, bytes)
        .map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

pub const SWITCHES: [(&str, bool); 1] = [("clean_public", true)];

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
    totals: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub sites: Vec<Site>,
    pub cross_seed_key: String,
}

impl Settings {
    pub fn site(&self, name: &str) -> Option<&Site> {
        self.sites.iter().find(|site| site.name == name)
    }

    fn known(&self) -> Known {
        let switches = SWITCHES
            .iter()
            .map(|(name, on)| (name.to_string(), *on))
            .collect();
        let totals = self
            .sites
            .iter()
            .filter(|site| site.by_hand())
            .map(|site| of_tracker("totals", &site.name))
            .collect();
        Known { switches, totals }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Snapshot {
    pub switches: BTreeMap<String, bool>,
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

impl Controls {
    pub fn load(path: &Path, settings: &Settings) -> Controls {
        let saved: Value = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        let known = settings.known();
        let chosen = Chosen {
            switches: kept(
                &saved,
                "switches",
                known.switches.iter().map(|(name, _)| name),
            ),
            totals: kept(&saved, "totals", known.totals.iter()),
            weights: BTreeMap::deserialize(&saved["weights"]).unwrap_or_default(),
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

    pub fn snapshot(&self) -> Snapshot {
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
        Snapshot {
            switches,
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
        }
    }

    #[test]
    fn a_state_with_trackers_loads_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        let mut state = State::default();
        state.trackers.insert(
            "beta".into(),
            Standing {
                priority: Some(13),
                ..Standing::default()
            },
        );
        write_json(&path, &state).unwrap();
        assert_eq!(state, load_state(&path).unwrap());
    }

    #[test]
    fn a_state_that_still_holds_the_pauses_loads_without_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        fs::write(
            &path,
            r#"{"zen": {"a": [5, 6]}, "trackers": {"alpha": {"paused": true, "held": true, "restore": {"3": 1}, "account": [[1700000000.0, 300, 100, 1500.0]], "priority": 13, "daily": [{"day": "2026-12-01", "zen": 1500.0}]}}}"#,
        )
        .unwrap();
        let state = load_state(&path).unwrap();
        assert_eq!((5, 6), state.farm_time["a"]);
        assert_eq!(Some(13), state.trackers["alpha"].priority);
        assert_eq!("2026-12-01", state.trackers["alpha"].daily[0].day);
        assert_eq!(json!([5, 6]), json!(state)["zen"]["a"]);
    }

    #[test]
    fn a_missing_state_starts_empty() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(
            State::default(),
            load_state(&folder.path().join("none.json")).unwrap()
        );
    }

    #[test]
    fn a_broken_state_stops_ratio_instead_of_wiping_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("state.json");
        fs::write(&path, "{broken").unwrap();
        assert!(load_state(&path).is_err());
    }

    #[test]
    fn dead_controls_are_dropped_the_tracker_ones_included() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("controls.json");
        fs::write(
            &path,
            r#"{"switches": {"hold": false, "hold:alpha": false, "clean_public": false, "free": true, "force_upgrade": true}, "numbers": {"floor": 1.0, "floor:alpha": 1.2, "blocked:alpha": 0.8, "even:beta": 1.0, "goal:beta": 3.0, "farm_size_gb": 50, "free_max_gb": 0.5}}"#,
        )
        .unwrap();
        let controls = Controls::load(&path, &settings());
        let snapshot = controls.snapshot();
        assert!(!snapshot.on("clean_public"));
        assert_eq!(
            vec!["clean_public"],
            snapshot.switches.keys().collect::<Vec<_>>()
        );
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(json!({"switches": {"clean_public": false}}), saved);
    }

    #[test]
    fn a_control_out_of_range_or_unknown_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let mut controls = Controls::load(&folder.path().join("controls.json"), &settings());
        assert!(controls.change("farm_size_gb", &json!(150)).is_err());
        assert!(controls.change("clean_public", &json!(1)).is_err());
        assert!(controls.change("force_upgrade", &json!(true)).is_err());
        for gone in ["floor:alpha", "blocked:alpha", "even:alpha", "goal:alpha"] {
            assert!(controls.change(gone, &json!(1.5)).is_err(), "{gone}");
        }
        assert!(controls.change("hold:alpha", &json!(false)).is_err());
        assert!(controls.change("free", &json!(true)).is_err());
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
        let entered = controls.snapshot().totals;
        assert_eq!(300.5, entered["totals:beta"].uploaded_gb);
        let restarted = Controls::load(&path, &settings);
        assert_eq!(entered, restarted.snapshot().totals);
        settings.sites[1].key = "key".into();
        let keyed = Controls::load(&path, &settings);
        assert!(keyed.snapshot().totals.is_empty());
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
        let weights = Controls::load(&path, &settings()).snapshot().weights;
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
        assert!(controls.change("clean_public", &json!(false)).is_err());
        assert!(controls.snapshot().on("clean_public"));
    }
}
