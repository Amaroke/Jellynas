use crate::api::Api;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const GOOD_EPISODE: &str = "Existing file meets cutoff";
const WHOLE_SEASON: &str = "Full season pack";
const FULL_HD: i64 = 1080;
const OTHER_CUTS: [&str; 2] = ["extended", "compilation"];
const CLOSING: [&str; 2] = ["downloadFolderImported", "downloadIgnored"];
const MOST_GRABS: usize = 3;
const QUEUE: &str = "/queue?pageSize=1000";
const IMPORTED: &str = "Episode file already imported";
const NO_BETTER: [&str; 2] = ["Not a Custom Format upgrade", "Not an upgrade"];

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Book {
    #[serde(rename = "judged-10-to-60")]
    pub named: BTreeMap<String, i64>,
    last: (i64, i64),
}

struct Show<'a> {
    api: &'a dyn Api,
    id: i64,
    score: i64,
    value: Value,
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

fn list(value: Value) -> Vec<Value> {
    match value {
        Value::Array(values) => values,
        _ => vec![],
    }
}

fn monitored(value: &Value) -> bool {
    value["monitored"] == json!(true)
}

fn below(file: &Value, score: i64) -> bool {
    file["qualityCutoffNotMet"] == json!(true)
        || file["customFormatScore"]
            .as_i64()
            .is_some_and(|found| found < score)
}

fn words(title: &Value) -> Vec<String> {
    title
        .as_str()
        .unwrap_or_default()
        .to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric())
        .map(str::to_string)
        .collect()
}

fn cut_otherwise(release: &Value, show: &Value) -> bool {
    let show = words(&show["title"]);
    words(&release["title"])
        .iter()
        .any(|word| OTHER_CUTS.contains(&word.as_str()) && !show.contains(word))
}

struct Past {
    events: Vec<Value>,
    queue: Vec<Value>,
}

impl Past {
    fn grabs(&self) -> impl Iterator<Item = &Value> {
        self.events
            .iter()
            .filter(|event| event["eventType"] == json!("grabbed"))
    }

    fn closed(&self, download: &Value) -> bool {
        download.is_null()
            || self
                .queue
                .iter()
                .any(|record| record["downloadId"] == *download)
            || self.events.iter().any(|event| {
                event["downloadId"] == *download
                    && event["eventType"]
                        .as_str()
                        .is_some_and(|kind| CLOSING.contains(&kind))
            })
    }

    fn spent(&self, title: &Value) -> bool {
        let mut times: BTreeMap<Option<i64>, usize> = BTreeMap::new();
        for grab in self.grabs().filter(|grab| grab["sourceTitle"] == *title) {
            if self.closed(&grab["downloadId"]) {
                return true;
            }
            *times.entry(grab["episodeId"].as_i64()).or_default() += 1;
        }
        times.values().any(|count| *count >= MOST_GRABS)
    }

    fn had_another_pack(&self, title: &Value) -> bool {
        self.grabs().any(|grab| {
            grab["data"]["releaseType"] == json!("SeasonPack") && grab["sourceTitle"] != *title
        })
    }
}

fn takes(release: &Value, show: &Value, past: &Past) -> bool {
    let title = &release["title"];
    let mut refusals = list(release["rejections"].clone())
        .into_iter()
        .filter(|reason| *reason != json!(WHOLE_SEASON))
        .peekable();
    release["fullSeason"] == json!(true)
        && release["quality"]["quality"]["resolution"] == json!(FULL_HD)
        && !cut_otherwise(release, show)
        && !past.spent(title)
        && (refusals.peek().is_none() || !past.had_another_pack(title))
        && refusals.all(|reason| {
            reason
                .as_str()
                .is_some_and(|reason| reason.starts_with(GOOD_EPISODE))
        })
}

fn shows(api: &dyn Api) -> Result<Vec<Show<'_>>, String> {
    let scores: BTreeMap<i64, i64> = list(api.get("/qualityprofile")?)
        .iter()
        .filter(|profile| profile["upgradeAllowed"] == json!(true))
        .filter_map(|profile| {
            let score = profile["cutoffFormatScore"].as_i64().unwrap_or_default();
            Some((profile["id"].as_i64()?, score))
        })
        .collect();
    let mut found: Vec<Show> = list(api.get("/series")?)
        .into_iter()
        .filter(monitored)
        .filter_map(|value| {
            Some(Show {
                api,
                id: value["id"].as_i64()?,
                score: *scores.get(&value["qualityProfileId"].as_i64()?)?,
                value,
            })
        })
        .collect();
    found.sort_by_key(|show| show.id);
    Ok(found)
}

