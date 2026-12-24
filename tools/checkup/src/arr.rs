use crate::cutoff::{self, Cutoff};
use crate::menu::Action;
use crate::nas::{self, list};
use crate::report::Report;
use crate::table;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

const LIMIT: usize = 10;
const QUEUE: &str = "/api/v3/queue?pageSize=5000";
const WANTED: &str = "/api/v3/wanted/missing?pageSize=5000&monitored=true&includeSeries=true";
const QUEUED: &str = "{totalRecords, records: [.records[] | {id, movieId, seriesId, episodeId, downloadId, title, downloadClient, status, trackedDownloadState, timeleft}]}";
const MISSING: &str = "{totalRecords, records: [.records[] | {id, seasonNumber, episodeNumber, airDateUtc, series: {title: .series.title}}]}";
const RADARR_FACTS: [(&str, &str); 4] = [
    ("containers", "containers"),
    ("library", "library"),
    ("missing", "missing movies"),
    ("movies", "movies"),
];
const SONARR_FACTS: [(&str, &str); 4] = [
    ("containers", "containers"),
    ("library", "library"),
    ("missing", "missing episodes"),
    ("series", "series"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Radarr,
    Sonarr,
}

impl Kind {
    fn app(self) -> &'static str {
        match self {
            Kind::Radarr => "radarr",
            Kind::Sonarr => "sonarr",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Kind::Radarr => "Radarr",
            Kind::Sonarr => "Sonarr",
        }
    }

    fn lists(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            Kind::Radarr => &[("queue", QUEUE, QUEUED)],
            Kind::Sonarr => &[("queue", QUEUE, QUEUED), ("wanted", WANTED, MISSING)],
        }
    }

    fn facts(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Radarr => &RADARR_FACTS,
            Kind::Sonarr => &SONARR_FACTS,
        }
    }
}

pub struct Snapshot {
    pub report: Report,
    pub queue: Option<Value>,
    pub wanted: Option<Value>,
    pub cutoff: Option<Cutoff>,
}

#[derive(Debug, PartialEq)]
struct Offer {
    id: String,
    label: String,
    body: Value,
}

pub fn script(kind: Kind) -> String {
    let mut script = String::new();
    for (name, path, filter) in kind.lists() {
        script += &nas::mark(name);
        script += &nas::read(kind.app(), path, filter);
    }
    script + &cutoff::script(kind.app()) + &nas::check(kind.app())
}

pub fn actions(kind: Kind, text: &str) -> Vec<Action> {
    offers(kind, &parse(kind, text))
        .into_iter()
        .map(|offer| {
            Action::new(
                format!("{}:{}", kind.app(), offer.id),
                offer.label,
                move || search(kind, &offer.body),
            )
            .follow(kind.app())
        })
        .collect()
}

fn whole(sections: &BTreeMap<String, String>, name: &str) -> Result<Value, String> {
    let found = nas::json(sections, name)?;
    let Some(records) = found["records"].as_array() else {
        return Err("the NAS sent no records".into());
    };
    let expected = found["totalRecords"].as_u64().unwrap_or(0);
    if (records.len() as u64) < expected {
        return Err(format!("read {} of {expected} records", records.len()));
    }
    Ok(found)
}

pub fn parse(kind: Kind, text: &str) -> Snapshot {
    let sections = nas::sections(text);
    let mut report = Report::read(&sections, kind.facts());
    let mut read = |name: &str| match whole(&sections, name) {
        Ok(list) => Some(list),
        Err(error) => {
            report.unknown(format!("{name}: {error}"));
            None
        }
    };
    let queue = read("queue");
    let wanted = match kind {
        Kind::Radarr => None,
        Kind::Sonarr => read("wanted"),
    };
    let coming = queue
        .as_ref()
        .map(|queue| queued(kind, queue).into_keys().collect())
        .unwrap_or_default();
    let cutoff = match cutoff::parse(&sections, &coming) {
        Ok(cutoff) => Some(cutoff),
        Err(error) => {
            report.unknown(format!("cutoff: {error}"));
            None
        }
    };
    Snapshot {
        report,
        queue,
        wanted,
        cutoff,
    }
}

fn records(page: &Value) -> &[Value] {
    page["records"].as_array().map_or(&[], Vec::as_slice)
}

