use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::env;
use std::sync::{Mutex, OnceLock};
use thiserror::Error;

static REGISTRY: OnceLock<Mutex<Option<TrackerRegistry>>> = OnceLock::new();

fn get_registry() -> Result<TrackerRegistry, ConfigError> {
    let mutex = REGISTRY.get_or_init(|| Mutex::new(None));
    let mut guard = mutex.lock().unwrap();
    if guard.is_none() {
        *guard = Some(load_trackers()?);
    }
    Ok(guard.as_ref().unwrap().clone())
}

pub fn reset_registry() {
    if let Some(mutex) = REGISTRY.get() {
        let mut guard = mutex.lock().unwrap();
        *guard = None;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracker {
    pub name: String,
    pub display_name: String,
    pub url: String,
    pub api_key: String,
    pub prowlarr_indexer_ids: Vec<u64>,
    pub ratio_hold: bool,
    pub cross_seed_enabled: bool,
    pub farm_enabled: bool,
    pub category: String,
}

#[derive(Debug, Clone, Default)]
pub struct TrackerRegistry {
    trackers: Vec<Tracker>,
    by_name: HashMap<String, Tracker>,
}

impl TrackerRegistry {
    pub fn get() -> Result<TrackerRegistry, ConfigError> {
        get_registry()
    }

    pub fn iter_all(&self) -> impl Iterator<Item = &Tracker> {
        self.trackers.iter()
    }

    pub fn iter_farm(&self) -> impl Iterator<Item = &Tracker> {
        self.trackers.iter().filter(|t| t.farm_enabled)
    }

    pub fn iter_cross_seed(&self) -> impl Iterator<Item = &Tracker> {
        self.trackers.iter().filter(|t| t.cross_seed_enabled)
    }

    pub fn iter_hold(&self) -> impl Iterator<Item = &Tracker> {
        self.trackers.iter().filter(|t| t.ratio_hold)
    }

    pub fn get_by_name(&self, name: &str) -> Option<&Tracker> {
        self.by_name.get(name)
    }

    pub fn farm_trackers(&self) -> Vec<&Tracker> {
        self.iter_farm().collect()
    }

    pub fn cross_seed_trackers(&self) -> Vec<&Tracker> {
        self.iter_cross_seed().collect()
    }

    pub fn hold_trackers(&self) -> Vec<&Tracker> {
        self.iter_hold().collect()
    }

    pub fn prowlarr_indexer_ids_for_farm(&self) -> Vec<u64> {
        self.iter_farm()
            .flat_map(|t| t.prowlarr_indexer_ids.clone())
            .collect()
    }

    pub fn prowlarr_indexer_ids_for_cross_seed(&self) -> Vec<u64> {
        self.iter_cross_seed()
            .flat_map(|t| t.prowlarr_indexer_ids.clone())
            .collect()
    }

    pub fn prowlarr_indexer_ids_for_hold(&self) -> Vec<u64> {
        self.iter_hold()
            .flat_map(|t| t.prowlarr_indexer_ids.clone())
            .collect()
    }
}

#[derive(Debug, Error, Clone)]
pub enum ConfigError {
    #[error("no trackers configured (set TRACKER_0_NAME, TRACKER_0_URL, etc.)")]
    NoTrackers,
    #[error("tracker {index}: missing {field}")]
    MissingField { index: usize, field: &'static str },
    #[error("tracker {index}: invalid {field}: {error}")]
    InvalidField {
        index: usize,
        field: &'static str,
        error: String,
    },
    #[error("duplicate tracker name: {name}")]
    DuplicateName { name: String },
}

fn load_trackers() -> Result<TrackerRegistry, ConfigError> {
    let mut trackers = Vec::new();
    let mut by_name = HashMap::new();

    for index in 0.. {
        let prefix = format!("TRACKER_{}_", index);

        let name = match env::var(format!("{}NAME", prefix)) {
            Ok(v) if !v.is_empty() => v,
            Ok(_) => break,
            Err(_) => break,
        };

        let display_name =
            env::var(format!("{}DISPLAY_NAME", prefix)).unwrap_or_else(|_| name.clone());

        let url = env::var(format!("{}URL", prefix)).map_err(|_| ConfigError::MissingField {
            index,
            field: "URL",
        })?;

        let api_key =
            env::var(format!("{}API_KEY", prefix)).map_err(|_| ConfigError::MissingField {
                index,
                field: "API_KEY",
            })?;

        let prowlarr_indexer_ids = env::var(format!("{}PROWLARR_INDEXER_IDS", prefix))
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().parse())
            .collect::<Result<Vec<u64>, _>>()
            .map_err(|e| ConfigError::InvalidField {
                index,
                field: "PROWLARR_INDEXER_IDS",
                error: e.to_string(),
            })?;

        let ratio_hold = env::var(format!("{}RATIO_HOLD", prefix))
            .unwrap_or_default()
            .parse()
            .unwrap_or(false);

        let cross_seed_enabled = env::var(format!("{}CROSS_SEED_ENABLED", prefix))
            .unwrap_or_default()
            .parse()
            .unwrap_or(false);

        let farm_enabled = env::var(format!("{}FARM_ENABLED", prefix))
            .unwrap_or_default()
            .parse()
            .unwrap_or(false);

        let category =
            env::var(format!("{}CATEGORY", prefix)).unwrap_or_else(|_| name.to_lowercase());

        let tracker = Tracker {
            name: name.clone(),
            display_name,
            url,
            api_key,
            prowlarr_indexer_ids,
            ratio_hold,
            cross_seed_enabled,
            farm_enabled,
            category,
        };

        if by_name.contains_key(&name) {
            return Err(ConfigError::DuplicateName { name });
        }

        by_name.insert(name, tracker.clone());
        trackers.push(tracker);
    }

    if trackers.is_empty() {
        return Err(ConfigError::NoTrackers);
    }

    Ok(TrackerRegistry { trackers, by_name })
}

pub mod test_helpers {
    use std::env;

    pub fn set_tracker_env(index: usize, vars: &[(&str, &str)]) {
        for (key, value) in vars {
            env::set_var(format!("TRACKER_{}_{}", index, key), value);
        }
    }

    pub fn clear_tracker_env(index: usize) {
        let prefix = format!("TRACKER_{}_", index);
        for key in [
            "NAME",
            "DISPLAY_NAME",
            "URL",
            "API_KEY",
            "PROWLARR_INDEXER_IDS",
            "RATIO_HOLD",
            "CROSS_SEED_ENABLED",
            "FARM_ENABLED",
            "CATEGORY",
        ] {
            env::remove_var(format!("{}{}", prefix, key));
        }
    }

    pub fn clear_all_tracker_env() {
        for i in 0..10 {
            clear_tracker_env(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::{clear_all_tracker_env, set_tracker_env};

    fn setup() {
        clear_all_tracker_env();
        reset_registry();
    }

    fn teardown() {
        clear_all_tracker_env();
        reset_registry();
    }

    #[test]
    fn loads_single_tracker_from_env() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("PROWLARR_INDEXER_IDS", "3,7"),
                ("RATIO_HOLD", "true"),
                ("CROSS_SEED_ENABLED", "true"),
                ("FARM_ENABLED", "true"),
                ("CATEGORY", "alpha"),
            ],
        );

        let registry = load_trackers().unwrap();
        assert_eq!(registry.trackers.len(), 1);
        let t = &registry.trackers[0];
        assert_eq!(t.name, "alpha");
        assert_eq!(t.url, "https://alpha.example.org");
        assert_eq!(t.api_key, "secret123");
        assert_eq!(t.prowlarr_indexer_ids, vec![3, 7]);
        assert!(t.ratio_hold);
        assert!(t.cross_seed_enabled);
        assert!(t.farm_enabled);
        assert_eq!(t.category, "alpha");

        teardown();
    }

    #[test]
    fn loads_multiple_trackers_from_env() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "tl"),
                ("URL", "https://tracker.example"),
                ("API_KEY", "secret456"),
            ],
        );

        let registry = load_trackers().unwrap();
        assert_eq!(registry.trackers.len(), 2);
        assert_eq!(registry.trackers[0].name, "alpha");
        assert_eq!(registry.trackers[1].name, "tl");

        teardown();
    }

    #[test]
    fn defaults_for_optional_fields() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
            ],
        );

        let registry = load_trackers().unwrap();
        let t = &registry.trackers[0];
        assert_eq!(t.display_name, "alpha");
        assert_eq!(t.prowlarr_indexer_ids, vec![]);
        assert!(!t.ratio_hold);
        assert!(!t.cross_seed_enabled);
        assert!(!t.farm_enabled);
        assert_eq!(t.category, "alpha");

        teardown();
    }

    #[test]
    fn filters_farm_trackers() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("FARM_ENABLED", "true"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "tl"),
                ("URL", "https://tracker.example"),
                ("API_KEY", "secret456"),
                ("FARM_ENABLED", "false"),
            ],
        );

        let registry = load_trackers().unwrap();
        let farm: Vec<_> = registry.iter_farm().collect();
        assert_eq!(farm.len(), 1);
        assert_eq!(farm[0].name, "alpha");

        teardown();
    }

    #[test]
    fn filters_cross_seed_trackers() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("CROSS_SEED_ENABLED", "true"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "tl"),
                ("URL", "https://tracker.example"),
                ("API_KEY", "secret456"),
                ("CROSS_SEED_ENABLED", "false"),
            ],
        );

        let registry = load_trackers().unwrap();
        let cs: Vec<_> = registry.iter_cross_seed().collect();
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].name, "alpha");

        teardown();
    }

    #[test]
    fn filters_hold_trackers() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("RATIO_HOLD", "true"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "tl"),
                ("URL", "https://tracker.example"),
                ("API_KEY", "secret456"),
                ("RATIO_HOLD", "false"),
            ],
        );

        let registry = load_trackers().unwrap();
        let hold: Vec<_> = registry.iter_hold().collect();
        assert_eq!(hold.len(), 1);
        assert_eq!(hold[0].name, "alpha");

        teardown();
    }

    #[test]
    fn collects_prowlarr_indexer_ids() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("PROWLARR_INDEXER_IDS", "3,7"),
                ("FARM_ENABLED", "true"),
                ("CROSS_SEED_ENABLED", "true"),
                ("RATIO_HOLD", "true"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "tl"),
                ("URL", "https://tracker.example"),
                ("API_KEY", "secret456"),
                ("PROWLARR_INDEXER_IDS", "5,9"),
                ("FARM_ENABLED", "true"),
                ("CROSS_SEED_ENABLED", "true"),
                ("RATIO_HOLD", "true"),
            ],
        );

        let registry = load_trackers().unwrap();
        assert_eq!(registry.prowlarr_indexer_ids_for_farm(), vec![3, 7, 5, 9]);
        assert_eq!(
            registry.prowlarr_indexer_ids_for_cross_seed(),
            vec![3, 7, 5, 9]
        );
        assert_eq!(registry.prowlarr_indexer_ids_for_hold(), vec![3, 7, 5, 9]);

        teardown();
    }

    #[test]
    fn rejects_duplicate_names() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
            ],
        );
        set_tracker_env(
            1,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha-2.example.org"),
                ("API_KEY", "secret456"),
            ],
        );

        let result = load_trackers();
        assert!(matches!(result, Err(ConfigError::DuplicateName { .. })));

        teardown();
    }

    #[test]
    fn rejects_invalid_prowlarr_indexer_ids() {
        setup();
        set_tracker_env(
            0,
            &[
                ("NAME", "alpha"),
                ("URL", "https://alpha.example.org"),
                ("API_KEY", "secret123"),
                ("PROWLARR_INDEXER_IDS", "3,abc"),
            ],
        );

        let result = load_trackers();
        assert!(matches!(
            result,
            Err(ConfigError::InvalidField {
                field: "PROWLARR_INDEXER_IDS",
                ..
            })
        ));

        teardown();
    }
}
