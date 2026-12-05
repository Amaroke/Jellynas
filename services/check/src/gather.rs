use crate::api::{agent, clean};
use crate::input::Input;
use gix::status::UntrackedFiles;
use jiff::{SignedDuration, Timestamp};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::Path;

const BODY_LIMIT: u64 = 64 * 1024 * 1024;
const LOG_WINDOW: SignedDuration = SignedDuration::from_hours(24);
const LOSSY: &str = "('mp3', 'm4a', 'aac', 'ogg', 'opus')";

pub trait Docker {
    fn get(&self, path: &str) -> Result<Vec<u8>, String>;
}

pub struct Proxy(pub String);

impl Docker for Proxy {
    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let mut response = agent()
            .get(format!("{}{path}", self.0))
            .call()
            .map_err(clean)?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(clean)?;
        if (200..300).contains(&status) {
            Ok(body)
        } else {
            Err(format!(
                "HTTP {status}: {}",
                String::from_utf8_lossy(&body)
                    .chars()
                    .take(200)
                    .collect::<String>()
            ))
        }
    }
}

fn health(status: &str) -> Option<&'static str> {
    [
        ("(healthy)", "healthy"),
        ("(unhealthy)", "unhealthy"),
        ("(health: starting)", "starting"),
    ]
    .into_iter()
    .find_map(|(marker, health)| status.contains(marker).then_some(health))
}

pub fn containers(docker: &impl Docker, names: &[&str], input: &mut Input) -> Result<(), String> {
    let listed: Value = serde_json::from_slice(&docker.get("/containers/json?all=1")?)
        .map_err(|error| error.to_string())?;
    let listed = listed.as_array().cloned().unwrap_or_default();
    for name in names {
        let slashed = format!("/{name}");
        let found = listed.iter().find(|container| {
            container["Names"]
                .as_array()
                .is_some_and(|aliases| aliases.iter().any(|alias| alias == slashed.as_str()))
        });
        let Some(container) = found else {
            input.states.insert(name.to_string(), "missing".into());
            continue;
        };
        let state = container["State"].as_str().unwrap_or("unknown");
        let state = match health(container["Status"].as_str().unwrap_or_default()) {
            Some(health) => format!("{state} {health}"),
            None => state.to_string(),
        };
        input.states.insert(name.to_string(), state);
        let mounts: Vec<String> = container["Mounts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|mount| mount["Destination"].as_str().map(String::from))
            .collect();
        if !mounts.is_empty() {
            input.mounts.insert(name.to_string(), mounts);
        }
    }
    Ok(())
}

pub fn demux(bytes: &[u8]) -> Vec<String> {
    let framed = bytes.len() >= 8 && bytes[0] <= 2 && bytes[1..4] == [0, 0, 0];
    let mut text = Vec::with_capacity(bytes.len());
    if framed {
        let mut rest = bytes;
        while rest.len() >= 8 {
            let size = u32::from_be_bytes([rest[4], rest[5], rest[6], rest[7]]) as usize;
            let end = (8 + size).min(rest.len());
            text.extend_from_slice(&rest[8..end]);
            rest = &rest[end..];
        }
    } else {
        text.extend_from_slice(bytes);
    }
    String::from_utf8_lossy(&text)
        .lines()
        .map(String::from)
        .collect()
}

pub fn logs(
    docker: &impl Docker,
    names: &[&str],
    now: Timestamp,
    input: &mut Input,
) -> Vec<(String, String)> {
    let since = (now - LOG_WINDOW).as_second();
    let mut failed = Vec::new();
    for name in names {
        let path = format!("/containers/{name}/logs?stdout=1&stderr=1&timestamps=1&since={since}");
        match docker.get(&path) {
            Ok(bytes) => {
                let lines = demux(&bytes);
                if !lines.is_empty() {
                    input.logs.insert(name.to_string(), lines);
                }
            }
            Err(error) => failed.push((name.to_string(), error)),
        }
    }
    failed
}

fn open(path: &Path, live: bool) -> Option<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let location = path.to_str()?;
    if !path.is_file() {
        return None;
    }
    let frozen = format!("file:{location}?immutable=1");
    let uris = if live {
        vec![format!("file:{location}?mode=ro"), frozen]
    } else {
        vec![frozen]
    };
    uris.into_iter().find_map(|uri| {
        let connection = Connection::open_with_flags(uri, flags).ok()?;
        connection
            .query_row("select count(*) from sqlite_master", [], |_| Ok(()))
            .ok()?;
        Some(connection)
    })
}