fn approve(item: &Value) -> bool {
    let client = item["downloadClient"].as_str().unwrap_or("");
    let status = item["status"].as_str().unwrap_or("").to_lowercase();
    client.starts_with("qBittorrent ") && matches!(status.as_str(), "paused" | "stopped")
}

fn queued(kind: Kind, queue: &Value) -> BTreeMap<u64, &'static str> {
    let key = match kind {
        Kind::Radarr => "movieId",
        Kind::Sonarr => "episodeId",
    };
    records(queue)
        .iter()
        .filter_map(|item| {
            let state = if approve(item) {
                "to approve"
            } else {
                "downloading"
            };
            Some((item[key].as_u64()?, state))
        })
        .collect()
}

fn movie_targets(snapshot: &Snapshot) -> Vec<(u64, String)> {
    let (Some(missing), Some(queue)) = (snapshot.report.fact("missing"), &snapshot.queue) else {
        return vec![];
    };
    let queued = queued(Kind::Radarr, queue);
    let mut found: Vec<(u64, String)> = list(&missing["items"])
        .iter()
        .filter(|movie| movie["isAvailable"] == json!(true))
        .filter_map(|movie| Some((movie["id"].as_u64()?, table::text(&movie["title"]))))
        .filter(|(id, _)| !queued.contains_key(id))
        .collect();
    found.sort();
    found.truncate(LIMIT);
    found
}

fn episode_label(episode: &Value) -> String {
    let number = |key: &str| {
        episode[key]
            .as_u64()
            .map_or("??".into(), |number| format!("{number:02}"))
    };
    format!(
        "{} S{}E{}",
        table::text(&episode["series"]["title"]),
        number("seasonNumber"),
        number("episodeNumber")
    )
}

fn episode_targets(snapshot: &Snapshot) -> Vec<(u64, String)> {
    let (Some(wanted), Some(queue)) = (&snapshot.wanted, &snapshot.queue) else {
        return vec![];
    };
    let queued = queued(Kind::Sonarr, queue);
    let mut found: Vec<&Value> = records(wanted)
        .iter()
        .filter(|episode| {
            episode["id"]
                .as_u64()
                .is_some_and(|id| !queued.contains_key(&id))
        })
        .collect();
    found.sort_by_key(|episode| episode["airDateUtc"].as_str().unwrap_or("").to_string());
    found
        .into_iter()
        .take(LIMIT)
        .filter_map(|episode| Some((episode["id"].as_u64()?, episode_label(episode))))
        .collect()
}

fn incomplete(snapshot: &Snapshot) -> Vec<&Value> {
    list(&snapshot.report.facts()["series"])
        .iter()
        .filter(|series| series["monitored"] == json!(true))
        .filter(|series| {
            series["episodeFiles"].as_u64().unwrap_or(0)
                < series["episodesWanted"].as_u64().unwrap_or(0)
        })
        .collect()
}

