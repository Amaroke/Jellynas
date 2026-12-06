use crate::nas::{self, CLONE};
use crate::{menu, table};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;

const LIMIT: usize = 10;
const QUEUE: &str = "/api/v3/queue?page=1&pageSize=200";
const WANTED: &str = "/api/v3/wanted/missing?page=1&pageSize=200&monitored=true&includeSeries=true";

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
}

pub struct Snapshot {
    pub report: Value,
    pub queue: Value,
    pub wanted: Value,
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
    let snapshot = gather(kind)?;
    show(kind, &snapshot);
    let mut offers = offers(kind, &snapshot);
    while let Some(index) = menu::pick(&offers.iter().map(Offer::label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        let result = match &offer {
            Offer::Search { body, bulk, .. } => search(kind, body, !bulk),
            Offer::Series => series(&snapshot),
        };
        if let Err(error) = result {
            println!("{error}");
        }
        if offer.bulk() {
            offers.retain(|offer| !offer.bulk());
        }
    }
    Ok(())
}

fn gather(kind: Kind) -> Result<Snapshot, String> {
    let app = kind.app();
    let mut script = format!(
        "set -e\ncd {CLONE}\ngit -c safe.directory={CLONE} pull --ff-only -q\n{}sh scripts/check.sh {app} < /dev/null\n{}{}",
        nas::mark("report"),
        nas::mark("queue"),
        nas::api_call(app, "GET", QUEUE, None),
    );
    if kind == Kind::Sonarr {
        script += &nas::mark("wanted");
        script += &nas::api_call(app, "GET", WANTED, None);
    }
    let sections = nas::sections(&nas::run(&script)?);
    Ok(Snapshot {
        report: nas::json(&sections, "report")?,
        queue: nas::json(&sections, "queue")?,
        wanted: if kind == Kind::Sonarr {
            nas::json(&sections, "wanted")?
        } else {
            Value::Null
        },
    })
}

fn records(page: &Value) -> &[Value] {
    page["records"].as_array().map_or(&[], Vec::as_slice)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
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
    let queued = queued(Kind::Radarr, &snapshot.queue);
    let mut found: Vec<(u64, String)> = list(&snapshot.report["facts"]["missing"]["items"])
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
    format!(
        "{} S{:02}E{:02}",
        table::text(&episode["series"]["title"]),
        episode["seasonNumber"].as_u64().unwrap_or(0),
        episode["episodeNumber"].as_u64().unwrap_or(0)
    )
}

fn episode_targets(snapshot: &Snapshot) -> Vec<(u64, String)> {
    let queued = queued(Kind::Sonarr, &snapshot.queue);
    let mut found: Vec<&Value> = records(&snapshot.wanted)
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
    list(&snapshot.report["facts"]["series"])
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

fn offers(kind: Kind, snapshot: &Snapshot) -> Vec<Offer> {
    let facts = &snapshot.report["facts"];
    let cutoff = facts["cutoffUnmet"].as_u64().unwrap_or(0);
    let mut found = vec![];
    match kind {
        Kind::Radarr => {
            let targets = movie_targets(snapshot);
            if !targets.is_empty() {
                found.push(Offer::Search {
                    label: format!("Search {} released missing movies: {}", targets.len(), names(&targets)),
                    body: json!({"name": "MoviesSearch", "movieIds": targets.iter().map(|(id, _)| id).collect::<Vec<_>>()}),
                    bulk: false,
                });
            }
            found.push(Offer::Search {
                label: "Search every monitored missing movie (bulk)".into(),
                body: json!({"name": "MissingMoviesSearch", "monitored": true}),
                bulk: true,
            });
            if cutoff > 0 {
                found.push(Offer::Search {
                    label: format!("Search the {cutoff} movies below the cutoff (bulk)"),
                    body: json!({"name": "CutOffUnmetMoviesSearch"}),
                    bulk: true,
                });
            }
        }
        Kind::Sonarr => {
            let targets = episode_targets(snapshot);
            if !targets.is_empty() {
                found.push(Offer::Search {
                    label: format!("Search {} aired missing episodes: {}", targets.len(), names(&targets)),
                    body: json!({"name": "EpisodeSearch", "episodeIds": targets.iter().map(|(id, _)| id).collect::<Vec<_>>()}),
                    bulk: false,
                });
            }
            if !incomplete(snapshot).is_empty() {
                found.push(Offer::Series);
            }
            found.push(Offer::Search {
                label: "Search every monitored missing episode (bulk)".into(),
                body: json!({"name": "MissingEpisodeSearch", "monitored": true}),
                bulk: true,
            });
            if cutoff > 0 {
                found.push(Offer::Search {
                    label: format!("Search the {cutoff} episodes below the cutoff (bulk)"),
                    body: json!({"name": "CutoffUnmetEpisodeSearch"}),
                    bulk: true,
                });
            }
        }
    }
    found
}

fn show(kind: Kind, snapshot: &Snapshot) {
    let facts = &snapshot.report["facts"];
    let containers: Vec<String> = facts["containers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, state)| format!("{name} {}", table::text(state)))
        .collect();
    println!("\n{} {}", kind.title(), table::text(&facts["version"]));
    println!("Containers: {}", containers.join(", "));
    let queued = queued(kind, &snapshot.queue);
    match kind {
        Kind::Radarr => show_movies(facts, &queued),
        Kind::Sonarr => show_series(snapshot),
    }
    show_queue(&snapshot.queue);
    show_problems(&snapshot.report);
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

fn show_movies(facts: &Value, queued: &BTreeMap<u64, &str>) {
    let library = &facts["library"];
    println!(
        "Library: {} movies, {} monitored, {} with a file",
        table::text(&library["movies"]),
        table::text(&library["monitored"]),
        table::text(&library["withFile"])
    );
    let rows: Vec<Vec<String>> = list(&facts["missing"]["items"])
        .iter()
        .map(|movie| {
            let id = movie["id"].as_u64().unwrap_or(0);
            vec![
                id.to_string(),
                table::text(&movie["title"]),
                table::text(&movie["year"]),
                table::text(&movie["status"]),
                queued.get(&id).copied().unwrap_or("").to_string(),
            ]
        })
        .collect();
    table::print(
        "Missing movies",
        &["Id", "Title", "Year", "Status", "Queue"],
        &rows,
    );
    table::print(
        "Movies by folder",
        &["Folder", "Movies"],
        &by_folder(list(&facts["movies"]).iter()),
    );
}

fn show_series(snapshot: &Snapshot) {
    let facts = &snapshot.report["facts"];
    let library = &facts["library"];
    println!(
        "Library: {} series, {} monitored, {} episode files",
        table::text(&library["series"]),
        table::text(&library["monitored"]),
        table::text(&library["episodeFiles"])
    );
    let mut approving: BTreeMap<u64, u64> = BTreeMap::new();
    for item in records(&snapshot.queue).iter().filter(|item| approve(item)) {
        if let Some(id) = item["seriesId"].as_u64() {
            *approving.entry(id).or_default() += 1;
        }
    }
    let missing = &facts["missing"]["items"];
    let incomplete = incomplete(snapshot);
    let rows: Vec<Vec<String>> = incomplete
        .iter()
        .map(|series| {
            let id = series["id"].as_u64().unwrap_or(0);
            let title = table::text(&series["title"]);
            vec![
                id.to_string(),
                title.clone(),
                format!(
                    "{}/{}",
                    table::text(&series["episodeFiles"]),
                    table::text(&series["episodesWanted"])
                ),
                table::text(&missing[&title]),
                approving.get(&id).map_or(String::new(), u64::to_string),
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
    let complete = list(&facts["series"])
        .iter()
        .filter(|series| !incomplete.iter().any(|other| other["id"] == series["id"]));
    table::print(
        "Complete series by folder",
        &["Folder", "Series"],
        &by_folder(complete),
    );
}

fn show_queue(queue: &Value) {
    let rows: Vec<Vec<String>> = records(queue)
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
        .collect();
    table::print(
        "Queue",
        &["Title", "Client", "Status", "State", "Left"],
        &rows,
    );
}

fn problems(report: &Value) -> Vec<String> {
    let mut found: Vec<String> = list(&report["findings"])
        .iter()
        .map(|finding| {
            format!(
                "[{}] {}: {}",
                table::text(&finding["severity"]),
                table::text(&finding["source"]),
                table::text(&finding["detail"])
            )
        })
        .collect();
    found.extend(
        list(&report["errors"])
            .iter()
            .map(|error| format!("[error] {}", table::text(error))),
    );
    found
}

fn show_problems(report: &Value) {
    println!("\nProblems");
    let found = problems(report);
    if found.is_empty() {
        println!("  none");
    }
    for problem in found {
        println!("  {problem}\n");
    }
}

fn search(kind: Kind, body: &Value, follow: bool) -> Result<(), String> {
    let start = Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let sent = nas::api(
        kind.app(),
        "POST",
        "/api/v3/command",
        Some(&body.to_string()),
    )?;
    let id = sent["id"].as_u64().ok_or("The NAS sent no command id")?;
    println!("Search sent, command {id}.");
    if !follow {
        return Ok(());
    }
    for _ in 0..2 {
        println!("Waiting 30 seconds…");
        thread::sleep(Duration::from_secs(30));
        let command = nas::api(kind.app(), "GET", &format!("/api/v3/command/{id}"), None)?;
        let status = table::text(&command["status"]);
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
        .ok_or(format!("{answer} is no incomplete series"))?;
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

    fn radarr() -> Snapshot {
        Snapshot {
            report: json!({"facts": {
                "cutoffUnmet": 3,
                "missing": {"items": [
                    {"id": 12, "title": "Dune", "isAvailable": true},
                    {"id": 4, "title": "Heat", "isAvailable": true},
                    {"id": 7, "title": "Shrek 5", "isAvailable": false},
                    {"id": 9, "title": "Alien", "isAvailable": true}
                ]}
            }}),
            queue: json!({"records": [
                {"movieId": 9, "downloadClient": "qBittorrent C411", "status": "paused"}
            ]}),
            wanted: Value::Null,
        }
    }

    fn sonarr() -> Snapshot {
        Snapshot {
            report: json!({"facts": {
                "cutoffUnmet": 0,
                "series": [
                    {"id": 1, "title": "Blue Box", "monitored": true, "episodeFiles": 3, "episodesWanted": 4},
                    {"id": 2, "title": "Heat", "monitored": true, "episodeFiles": 4, "episodesWanted": 4},
                    {"id": 3, "title": "Old", "monitored": false, "episodeFiles": 0, "episodesWanted": 4}
                ]
            }}),
            queue: json!({"records": [
                {"episodeId": 30, "seriesId": 1, "downloadClient": "qBittorrent", "status": "downloading"}
            ]}),
            wanted: json!({"records": [
                {"id": 31, "seasonNumber": 2, "episodeNumber": 1, "airDateUtc": "2025-04-01T00:00:00Z", "series": {"title": "Blue Box"}},
                {"id": 30, "seasonNumber": 1, "episodeNumber": 9, "airDateUtc": "2024-01-01T00:00:00Z", "series": {"title": "Blue Box"}},
                {"id": 32, "seasonNumber": 1, "episodeNumber": 2, "airDateUtc": "2020-01-01T00:00:00Z", "series": {"title": "South Park"}}
            ]}),
        }
    }

    #[test]
    fn a_stopped_grab_of_a_private_tracker_waits_for_approval() {
        assert!(approve(
            &json!({"downloadClient": "qBittorrent C411", "status": "paused"})
        ));
        assert!(!approve(
            &json!({"downloadClient": "qBittorrent", "status": "paused"})
        ));
        assert!(!approve(
            &json!({"downloadClient": "qBittorrent C411", "status": "downloading"})
        ));
    }

    #[test]
    fn the_released_movies_out_of_the_queue_are_searched_oldest_first() {
        assert_eq!(
            vec![(4, "Heat".to_string()), (12, "Dune".to_string())],
            movie_targets(&radarr())
        );
    }

    #[test]
    fn the_aired_episodes_out_of_the_queue_are_searched_oldest_first() {
        assert_eq!(
            vec![
                (32, "South Park S01E02".to_string()),
                (31, "Blue Box S02E01".to_string())
            ],
            episode_targets(&sonarr())
        );
    }

    #[test]
    fn a_monitored_series_short_of_its_wanted_episodes_is_incomplete() {
        let snapshot = sonarr();
        let ids: Vec<&Value> = incomplete(&snapshot)
            .iter()
            .map(|series| &series["id"])
            .collect();
        assert_eq!(vec![&json!(1)], ids);
    }

    #[test]
    fn radarr_offers_the_targets_then_the_bulk_searches() {
        let found = offers(Kind::Radarr, &radarr());
        assert_eq!(
            vec![
                "Search 2 released missing movies: Heat, Dune",
                "Search every monitored missing movie (bulk)",
                "Search the 3 movies below the cutoff (bulk)",
            ],
            found.iter().map(Offer::label).collect::<Vec<_>>()
        );
        assert_eq!(
            Offer::Search {
                label: "Search 2 released missing movies: Heat, Dune".into(),
                body: json!({"name": "MoviesSearch", "movieIds": [4, 12]}),
                bulk: false,
            },
            found[0]
        );
    }

    #[test]
    fn sonarr_offers_a_series_search_when_one_is_incomplete() {
        let found = offers(Kind::Sonarr, &sonarr());
        assert_eq!(
            vec![
                "Search 2 aired missing episodes: South Park S01E02, Blue Box S02E01",
                "Search one incomplete series",
                "Search every monitored missing episode (bulk)",
            ],
            found.iter().map(Offer::label).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_problem_is_shown_whole() {
        let detail = "x".repeat(300);
        let report = json!({
            "findings": [{"severity": "medium", "source": "radarr", "detail": detail}],
            "errors": ["queue: timed out"]
        });
        assert_eq!(
            vec![
                format!("[medium] radarr: {detail}"),
                "[error] queue: timed out".to_string()
            ],
            problems(&report)
        );
    }

    #[test]
    fn a_long_list_of_names_is_shortened() {
        let targets: Vec<(u64, String)> = (1..=5).map(|id| (id, format!("M{id}"))).collect();
        assert_eq!("M1, M2, M3 and 2 more", names(&targets));
    }
}
