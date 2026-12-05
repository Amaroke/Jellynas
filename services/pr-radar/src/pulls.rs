use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

pub const FAILED: [&str; 2] = ["FAILURE", "ERROR"];
const BOTS: [&str; 3] = ["renovate", "dependabot", "github-actions"];
const TITLE_LENGTH: usize = 256;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Opened,
    Failed,
    Merged,
    Closed,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Opened => "nouvelle PR",
            Kind::Failed => "CI en échec",
            Kind::Merged => "mergée",
            Kind::Closed => "fermée sans merge",
        }
    }

    fn color(self) -> u32 {
        match self {
            Kind::Opened => 0x3FB950,
            Kind::Failed => 0xF85149,
            Kind::Merged => 0xA371F7,
            Kind::Closed => 0x8B949E,
        }
    }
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

pub fn events(previous: &Pulls, current: &Pulls) -> Vec<(Kind, Pull)> {
    let mut found = Vec::new();
    for (key, pull) in current {
        let old = previous.get(key);
        let kind = if pull.state == "OPEN" {
            match old {
                Some(old) if old.state == "OPEN" => {
                    let fails = failed(pull.ci.as_deref())
                        && (!failed(old.ci.as_deref()) || old.sha != pull.sha);
                    fails.then_some(Kind::Failed)
                }
                _ => Some(Kind::Opened),
            }
        } else if old.is_none_or(|old| old.state == "OPEN") {
            Some(if pull.state == "MERGED" {
                Kind::Merged
            } else {
                Kind::Closed
            })
        } else {
            None
        };
        if let Some(kind) = kind {
            found.push((kind, pull.clone()));
        }
    }
    found
}