impl Show<'_> {
    fn seasons_below(&self) -> Result<BTreeMap<i64, i64>, String> {
        let id = self.id;
        let files: Vec<i64> = list(self.api.get(&format!("/episodefile?seriesId={id}"))?)
            .iter()
            .filter(|file| below(file, self.score))
            .filter_map(|file| file["id"].as_i64())
            .collect();
        if files.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut seasons = BTreeMap::new();
        for episode in list(self.api.get(&format!("/episode?seriesId={id}"))?) {
            let held = episode["episodeFileId"]
                .as_i64()
                .is_some_and(|file| files.contains(&file));
            let (Some(season), Some(episode_id)) =
                (episode["seasonNumber"].as_i64(), episode["id"].as_i64())
            else {
                continue;
            };
            if monitored(&episode) && held && season > 0 {
                let first = seasons.entry(season).or_insert(episode_id);
                *first = episode_id.min(*first);
            }
        }
        Ok(seasons)
    }

    fn pack(&self, season: i64, episode: i64) -> Result<Option<Value>, String> {
        let of = format!("seriesId={}&seasonNumber={season}", self.id);
        let past = Past {
            events: list(self.api.get(&format!("/history/series?{of}"))?),
            queue: list(self.api.get(QUEUE)?["records"].clone()),
        };
        let releases = if self.value["seriesType"] == json!("anime") {
            self.api.get(&format!("/release?episodeId={episode}"))?
        } else {
            self.api.get(&format!("/release?{of}"))?
        };
        Ok(list(releases)
            .into_iter()
            .filter(|release| takes(release, &self.value, &past))
            .min_by_key(|release| release["releaseWeight"].as_i64().unwrap_or(i64::MAX)))
    }
}

type Turn<'a, 'b> = (&'a Show<'b>, i64, i64);

fn next<'a, 'b>(shows: &'a [Show<'b>], last: (i64, i64)) -> Result<Option<Turn<'a, 'b>>, String> {
    for show in shows.iter().filter(|show| show.id >= last.0) {
        let found = show
            .seasons_below()?
            .into_iter()
            .find(|(season, _)| (show.id, *season) > last);
        if let Some((season, episode)) = found {
            return Ok(Some((show, season, episode)));
        }
    }
    for show in shows.iter().filter(|show| show.id <= last.0) {
        if let Some((season, episode)) = show.seasons_below()?.into_iter().next() {
            return Ok(Some((show, season, episode)));
        }
    }
    Ok(None)
}

fn reasons(record: &Value) -> Vec<String> {
    list(record["statusMessages"].clone())
        .iter()
        .flat_map(|status| list(status["messages"].clone()))
        .filter_map(|reason| reason.as_str().map(str::to_string))
        .collect()
}

fn imported_as_far_as_useful(record: &Value) -> bool {
    let reasons = reasons(record);
    let imported = |reason: &String| reason.starts_with(IMPORTED);
    record["trackedDownloadState"] == json!("importBlocked")
        && reasons.iter().any(imported)
        && reasons.iter().all(|reason| {
            imported(reason) || NO_BETTER.iter().any(|start| reason.starts_with(start))
        })
}

pub fn clear(sonarr: &dyn Api) -> Result<usize, String> {
    let queue = sonarr.get(QUEUE)?;
    let ids: Vec<i64> = list(queue["records"].clone())
        .iter()
        .filter(|record| imported_as_far_as_useful(record))
        .filter_map(|record| record["id"].as_i64())
        .collect();
    if !ids.is_empty() {
        sonarr.send(
            "DELETE",
            "/queue/bulk?removeFromClient=false&blocklist=false&skipRedownload=true",
            &json!({"ids": ids}),
        )?;
    }
    Ok(ids.len())
}

