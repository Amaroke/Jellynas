use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub const LIBRARIES: [(&str, &str); 2] = [
    ("/sources/sonarr/sonarr.db", "EpisodeFiles"),
    ("/sources/radarr/radarr.db", "MovieFiles"),
];

const UNKNOWN: [&str; 4] = ["", "und", "zxx", "mis"];

fn french(language: &str) -> bool {
    matches!(language, "fre" | "fra" | "fr")
}

fn streams(media: &Value) -> Vec<Value> {
    media["rawStreamData"]
        .as_str()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|data| data["streams"].as_array().cloned())
        .unwrap_or_default()
}

fn language(stream: &Value) -> String {
    stream["tags"]["language"]
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
}

fn forced(stream: &Value) -> bool {
    stream["disposition"]["forced"].as_i64() == Some(1) || titled(stream, "forced")
}

fn titled(stream: &Value, word: &str) -> bool {
    stream["tags"]["title"]
        .as_str()
        .is_some_and(|title| title.to_lowercase().contains(word))
}

fn commentary(stream: &Value) -> bool {
    stream["disposition"]["comment"].as_i64() == Some(1) || titled(stream, "comment")
}

struct Said {
    x265: bool,
    multi: bool,
    vostfr: bool,
}

fn said(name: &str) -> Said {
    let lower = name.to_lowercase();
    let words: Vec<&str> = lower
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let next = |index: usize| words.get(index + 1).copied().unwrap_or_default();
    let mut found = Said {
        x265: false,
        multi: false,
        vostfr: false,
    };
    for (index, word) in words.iter().enumerate() {
        found.x265 |= matches!(*word, "x265" | "h265")
            || word.starts_with("hevc")
            || (matches!(*word, "x" | "h") && next(index) == "265");
        found.multi |= *word == "multi" && !next(index).starts_with("sub");
        found.vostfr |=
            (word.starts_with("vost") && word.contains("fr")) || word.starts_with("subfr");
    }
    found
}

pub fn tags(name: &str, media: &Value) -> Vec<&'static str> {
    let said = said(name);
    let streams = streams(media);
    let of = |kind: &'static str| {
        streams
            .iter()
            .filter(move |stream| stream["codec_type"].as_str() == Some(kind))
    };
    let audio: Vec<String> = of("audio")
        .filter(|stream| !commentary(stream))
        .map(language)
        .collect();
    let french_audio = audio.iter().any(|found| french(found));
    let tagged_original = audio
        .iter()
        .any(|found| !french(found) && !UNKNOWN.contains(&found.as_str()));
    let original_audio = tagged_original || (!french_audio && !audio.is_empty());
    let french_subtitles =
        of("subtitle").any(|stream| french(&language(stream)) && !forced(stream));
    let mut found = vec![];
    if of("video").any(|stream| stream["codec_name"].as_str() == Some("hevc")) && !said.x265 {
        found.push("x265");
    }
    if french_audio && tagged_original && !said.multi {
        found.push("MULTi");
    }
    if french_subtitles && original_audio && !said.vostfr {
        found.push("VOSTFR");
    }
    found
}

fn named(name: &str, group: Option<&str>, missing: &[&str]) -> String {
    let tags = missing.join(" ");
    let suffix = group
        .map(str::trim)
        .filter(|group| !group.is_empty())
        .map(|group| format!("-{group}"));
    match suffix {
        Some(suffix) if name.ends_with(&suffix) && name.len() > suffix.len() => {
            let head = &name[..name.len() - suffix.len()];
            format!("{} {tags}{suffix}", head.trim_end())
        }
        _ => format!("{name} {tags}"),
    }
}

fn stem(path: &str) -> Option<String> {
    let file = Path::new(path).file_stem()?.to_str()?.trim();
    (!file.is_empty()).then(|| file.to_string())
}

pub fn base(scene: Option<&str>, original: Option<&str>, relative: Option<&str>) -> Option<String> {
    if let Some(scene) = scene.map(str::trim).filter(|scene| !scene.is_empty()) {
        return Some(scene.to_string());
    }
    [original, relative].into_iter().flatten().find_map(stem)
}

