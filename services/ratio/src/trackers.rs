use std::collections::BTreeSet;

pub const SLOTS: usize = 3;
pub const BLOCKED: f64 = 0.8;
pub const EVEN: f64 = 1.0;
pub const GOAL: f64 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub name: String,
    pub display: String,
    pub announce: String,
    pub url: String,
    pub key: String,
    pub indexers: Vec<String>,
    pub floor: f64,
    pub blocked: f64,
    pub even: f64,
    pub goal: f64,
}

fn ids(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect()
}

fn or(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.into()
    } else {
        text
    }
}

pub fn from_env(read: impl Fn(&str) -> String, floor: f64) -> Result<Vec<Site>, String> {
    let mut sites: Vec<Site> = vec![];
    let mut names = BTreeSet::new();
    for slot in 1..=SLOTS {
        let get = |field: &str| read(&format!("TRACKER_{slot}_{field}")).trim().to_string();
        let name = get("NAME").to_lowercase();
        if name.is_empty() {
            continue;
        }
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!(
                "Set TRACKER_{slot}_NAME in .env to letters, digits and dashes only"
            ));
        }
        if !names.insert(name.clone()) {
            return Err(format!(
                "TRACKER_{slot}_NAME repeats {name}, give each tracker its own name"
            ));
        }
        let url = get("URL").trim_end_matches('/').to_string();
        if url.is_empty() {
            return Err(format!(
                "Set TRACKER_{slot}_URL in .env to the address of {name}"
            ));
        }
        sites.push(Site {
            display: or(get("DISPLAY_NAME"), &name),
            announce: or(get("ANNOUNCE").to_lowercase(), &name),
            url,
            key: get("API_KEY"),
            indexers: ids(&get("INDEXER_IDS")),
            floor,
            blocked: BLOCKED,
            even: EVEN,
            goal: GOAL,
            name,
        });
    }
    Ok(sites)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> String {
        let found: HashMap<String, String> = pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        move |name| found.get(name).cloned().unwrap_or_default()
    }

    #[test]
    fn each_filled_slot_becomes_a_tracker() {
        let sites = from_env(
            env(&[
                ("TRACKER_1_NAME", "Alpha"),
                ("TRACKER_1_URL", "https://alpha.example/"),
                ("TRACKER_1_API_KEY", "k1"),
                ("TRACKER_1_INDEXER_IDS", "3, 7"),
                ("TRACKER_3_NAME", "beta"),
                ("TRACKER_3_DISPLAY_NAME", "Beta Club"),
                ("TRACKER_3_ANNOUNCE", "BETA-TRACK"),
                ("TRACKER_3_URL", "https://beta.example"),
            ]),
            1.2,
        )
        .unwrap();
        assert_eq!(2, sites.len());
        assert_eq!("alpha", sites[0].name);
        assert_eq!("alpha", sites[0].display);
        assert_eq!("alpha", sites[0].announce);
        assert_eq!("https://alpha.example", sites[0].url);
        assert_eq!(vec!["3", "7"], sites[0].indexers);
        assert_eq!(1.2, sites[0].floor);
        assert_eq!("Beta Club", sites[1].display);
        assert_eq!("beta-track", sites[1].announce);
        assert!(sites[1].key.is_empty());
    }

    #[test]
    fn no_tracker_is_a_valid_setup() {
        assert!(from_env(env(&[]), 1.2).unwrap().is_empty());
    }

    #[test]
    fn a_broken_tracker_is_refused() {
        let missing_url = env(&[("TRACKER_1_NAME", "alpha")]);
        assert!(from_env(missing_url, 1.2).is_err());
        let twice = env(&[
            ("TRACKER_1_NAME", "alpha"),
            ("TRACKER_1_URL", "https://a.example"),
            ("TRACKER_2_NAME", "ALPHA"),
            ("TRACKER_2_URL", "https://b.example"),
        ]);
        assert!(from_env(twice, 1.2).is_err());
        let odd = env(&[
            ("TRACKER_1_NAME", "al:pha"),
            ("TRACKER_1_URL", "https://a.example"),
        ]);
        assert!(from_env(odd, 1.2).is_err());
    }
}
