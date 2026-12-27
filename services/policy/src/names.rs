use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Book {
    #[serde(rename = "judged-10-to-60")]
    pub named: BTreeMap<String, i64>,
}

pub fn load(path: &Path) -> Book {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save(path: &Path, book: &Book) -> Result<(), String> {
    let text = serde_json::to_string_pretty(book).map_err(|error| error.to_string())?;
    common::files::replace(path, text + "\n")
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn the_named_files_survive_and_the_position_of_the_loop_goes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("upgrades.json");
        fs::write(
            &path,
            r#"{"judged-10-to-60": {"EpisodeFiles": 15256, "MovieFiles": 402}, "last": [191, 2]}"#,
        )
        .unwrap();
        save(&path, &load(&path)).unwrap();
        let kept: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            json!({"judged-10-to-60": {"EpisodeFiles": 15256, "MovieFiles": 402}}),
            kept
        );
    }

    #[test]
    fn a_missing_file_or_another_way_to_judge_starts_over() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("upgrades.json");
        assert_eq!(Book::default(), load(&path));
        fs::write(&path, r#"{"judged-full": {"EpisodeFiles": 12}}"#).unwrap();
        assert_eq!(Book::default(), load(&path));
    }
}