struct Row {
    id: i64,
    scene: Option<String>,
    original: Option<String>,
    relative: Option<String>,
    info: Option<String>,
    group: Option<String>,
}

pub fn fix(connection: &Connection, table: &str, after: i64) -> Result<(usize, i64), String> {
    if !LIBRARIES.iter().any(|(_, known)| *known == table) {
        return Err(format!("{table} is no table of files"));
    }
    let fail = |error: rusqlite::Error| format!("{table}: {error}");
    let mut changes: Vec<(i64, Option<String>, String)> = vec![];
    let mut last = after;
    {
        let mut statement = connection
            .prepare(&format!(
                "SELECT Id, SceneName, OriginalFilePath, RelativePath, MediaInfo, ReleaseGroup \
                 FROM {table} WHERE Id > ?1 ORDER BY Id"
            ))
            .map_err(fail)?;
        let rows = statement
            .query_map([after], |row| {
                Ok(Row {
                    id: row.get(0)?,
                    scene: row.get(1)?,
                    original: row.get(2)?,
                    relative: row.get(3)?,
                    info: row.get(4)?,
                    group: row.get(5)?,
                })
            })
            .map_err(fail)?;
        for row in rows {
            let row = row.map_err(fail)?;
            last = last.max(row.id);
            let media = row
                .info
                .and_then(|info| serde_json::from_str::<Value>(&info).ok())
                .unwrap_or(Value::Null);
            let Some(name) = base(
                row.scene.as_deref(),
                row.original.as_deref(),
                row.relative.as_deref(),
            ) else {
                continue;
            };
            let missing = tags(&name, &media);
            if !missing.is_empty() {
                let after = named(&name, row.group.as_deref(), &missing);
                changes.push((row.id, row.scene, after));
            }
        }
    }
    let mut done = 0;
    for (id, before, after) in changes {
        done += connection
            .execute(
                &format!("UPDATE {table} SET SceneName = ?1 WHERE Id = ?2 AND SceneName IS ?3"),
                (after, id, before),
            )
            .map_err(fail)?;
    }
    Ok((done, last))
}

