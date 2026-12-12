use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const FAILED: [&str; 2] = ["FAILURE", "ERROR"];
const BOTS: [&str; 3] = ["renovate", "dependabot", "github-actions"];

fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Pull {
    #[serde(default, deserialize_with = "lenient")]
    pub additions: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub author: String,
    #[serde(default)]
    pub ci: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub created: String,
    #[serde(default, deserialize_with = "lenient")]
    pub deletions: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub draft: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub files: u64,
    #[serde(default, deserialize_with = "lenient")]
    pub labels: Vec<String>,
    #[serde(default)]
    pub merge: Option<String>,
    pub number: u64,
    pub repo: String,
    #[serde(default)]
    pub review: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub sha: String,
    pub state: String,
    #[serde(default, deserialize_with = "lenient")]
    pub title: String,
    #[serde(default, deserialize_with = "lenient")]
    pub url: String,
}

pub type Pulls = BTreeMap<String, Pull>;

pub fn key(pull: &Pull) -> String {
    format!("{}#{}", pull.repo, pull.number)
}

pub fn failed(ci: Option<&str>) -> bool {
    ci.is_some_and(|ci| FAILED.contains(&ci))
}

pub fn ci_label(ci: Option<&str>) -> &'static str {
    match ci {
        Some("SUCCESS") => "verte",
        Some("FAILURE" | "ERROR") => "en échec",
        Some("PENDING") => "en cours",
        Some("EXPECTED") => "en attente",
        _ => "aucune",
    }
}

pub fn stats(pulls: &Pulls) -> Value {
    let open: Vec<&Pull> = pulls.values().filter(|pull| pull.state == "OPEN").collect();
    let bots = open
        .iter()
        .filter(|pull| BOTS.contains(&pull.author.as_str()) || pull.author.ends_with("[bot]"))
        .count();
    let failing = open
        .iter()
        .filter(|pull| failed(pull.ci.as_deref()))
        .count();
    json!({"open": open.len(), "bots": bots, "failing": failing})
}

pub fn load(path: &Path) -> Result<Option<Pulls>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| format!("{} is not a state: {error}", path.display())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

pub fn save(path: &Path, pulls: &Pulls) -> Result<(), String> {
    let fail = |error: std::io::Error| format!("Cannot write {}: {error}", path.display());
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(fail)?;
    }
    let text = serde_json::to_string_pretty(pulls).map_err(|error| error.to_string())? + "\n";
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(fail)?;
    fs::rename(&temporary, path).map_err(fail)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn pull(number: u64) -> Pull {
        Pull {
            repo: "Amaroke/Jellynas".into(),
            number,
            title: format!("Update thing {number}"),
            url: format!("https://github.com/Amaroke/Jellynas/pull/{number}"),
            author: "renovate".into(),
            state: "OPEN".into(),
            sha: "a1".into(),
            ci: Some("SUCCESS".into()),
            ..Pull::default()
        }
    }

    pub fn with(number: u64, change: impl FnOnce(&mut Pull)) -> Pull {
        let mut found = pull(number);
        change(&mut found);
        found
    }

    pub fn keyed(pulls: impl IntoIterator<Item = Pull>) -> Pulls {
        pulls.into_iter().map(|pull| (key(&pull), pull)).collect()
    }

    fn in_state(value: &str) -> impl Fn(&mut Pull) {
        move |pull| pull.state = value.into()
    }

    #[test]
    fn the_counts_cover_open_pulls_only() {
        let pulls = keyed([
            pull(1),
            with(2, |pull| {
                pull.ci = Some("FAILURE".into());
                pull.author = "Amaroke".into();
            }),
            with(3, in_state("MERGED")),
        ]);
        assert_eq!(json!({"open": 2, "bots": 1, "failing": 1}), stats(&pulls));
    }

    fn folder() -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let state = folder.path().join("pr-radar").join("state.json");
        (folder, state)
    }

    #[test]
    fn a_saved_state_reads_back() {
        let (_folder, state) = folder();
        assert_eq!(None, load(&state).unwrap());
        save(&state, &keyed([pull(1)])).unwrap();
        assert_eq!(Some(keyed([pull(1)])), load(&state).unwrap());
    }

    #[test]
    fn a_state_written_by_the_python_radar_reads() {
        let (_folder, state) = folder();
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        fs::write(
            &state,
            r#"{
  "Amaroke/Jellynas#1": {
    "author": "renovate",
    "ci": null,
    "draft": false,
    "number": 1,
    "repo": "Amaroke/Jellynas",
    "sha": "a1",
    "state": "OPEN",
    "title": "Update thing 1",
    "url": "https://github.com/Amaroke/Jellynas/pull/1"
  },
  "Amaroke/Jellynas#2": {
    "additions": 3,
    "author": "Amaroke",
    "ci": "FAILURE",
    "created": "2026-11-17T20:00:00Z",
    "deletions": 1,
    "draft": false,
    "files": 2,
    "labels": ["major"],
    "merge": "BLOCKED",
    "number": 2,
    "repo": "Amaroke/Jellynas",
    "review": null,
    "sha": "b2",
    "state": "OPEN",
    "title": "Fix été",
    "url": "https://github.com/Amaroke/Jellynas/pull/2"
  }
}
"#,
        )
        .unwrap();
        let previous = load(&state).unwrap().unwrap();
        assert_eq!(None, previous["Amaroke/Jellynas#1"].ci);
        assert_eq!("Fix été", previous["Amaroke/Jellynas#2"].title);
    }
}
