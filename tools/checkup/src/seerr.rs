use crate::menu::{self, Done};
use crate::nas::{self, list};
use crate::report::{self, banner};
use crate::table;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const MEDIA: &str = "/api/v1/media?filter=partial&take=500&sort=mediaAdded";
const SERIES: &str = "/api/v3/series";
const SCAN: &str = "/api/v1/settings/jobs/jellyfin-full-scan/run";
const COMMAND: &str = "/api/v3/command";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verdict {
    Behind,
    Missing,
    Unmonitored,
    Airing,
    Upcoming,
    Unrequested,
    Announced,
    Absent,
}

impl Verdict {
    fn text(self) -> &'static str {
        match self {
            Verdict::Behind => "complete in Sonarr, Seerr is behind",
            Verdict::Missing => "episodes missing in Sonarr",
            Verdict::Unmonitored => "requested, unmonitored in Sonarr",
            Verdict::Airing => "airing, every aired episode is there",
            Verdict::Upcoming => "not aired yet",
            Verdict::Unrequested => "not requested",
            Verdict::Announced => "not in Sonarr yet",
            Verdict::Absent => "series not in Sonarr",
        }
    }
}

#[derive(Debug, PartialEq)]
struct Gap {
    series: Option<u64>,
    title: String,
    season: Option<u64>,
    seerr: String,
    sonarr: String,
    verdict: Verdict,
}

impl Gap {
    fn name(&self) -> String {
        match self.season {
            Some(season) => format!("{} S{season:02}", self.title),
            None => self.title.clone(),
        }
    }
}

struct Snapshot {
    gaps: Option<Vec<Gap>>,
    shows: usize,
    problems: Vec<String>,
}

#[derive(Debug, PartialEq)]
enum Offer {
    Scan(usize),
    Search(Vec<(u64, u64, String)>),
    Monitor(Vec<(u64, u64, String)>),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Scan(count) => format!(
                "Rescan Jellyfin in Seerr, {count} season{} complete in Sonarr",
                plural(*count)
            ),
            Offer::Search(targets) => format!(
                "Search {} season{} missing episodes: {}",
                targets.len(),
                plural(targets.len()),
                names(targets)
            ),
            Offer::Monitor(targets) => format!(
                "Monitor and search {} requested season{}: {}",
                targets.len(),
                plural(targets.len()),
                names(targets)
            ),
        }
    }
}