pub fn embed(kind: Kind, pull: &Pull) -> Value {
    let title = format!("#{} {}", pull.number, pull.title);
    let title = if title.chars().count() <= TITLE_LENGTH {
        title
    } else {
        title.chars().take(TITLE_LENGTH - 1).chain(['…']).collect()
    };
    let mut fields = vec![json!({"name": "Auteur", "value": pull.author, "inline": true})];
    if matches!(kind, Kind::Opened | Kind::Failed) {
        fields.push(json!({"name": "CI", "value": ci_label(pull.ci.as_deref()), "inline": true}));
    }
    if pull.draft && kind == Kind::Opened {
        fields.push(json!({"name": "Brouillon", "value": "oui", "inline": true}));
    }
    json!({
        "author": {"name": format!("{} · {}", pull.repo, kind.label())},
        "title": title,
        "url": pull.url,
        "color": kind.color(),
        "fields": fields,
    })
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

pub fn poll(
    state: &Path,
    read: impl FnOnce() -> Result<Pulls, String>,
    send: impl FnOnce(Vec<Value>) -> Result<(), String>,
) -> Result<Vec<(Kind, Pull)>, String> {
    let current = read()?;
    let found = match load(state)? {
        Some(previous) => events(&previous, &current),
        None => Vec::new(),
    };
    if !found.is_empty() {
        send(
            found
                .iter()
                .map(|(kind, pull)| embed(*kind, pull))
                .collect(),
        )?;
    }
    save(state, &current)?;
    Ok(found)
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

    fn ci(value: &str) -> impl Fn(&mut Pull) {
        move |pull| pull.ci = Some(value.into())
    }

    #[test]
    fn a_new_pull_is_announced() {
        assert_eq!(
            vec![(Kind::Opened, pull(1))],
            events(&Pulls::new(), &keyed([pull(1)]))
        );
    }

    #[test]
    fn a_known_pull_says_nothing_while_nothing_changes() {
        assert!(events(&keyed([pull(1)]), &keyed([pull(1)])).is_empty());
    }

    #[test]
    fn a_ci_that_turns_red_is_announced_once() {
        let red = with(1, ci("FAILURE"));
        assert_eq!(
            vec![(Kind::Failed, red.clone())],
            events(&keyed([with(1, ci("PENDING"))]), &keyed([red.clone()]))
        );
        assert!(events(&keyed([red.clone()]), &keyed([red])).is_empty());
    }

    #[test]
    fn a_new_commit_that_fails_again_is_announced() {
        let again = with(1, |pull| {
            pull.ci = Some("FAILURE".into());
            pull.sha = "b2".into();
        });
        assert_eq!(
            1,
            events(&keyed([with(1, ci("ERROR"))]), &keyed([again])).len()
        );
    }

    #[test]
    fn a_merge_and_a_close_are_announced_once() {
        let merged = with(1, in_state("MERGED"));
        let closed = with(2, in_state("CLOSED"));
        let now = keyed([merged.clone(), closed.clone()]);
        assert_eq!(
            vec![(Kind::Merged, merged), (Kind::Closed, closed)],
            events(&keyed([pull(1), pull(2)]), &now)
        );
        assert!(events(&now, &now).is_empty());
    }

    #[test]
    fn a_pull_merged_between_two_polls_is_still_announced() {
        let merged = with(3, in_state("MERGED"));
        assert_eq!(
            vec![(Kind::Merged, merged.clone())],
            events(&Pulls::new(), &keyed([merged]))
        );
    }

    #[test]
    fn a_new_pull_names_its_repo_author_and_ci() {
        let message = embed(
            Kind::Opened,
            &with(5, |pull| {
                pull.ci = Some("PENDING".into());
                pull.draft = true;
            }),
        );
        assert_eq!("Amaroke/Jellynas · nouvelle PR", message["author"]["name"]);
        assert_eq!("#5 Update thing 5", message["title"]);
        assert_eq!("https://github.com/Amaroke/Jellynas/pull/5", message["url"]);
        let names: Vec<&Value> = message["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| &field["name"])
            .collect();
        assert_eq!(vec!["Auteur", "CI", "Brouillon"], names);
        assert_eq!("en cours", message["fields"][1]["value"]);
    }

    #[test]
    fn each_kind_has_its_own_color() {
        let colors: std::collections::BTreeSet<u64> =
            [Kind::Opened, Kind::Failed, Kind::Merged, Kind::Closed]
                .into_iter()
                .map(|kind| embed(kind, &pull(1))["color"].as_u64().unwrap())
                .collect();
        assert_eq!(4, colors.len());
    }

    #[test]
    fn a_long_title_fits_discord() {
        let long = with(1, |pull| pull.title = "x".repeat(400));
        let title = embed(Kind::Opened, &long)["title"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(256, title.chars().count());
        assert!(title.ends_with('…'));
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

    fn saved(path: &Path) -> Pulls {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn the_first_poll_stays_silent_and_remembers() {
        let (_folder, state) = folder();
        let mut sent = Vec::new();
        let found = poll(
            &state,
            || Ok(keyed([pull(1)])),
            |embeds| {
                sent.push(embeds);
                Ok(())
            },
        )
        .unwrap();
        assert!(found.is_empty());
        assert!(sent.is_empty());
        assert_eq!(keyed([pull(1)]), saved(&state));
    }

    #[test]
    fn later_polls_send_what_changed_in_one_batch() {
        let (_folder, state) = folder();
        let mut sent = Vec::new();
        poll(&state, || Ok(keyed([pull(1)])), |_| Ok(())).unwrap();
        poll(
            &state,
            || Ok(keyed([with(1, in_state("MERGED")), pull(2)])),
            |embeds| {
                sent.push(embeds);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(1, sent.len());
        let kinds: Vec<&str> = sent[0]
            .iter()
            .map(|item| {
                item["author"]["name"]
                    .as_str()
                    .unwrap()
                    .split(" · ")
                    .nth(1)
                    .unwrap()
            })
            .collect();
        assert_eq!(vec!["mergée", "nouvelle PR"], kinds);
    }

    #[test]
    fn a_failed_send_keeps_the_old_state_to_retry() {
        let (_folder, state) = folder();
        poll(&state, || Ok(keyed([pull(1)])), |_| Ok(())).unwrap();
        let failed = poll(
            &state,
            || Ok(keyed([pull(2)])),
            |_| Err("Discord is down".into()),
        );
        assert_eq!(Err("Discord is down".to_string()), failed.map(|_| ()));
        assert_eq!(keyed([pull(1)]), saved(&state));
    }

    #[test]
    fn a_state_written_by_the_python_radar_reads_without_reposting() {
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
        let found = poll(&state, || Ok(previous.clone()), |_| Ok(())).unwrap();
        assert!(found.is_empty());
        assert_eq!(previous, saved(&state));
    }
}