pub fn search(sonarr: &dyn Api, book: &mut Book) -> Result<Option<String>, String> {
    let shows = shows(sonarr)?;
    let Some((show, season, episode)) = next(&shows, book.last)? else {
        return Ok(None);
    };
    book.last = (show.id, season);
    let title = show.value["title"].as_str().unwrap_or_default();
    let name = format!("{title} S{season:02}");
    let Some(pack) = show
        .pack(season, episode)
        .map_err(|error| format!("{name}: {error}"))?
    else {
        return Ok(Some(format!("no pack for {name}")));
    };
    let body = json!({"guid": pack["guid"], "indexerId": pack["indexerId"]});
    sonarr
        .send("POST", "/release", &body)
        .map_err(|error| format!("{name}: {error}"))?;
    let release = pack["title"].as_str().unwrap_or_default();
    Ok(Some(format!("grabbed {release} for {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;

    const MEETS: &str = "Existing file meets cutoff: 1080p (WEBDL-1080p, Bluray-1080p)";

    fn episode(id: i64, season: i64, file: i64) -> Value {
        json!({"id": id, "seasonNumber": season, "episodeFileId": file, "monitored": true})
    }

    fn release(weight: i64, resolution: i64, full: bool, rejections: &[&str]) -> Value {
        json!({"guid": format!("guid {weight}"), "indexerId": 3, "releaseWeight": weight,
               "title": format!("Pack {weight}"), "fullSeason": full,
               "quality": {"quality": {"resolution": resolution}}, "rejections": rejections})
    }

    fn sonarr(shows: &[(i64, &str)]) -> BTreeMap<String, Value> {
        let list: Vec<Value> = shows
            .iter()
            .map(|(id, kind)| {
                json!({"id": id, "title": format!("Show {id}"), "seriesType": kind,
                       "qualityProfileId": 2, "monitored": true})
            })
            .collect();
        let mut pages = BTreeMap::from([
            (
                "/qualityprofile".to_string(),
                json!([
                    {"id": 1, "upgradeAllowed": false, "cutoffFormatScore": 100000},
                    {"id": 2, "upgradeAllowed": true, "cutoffFormatScore": 10000},
                ]),
            ),
            ("/series".to_string(), json!(list)),
            (QUEUE.to_string(), json!({"records": []})),
        ]);
        for (id, _) in shows {
            pages.insert(
                format!("/episodefile?seriesId={id}"),
                json!([
                    {"id": 1, "qualityCutoffNotMet": true, "customFormatScore": 20000},
                    {"id": 2, "qualityCutoffNotMet": false, "customFormatScore": 4020},
                    {"id": 3, "qualityCutoffNotMet": false, "customFormatScore": 10000},
                ]),
            );
            pages.insert(
                format!("/episode?seriesId={id}"),
                json!([
                    episode(5, 3, 3),
                    episode(4, 2, 2),
                    episode(3, 1, 1),
                    episode(2, 1, 1),
                    episode(1, 0, 1)
                ]),
            );
            for season in 1..=2 {
                let of = format!("seriesId={id}&seasonNumber={season}");
                pages.insert(format!("/history/series?{of}"), json!([]));
                pages.insert(format!("/release?{of}"), json!([]));
            }
            pages.insert("/release?episodeId=2".into(), json!([]));
            pages.insert("/release?episodeId=4".into(), json!([]));
        }
        pages
    }

    fn with(kind: &str, releases: Value, history: Value) -> BTreeMap<String, Value> {
        let mut pages = sonarr(&[(1, kind)]);
        let path = if kind == "anime" {
            "/release?episodeId=2"
        } else {
            "/release?seriesId=1&seasonNumber=1"
        };
        pages.insert(path.into(), releases);
        pages.insert("/history/series?seriesId=1&seasonNumber=1".into(), history);
        pages
    }

    fn grabbed(pages: BTreeMap<String, Value>) -> Option<Value> {
        let fake = Fake::new(pages);
        search(&fake, &mut Book::default()).unwrap();
        assert!(fake.paths().iter().all(|path| path == "POST /release"));
        (!fake.paths().is_empty()).then(|| fake.body(0)["guid"].clone())
    }

    fn turns(pages: &BTreeMap<String, Value>, book: &mut Book, count: usize) -> Vec<String> {
        let fake = Fake::new(pages.clone());
        (0..count)
            .filter_map(|_| search(&fake, book).unwrap())
            .collect()
    }

    #[test]
    fn each_turn_takes_the_next_season_below_the_cutoff_then_starts_over() {
        let pages = sonarr(&[(5, "standard"), (1, "anime")]);
        assert_eq!(
            vec![
                "no pack for Show 1 S01",
                "no pack for Show 1 S02",
                "no pack for Show 5 S01",
                "no pack for Show 5 S02",
                "no pack for Show 1 S01"
            ],
            turns(&pages, &mut Book::default(), 5)
        );
    }

    #[test]
    fn the_best_whole_pack_in_1080p_is_grabbed() {
        let releases = json!([
            release(5, 1080, true, &[]),
            release(4, 1080, true, &[]),
            release(3, 720, true, &[]),
            release(2, 1080, false, &[]),
            release(1, 1080, true, &["30.6 GB is larger than maximum allowed"]),
        ]);
        let fake = Fake::new(with("standard", releases, json!([])));
        assert_eq!(
            Some("grabbed Pack 4 for Show 1 S01".into()),
            search(&fake, &mut Book::default()).unwrap()
        );
        assert_eq!(vec!["POST /release"], fake.paths());
        assert_eq!(json!({"guid": "guid 4", "indexerId": 3}), fake.body(0));
    }

    #[test]
    fn a_pack_refused_for_one_good_episode_is_grabbed_once() {
        let releases = || json!([release(4, 1080, true, &[MEETS])]);
        let pack = json!([event("grabbed", "Pack 9", "A")]);
        let mut single = json!([event("grabbed", "One", "A")]);
        single[0]["data"]["releaseType"] = json!("SingleEpisode");
        assert_eq!(
            Some(json!("guid 4")),
            grabbed(with("standard", releases(), single))
        );
        assert_eq!(None, grabbed(with("standard", releases(), pack)));
    }

    #[test]
    fn a_pack_already_imported_is_not_taken_again() {
        let releases = json!([release(4, 1080, true, &[]), release(5, 1080, true, &[])]);
        let history = json!([
            event("grabbed", "Pack 4", "A"),
            event("downloadFolderImported", "Episode 1", "A"),
        ]);
        assert_eq!(
            Some(json!("guid 5")),
            grabbed(with("standard", releases, history))
        );
    }

    fn event(kind: &str, title: &str, hash: &str) -> Value {
        json!({"eventType": kind, "sourceTitle": title, "downloadId": hash, "episodeId": 2,
               "data": {"releaseType": "SeasonPack"}})
    }

    fn taken_again(history: Value, queue: Value, rejections: &[&str]) -> bool {
        let releases = json!([release(4, 1080, true, rejections)]);
        let mut pages = with("standard", releases, history);
        pages.insert(QUEUE.into(), json!({"records": queue}));
        grabbed(pages).is_some()
    }

    #[test]
    fn a_pack_never_imported_is_taken_again() {
        let mut history = vec![
            event("grabbed", "Pack 4", "A"),
            event("downloadFailed", "Pack 4", "A"),
            event("grabbed", "Pack 9", "B"),
            event("downloadFolderImported", "Episode 1", "B"),
        ];
        assert!(taken_again(json!(history), json!([]), &[]));
        for closed in ["downloadFolderImported", "downloadIgnored"] {
            let mut closing = history.clone();
            closing.push(event(closed, "Episode 1", "A"));
            assert!(!taken_again(json!(closing), json!([]), &[]));
        }
        history[0]["downloadId"] = json!(null);
        assert!(!taken_again(json!(history), json!([]), &[]));
    }

    #[test]
    fn a_pack_still_in_the_queue_is_not_taken_again() {
        let history = json!([event("grabbed", "Pack 4", "A")]);
        let other = json!([{"downloadId": "B"}]);
        let same = json!([{"downloadId": "B"}, {"downloadId": "A"}]);
        assert!(taken_again(history.clone(), other, &[]));
        assert!(!taken_again(history, same, &[]));
    }

    #[test]
    fn a_pack_is_taken_three_times_at_most() {
        let mut history = vec![event("grabbed", "Pack 4", "A"); 2];
        let mut other = event("grabbed", "Pack 4", "A");
        other["episodeId"] = json!(3);
        history.push(other);
        assert!(taken_again(json!(history), json!([]), &[]));
        history.push(event("grabbed", "Pack 4", "A"));
        assert!(!taken_again(json!(history), json!([]), &[]));
    }

    #[test]
    fn the_one_pack_of_a_season_with_good_episodes_can_be_taken_again() {
        let same = json!([event("grabbed", "Pack 4", "A")]);
        let other = json!([event("grabbed", "Pack 9", "A")]);
        assert!(taken_again(same, json!([]), &[MEETS]));
        assert!(!taken_again(other, json!([]), &[MEETS]));
    }

    #[test]
    fn a_pack_cut_otherwise_than_the_season_is_left() {
        let named = |title: &str| {
            let mut found = release(4, 1080, true, &[]);
            found["title"] = json!(title);
            json!([found])
        };
        for title in [
            "Show 1 S1 Extended Edition (2014) VOSTFR 1080p x265-GRP",
            "Show.1.S01.EXTENDED.1080p.WEB.H264-GRP",
            "Show 1 S01 Compilation 1080p",
        ] {
            assert_eq!(None, grabbed(with("standard", named(title), json!([]))));
        }
        for title in ["Show 1 S01 UNCUT 1080p", "Show 1 S01 Uncensored 1080p"] {
            assert!(grabbed(with("standard", named(title), json!([]))).is_some());
        }
        let mut pages = with("standard", named("Extended.Family.S01.1080p"), json!([]));
        pages.get_mut("/series").unwrap()[0]["title"] = json!("Extended Family");
        assert!(grabbed(pages).is_some());
    }

    #[test]
    fn an_anime_finds_its_pack_from_one_episode() {
        let releases = json!([
            release(4, 1080, true, &["Wrong series", "Full season pack"]),
            release(5, 1080, true, &[MEETS, "Full season pack"]),
        ]);
        assert_eq!(
            Some(json!("guid 5")),
            grabbed(with("anime", releases, json!([])))
        );
    }

    #[test]
    fn a_season_whose_releases_cannot_be_read_gives_its_turn() {
        let mut pages = sonarr(&[(1, "standard")]);
        pages.remove("/release?seriesId=1&seasonNumber=1");
        let fake = Fake::new(pages);
        let mut book = Book::default();
        assert!(search(&fake, &mut book).is_err());
        assert_eq!(
            Some("no pack for Show 1 S02".into()),
            search(&fake, &mut book).unwrap()
        );
    }

    #[test]
    fn what_is_not_monitored_or_allows_no_upgrade_is_left_alone() {
        let mut pages = sonarr(&[(1, "standard"), (2, "standard"), (3, "standard")]);
        pages.get_mut("/series").unwrap()[0]["monitored"] = json!(false);
        pages.get_mut("/series").unwrap()[1]["qualityProfileId"] = json!(1);
        for index in 0..5 {
            pages.get_mut("/episode?seriesId=3").unwrap()[index]["monitored"] = json!(false);
        }
        assert!(turns(&pages, &mut Book::default(), 3).is_empty());
    }

    #[test]
    fn the_position_survives_a_restart_and_the_files_are_judged_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("upgrades.json");
        assert_eq!(Book::default(), load(&path));
        std::fs::write(
            &path,
            r#"{"judged-full": {"EpisodeFiles": 12}, "turn": 9, "anime": [1, 2, 3], "other": [1, 2, 3]}"#,
        )
        .unwrap();
        let mut book = load(&path);
        assert_eq!(Book::default(), book);
        let pages = sonarr(&[(1, "standard")]);
        turns(&pages, &mut book, 1);
        book.named.insert("EpisodeFiles".into(), 12);
        save(&path, &book).unwrap();
        let mut again = load(&path);
        assert_eq!(book, again);
        assert_eq!(vec!["no pack for Show 1 S02"], turns(&pages, &mut again, 1));
    }

    fn queued(id: i64, hash: &str, state: &str, reasons: &[&str]) -> Value {
        let messages: Vec<Value> = reasons
            .iter()
            .map(|reason| json!({"title": "file", "messages": [reason]}))
            .chain([json!({"title": "One or more episodes were not imported", "messages": []})])
            .collect();
        json!({"id": id, "downloadId": hash, "trackedDownloadState": state,
               "statusMessages": messages})
    }

    #[test]
    fn a_pack_whose_better_episodes_are_imported_leaves_the_queue() {
        let done = "Episode file already imported at 12/25/2026 18:50:07";
        let kept = "Not a Custom Format upgrade for existing episode file(s). New: [x265] (2805)";
        let fake = Fake::new(BTreeMap::from([(
            QUEUE.to_string(),
            json!({"records": [
                queued(1, "a", "importBlocked", &[done, kept]),
                queued(2, "a", "importBlocked", &[done, kept]),
                queued(3, "b", "importBlocked", &[done, "Unable to parse file"]),
                queued(4, "c", "importBlocked", &[kept]),
                queued(5, "d", "downloading", &[done]),
            ]}),
        )]));
        assert_eq!(Ok(2), clear(&fake));
        assert_eq!(
            vec!["DELETE /queue/bulk?removeFromClient=false&blocklist=false&skipRedownload=true"],
            fake.paths()
        );
        assert_eq!(json!({"ids": [1, 2]}), fake.body(0));
    }

    #[test]
    fn an_empty_queue_is_left_alone() {
        let fake = Fake::new(BTreeMap::from([(
            QUEUE.to_string(),
            json!({"records": []}),
        )]));
        assert_eq!(Ok(0), clear(&fake));
        assert!(fake.paths().is_empty());
    }
}