pub fn fix_library(database: &Path, table: &str, after: i64) -> Result<(usize, i64), String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(database, flags)
        .map_err(|error| format!("{}: {error}", database.display()))?;
    connection
        .busy_timeout(Duration::from_secs(10))
        .map_err(|error| error.to_string())?;
    fix(&connection, table, after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stream(kind: &str, codec: &str, language: &str, forced: u8, title: &str) -> Value {
        json!({
            "codec_type": kind,
            "codec_name": codec,
            "disposition": {"forced": forced},
            "tags": {"language": language, "title": title},
        })
    }

    fn media(streams: Vec<Value>) -> Value {
        let raw = json!({"streams": streams}).to_string();
        json!({"rawStreamData": raw, "videoFormat": "ignored"})
    }

    fn anime() -> Value {
        media(vec![
            stream("video", "hevc", "jpn", 0, ""),
            stream("audio", "aac", "fre", 0, ""),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 1, "Forced"),
            stream("subtitle", "ass", "fre", 0, ""),
        ])
    }

    #[test]
    fn a_multi_anime_with_french_subtitles_gets_vostfr() {
        let name = "Ranma 1-2 (2024) S03E12 MULTi 1080p NF WEB-DL AAC2.0 H.265-Tsundere-Raws";
        assert_eq!(vec!["VOSTFR"], tags(name, &anime()));
    }

    #[test]
    fn a_name_that_says_everything_gets_nothing() {
        let name = "Show S01E01 MULTi VOSTFR 1080p WEB x265-GRP";
        assert!(tags(name, &anime()).is_empty());
    }

    #[test]
    fn a_bare_name_gets_every_tag_the_file_holds() {
        assert_eq!(
            vec!["x265", "MULTi", "VOSTFR"],
            tags("Show - S01E01 - Pilot", &anime())
        );
    }

    #[test]
    fn forced_french_subtitles_alone_are_no_vostfr() {
        let file = media(vec![
            stream("video", "h264", "und", 0, ""),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fra", 1, ""),
            stream("subtitle", "ass", "fre", 0, "Forced"),
        ]);
        assert!(tags("Show S01E01 1080p WEB H264-GRP", &file).is_empty());
    }

    #[test]
    fn french_audio_alone_is_neither_multi_nor_vostfr() {
        let file = media(vec![
            stream("video", "h264", "und", 0, ""),
            stream("audio", "ac3", "fra", 0, ""),
            stream("audio", "ac3", "und", 0, ""),
            stream("subtitle", "srt", "fre", 0, "SDH"),
        ]);
        assert!(tags("Film 2020 FRENCH 1080p WEB H264-GRP", &file).is_empty());
    }

    #[test]
    fn original_audio_with_french_subtitles_is_vostfr_but_not_multi() {
        let file = media(vec![
            stream("video", "h264", "und", 0, ""),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        assert_eq!(
            vec!["VOSTFR"],
            tags("Show S01E01 1080p WEB H264-GRP", &file)
        );
    }

    #[test]
    fn a_media_info_without_streams_gives_no_tag() {
        assert!(tags("Show S01E01", &json!({})).is_empty());
        assert!(tags("Show S01E01", &json!({"rawStreamData": "not json"})).is_empty());
    }

    #[test]
    fn the_base_is_the_scene_name_or_else_the_file_name() {
        assert_eq!(
            Some("Show.S01E01.WEB-GRP".to_string()),
            base(
                Some("Show.S01E01.WEB-GRP"),
                Some("dl/other.mkv"),
                Some("Season 1/x.mkv")
            )
        );
        assert_eq!(
            Some("Show.S01E01.WEB-GRP".to_string()),
            base(
                Some(" "),
                Some("shows/Show.S01E01.WEB-GRP.mkv"),
                Some("Season 1/x.mkv")
            )
        );
        assert_eq!(
            Some("Show - S01E01 - Pilot".to_string()),
            base(None, None, Some("Season 1/Show - S01E01 - Pilot.mkv"))
        );
        assert_eq!(None, base(None, Some(""), None));
    }

    type Fixture<'a> = (i64, Option<&'a str>, Option<&'a str>, &'a str, Value);

    fn library(rows: &[Fixture]) -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE EpisodeFiles (Id INTEGER PRIMARY KEY, SceneName TEXT, \
                 OriginalFilePath TEXT, RelativePath TEXT, MediaInfo TEXT, ReleaseGroup TEXT)",
            )
            .unwrap();
        for (id, scene, original, relative, info) in rows {
            connection
                .execute(
                    "INSERT INTO EpisodeFiles (Id, SceneName, OriginalFilePath, RelativePath, MediaInfo) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    (id, scene, original, relative, info.to_string()),
                )
                .unwrap();
        }
        connection
    }

    fn scene_of(connection: &Connection, id: i64) -> Option<String> {
        connection
            .query_row(
                "SELECT SceneName FROM EpisodeFiles WHERE Id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn fix_adds_the_missing_tags_and_leaves_the_rest() {
        let connection = library(&[
            (
                1,
                Some("Ranma S03E12 MULTi 1080p H.265-Raws"),
                None,
                "a.mkv",
                anime(),
            ),
            (
                2,
                Some("Show S01E01 MULTi VOSTFR x265-GRP"),
                None,
                "b.mkv",
                anime(),
            ),
            (
                3,
                None,
                Some("dl/Show.S01E02.1080p-GRP.mkv"),
                "c.mkv",
                anime(),
            ),
            (4, None, None, "Season 1/Show - S01E03.mkv", json!({})),
        ]);
        assert_eq!(2, fix(&connection, "EpisodeFiles", 0).unwrap().0);
        assert_eq!(
            Some("Ranma S03E12 MULTi 1080p H.265-Raws VOSTFR".to_string()),
            scene_of(&connection, 1)
        );
        assert_eq!(
            Some("Show S01E01 MULTi VOSTFR x265-GRP".to_string()),
            scene_of(&connection, 2)
        );
        assert_eq!(
            Some("Show.S01E02.1080p-GRP x265 MULTi VOSTFR".to_string()),
            scene_of(&connection, 3)
        );
        assert_eq!(None, scene_of(&connection, 4));
        assert_eq!(0, fix(&connection, "EpisodeFiles", 0).unwrap().0);
    }

    #[test]
    fn fix_refuses_an_unknown_table() {
        let connection = library(&[]);
        assert!(fix(&connection, "Users; DROP TABLE EpisodeFiles", 0).is_err());
    }

    #[test]
    fn multi_subs_is_no_multi_audio() {
        let name = "[Erai-raws] Show - 01 [1080p][Multi-Subs] [ABCD1234]";
        assert_eq!(vec!["x265", "MULTi", "VOSTFR"], tags(name, &anime()));
        assert_eq!(
            vec!["x265", "MULTi"],
            tags("Show 01 MultiSub VOSTFR", &anime())
        );
    }

    #[test]
    fn the_words_of_the_name_are_read_whole() {
        let name = "Multiverse S01E01 MULTi VOSTFRENCH 1080p HEVC10bit-GRP";
        assert!(tags(name, &anime()).is_empty());
        assert!(tags("Show S01E01 MULTi VFF SUBFRENCH H 265-GRP", &anime()).is_empty());
    }

    #[test]
    fn untagged_audio_alone_with_french_subtitles_is_vostfr() {
        let file = media(vec![
            stream("video", "h264", "und", 0, ""),
            stream("audio", "flac", "und", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        assert_eq!(vec!["VOSTFR"], tags("[Raws] Show - 01 [1080p]", &file));
    }

    #[test]
    fn a_commentary_track_is_no_original_audio() {
        let commentary = json!({
            "codec_type": "audio", "codec_name": "ac3",
            "disposition": {"comment": 1, "forced": 0},
            "tags": {"language": "eng"},
        });
        let titled = json!({
            "codec_type": "audio", "codec_name": "ac3",
            "disposition": {"comment": 0},
            "tags": {"language": "eng", "title": "Director's Commentary"},
        });
        let file = media(vec![
            stream("video", "h264", "und", 0, ""),
            stream("audio", "ac3", "fre", 0, ""),
            commentary,
            titled,
            stream("subtitle", "srt", "fre", 0, ""),
        ]);
        assert!(tags("Film 2020 FRENCH 1080p BluRay H264-GRP", &file).is_empty());
    }

    #[test]
    fn the_tags_go_before_the_release_group() {
        let connection = library(&[
            (
                1,
                Some("Ranma S03E12 MULTi 1080p H.265-Tsundere-Raws"),
                None,
                "a.mkv",
                anime(),
            ),
            (2, Some("Show S01E01 1080p WEB"), None, "b.mkv", anime()),
        ]);
        connection
            .execute_batch(
                "UPDATE EpisodeFiles SET ReleaseGroup = 'Tsundere-Raws' WHERE Id = 1; \
                 UPDATE EpisodeFiles SET ReleaseGroup = 'GRP' WHERE Id = 2",
            )
            .unwrap();
        assert_eq!(2, fix(&connection, "EpisodeFiles", 0).unwrap().0);
        assert_eq!(
            Some("Ranma S03E12 MULTi 1080p H.265 VOSTFR-Tsundere-Raws".to_string()),
            scene_of(&connection, 1)
        );
        assert_eq!(
            Some("Show S01E01 1080p WEB x265 MULTi VOSTFR".to_string()),
            scene_of(&connection, 2)
        );
    }

    #[test]
    fn fix_starts_after_the_last_file_seen() {
        let connection = library(&[
            (1, Some("A S01E01 1080p WEB"), None, "a.mkv", anime()),
            (5, Some("B S01E01 1080p WEB"), None, "b.mkv", anime()),
        ]);
        assert_eq!((1, 5), fix(&connection, "EpisodeFiles", 1).unwrap());
        assert_eq!(
            Some("A S01E01 1080p WEB".to_string()),
            scene_of(&connection, 1)
        );
        assert_eq!((0, 5), fix(&connection, "EpisodeFiles", 5).unwrap());
        assert_eq!((0, 9), fix(&connection, "EpisodeFiles", 9).unwrap());
    }
}