fn names(targets: &[(u64, String)]) -> String {
    let shown: Vec<&str> = targets
        .iter()
        .take(3)
        .map(|(_, name)| name.as_str())
        .collect();
    let more = targets.len().saturating_sub(3);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

fn missing_count(snapshot: &Snapshot) -> u64 {
    snapshot.report.fact("missing").map_or(0, |missing| {
        missing["total"]
            .as_u64()
            .unwrap_or_else(|| match &missing["items"] {
                Value::Object(counts) => counts.values().filter_map(Value::as_u64).sum(),
                items => list(items).len() as u64,
            })
    })
}

fn offers(kind: Kind, snapshot: &Snapshot) -> Vec<Offer> {
    let missing = missing_count(snapshot);
    let (id, targets, noun, command, key, every, bulk) = match kind {
        Kind::Radarr => (
            "released",
            movie_targets(snapshot),
            "released missing movies",
            "MoviesSearch",
            "movieIds",
            "movie",
            "MissingMoviesSearch",
        ),
        Kind::Sonarr => (
            "aired",
            episode_targets(snapshot),
            "aired missing episodes",
            "EpisodeSearch",
            "episodeIds",
            "episode",
            "MissingEpisodeSearch",
        ),
    };
    let mut found = vec![];
    if !targets.is_empty() {
        found.push(Offer {
            id: id.into(),
            label: format!("Search {} {noun}: {}", targets.len(), names(&targets)),
            body: json!({"name": command, key: targets.iter().map(|(id, _)| id).collect::<Vec<_>>()}),
        });
    }
    if missing > 0 {
        found.push(Offer {
            id: "missing".into(),
            label: format!("Search the {missing} monitored missing {every}s (bulk)"),
            body: json!({"name": bulk, "monitored": true}),
        });
    }
    if kind == Kind::Sonarr {
        found.extend(incomplete(snapshot).into_iter().map(|series| Offer {
            id: format!("series-{}", series["id"]),
            label: format!(
                "Search the missing episodes of {}",
                table::text(&series["title"])
            ),
            body: json!({"name": "SeriesSearch", "seriesId": series["id"]}),
        }));
    }
    found
}

fn waiting(queue: &Value) -> usize {
    records(queue)
        .iter()
        .filter(|item| approve(item))
        .map(|item| table::text(&item["downloadId"]))
        .collect::<BTreeSet<_>>()
        .len()
}

fn problems(snapshot: &Snapshot, now: Timestamp) -> Vec<String> {
    let mut found = snapshot.report.problems();
    found.extend(
        snapshot
            .cutoff
            .as_ref()
            .and_then(|cutoff| cutoff::problem(cutoff, now)),
    );
    found
}

pub fn show(kind: Kind, text: &str) {
    let snapshot = &parse(kind, text);
    snapshot.report.header(kind.title());
    let queued = snapshot.queue.as_ref().map(|queue| queued(kind, queue));
    match kind {
        Kind::Radarr => show_movies(snapshot, queued.as_ref()),
        Kind::Sonarr => show_series(snapshot),
    }
    show_queue(snapshot.queue.as_ref());
    let noun = match kind {
        Kind::Radarr => "movies",
        Kind::Sonarr => "episodes",
    };
    println!(
        "\n{}",
        snapshot
            .cutoff
            .as_ref()
            .map_or(format!("Below the cutoff: {}", table::UNKNOWN), |cutoff| {
                cutoff::line(cutoff, noun, snapshot.queue.as_ref().map(waiting))
            })
    );
    crate::report::show_problems(&problems(snapshot, Timestamp::now()));
}

fn by_folder<'a>(items: impl Iterator<Item = &'a Value>) -> Vec<Vec<String>> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for item in items {
        *counts.entry(table::text(&item["rootFolder"])).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(folder, count)| vec![folder, count.to_string()])
        .collect()
}

fn library_line(snapshot: &Snapshot, fields: [(&str, &str); 3]) {
    let Some(library) = snapshot.report.fact("library") else {
        println!("Library: {}", table::UNKNOWN);
        return;
    };
    let parts: Vec<String> = fields
        .iter()
        .map(|(key, noun)| format!("{} {noun}", table::known(&library[*key])))
        .collect();
    println!("Library: {}", parts.join(", "));
}

fn unmonitored_movies(movies: &Value) -> Vec<Vec<String>> {
    list(movies)
        .iter()
        .filter(|movie| movie["monitored"] == json!(false))
        .map(|movie| {
            vec![
                table::text(&movie["id"]),
                table::text(&movie["title"]),
                table::text(&movie["year"]),
                if movie["hasFile"] == json!(true) {
                    "yes".into()
                } else {
                    "no".into()
                },
                table::text(&movie["rootFolder"]),
            ]
        })
        .collect()
}

fn unmonitored_series(all: &Value) -> Vec<Vec<String>> {
    list(all)
        .iter()
        .filter(|series| series["monitored"] == json!(false))
        .map(|series| {
            vec![
                table::text(&series["id"]),
                table::text(&series["title"]),
                format!(
                    "{}/{}",
                    table::text(&series["episodeFiles"]),
                    table::text(&series["episodesTotal"])
                ),
                table::text(&series["rootFolder"]),
            ]
        })
        .collect()
}

