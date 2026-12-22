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
    stream["disposition"]["forced"].as_i64() == Some(1)
        || stream["tags"]["title"]
            .as_str()
            .is_some_and(|title| title.to_lowercase().contains("forced"))
}

pub fn tags(name: &str, media: &Value) -> Vec<&'static str> {
    let lower = name.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    let streams = streams(media);
    let of = |kind: &'static str| {
        streams
            .iter()
            .filter(move |stream| stream["codec_type"].as_str() == Some(kind))
    };
    let audio: Vec<String> = of("audio").map(language).collect();
    let french_audio = audio.iter().any(|found| french(found));
    let original_audio = audio
        .iter()
        .any(|found| !french(found) && !UNKNOWN.contains(&found.as_str()));
    let french_subtitles =
        of("subtitle").any(|stream| french(&language(stream)) && !forced(stream));
    let mut found = vec![];
    if of("video").any(|stream| stream["codec_name"].as_str() == Some("hevc"))
        && !says(&["x265", "h265", "h.265", "hevc"])
    {
        found.push("x265");
    }
    if french_audio && original_audio && !says(&["multi"]) {
        found.push("MULTi");
    }
    if french_subtitles && original_audio && !says(&["vostfr", "subfrench", "stfr"]) {
        found.push("VOSTFR");
    }
    found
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

type Row = (
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub fn fix(connection: &Connection, table: &str) -> Result<usize, String> {
    if !LIBRARIES.iter().any(|(_, known)| *known == table) {
        return Err(format!("{table} is no table of files"));
    }
    let fail = |error: rusqlite::Error| format!("{table}: {error}");
    let mut changes: Vec<(i64, Option<String>, String)> = vec![];
    {
        let mut statement = connection
            .prepare(&format!(
                "SELECT Id, SceneName, OriginalFilePath, RelativePath, MediaInfo FROM {table}"
            ))
            .map_err(fail)?;
        let rows = statement
            .query_map([], |row| -> rusqlite::Result<Row> {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .map_err(fail)?;
        for row in rows {
            let (id, scene, original, relative, info) = row.map_err(fail)?;
            let media = info
                .and_then(|info| serde_json::from_str::<Value>(&info).ok())
                .unwrap_or(Value::Null);
            let Some(name) = base(scene.as_deref(), original.as_deref(), relative.as_deref())
            else {
                continue;
            };
            let missing = tags(&name, &media);
            if !missing.is_empty() {
                changes.push((id, scene, format!("{name} {}", missing.join(" "))));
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
    Ok(done)
}

pub fn fix_library(database: &Path, table: &str) -> Result<usize, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(database, flags)
        .map_err(|error| format!("{}: {error}", database.display()))?;
    connection
        .busy_timeout(Duration::from_secs(10))
        .map_err(|error| error.to_string())?;
    fix(&connection, table)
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
                 OriginalFilePath TEXT, RelativePath TEXT, MediaInfo TEXT)",
            )
            .unwrap();
        for (id, scene, original, relative, info) in rows {
            connection
                .execute(
                    "INSERT INTO EpisodeFiles VALUES (?1, ?2, ?3, ?4, ?5)",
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
        assert_eq!(2, fix(&connection, "EpisodeFiles").unwrap());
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
        assert_eq!(0, fix(&connection, "EpisodeFiles").unwrap());
    }

    #[test]
    fn fix_refuses_an_unknown_table() {
        let connection = library(&[]);
        assert!(fix(&connection, "Users; DROP TABLE EpisodeFiles").is_err());
    }
}
