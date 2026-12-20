use crate::menu::{self, Done};
use crate::nas::{self, list};
use crate::report::Report;
use crate::table;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

const LIMIT: usize = 10;
const PAGE_SIZE: u64 = 200;
const QUEUE: &str = "/api/v3/queue?pageSize=200";
const WANTED: &str = "/api/v3/wanted/missing?pageSize=200&monitored=true&includeSeries=true";
const RADARR_FACTS: [(&str, &str); 5] = [
    ("containers", "containers"),
    ("library", "library"),
    ("missing", "missing movies"),
    ("cutoffUnmet", "movies below the cutoff"),
    ("movies", "movies"),
];
const SONARR_FACTS: [(&str, &str); 5] = [
    ("containers", "containers"),
    ("library", "library"),
    ("missing", "missing episodes"),
    ("cutoffUnmet", "episodes below the cutoff"),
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

    fn lists(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Kind::Radarr => &[("queue", QUEUE)],
            Kind::Sonarr => &[("queue", QUEUE), ("wanted", WANTED)],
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
}

#[derive(Debug, PartialEq)]
enum Offer {
    Search {
        label: String,
        body: Value,
        bulk: bool,
    },
    Series,
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Search { label, .. } => label.clone(),
            Offer::Series => "Search one incomplete series".into(),
        }
    }

    fn bulk(&self) -> bool {
        matches!(self, Offer::Search { bulk: true, .. })
    }
}

pub fn run(kind: Kind) -> Result<(), String> {
    println!("Reading {} on the NAS…", kind.title());
    let mut text = nas::run(&script(kind))?;
    let rest = rest(kind, &text);
    if !rest.is_empty() {
        text += &nas::run(&rest)?;
    }
    let snapshot = parse(kind, &text);
    show(kind, &snapshot);
    menu::serve(offers(kind, &snapshot), Offer::label, |offer, offers| {
        match offer {
            Offer::Search { body, bulk, .. } => search(kind, body, !bulk)?,
            Offer::Series => series(&snapshot)?,
        }
        if offer.bulk() {
            offers.retain(|offer| !offer.bulk());
        }
        Ok(Done::Yes)
    })
}

fn script(kind: Kind) -> String {
    let mut script = nas::check(kind.app());
    for (name, path) in kind.lists() {
        script += &read_page(kind, name, path, 1);
    }
    script
}

fn section(name: &str, page: u64) -> String {
    if page == 1 {
        name.to_string()
    } else {
        format!("{name} {page}")
    }
}

fn read_page(kind: Kind, name: &str, path: &str, page: u64) -> String {
    let path = format!("{path}&page={page}");
    format!(
        "{}{}",
        nas::mark(&section(name, page)),
        nas::going_on(&nas::api_call(kind.app(), "GET", &path, None))
    )
}

fn total(page: &Value) -> u64 {
    page["totalRecords"].as_u64().unwrap_or(0)
}

fn pages(first: &Value) -> u64 {
    total(first).div_ceil(PAGE_SIZE).max(1)
}

fn rest(kind: Kind, text: &str) -> String {
    let sections = nas::sections(text);
    let mut script = String::new();
    for (name, path) in kind.lists() {
        let Ok(first) = nas::json(&sections, name) else {
            continue;
        };
        for page in 2..=pages(&first) {
            script += &read_page(kind, name, path, page);
        }
    }
    script
}