fn unmonitored_seasons(all: &Value) -> Option<Vec<Vec<String>>> {
    let monitored: Vec<&Value> = list(all)
        .iter()
        .filter(|series| series["monitored"] == json!(true))
        .collect();
    if monitored
        .iter()
        .any(|series| !series["unmonitoredSeasons"].is_array())
    {
        return None;
    }
    Some(
        monitored
            .into_iter()
            .filter(|series| !list(&series["unmonitoredSeasons"]).is_empty())
            .map(|series| {
                let seasons: Vec<String> = list(&series["unmonitoredSeasons"])
                    .iter()
                    .map(table::text)
                    .collect();
                vec![
                    table::text(&series["id"]),
                    table::text(&series["title"]),
                    seasons.join(", "),
                ]
            })
            .collect(),
    )
}

fn show_movies(snapshot: &Snapshot, queued: Option<&BTreeMap<u64, &str>>) {
    library_line(
        snapshot,
        [
            ("movies", "movies"),
            ("monitored", "monitored"),
            ("withFile", "with a file"),
        ],
    );
    let rows = snapshot.report.fact("missing").map(|missing| {
        list(&missing["items"])
            .iter()
            .map(|movie| {
                vec![
                    table::text(&movie["id"]),
                    table::text(&movie["title"]),
                    table::text(&movie["year"]),
                    table::text(&movie["status"]),
                    match (queued, movie["id"].as_u64()) {
                        (None, _) => table::UNKNOWN.into(),
                        (Some(queued), Some(id)) => {
                            queued.get(&id).copied().unwrap_or("").to_string()
                        }
                        (Some(_), None) => String::new(),
                    },
                ]
            })
            .collect()
    });
    table::print_known(
        "Missing movies",
        &["Id", "Title", "Year", "Status", "Queue"],
        rows,
    );
    table::print_known(
        "Unmonitored movies",
        &["Id", "Title", "Year", "File", "Folder"],
        snapshot.report.fact("movies").map(unmonitored_movies),
    );
    table::print_known(
        "Movies by folder",
        &["Folder", "Movies"],
        snapshot
            .report
            .fact("movies")
            .map(|movies| by_folder(list(movies).iter())),
    );
}

fn show_series(snapshot: &Snapshot) {
    library_line(
        snapshot,
        [
            ("series", "series"),
            ("monitored", "monitored"),
            ("episodeFiles", "episode files"),
        ],
    );
    let approving = snapshot.queue.as_ref().map(|queue| {
        let mut found: BTreeMap<u64, u64> = BTreeMap::new();
        for item in records(queue).iter().filter(|item| approve(item)) {
            if let Some(id) = item["seriesId"].as_u64() {
                *found.entry(id).or_default() += 1;
            }
        }
        found
    });
    let missing = snapshot
        .report
        .fact("missing")
        .map(|missing| &missing["items"]);
    let Some(all) = snapshot.report.fact("series") else {
        table::print_known("Incomplete series", &[], None);
        table::print_known("Complete series by folder", &[], None);
        return;
    };
    let incomplete = incomplete(snapshot);
    let rows: Vec<Vec<String>> = incomplete
        .iter()
        .map(|series| {
            let title = table::text(&series["title"]);
            vec![
                table::text(&series["id"]),
                title.clone(),
                format!(
                    "{}/{}",
                    table::text(&series["episodeFiles"]),
                    table::text(&series["episodesWanted"])
                ),
                missing.map_or(table::UNKNOWN.into(), |missing| {
                    table::text(&missing[&title])
                }),
                match (&approving, series["id"].as_u64()) {
                    (None, _) => table::UNKNOWN.into(),
                    (Some(approving), Some(id)) => {
                        approving.get(&id).map_or(String::new(), u64::to_string)
                    }
                    (Some(_), None) => String::new(),
                },
                table::text(&series["status"]),
                table::text(&series["rootFolder"]),
            ]
        })
        .collect();
    table::print(
        "Incomplete series",
        &[
            "Id",
            "Title",
            "Files",
            "Missing",
            "To approve",
            "Status",
            "Folder",
        ],
        &rows,
    );
    table::print(
        "Unmonitored series",
        &["Id", "Title", "Files", "Folder"],
        &unmonitored_series(all),
    );
    table::print_known(
        "Unmonitored seasons of monitored series",
        &["Id", "Title", "Seasons"],
        unmonitored_seasons(all),
    );
    let complete = list(all)
        .iter()
        .filter(|series| !incomplete.iter().any(|other| other["id"] == series["id"]));
    table::print(
        "Complete series by folder",
        &["Folder", "Series"],
        &by_folder(complete),
    );
}