fn plural(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn names(targets: &[(u64, u64, String)]) -> String {
    let shown: Vec<&str> = targets
        .iter()
        .take(3)
        .map(|(_, _, name)| name.as_str())
        .collect();
    let more = targets.len().saturating_sub(3);
    if more > 0 {
        format!("{} and {more} more", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading Seerr on the NAS…");
    let snapshot = parse(&nas::run(&script())?);
    show(&snapshot);
    menu::serve(offers(&snapshot), Offer::label, |offer, _| {
        match offer {
            Offer::Scan(_) => scan()?,
            Offer::Search(targets) => search(targets)?,
            Offer::Monitor(targets) => monitor(targets)?,
        }
        Ok(Done::Yes)
    })
}

fn script() -> String {
    format!(
        "{}{}{}{}",
        nas::mark("media"),
        nas::going_on(&nas::api_call("seerr", "GET", MEDIA, None)),
        nas::mark("series"),
        nas::going_on(&nas::api_call("sonarr", "GET", SERIES, None)),
    )
}

fn parse(text: &str) -> Snapshot {
    let sections = nas::sections(text);
    let mut problems = vec![];
    let media = nas::json(&sections, "media")
        .and_then(|page| {
            page["results"]
                .is_array()
                .then_some(page)
                .ok_or("the NAS sent no results".into())
        })
        .map_err(|error| problems.push(format!("Seerr media: {error}")))
        .ok();
    let series = nas::json(&sections, "series")
        .and_then(|all| {
            all.is_array()
                .then_some(all)
                .ok_or("the NAS sent no series".into())
        })
        .map_err(|error| problems.push(format!("Sonarr series: {error}")))
        .ok();
    let shows = media
        .as_ref()
        .map_or(0, |page| list(&page["results"]).len());
    let gaps = match (&media, &series) {
        (Some(media), Some(series)) => Some(gaps(&media["results"], series)),
        _ => None,
    };
    Snapshot {
        gaps,
        shows,
        problems,
    }
}

fn sonarr_of<'a>(show: &Value, series: &'a [Value]) -> Option<&'a Value> {
    let by = |key: &str, value: &Value| {
        (!value.is_null())
            .then(|| series.iter().find(|item| &item[key] == value))
            .flatten()
    };
    by("id", &show["externalServiceId"]).or_else(|| by("tvdbId", &show["tvdbId"]))
}

fn status(code: &Value) -> String {
    match code.as_u64() {
        Some(1) => "unknown",
        Some(2) => "pending",
        Some(3) => "processing",
        Some(4) => "partial",
        Some(5) => "available",
        Some(6) => "blocklisted",
        Some(7) => "deleted",
        _ => "?",
    }
    .into()
}

fn verdict(requested: bool, season: Option<&Value>) -> Verdict {
    let Some(season) = season else {
        return Verdict::Announced;
    };
    let count = |key: &str| season["statistics"][key].as_u64().unwrap_or(0);
    let (files, aired, total) = (
        count("episodeFileCount"),
        count("episodeCount"),
        count("totalEpisodeCount"),
    );
    if files > 0 && files >= aired && files >= total {
        return Verdict::Behind;
    }
    if season["monitored"] != json!(true) {
        return if requested {
            Verdict::Unmonitored
        } else {
            Verdict::Unrequested
        };
    }
    if files < aired {
        Verdict::Missing
    } else if aired == 0 {
        Verdict::Upcoming
    } else {
        Verdict::Airing
    }
}

fn gaps(media: &Value, series: &Value) -> Vec<Gap> {
    let series = list(series);
    let mut found = vec![];
    for show in list(media)
        .iter()
        .filter(|show| show["mediaType"] == json!("tv"))
    {
        let Some(sonarr) = sonarr_of(show, series) else {
            found.push(Gap {
                series: None,
                title: format!("tmdb {}", table::text(&show["tmdbId"])),
                season: None,
                seerr: status(&show["status"]),
                sonarr: String::new(),
                verdict: Verdict::Absent,
            });
            continue;
        };
        let title = table::text(&sonarr["title"]);
        for season in list(&show["seasons"]) {
            let Some(number) = season["seasonNumber"].as_u64().filter(|n| *n > 0) else {
                continue;
            };
            if season["status"] == json!(5) {
                continue;
            }
            let own = list(&sonarr["seasons"])
                .iter()
                .find(|item| item["seasonNumber"] == json!(number));
            let counts = own.map_or(String::new(), |own| {
                let statistics = &own["statistics"];
                format!(
                    "{}/{}/{}{}",
                    table::text(&statistics["episodeFileCount"]),
                    table::text(&statistics["episodeCount"]),
                    table::text(&statistics["totalEpisodeCount"]),
                    if own["monitored"] == json!(true) {
                        ""
                    } else {
                        " unmonitored"
                    }
                )
            });
            found.push(Gap {
                series: sonarr["id"].as_u64(),
                title: title.clone(),
                season: Some(number),
                seerr: status(&season["status"]),
                sonarr: counts,
                verdict: verdict(season["status"] != json!(1), own),
            });
        }
    }
    found.sort_by(|a, b| {
        (a.title.to_lowercase(), a.season).cmp(&(b.title.to_lowercase(), b.season))
    });
    found
}

fn targets(gaps: &[Gap], verdict: Verdict) -> Vec<(u64, u64, String)> {
    gaps.iter()
        .filter(|gap| gap.verdict == verdict)
        .filter_map(|gap| Some((gap.series?, gap.season?, gap.name())))
        .collect()
}

fn offers(snapshot: &Snapshot) -> Vec<Offer> {
    let Some(gaps) = &snapshot.gaps else {
        return vec![];
    };
    let mut found = vec![];
    let behind = gaps
        .iter()
        .filter(|gap| gap.verdict == Verdict::Behind)
        .count();
    if behind > 0 {
        found.push(Offer::Scan(behind));
    }
    let missing = targets(gaps, Verdict::Missing);
    if !missing.is_empty() {
        found.push(Offer::Search(missing));
    }
    let unmonitored = targets(gaps, Verdict::Unmonitored);
    if !unmonitored.is_empty() {
        found.push(Offer::Monitor(unmonitored));
    }
    found
}

fn problems(snapshot: &Snapshot) -> Vec<String> {
    let mut found = vec![];
    if let Some(gaps) = &snapshot.gaps {
        let names = |verdict: Verdict| -> Vec<String> {
            gaps.iter()
                .filter(|gap| gap.verdict == verdict)
                .map(Gap::name)
                .collect()
        };
        let behind = names(Verdict::Behind);
        if !behind.is_empty() {
            found.push(format!(
                "[low] seerr: {} season{} complete in Sonarr but not available in Seerr: {}. A rescan fixes a late Seerr. A season still behind after it counts more episodes on TMDB than on TVDB, nothing is left to fetch.",
                behind.len(),
                plural(behind.len()),
                behind.join(", ")
            ));
        }
        let missing = names(Verdict::Missing);
        if !missing.is_empty() {
            found.push(format!(
                "[medium] sonarr: aired episodes missing in {}",
                missing.join(", ")
            ));
        }
        let unmonitored = names(Verdict::Unmonitored);
        if !unmonitored.is_empty() {
            found.push(format!(
                "[medium] sonarr: requested in Seerr but unmonitored: {}",
                unmonitored.join(", ")
            ));
        }
        let absent = names(Verdict::Absent);
        if !absent.is_empty() {
            found.push(format!(
                "[medium] sonarr: partially available in Seerr but not in Sonarr, request it again in Seerr: {}",
                absent.join(", ")
            ));
        }
    }
    found.extend(report::unknown(&snapshot.problems));
    found
}

fn show(snapshot: &Snapshot) {
    banner("Seerr", "", None);
    println!("Partially available shows: {}", snapshot.shows);
    let rows = snapshot.gaps.as_ref().map(|gaps| {
        gaps.iter()
            .map(|gap| {
                vec![
                    gap.series.map_or(String::new(), |id| id.to_string()),
                    gap.title.clone(),
                    gap.season
                        .map_or(String::new(), |season| season.to_string()),
                    gap.seerr.clone(),
                    gap.sonarr.clone(),
                    gap.verdict.text().into(),
                ]
            })
            .collect()
    });
    table::print_known(
        "Seasons not available in Seerr",
        &[
            "Id",
            "Title",
            "Season",
            "Seerr",
            "Sonarr files/aired/total",
            "Verdict",
        ],
        rows,
    );
    report::show_problems(&problems(snapshot));
}

fn scan() -> Result<(), String> {
    nas::api("seerr", "POST", SCAN, Some("{}"))?;
    println!(
        "Jellyfin scan started in Seerr. Run checkup seerr again once it is over, in a few minutes."
    );
    Ok(())
}

fn season_search(series: u64, season: u64) -> String {
    nas::going_on(&nas::api_call(
        "sonarr",
        "POST",
        COMMAND,
        Some(
            &json!({"name": "SeasonSearch", "seriesId": series, "seasonNumber": season})
                .to_string(),
        ),
    ))
}

fn sent(text: &str, names: &[String]) {
    let sections = nas::sections(text);
    for (index, name) in names.iter().enumerate() {
        match nas::json(&sections, &index.to_string()) {
            Ok(reply) if reply["id"].is_u64() => {
                println!("  {name}: command {}", table::text(&reply["id"]));
            }
            Ok(reply) => println!("  {name}: {}", table::text(&reply)),
            Err(error) => println!("  {name}: {error}"),
        }
    }
}

fn search(targets: &[(u64, u64, String)]) -> Result<(), String> {
    let mut script = String::new();
    for (index, (series, season, _)) in targets.iter().enumerate() {
        script += &nas::mark(&index.to_string());
        script += &season_search(*series, *season);
    }
    let text = nas::run(&script)?;
    println!("Searches sent:");
    sent(
        &text,
        &targets
            .iter()
            .map(|(_, _, name)| name.clone())
            .collect::<Vec<_>>(),
    );
    Ok(())
}

fn monitored(mut series: Value, seasons: &[u64]) -> Value {
    if let Some(all) = series["seasons"].as_array_mut() {
        for season in all.iter_mut() {
            if season["seasonNumber"]
                .as_u64()
                .is_some_and(|number| seasons.contains(&number))
            {
                season["monitored"] = json!(true);
            }
        }
    }
    series["monitored"] = json!(true);
    series
}

fn monitor(targets: &[(u64, u64, String)]) -> Result<(), String> {
    let mut wanted: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for (series, season, _) in targets {
        wanted.entry(*series).or_default().push(*season);
    }
    let mut script = String::new();
    for series in wanted.keys() {
        script += &nas::mark(&series.to_string());
        script += &nas::going_on(&nas::api_call(
            "sonarr",
            "GET",
            &format!("{SERIES}/{series}"),
            None,
        ));
    }
    let read = nas::sections(&nas::run(&script)?);
    let mut script = String::new();
    let mut labels = vec![];
    for (series, seasons) in &wanted {
        let current = match nas::json(&read, &series.to_string()) {
            Ok(current) if current["id"] == json!(series) => current,
            Ok(_) | Err(_) => {
                println!("  Cannot read series {series} in Sonarr, left as is.");
                continue;
            }
        };
        script += &nas::mark(&labels.len().to_string());
        script += &nas::going_on(&nas::api_call(
            "sonarr",
            "PUT",
            &format!("{SERIES}/{series}"),
            Some(&monitored(current.clone(), seasons).to_string()),
        ));
        labels.push(format!("{} monitored", table::text(&current["title"])));
        for season in seasons {
            script += &nas::mark(&labels.len().to_string());
            script += &season_search(*series, *season);
            labels.push(format!(
                "{} S{season:02} search",
                table::text(&current["title"])
            ));
        }
    }
    if labels.is_empty() {
        return Err("no series could be read in Sonarr".into());
    }
    let text = nas::run(&script)?;
    println!("Sent:");
    sent(&text, &labels);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAS: &str = r#"@@ media
{"pageInfo": {"results": 4}, "results": [
  {"id": 1, "mediaType": "tv", "tmdbId": 10, "tvdbId": 100, "externalServiceId": null, "status": 4, "seasons": [
    {"seasonNumber": 1, "status": 5},
    {"seasonNumber": 2, "status": 4},
    {"seasonNumber": 3, "status": 1}
  ]},
  {"id": 2, "mediaType": "tv", "tmdbId": 20, "tvdbId": 200, "externalServiceId": 2, "status": 4, "seasons": [
    {"seasonNumber": 1, "status": 7},
    {"seasonNumber": 2, "status": 2},
    {"seasonNumber": 3, "status": 1},
    {"seasonNumber": 4, "status": 1}
  ]},
  {"id": 3, "mediaType": "tv", "tmdbId": 30, "tvdbId": 300, "status": 4, "seasons": []},
  {"id": 4, "mediaType": "movie", "tmdbId": 40, "status": 4, "seasons": []}
]}
@@ sonarr
@@ series
HTTP 200
[
  {"id": 1, "title": "Blue Box", "tvdbId": 100, "seasons": [
    {"seasonNumber": 2, "monitored": true, "statistics": {"episodeFileCount": 12, "episodeCount": 12, "totalEpisodeCount": 12}},
    {"seasonNumber": 3, "monitored": false, "statistics": {"episodeFileCount": 0, "episodeCount": 0, "totalEpisodeCount": 8}}
  ]},
  {"id": 2, "title": "Lost", "tvdbId": 999, "seasons": [
    {"seasonNumber": 1, "monitored": true, "statistics": {"episodeFileCount": 0, "episodeCount": 12, "totalEpisodeCount": 12}},
    {"seasonNumber": 2, "monitored": false, "statistics": {"episodeFileCount": 0, "episodeCount": 0, "totalEpisodeCount": 6}},
    {"seasonNumber": 3, "monitored": true, "statistics": {"episodeFileCount": 4, "episodeCount": 4, "totalEpisodeCount": 6}}
  ]}
]
"#;

    fn verdicts(snapshot: &Snapshot) -> Vec<(String, Verdict)> {
        snapshot
            .gaps
            .as_ref()
            .unwrap()
            .iter()
            .map(|gap| (gap.name(), gap.verdict))
            .collect()
    }

    #[test]
    fn each_season_short_in_seerr_gets_a_verdict_from_sonarr() {
        assert_eq!(
            vec![
                ("Blue Box S02".to_string(), Verdict::Behind),
                ("Blue Box S03".to_string(), Verdict::Unrequested),
                ("Lost S01".to_string(), Verdict::Missing),
                ("Lost S02".to_string(), Verdict::Unmonitored),
                ("Lost S03".to_string(), Verdict::Airing),
                ("Lost S04".to_string(), Verdict::Announced),
                ("tmdb 30".to_string(), Verdict::Absent),
            ],
            verdicts(&parse(NAS))
        );
    }

    #[test]
    fn a_monitored_season_with_nothing_aired_is_upcoming() {
        let season = json!({"monitored": true, "statistics": {"episodeFileCount": 0, "episodeCount": 0, "totalEpisodeCount": 6}});
        assert_eq!(Verdict::Upcoming, verdict(false, Some(&season)));
    }

    #[test]
    fn the_offers_follow_the_verdicts() {
        assert_eq!(
            vec![
                Offer::Scan(1),
                Offer::Search(vec![(2, 1, "Lost S01".into())]),
                Offer::Monitor(vec![(2, 2, "Lost S02".into())]),
            ],
            offers(&parse(NAS))
        );
    }

    #[test]
    fn an_unread_sonarr_is_unknown_and_offers_nothing() {
        let text = NAS.split("@@ sonarr").next().unwrap_or_default();
        let snapshot = parse(text);
        assert_eq!(None, snapshot.gaps);
        assert_eq!(4, snapshot.shows);
        assert!(problems(&snapshot)[0].starts_with("[unknown] Sonarr series: "));
        assert!(offers(&snapshot).is_empty());
    }

    #[test]
    fn monitoring_turns_on_the_series_and_the_seasons_asked() {
        let series = json!({"id": 2, "monitored": false, "seasons": [
            {"seasonNumber": 1, "monitored": false},
            {"seasonNumber": 2, "monitored": false}
        ]});
        assert_eq!(
            json!({"id": 2, "monitored": true, "seasons": [
                {"seasonNumber": 1, "monitored": false},
                {"seasonNumber": 2, "monitored": true}
            ]}),
            monitored(series, &[2])
        );
    }
}