fn rows(path: &Path, live: bool, query: &str) -> Vec<String> {
    let Some(connection) = open(path, live) else {
        return Vec::new();
    };
    let Ok(mut statement) = connection.prepare(query) else {
        return Vec::new();
    };
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .map(|found| found.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

pub fn indexers(database: &Path) -> Vec<String> {
    rows(
        database,
        false,
        "select ProviderId || '|' || ifnull(DisabledTill, '') from IndexerStatus",
    )
}

pub fn audio(database: &Path, app: &str) -> Vec<String> {
    let folders = match app {
        "radarr" => "b.Path like '/data/media/movies/%'",
        "sonarr" => "b.Path like '/data/media/shows/%' or b.Path like '/data/media/anime/%'",
        _ => return Vec::new(),
    };
    rows(
        database,
        false,
        &format!(
            "with quebec as (
               select distinct ItemId from MediaStreamInfos
               where StreamType = 0 and (Title like '%vfq%' or Title like '%qu_bec%'))
             select b.Path || '|' || ifnull(s.Language, '') || '|' ||
               replace(replace(ifnull(s.Title, ''), char(10), ' '), '|', ' ')
             from quebec q
             join MediaStreamInfos s on s.ItemId = q.ItemId and s.StreamType = 0
             join BaseItems b on b.Id = q.ItemId
             where {folders}"
        ),
    )
}

pub fn jobs(database: &Path) -> Vec<String> {
    rows(
        database,
        true,
        &format!(
            "select
               case when status = 'done' then 'lossy' else 'failed' end || '|' ||
               id || '|' || replace(artist_name, '|', '/') || '|' ||
               replace(track_name, '|', '/') || '|' ||
               replace(ifnull(album_name, ''), '|', '/') || '|' ||
               ifnull(quality_format, '') || '|' ||
               replace(replace(ifnull(error, status), char(10), ' '), '|', '/')
             from download_jobs
             where status in ('failed', 'blocked')
               or (status = 'done' and quality_format in {LOSSY})"
        ),
    )
}

const DIRTY: &str = "The Clone must be on main without local changes";
const UNREADABLE: &str = "The check cannot read the Clone";

fn unreadable(error: impl std::fmt::Display) -> String {
    format!("{UNREADABLE}: {error}")
}

pub fn clean_main(clone: &Path) -> Result<(), String> {
    let options = gix::open::Options::isolated().with_trust(gix::sec::Trust::Full);
    let repo = gix::open_opts(clone, options).map_err(unreadable)?;
    let branch = repo
        .head_name()
        .map_err(unreadable)?
        .map(|name| name.shorten().to_string());
    if branch.as_deref() != Some("main") {
        return Err(DIRTY.into());
    }
    let mut changes = repo
        .status(gix::progress::Discard)
        .map_err(unreadable)?
        .untracked_files(UntrackedFiles::Files)
        .into_iter(None)
        .map_err(unreadable)?;
    match changes.next() {
        None => Ok(()),
        Some(Ok(_)) => Err(DIRTY.into()),
        Some(Err(error)) => Err(unreadable(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::process::Command;
    use tempfile::TempDir;

    struct Recorded(BTreeMap<String, Vec<u8>>);

    impl Docker for Recorded {
        fn get(&self, path: &str) -> Result<Vec<u8>, String> {
            self.0
                .get(path)
                .cloned()
                .ok_or_else(|| format!("HTTP 404: no such container for {path}"))
        }
    }

    fn frame(stream: u8, text: &str) -> Vec<u8> {
        let mut bytes = vec![stream, 0, 0, 0];
        bytes.extend_from_slice(&(text.len() as u32).to_be_bytes());
        bytes.extend_from_slice(text.as_bytes());
        bytes
    }

    fn recorded(pages: &[(&str, Vec<u8>)]) -> Recorded {
        Recorded(
            pages
                .iter()
                .map(|(path, body)| (path.to_string(), body.clone()))
                .collect(),
        )
    }

    fn listed() -> Recorded {
        recorded(&[(
            "/containers/json?all=1",
            include_bytes!("fixtures/containers.json").to_vec(),
        )])
    }

    #[test]
    fn reads_the_state_and_health_of_each_container() {
        let mut input = Input::default();
        let names = [
            "radarr",
            "lazylibrarian",
            "gluetun",
            "prowlarr",
            "qbittorrent",
            "ratio",
        ];
        containers(&listed(), &names, &mut input).unwrap();
        assert_eq!(input.states["radarr"], "running healthy");
        assert_eq!(input.states["lazylibrarian"], "running");
        assert_eq!(input.states["gluetun"], "running unhealthy");
        assert_eq!(input.states["prowlarr"], "running starting");
        assert_eq!(input.states["qbittorrent"], "exited");
        assert_eq!(input.states["ratio"], "missing");
    }

    #[test]
    fn reads_the_mounts_of_each_container() {
        let mut input = Input::default();
        containers(&listed(), &["lazylibrarian", "gluetun"], &mut input).unwrap();
        assert_eq!(
            input.mounts["lazylibrarian"],
            vec!["/config", "/data/media/books"]
        );
        assert!(!input.mounts.contains_key("gluetun"));
    }

    #[test]
    fn fails_when_docker_cannot_be_reached() {
        let mut input = Input::default();
        assert!(containers(&recorded(&[]), &["radarr"], &mut input).is_err());
        assert!(input.states.is_empty());
    }

    #[test]
    fn splits_the_stdout_and_stderr_frames_into_lines() {
        let mut bytes = frame(1, "2026-12-05T10:00:00.1Z started\n2026-12-05T10:00:01.2Z ");
        bytes.extend(frame(1, "ready\n"));
        bytes.extend(frame(2, "2026-12-05T10:00:02.3Z [Warn] slow\n"));
        assert_eq!(
            demux(&bytes),
            vec![
                "2026-12-05T10:00:00.1Z started",
                "2026-12-05T10:00:01.2Z ready",
                "2026-12-05T10:00:02.3Z [Warn] slow",
            ]
        );
    }

    #[test]
    fn reads_the_raw_logs_of_a_container_with_a_terminal() {
        assert_eq!(
            demux(b"2026-12-05T10:00:00Z one\n2026-12-05T10:00:01Z two\n"),
            vec!["2026-12-05T10:00:00Z one", "2026-12-05T10:00:01Z two"]
        );
    }

    #[test]
    fn reads_the_last_day_of_logs_with_timestamps() {
        let now: Timestamp = "2026-12-05T12:00:00Z".parse().unwrap();
        let since = "2026-12-04T12:00:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .as_second();
        let docker = recorded(&[(
            &format!("/containers/radarr/logs?stdout=1&stderr=1&timestamps=1&since={since}"),
            frame(1, "2026-12-05T11:00:00Z [Error] boom\n"),
        )]);
        let mut input = Input::default();
        let failed = logs(&docker, &["radarr", "ratio"], now, &mut input);
        assert_eq!(1, failed.len());
        assert_eq!("ratio", failed[0].0);
        assert_eq!(
            input.logs["radarr"],
            vec!["2026-12-05T11:00:00Z [Error] boom"]
        );
        assert!(!input.logs.contains_key("ratio"));
    }

    fn database(sql: &str) -> (TempDir, std::path::PathBuf) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("app.db");
        Connection::open(&path).unwrap().execute_batch(sql).unwrap();
        (dir, path)
    }

    #[test]
    fn reads_when_each_indexer_comes_back() {
        let (_dir, path) = database(
            "create table IndexerStatus (Id integer primary key, ProviderId integer, DisabledTill datetime);
             insert into IndexerStatus (ProviderId, DisabledTill) values (1, '2026-11-26 18:29:53Z'), (2, null);",
        );
        assert_eq!(indexers(&path), vec!["1|2026-11-26 18:29:53Z", "2|"]);
    }

    #[test]
    fn reads_nothing_from_a_missing_database() {
        let dir = TempDir::new().unwrap();
        assert!(indexers(&dir.path().join("radarr.db")).is_empty());
        assert!(jobs(&dir.path().join("aurral.db")).is_empty());
    }

    const JELLYFIN: &str = "
        create table BaseItems (Id text primary key, Path text);
        create table MediaStreamInfos (ItemId text, StreamType integer, Language text, Title text);
        insert into BaseItems values
          ('m', '/data/media/movies/Film (2020)/Film.mkv'),
          ('s', '/data/media/shows/Show/S01E01.mkv'),
          ('f', '/data/media/movies/Other (2021)/Other.mkv');
        insert into MediaStreamInfos values
          ('m', 0, 'fre', 'VFQ'),
          ('m', 0, 'eng', 'English|5.1'),
          ('m', 1, 'fre', 'VFQ subtitles'),
          ('s', 0, 'fre', 'Québec'),
          ('f', 0, 'fre', 'VFF');";

    #[test]
    fn reads_every_audio_track_of_a_movie_with_a_quebec_track() {
        let (_dir, path) = database(JELLYFIN);
        let mut tracks = audio(&path, "radarr");
        tracks.sort();
        assert_eq!(
            tracks,
            vec![
                "/data/media/movies/Film (2020)/Film.mkv|eng|English 5.1",
                "/data/media/movies/Film (2020)/Film.mkv|fre|VFQ",
            ]
        );
        assert_eq!(
            audio(&path, "sonarr"),
            vec!["/data/media/shows/Show/S01E01.mkv|fre|Québec"]
        );
        assert!(audio(&path, "lazylibrarian").is_empty());
    }

    #[test]
    fn reads_the_failed_and_lossy_jobs_of_aurral() {
        let (_dir, path) = database(
            "create table download_jobs (id text, status text, artist_name text, track_name text,
               album_name text, quality_format text, error text);
             insert into download_jobs values
               ('1', 'failed', 'AC|DC', 'Thunder', null, null, 'No source
found'),
               ('2', 'blocked', 'Muse', 'Uprising', 'The Resistance', null, null),
               ('3', 'done', 'Air', 'Alone', 'Talkie', 'mp3', null),
               ('4', 'done', 'Air', 'Clouds', 'Talkie', 'flac', null),
               ('5', 'queued', 'Air', 'Sexy', 'Talkie', null, null);",
        );
        assert_eq!(
            jobs(&path),
            vec![
                "failed|1|AC/DC|Thunder|||No source found",
                "failed|2|Muse|Uprising|The Resistance||blocked",
                "lossy|3|Air|Alone|Talkie|mp3|done",
            ]
        );
    }

    fn git(dir: &Path, args: &[&str]) {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    fn clone() -> TempDir {
        let dir = TempDir::new().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        fs::write(dir.path().join(".gitignore"), ".env\n").unwrap();
        fs::write(dir.path().join("README.md"), "Jellynas\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-q", "-m", "First"]);
        fs::write(dir.path().join(".env"), "KEY=1\n").unwrap();
        dir
    }

    #[test]
    fn accepts_a_clean_main() {
        assert_eq!(clean_main(clone().path()), Ok(()));
    }

    #[test]
    fn refuses_another_branch() {
        let dir = clone();
        git(dir.path(), &["switch", "-q", "-c", "work"]);
        assert_eq!(clean_main(dir.path()), Err(DIRTY.into()));
    }

    #[test]
    fn refuses_a_changed_file() {
        let dir = clone();
        fs::write(dir.path().join("README.md"), "Changed\n").unwrap();
        assert_eq!(clean_main(dir.path()), Err(DIRTY.into()));
    }

    #[test]
    fn refuses_a_staged_file() {
        let dir = clone();
        fs::write(dir.path().join("new.md"), "New\n").unwrap();
        git(dir.path(), &["add", "new.md"]);
        assert_eq!(clean_main(dir.path()), Err(DIRTY.into()));
    }

    #[test]
    fn refuses_an_untracked_file() {
        let dir = clone();
        fs::write(dir.path().join("notes.txt"), "Mine\n").unwrap();
        assert_eq!(clean_main(dir.path()), Err(DIRTY.into()));
    }

    #[test]
    fn says_when_it_cannot_read_the_clone() {
        let dir = TempDir::new().unwrap();
        assert!(clean_main(dir.path()).unwrap_err().starts_with(UNREADABLE));
    }
}