fn whole(sections: &BTreeMap<String, String>, name: &str) -> Result<Value, String> {
    let read = |page: u64| {
        let found = nas::json(sections, &section(name, page))?;
        if found["records"].is_array() {
            Ok(found)
        } else {
            Err("the NAS sent no records".to_string())
        }
    };
    let first = read(1)?;
    let last = pages(&first);
    if last == 1 {
        return Ok(first);
    }
    let mut seen = BTreeSet::new();
    let mut all = vec![];
    let mut expected = 0;
    for number in 1..=last {
        let page = read(number)?;
        expected = total(&page);
        all.extend(
            records(&page)
                .iter()
                .filter(|record| seen.insert(record["id"].as_u64()))
                .cloned(),
        );
    }
    if (all.len() as u64) < expected {
        return Err(format!("read {} of {expected} records", all.len()));
    }
    Ok(json!({"records": all}))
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
    Snapshot {
        report,
        queue,
        wanted,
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
    let cutoff = snapshot
        .report
        .fact("cutoffUnmet")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let missing = missing_count(snapshot);
    let (targets, noun, command, key, every, bulk_missing, bulk_cutoff) = match kind {
        Kind::Radarr => (
            movie_targets(snapshot),
            "released missing movies",
            "MoviesSearch",
            "movieIds",
            "movie",
            "MissingMoviesSearch",
            "CutOffUnmetMoviesSearch",
        ),
        Kind::Sonarr => (
            episode_targets(snapshot),
            "aired missing episodes",
            "EpisodeSearch",
            "episodeIds",
            "episode",
            "MissingEpisodeSearch",
            "CutoffUnmetEpisodeSearch",
        ),
    };
    let mut found = vec![];
    if !targets.is_empty() {
        found.push(Offer::Search {
            label: format!("Search {} {noun}: {}", targets.len(), names(&targets)),
            body: json!({"name": command, key: targets.iter().map(|(id, _)| id).collect::<Vec<_>>()}),
            bulk: false,
        });
    }
    if kind == Kind::Sonarr && !incomplete(snapshot).is_empty() {
        found.push(Offer::Series);
    }
    if missing > 0 {
        found.push(Offer::Search {
            label: format!("Search the {missing} monitored missing {every}s (bulk)"),
            body: json!({"name": bulk_missing, "monitored": true}),
            bulk: true,
        });
    }
    if cutoff > 0 {
        found.push(Offer::Search {
            label: format!("Search the {cutoff} {every}s below the cutoff (bulk)"),
            body: json!({"name": bulk_cutoff}),
            bulk: true,
        });
    }
    found
}

fn show(kind: Kind, snapshot: &Snapshot) {
    snapshot.report.header(kind.title());
    let queued = snapshot.queue.as_ref().map(|queue| queued(kind, queue));
    match kind {
        Kind::Radarr => show_movies(snapshot, queued.as_ref()),
        Kind::Sonarr => show_series(snapshot),
    }
    show_queue(snapshot.queue.as_ref());
    crate::report::show_problems(&snapshot.report.problems());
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

fn show_queue(queue: Option<&Value>) {
    let rows = queue.map(|queue| {
        records(queue)
            .iter()
            .map(|item| {
                vec![
                    table::text(&item["title"]),
                    table::text(&item["downloadClient"]),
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
    });
    table::print_known(
        "Queue",
        &["Title", "Client", "Status", "State", "Left"],
        rows,
    );
}

fn search(kind: Kind, body: &Value, follow: bool) -> Result<(), String> {
    let start = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let sent = nas::api(
        kind.app(),
        "POST",
        "/api/v3/command",
        Some(&body.to_string()),
    )?;
    let Some(id) = sent["id"].as_u64() else {
        println!("Search sent, but the NAS gave no command id to follow it.");
        return Ok(());
    };
    println!("Search sent, command {id}.");
    if follow && let Err(error) = watch(kind, id, &start) {
        println!("Cannot follow the search: {error}");
    }
    Ok(())
}

fn watch(kind: Kind, id: u64, start: &str) -> Result<(), String> {
    for _ in 0..2 {
        println!("Waiting 30 seconds…");
        thread::sleep(Duration::from_secs(30));
        let command = nas::api(kind.app(), "GET", &format!("/api/v3/command/{id}"), None)?;
        let status = table::known(&command["status"]);
        println!("Search {status}.");
        if status == "completed" || status == "failed" {
            break;
        }
    }
    let history = nas::api(
        kind.app(),
        "GET",
        &format!("/api/v3/history/since?date={start}&eventType=1"),
        None,
    )?;
    let rows: Vec<Vec<String>> = list(&history)
        .iter()
        .map(|grab| vec![table::text(&grab["sourceTitle"])])
        .collect();
    table::print("Grabbed", &["Release"], &rows);
    Ok(())
}

fn series(snapshot: &Snapshot) -> Result<(), String> {
    let answer = menu::ask("Id of the series: ")?;
    let found = incomplete(snapshot)
        .into_iter()
        .find(|series| {
            series["id"]
                .as_u64()
                .is_some_and(|id| id.to_string() == answer)
        })
        .ok_or(format!("{answer} is not the id of an incomplete series"))?;
    println!("Searching {}.", table::text(&found["title"]));
    search(
        Kind::Sonarr,
        &json!({"name": "SeriesSearch", "seriesId": found["id"]}),
        true,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADARR: &str = r#"@@ report
{"facts": {
  "containers": {},
  "library": {"movies": 4, "monitored": 4, "withFile": 0},
  "movies": [],
  "cutoffUnmet": 3,
  "missing": {"total": 4, "items": [
    {"id": 12, "title": "Dune", "isAvailable": true},
    {"id": 4, "title": "Heat", "isAvailable": true},
    {"id": 7, "title": "Shrek 5", "isAvailable": false},
    {"id": 9, "title": "Alien", "isAvailable": true}
  ]}
}}
@@ queue
{"records": [{"movieId": 9, "downloadClient": "qBittorrent ALPHA", "status": "paused"}]}
"#;

    const SONARR: &str = r#"@@ report
{"facts": {
  "containers": {},
  "library": {"series": 3, "monitored": 2, "episodeFiles": 7},
  "missing": {"total": 3, "items": {"Blue Box": 2, "South Park": 1}},
  "cutoffUnmet": 0,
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
"#;

    fn labels(kind: Kind, text: &str) -> Vec<String> {
        offers(kind, &parse(kind, text))
            .iter()
            .map(Offer::label)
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

    fn paged(section: &str, page: u64, total: u64, records: &[Value]) -> String {
        let name = if page == 1 {
            section.to_string()
        } else {
            format!("{section} {page}")
        };
        format!(
            "@@ {name}\n{}\n",
            json!({"page": page, "totalRecords": total, "records": records})
        )
    }

    fn sonarr(queue: &str, wanted: &str) -> String {
        let report = SONARR.split("@@ queue").next().unwrap_or_default();
        format!("{report}{queue}{wanted}")
    }

    fn grabs(ids: std::ops::RangeInclusive<u64>) -> Vec<Value> {
        ids.map(|id| json!({"id": id, "episodeId": id})).collect()
    }

    fn episodes(ids: std::ops::RangeInclusive<u64>) -> Vec<Value> {
        ids.map(|id| {
            json!({"id": id, "seasonNumber": 7, "episodeNumber": id, "series": {"title": "Heat"}})
        })
        .collect()
    }

    #[test]
    fn the_pages_after_the_first_are_asked_for() {
        let text = sonarr(
            &paged("queue", 1, 401, &grabs(1..=200)),
            &paged("wanted", 1, 200, &episodes(1..=200)),
        );
        let script = rest(Kind::Sonarr, &text);
        let asked: Vec<&str> = script
            .lines()
            .filter_map(|line| line.split('\'').nth(1))
            .collect();
        assert_eq!(
            vec![
                "@@ queue 2",
                "/api/v3/queue?pageSize=200&page=2",
                "@@ queue 3",
                "/api/v3/queue?pageSize=200&page=3",
            ],
            asked
        );
    }

    #[test]
    fn an_episode_on_the_second_page_of_the_queue_is_not_searched() {
        let text = sonarr(
            &(paged("queue", 1, 250, &grabs(1..=200)) + &paged("queue", 2, 250, &grabs(201..=250))),
            &paged("wanted", 1, 2, &episodes(250..=251)),
        );
        assert_eq!(
            vec![(251, "Heat S07E251".to_string())],
            episode_targets(&parse(Kind::Sonarr, &text))
        );
    }

    #[test]
    fn an_episode_on_the_second_page_of_wanted_is_searched() {
        let text = sonarr(
            &paged("queue", 1, 200, &grabs(1..=200)),
            &(paged("wanted", 1, 201, &episodes(1..=200))
                + &paged("wanted", 2, 201, &episodes(201..=201))),
        );
        assert_eq!(
            vec![(201, "Heat S07E201".to_string())],
            episode_targets(&parse(Kind::Sonarr, &text))
        );
    }

    #[test]
    fn a_queue_read_in_part_is_unknown_and_stops_the_targeted_search() {
        let first = paged("queue", 1, 250, &grabs(1..=200));
        for second in [
            String::new(),
            "@@ queue 2\nError\n".to_string(),
            paged("queue", 2, 250, &grabs(151..=200)),
        ] {
            let text = sonarr(
                &format!("{first}{second}"),
                &paged("wanted", 1, 1, &episodes(250..=250)),
            );
            let snapshot = parse(Kind::Sonarr, &text);
            assert!(snapshot.queue.is_none());
            assert!(
                snapshot
                    .report
                    .problems()
                    .iter()
                    .any(|problem| problem.starts_with("[unknown] queue: "))
            );
            assert!(episode_targets(&snapshot).is_empty());
        }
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
    fn radarr_offers_the_targets_then_the_bulk_searches() {
        assert_eq!(
            vec![
                "Search 2 released missing movies: Heat, Dune",
                "Search the 4 monitored missing movies (bulk)",
                "Search the 3 movies below the cutoff (bulk)",
            ],
            labels(Kind::Radarr, RADARR)
        );
        assert_eq!(
            Offer::Search {
                label: "Search 2 released missing movies: Heat, Dune".into(),
                body: json!({"name": "MoviesSearch", "movieIds": [4, 12]}),
                bulk: false,
            },
            offers(Kind::Radarr, &parse(Kind::Radarr, RADARR))[0]
        );
    }

    #[test]
    fn sonarr_offers_a_series_search_when_one_is_incomplete() {
        assert_eq!(
            vec![
                "Search 2 aired missing episodes: South Park S01E02, Blue Box S02E01",
                "Search one incomplete series",
                "Search the 3 monitored missing episodes (bulk)",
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
            vec![
                "Search the 4 monitored missing movies (bulk)",
                "Search the 3 movies below the cutoff (bulk)",
            ],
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
        let text = "@@ report\n{\"facts\": {\"containers\": {}}}\n@@ queue\n{\"records\": []}\n";
        let snapshot = parse(Kind::Radarr, text);
        assert_eq!(
            vec![
                "[unknown] library: not read on the NAS",
                "[unknown] missing movies: not read on the NAS",
                "[unknown] movies below the cutoff: not read on the NAS",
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