fn queue_rows(queue: &Value) -> Vec<Vec<String>> {
    let mut found: BTreeMap<String, (usize, &Value)> = BTreeMap::new();
    for item in records(queue) {
        found
            .entry(table::text(&item["title"]))
            .or_insert((0, item))
            .0 += 1;
    }
    found
        .into_iter()
        .map(|(title, (count, item))| {
            vec![
                title,
                count.to_string(),
                if approve(item) {
                    "to approve".into()
                } else {
                    table::text(&item["status"])
                },
                table::text(&item["trackedDownloadState"]),
                table::text(&item["timeleft"]),
            ]
        })
        .collect()
}

fn show_queue(queue: Option<&Value>) {
    table::print_known(
        "Queue",
        &["Title", "Items", "Status", "State", "Left"],
        queue.map(queue_rows),
    );
}

fn search(kind: Kind, body: &Value) -> Result<(), String> {
    let sent = nas::api(
        kind.app(),
        "POST",
        "/api/v3/command",
        Some(&body.to_string()),
    )?;
    match sent["id"].as_u64() {
        Some(id) => println!("Search sent, command {id}."),
        None => println!("Search sent, but the NAS gave no command id."),
    }
    Ok(())
}

pub fn grabbed(app: &str, start: Timestamp) -> Result<(), String> {
    println!("\nWaiting a minute for what {app} grabs…");
    thread::sleep(Duration::from_secs(60));
    let start = start.strftime("%Y-%m-%dT%H:%M:%SZ");
    let history = nas::api(
        app,
        "GET",
        &format!("/api/v3/history/since?date={start}&eventType=1"),
        None,
    )?;
    let releases: BTreeSet<String> = list(&history)
        .iter()
        .map(|grab| table::text(&grab["sourceTitle"]))
        .collect();
    let rows: Vec<Vec<String>> = releases.into_iter().map(|title| vec![title]).collect();
    table::print(&format!("Grabbed by {app}"), &["Release"], &rows);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADARR: &str = r#"@@ report
{"facts": {
  "containers": {},
  "library": {"movies": 4, "monitored": 4, "withFile": 0},
  "movies": [],
  "missing": {"total": 4, "items": [
    {"id": 12, "title": "Dune", "isAvailable": true},
    {"id": 4, "title": "Heat", "isAvailable": true},
    {"id": 7, "title": "Shrek 5", "isAvailable": false},
    {"id": 9, "title": "Alien", "isAvailable": true}
  ]}
}}
@@ queue
{"records": [{"movieId": 9, "downloadClient": "qBittorrent ALPHA", "status": "paused", "downloadId": "A"}]}
@@ profiles
[]
@@ items
[]
@@ files
@@ upgraded
0
"#;

    const SONARR: &str = r#"@@ report
{"facts": {
  "containers": {},
  "library": {"series": 3, "monitored": 2, "episodeFiles": 7},
  "missing": {"total": 3, "items": {"Blue Box": 2, "South Park": 1}},
  "series": [
    {"id": 1, "title": "Blue Box", "monitored": true, "episodeFiles": 3, "episodesWanted": 4},
    {"id": 2, "title": "Heat", "monitored": true, "episodeFiles": 4, "episodesWanted": 4},
    {"id": 3, "title": "Old", "monitored": false, "episodeFiles": 0, "episodesWanted": 4}
  ]
}}
@@ queue
{"records": [{"episodeId": 30, "seriesId": 1, "downloadClient": "qBittorrent", "status": "downloading"}]}
@@ wanted
{"records": [
  {"id": 31, "seasonNumber": 2, "episodeNumber": 1, "airDateUtc": "2025-04-01T00:00:00Z", "series": {"title": "Blue Box"}},
  {"id": 30, "seasonNumber": 1, "episodeNumber": 9, "airDateUtc": "2024-01-01T00:00:00Z", "series": {"title": "Blue Box"}},
  {"id": 32, "seasonNumber": 1, "episodeNumber": 2, "airDateUtc": "2020-01-01T00:00:00Z", "series": {"title": "South Park"}}
]}
@@ profiles
[]
@@ items
[]
@@ files
@@ upgraded
0
"#;

    fn labels(kind: Kind, text: &str) -> Vec<String> {
        offers(kind, &parse(kind, text))
            .into_iter()
            .map(|offer| format!("{} {}", offer.id, offer.label))
            .collect()
    }

    #[test]
    fn a_stopped_grab_of_a_private_tracker_waits_for_approval() {
        assert!(approve(
            &json!({"downloadClient": "qBittorrent ALPHA", "status": "paused"})
        ));
        assert!(!approve(
            &json!({"downloadClient": "qBittorrent", "status": "paused"})
        ));
        assert!(!approve(
            &json!({"downloadClient": "qBittorrent ALPHA", "status": "downloading"})
        ));
    }

    #[test]
    fn the_released_movies_out_of_the_queue_are_searched_oldest_first() {
        assert_eq!(
            vec![(4, "Heat".to_string()), (12, "Dune".to_string())],
            movie_targets(&parse(Kind::Radarr, RADARR))
        );
    }

    #[test]
    fn the_aired_episodes_out_of_the_queue_are_searched_oldest_first() {
        assert_eq!(
            vec![
                (32, "South Park S01E02".to_string()),
                (31, "Blue Box S02E01".to_string())
            ],
            episode_targets(&parse(Kind::Sonarr, SONARR))
        );
    }

    #[test]
    fn a_queue_read_in_part_is_unknown_and_stops_the_targeted_search() {
        let text = RADARR.replace(r#"{"records""#, r#"{"totalRecords": 2, "records""#);
        let snapshot = parse(Kind::Radarr, &text);
        assert!(snapshot.queue.is_none());
        assert_eq!(
            vec!["[unknown] queue: read 1 of 2 records"],
            snapshot.report.problems()
        );
        assert!(movie_targets(&snapshot).is_empty());
    }

    #[test]
    fn the_queue_shows_a_season_pack_once() {
        let queue = json!({"records": [
            {"title": "Lost.S01", "downloadId": "A", "downloadClient": "qBittorrent ALPHA", "status": "paused"},
            {"title": "Lost.S01", "downloadId": "A", "downloadClient": "qBittorrent ALPHA", "status": "paused"},
            {"title": "Heat", "downloadId": "B", "downloadClient": "qBittorrent", "status": "downloading"}
        ]});
        assert_eq!(
            vec![
                vec!["Heat", "1", "downloading", "", ""],
                vec!["Lost.S01", "2", "to approve", "", ""],
            ],
            queue_rows(&queue)
        );
        assert_eq!(1, waiting(&queue));
    }

    #[test]
    fn a_blocked_search_of_the_upgrades_is_a_problem() {
        let mut snapshot = parse(Kind::Radarr, RADARR);
        let now = "2026-12-24T12:00:00Z".parse().unwrap();
        assert!(problems(&snapshot, now).is_empty());
        snapshot.cutoff = Some(Cutoff {
            never: 1,
            vain: 0,
            coming: 0,
            upgraded: 0,
            last: None,
        });
        assert_eq!(1, problems(&snapshot, now).len());
    }

    #[test]
    fn a_monitored_series_short_of_its_wanted_episodes_is_incomplete() {
        let snapshot = parse(Kind::Sonarr, SONARR);
        let ids: Vec<&Value> = incomplete(&snapshot)
            .iter()
            .map(|series| &series["id"])
            .collect();
        assert_eq!(vec![&json!(1)], ids);
    }

    #[test]
    fn radarr_offers_the_targets_then_the_bulk_search() {
        assert_eq!(
            vec![
                "released Search 2 released missing movies: Heat, Dune",
                "missing Search the 4 monitored missing movies (bulk)",
            ],
            labels(Kind::Radarr, RADARR)
        );
        assert_eq!(
            json!({"name": "MoviesSearch", "movieIds": [4, 12]}),
            offers(Kind::Radarr, &parse(Kind::Radarr, RADARR))[0].body
        );
    }

    #[test]
    fn sonarr_offers_a_search_of_each_incomplete_series() {
        assert_eq!(
            vec![
                "aired Search 2 aired missing episodes: South Park S01E02, Blue Box S02E01",
                "missing Search the 3 monitored missing episodes (bulk)",
                "series-1 Search the missing episodes of Blue Box",
            ],
            labels(Kind::Sonarr, SONARR)
        );
    }

    #[test]
    fn a_garbled_queue_is_unknown_and_stops_the_targeted_search() {
        let text = RADARR.replace(r#"{"records": [{"movieId""#, r#"{"records" [{"movieId""#);
        let snapshot = parse(Kind::Radarr, &text);
        assert_eq!(None, snapshot.queue);
        assert!(
            snapshot
                .report
                .problems()
                .iter()
                .any(|problem| problem.starts_with("[unknown] queue: "))
        );
        assert_eq!(
            vec!["missing Search the 4 monitored missing movies (bulk)"],
            labels(Kind::Radarr, &text)
        );
    }

    #[test]
    fn a_missing_wanted_section_is_unknown_and_stops_the_episode_search() {
        let text = SONARR.split("@@ wanted").next().unwrap_or_default();
        let snapshot = parse(Kind::Sonarr, text);
        assert_eq!(None, snapshot.wanted);
        assert!(
            snapshot
                .report
                .problems()
                .iter()
                .any(|problem| problem.starts_with("[unknown] wanted: "))
        );
        assert!(
            !labels(Kind::Sonarr, text)
                .iter()
                .any(|label| label.contains("aired"))
        );
    }

    #[test]
    fn missing_facts_are_unknown_and_offer_no_search() {
        let text = "@@ report\n{\"facts\": {\"containers\": {}}}\n@@ queue\n{\"records\": []}\n@@ profiles\n[]\n@@ items\n[]\n@@ upgraded\n0\n";
        let snapshot = parse(Kind::Radarr, text);
        assert_eq!(
            vec![
                "[unknown] library: not read on the NAS",
                "[unknown] missing movies: not read on the NAS",
                "[unknown] movies: not read on the NAS",
            ],
            snapshot.report.problems()
        );
        assert!(offers(Kind::Radarr, &snapshot).is_empty());
    }

    #[test]
    fn a_garbled_report_offers_nothing() {
        let text = "@@ report\n{\"facts\": \n@@ queue\n{\"records\": []}\n";
        let snapshot = parse(Kind::Sonarr, text);
        assert!(snapshot.report.problems()[0].starts_with("[unknown] report: "));
        assert!(offers(Kind::Sonarr, &snapshot).is_empty());
    }

    #[test]
    fn the_unmonitored_series_and_seasons_are_listed() {
        let all = json!([
            {"id": 1, "title": "Blue Box", "monitored": true, "unmonitoredSeasons": [2, 3]},
            {"id": 2, "title": "Heat", "monitored": true, "unmonitoredSeasons": []},
            {"id": 3, "title": "Old", "monitored": false, "episodeFiles": 0, "episodesTotal": 4, "unmonitoredSeasons": [1]}
        ]);
        assert_eq!(vec![vec!["3", "Old", "0/4", ""]], unmonitored_series(&all));
        assert_eq!(
            Some(vec![vec![
                "1".to_string(),
                "Blue Box".into(),
                "2, 3".into()
            ]]),
            unmonitored_seasons(&all)
        );
    }

    #[test]
    fn seasons_unread_by_an_old_check_are_unknown() {
        assert_eq!(
            None,
            unmonitored_seasons(&json!([{"id": 1, "monitored": true}]))
        );
    }

    #[test]
    fn the_unmonitored_movies_are_listed() {
        let movies = json!([
            {"id": 1, "title": "Heat", "year": 1995, "monitored": false, "hasFile": true, "rootFolder": "/m"},
            {"id": 2, "title": "Dune", "monitored": true}
        ]);
        assert_eq!(
            vec![vec!["1", "Heat", "1995", "yes", "/m"]],
            unmonitored_movies(&movies)
        );
    }

    #[test]
    fn an_episode_without_numbers_shows_question_marks() {
        assert_eq!(
            "Heat S??E??",
            episode_label(&json!({"series": {"title": "Heat"}}))
        );
    }

    #[test]
    fn a_long_list_of_names_is_shortened() {
        let targets: Vec<(u64, String)> = (1..=5).map(|id| (id, format!("M{id}"))).collect();
        assert_eq!("M1, M2, M3 and 2 more", names(&targets));
    }
}
