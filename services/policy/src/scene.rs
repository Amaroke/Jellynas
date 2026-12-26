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

fn tag<'a>(stream: &'a Value, key: &str) -> Option<&'a str> {
    stream["tags"]
        .as_object()?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, value)| value.as_str())
}

fn language(stream: &Value) -> String {
    tag(stream, "language").unwrap_or_default().to_lowercase()
}

fn forced(stream: &Value) -> bool {
    (stream["disposition"]["forced"].as_i64() == Some(1) || titled(stream, "forced"))
        && !titled(stream, "full")
}

fn titled(stream: &Value, word: &str) -> bool {
    tag(stream, "title").is_some_and(|title| title.to_lowercase().contains(word))
}

fn commentary(stream: &Value) -> bool {
    stream["disposition"]["comment"].as_i64() == Some(1) || titled(stream, "comment")
}

struct Said {
    x265: bool,
    multi: bool,
    vostfr: bool,
    marked: bool,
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
        marked: false,
    };
    for (index, word) in words.iter().enumerate() {
        found.x265 |= matches!(*word, "x265" | "h265")
            || word.starts_with("hevc")
            || (matches!(*word, "x" | "h") && next(index) == "265");
        found.multi |= *word == "multi" && !next(index).starts_with("sub");
        found.vostfr |=
            (word.starts_with("vost") && word.contains("fr")) || word.starts_with("subfr");
        found.marked |= *word == "jnok";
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

#[derive(Clone, Copy)]
pub struct File {
    pub size: i64,
    pub french: bool,
    pub anime: bool,
    pub planned: Option<f64>,
    pub finale: bool,
}

const MIB_A_MINUTE: (f64, f64) = (10.0, 60.0);

fn title_words(stream: &Value) -> Vec<String> {
    tag(stream, "title")
        .unwrap_or_default()
        .to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

fn french_audio(stream: &Value) -> bool {
    let found = language(stream);
    if UNKNOWN.contains(&found.as_str()) {
        return title_words(stream).iter().any(|word| {
            matches!(
                word.as_str(),
                "vf" | "vff"
                    | "vfi"
                    | "vf2"
                    | "vfq"
                    | "fr"
                    | "french"
                    | "truefrench"
                    | "français"
                    | "francais"
            )
        });
    }
    french(&found)
        || title_words(stream).iter().any(|word| {
            matches!(
                word.as_str(),
                "vff" | "vfi" | "vf2" | "vfq" | "truefrench" | "français" | "francais"
            )
        })
}

fn quebec(stream: &Value) -> bool {
    title_words(stream).iter().any(|word| {
        word == "vfq"
            || word.starts_with("québ")
            || word.starts_with("queb")
            || word.starts_with("canad")
    })
}

fn cover(stream: &Value) -> bool {
    stream["disposition"]["attached_pic"].as_i64() == Some(1)
}

fn clock(time: &str) -> Option<f64> {
    time.split(':')
        .try_fold(0.0, |total, part| {
            Some(total * 60.0 + part.parse::<f64>().ok()?)
        })
        .map(|seconds| seconds / 60.0)
        .filter(|minutes| *minutes > 0.0)
}

fn minutes(media: &Value, streams: &[Value]) -> Option<f64> {
    streams
        .iter()
        .find(|stream| stream["codec_type"].as_str() == Some("video") && !cover(stream))
        .and_then(|picture| {
            [picture["duration"].as_str(), tag(picture, "duration")]
                .into_iter()
                .flatten()
                .find_map(clock)
        })
        .or_else(|| clock(media["runTime"].as_str()?))
}

const FAR: f64 = 10.0;

fn lasts_as_planned(total: f64, file: File) -> bool {
    file.planned.is_none_or(|planned| {
        let longer = !file.finale && total > planned * 1.5;
        let shorter = total < planned * 0.5;
        (total - planned).abs() <= FAR || !(longer || shorter)
    })
}

pub fn compliant(media: &Value, file: File) -> bool {
    let streams = streams(media);
    let of = |kind: &'static str| {
        streams
            .iter()
            .filter(move |stream| stream["codec_type"].as_str() == Some(kind))
    };
    let picture = of("video").filter(|stream| !cover(stream)).any(|stream| {
        let wide = stream["width"].as_i64().unwrap_or_default() >= 1800;
        let tall = stream["height"].as_i64().unwrap_or_default() >= 1000;
        (wide || tall) && matches!(stream["codec_name"].as_str(), Some("h264" | "hevc"))
    });
    let audio: Vec<&Value> = of("audio").filter(|stream| !commentary(stream)).collect();
    let dubbed = audio
        .iter()
        .any(|stream| french_audio(stream) && !quebec(stream));
    let original = file.french || audio.iter().any(|stream| !french_audio(stream));
    let subtitled = of("subtitle").any(|stream| french(&language(stream)) && !forced(stream));
    let languages = if file.anime {
        original && (dubbed || subtitled)
    } else {
        dubbed
    };
    let timed = minutes(media, &streams).is_some_and(|total| {
        let rate = file.size as f64 / 1_048_576.0 / total;
        (MIB_A_MINUTE.0..=MIB_A_MINUTE.1).contains(&rate) && lasts_as_planned(total, file)
    });
    picture && languages && timed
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
    linked: bool,
    file: File,
}

pub const MARK: &str = "JNOK";

fn context(table: &str) -> Option<(&'static str, &'static str)> {
    match table {
        "EpisodeFiles" => Some((
            "s.OriginalLanguage = 2, s.SeriesType = 2, e.Planned, e.Finale, e.File IS NOT NULL",
            "LEFT JOIN Series s ON s.Id = f.SeriesId \
             LEFT JOIN (SELECT EpisodeFileId AS File, \
             CASE WHEN MIN(Runtime) > 0 THEN CAST(SUM(Runtime) AS REAL) END AS Planned, \
             MAX(FinaleType IS NOT NULL) AS Finale \
             FROM Episodes GROUP BY EpisodeFileId) e ON e.File = f.Id",
        )),
        "MovieFiles" => Some((
            "d.OriginalLanguage = 2, p.Name = 'Anime 1080p', NULL, NULL, 1",
            "LEFT JOIN Movies m ON m.Id = f.MovieId \
             LEFT JOIN MovieMetadata d ON d.Id = m.MovieMetadataId \
             LEFT JOIN QualityProfiles p ON p.Id = m.QualityProfileId",
        )),
        _ => None,
    }
}

pub fn fix(connection: &Connection, table: &str, after: i64) -> Result<(usize, i64), String> {
    let Some(context) = context(table) else {
        return Err(format!("{table} is no table of files"));
    };
    let fail = |error: rusqlite::Error| format!("{table}: {error}");
    let mut changes: Vec<(i64, Option<String>, String)> = vec![];
    let mut last = after;
    let mut waiting = false;
    {
        let mut statement = connection
            .prepare(&format!(
                "SELECT f.Id, f.SceneName, f.OriginalFilePath, f.RelativePath, f.MediaInfo, \
                 f.ReleaseGroup, f.Size, {} FROM {table} f {} WHERE f.Id > ?1 ORDER BY f.Id",
                context.0, context.1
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
                    linked: row.get(11)?,
                    file: File {
                        size: row.get(6)?,
                        french: row.get::<_, Option<bool>>(7)?.unwrap_or_default(),
                        anime: row.get::<_, Option<bool>>(8)?.unwrap_or_default(),
                        planned: row.get(9)?,
                        finale: row.get::<_, Option<bool>>(10)?.unwrap_or_default(),
                    },
                })
            })
            .map_err(fail)?;
        for row in rows {
            let row = row.map_err(fail)?;
            waiting |= !row.linked;
            if !waiting {
                last = row.id;
            }
            if !row.linked {
                continue;
            }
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
            let mut missing = tags(&name, &media);
            if compliant(&media, row.file) && !said(&name).marked {
                missing.push(MARK);
            }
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
                 OriginalFilePath TEXT, RelativePath TEXT, MediaInfo TEXT, ReleaseGroup TEXT, \
                 SeriesId INTEGER, Size INTEGER NOT NULL DEFAULT 0); \
                 CREATE TABLE Series (Id INTEGER PRIMARY KEY, OriginalLanguage INTEGER, \
                 SeriesType INTEGER); \
                 CREATE TABLE Episodes (Id INTEGER PRIMARY KEY, EpisodeFileId INTEGER, \
                 Runtime INTEGER NOT NULL, FinaleType TEXT); \
                 CREATE TABLE MovieFiles (Id INTEGER PRIMARY KEY, MovieId INTEGER, SceneName TEXT, \
                 OriginalFilePath TEXT, RelativePath TEXT, MediaInfo TEXT, ReleaseGroup TEXT, \
                 Size INTEGER NOT NULL DEFAULT 0); \
                 CREATE TABLE Movies (Id INTEGER PRIMARY KEY, MovieMetadataId INTEGER, \
                 QualityProfileId INTEGER); \
                 CREATE TABLE MovieMetadata (Id INTEGER PRIMARY KEY, OriginalLanguage INTEGER); \
                 CREATE TABLE QualityProfiles (Id INTEGER PRIMARY KEY, Name TEXT)",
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
            connection
                .execute(
                    "INSERT INTO Episodes (EpisodeFileId, Runtime) VALUES (?1, 100)",
                    [id],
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

    const MIB: i64 = 1024 * 1024;

    fn video(codec: &str, width: i64, height: i64) -> Value {
        json!({"codec_type": "video", "codec_name": codec, "width": width, "height": height,
               "disposition": {}, "tags": {}})
    }

    fn film(streams: Vec<Value>) -> Value {
        let mut found = media(streams);
        found["runTime"] = json!("01:40:00.0000000");
        found
    }

    fn multi(picture: Value) -> Value {
        film(vec![
            picture,
            stream("audio", "ac3", "fre", 0, "VFF"),
            stream("audio", "ac3", "eng", 0, ""),
        ])
    }

    const FILM: File = File {
        size: 3000 * MIB,
        french: false,
        anime: false,
        planned: None,
        finale: false,
    };

    #[test]
    fn a_1080p_multi_film_within_the_sizes_is_compliant() {
        assert!(compliant(&multi(video("h264", 1920, 1080)), FILM));
        assert!(compliant(&multi(video("hevc", 1920, 800)), FILM));
        assert!(compliant(&multi(video("h264", 1440, 1080)), FILM));
    }

    #[test]
    fn a_720p_or_an_odd_codec_is_not_compliant() {
        assert!(!compliant(&multi(video("h264", 1280, 720)), FILM));
        assert!(!compliant(&multi(video("av1", 1920, 1080)), FILM));
        assert!(!compliant(&multi(video("vc1", 1920, 1080)), FILM));
    }

    #[test]
    fn a_cover_picture_is_no_video() {
        let cover = json!({"codec_type": "video", "codec_name": "mjpeg", "width": 600,
                           "height": 900, "disposition": {"attached_pic": 1}, "tags": {}});
        let mut file = multi(video("h264", 1920, 1080));
        let mut streams = streams(&file);
        streams.insert(0, cover);
        file["rawStreamData"] = json!(json!({"streams": streams}).to_string());
        assert!(compliant(&file, FILM));
    }

    #[test]
    fn the_size_must_stay_between_10_and_60_mib_a_minute() {
        let file = multi(video("h264", 1920, 1080));
        let at = |mib: i64| File {
            size: mib * 100 * MIB,
            ..FILM
        };
        assert!(compliant(&file, at(10)));
        assert!(compliant(&file, at(60)));
        assert!(!compliant(&file, at(9)));
        assert!(!compliant(&file, at(61)));
        let mut timeless = file.clone();
        timeless["runTime"] = json!(null);
        assert!(!compliant(&timeless, FILM));
    }

    fn lasting(container: &str, picture: &str) -> Value {
        let mut found = multi(video("h264", 1920, 1080));
        let mut streams = streams(&found);
        streams[0]["tags"] = json!({"DURATION": picture});
        found["rawStreamData"] = json!(json!({"streams": streams}).to_string());
        found["runTime"] = json!(container);
        found
    }

    fn planned(size: i64, planned: f64, finale: bool) -> File {
        File {
            size: size * MIB,
            planned: Some(planned),
            finale,
            ..FILM
        }
    }

    #[test]
    fn a_file_far_from_the_time_of_its_episode_is_not_compliant() {
        let of = |time: &str| lasting(time, "");
        assert!(!compliant(&of("00:45:54"), planned(1400, 25.0, false)));
        assert!(!compliant(&of("00:20:00"), planned(600, 45.0, false)));
        assert!(compliant(&of("00:45:54"), planned(1400, 50.0, false)));
        assert!(compliant(&of("00:22:50"), planned(700, 25.0, false)));
        assert!(compliant(&of("00:03:06"), planned(90, 2.0, false)));
        assert!(compliant(&of("00:03:06"), planned(90, 7.0, false)));
    }

    #[test]
    fn a_finale_may_last_longer_but_not_less() {
        let of = |time: &str| lasting(time, "");
        assert!(compliant(&of("00:44:00"), planned(1100, 20.0, true)));
        assert!(!compliant(&of("00:20:00"), planned(600, 45.0, true)));
    }

    #[test]
    fn the_time_of_the_picture_wins_over_a_wrong_container() {
        let file = lasting("01:41:22.2430000", "00:42:04.773000000");
        assert!(compliant(&file, planned(890, 42.0, false)));
        let unread = lasting("00:42:04", "N/A");
        assert!(compliant(&unread, planned(890, 42.0, false)));
        let mut seconds = lasting("01:41:22", "");
        let mut streams = streams(&seconds);
        streams[0]["duration"] = json!("2524.773");
        seconds["rawStreamData"] = json!(json!({"streams": streams}).to_string());
        assert!(compliant(&seconds, planned(890, 42.0, false)));
    }

    #[test]
    fn a_quebec_dub_is_no_french_audio() {
        let quebec = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "fre", 0, "VFQ"),
            stream("audio", "ac3", "eng", 0, ""),
        ]);
        assert!(!compliant(&quebec, FILM));
        let canada = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "fre", 0, "French (Canada)"),
            stream("audio", "ac3", "eng", 0, ""),
        ]);
        assert!(!compliant(&canada, FILM));
        let both = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "fre", 0, "VFQ"),
            stream("audio", "ac3", "fre", 0, "VFF"),
            stream("audio", "ac3", "eng", 0, ""),
        ]);
        assert!(compliant(&both, FILM));
    }

    #[test]
    fn untagged_tracks_are_read_from_their_title() {
        let file = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "aac", "", 0, "Français VFF HE-AAC 7.1"),
            stream("audio", "aac", "", 0, "English HE-AAC 7.1"),
        ]);
        assert!(compliant(&file, FILM));
    }

    #[test]
    fn a_film_or_a_show_needs_only_french_audio() {
        let french = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "fre", 0, ""),
        ]);
        assert!(compliant(&french, FILM));
        let original = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "eng", 0, ""),
            stream("subtitle", "srt", "fre", 0, ""),
        ]);
        assert!(!compliant(&original, FILM));
    }

    #[test]
    fn a_commentary_is_no_original_audio() {
        let file = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "fre", 0, ""),
            stream("audio", "ac3", "jpn", 0, "Commentary"),
        ]);
        assert!(!compliant(
            &file,
            File {
                anime: true,
                ..FILM
            }
        ));
    }

    #[test]
    fn an_anime_needs_its_original_audio_and_french_subtitles_or_audio() {
        let anime_file = File {
            anime: true,
            ..FILM
        };
        let subtitled = film(vec![
            video("hevc", 1920, 1080),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        assert!(compliant(&subtitled, anime_file));
        assert!(!compliant(&subtitled, FILM));
        let forced = film(vec![
            video("hevc", 1920, 1080),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 1, ""),
        ]);
        assert!(!compliant(&forced, anime_file));
        let dubbed = film(vec![
            video("hevc", 1920, 1080),
            stream("audio", "aac", "jpn", 0, ""),
            stream("audio", "aac", "fre", 0, ""),
        ]);
        assert!(compliant(&dubbed, anime_file));
        let french_only = film(vec![
            video("hevc", 1920, 1080),
            stream("audio", "aac", "fre", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        assert!(!compliant(&french_only, anime_file));
    }

    #[test]
    fn a_language_tag_in_capitals_is_read() {
        let capital = |language: &str| {
            json!({"codec_type": "audio", "codec_name": "ac3", "disposition": {},
                   "tags": {"LANGUAGE": language, "title": "Surround"}})
        };
        let file = film(vec![
            video("h264", 1920, 800),
            capital("fre"),
            capital("eng"),
        ]);
        assert!(compliant(&file, FILM));
    }

    #[test]
    fn a_french_title_wins_over_a_wrong_language_tag() {
        let file = film(vec![
            video("hevc", 1920, 800),
            stream(
                "audio",
                "ac3",
                "eng",
                0,
                "Français (VFF) [AC3 5.1 @448 kbps]",
            ),
            stream("audio", "ac3", "eng", 0, "English [AC3 5.1 @448 kbps]"),
        ]);
        assert!(compliant(&file, FILM));
        let english = film(vec![
            video("hevc", 1920, 800),
            stream("audio", "ac3", "eng", 0, "English (French release)"),
        ]);
        assert!(!compliant(&english, FILM));
    }

    #[test]
    fn full_subtitles_flagged_forced_are_full() {
        let file = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "ac3", "jpn", 0, "JPN VO : AC3 5.1"),
            stream("subtitle", "subrip", "fre", 1, "FR Full : SRT"),
        ]);
        let anime_file = File {
            anime: true,
            ..FILM
        };
        assert!(compliant(&file, anime_file));
        assert_eq!(vec!["VOSTFR"], tags("Film 2012 1080p H264-GRP", &file));
    }

    #[test]
    fn no_streams_is_not_compliant() {
        assert!(!compliant(&json!({}), FILM));
    }

    #[test]
    fn fix_marks_a_compliant_episode() {
        let file = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        let connection = library(&[
            (
                1,
                Some("Show S01E01 1080p WEB H264-GRP"),
                None,
                "a.mkv",
                file.clone(),
            ),
            (
                2,
                Some("Show S01E02 1080p WEB H264-GRP"),
                None,
                "b.mkv",
                file,
            ),
        ]);
        connection
            .execute_batch(&format!(
                "INSERT INTO Series VALUES (3, 8, 2), (4, 8, 0); \
                 UPDATE EpisodeFiles SET Size = {}; \
                 UPDATE EpisodeFiles SET SeriesId = 3 WHERE Id = 1; \
                 UPDATE EpisodeFiles SET SeriesId = 4 WHERE Id = 2",
                3000 * MIB
            ))
            .unwrap();
        assert_eq!(2, fix(&connection, "EpisodeFiles", 0).unwrap().0);
        assert_eq!(
            Some("Show S01E01 1080p WEB H264-GRP VOSTFR JNOK".to_string()),
            scene_of(&connection, 1)
        );
        assert_eq!(
            Some("Show S01E02 1080p WEB H264-GRP VOSTFR".to_string()),
            scene_of(&connection, 2)
        );
        assert_eq!(0, fix(&connection, "EpisodeFiles", 0).unwrap().0);
    }

    fn anime_library(files: i64) -> Connection {
        let info = film(vec![
            video("h264", 1920, 1080),
            stream("audio", "aac", "jpn", 0, ""),
            stream("subtitle", "ass", "fre", 0, ""),
        ]);
        let rows: Vec<Fixture> = (1..=files)
            .map(|id| (id, Some("Show VOSTFR"), None, "a.mkv", info.clone()))
            .collect();
        let connection = library(&rows);
        connection
            .execute_batch(&format!(
                "INSERT INTO Series VALUES (3, 8, 2); \
                 UPDATE EpisodeFiles SET SeriesId = 3, Size = {}",
                3000 * MIB
            ))
            .unwrap();
        connection
    }

    fn marked(connection: &Connection, id: i64) -> bool {
        scene_of(connection, id).unwrap().ends_with(MARK)
    }

    #[test]
    fn fix_compares_a_file_with_all_its_episodes() {
        let connection = anime_library(5);
        connection
            .execute_batch(
                "UPDATE Episodes SET Runtime = 50 WHERE EpisodeFileId IN (1, 2, 3); \
                 UPDATE Episodes SET FinaleType = 'season' WHERE EpisodeFileId = 2; \
                 INSERT INTO Episodes (EpisodeFileId, Runtime) VALUES (3, 50), (4, 0); \
                 UPDATE Episodes SET Runtime = 0 WHERE EpisodeFileId = 5",
            )
            .unwrap();
        fix(&connection, "EpisodeFiles", 0).unwrap();
        assert_eq!(
            vec![false, true, true, true, true],
            (1..=5)
                .map(|id| marked(&connection, id))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn fix_waits_for_the_episode_of_a_file() {
        let connection = anime_library(3);
        connection
            .execute_batch("UPDATE Episodes SET EpisodeFileId = 0 WHERE EpisodeFileId = 2")
            .unwrap();
        assert_eq!((2, 1), fix(&connection, "EpisodeFiles", 0).unwrap());
        assert!(!marked(&connection, 2));
        connection
            .execute_batch("UPDATE Episodes SET EpisodeFileId = 2 WHERE EpisodeFileId = 0")
            .unwrap();
        assert_eq!((1, 3), fix(&connection, "EpisodeFiles", 1).unwrap());
        assert!(marked(&connection, 2));
    }

    #[test]
    fn fix_marks_a_compliant_french_film() {
        let connection = library(&[]);
        let file = film(vec![
            video("hevc", 1920, 800),
            stream("audio", "ac3", "fre", 0, ""),
        ]);
        connection
            .execute(
                "INSERT INTO MovieFiles (Id, MovieId, SceneName, MediaInfo, Size) \
                 VALUES (1, 5, 'Film 2020 1080p BluRay x265-GRP', ?1, ?2)",
                (file.to_string(), 3000 * MIB),
            )
            .unwrap();
        connection
            .execute_batch(
                "INSERT INTO Movies VALUES (5, 6, 7); \
                 INSERT INTO MovieMetadata VALUES (6, 2); \
                 INSERT INTO QualityProfiles VALUES (7, 'MULTi 1080p')",
            )
            .unwrap();
        assert_eq!(1, fix(&connection, "MovieFiles", 0).unwrap().0);
        let scene: Option<String> = connection
            .query_row("SELECT SceneName FROM MovieFiles WHERE Id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            Some("Film 2020 1080p BluRay x265-GRP JNOK".to_string()),
            scene
        );
    }
}
