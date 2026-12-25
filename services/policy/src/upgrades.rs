use crate::api::Api;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const ANIME_TURN: u64 = 3;
const MOVIE: u8 = 0;
const SHOW: u8 = 1;
const GOOD_EPISODE: &str = "Existing file meets cutoff";
const FULL_HD: i64 = 1080;
const IMPORTED: &str = "Episode file already imported";
const NO_BETTER: [&str; 2] = ["Not a Custom Format upgrade", "Not an upgrade"];

type Spot = (u8, i64, i64);

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Book {
    #[serde(rename = "judged-full")]
    pub named: BTreeMap<String, i64>,
    turn: u64,
    anime: Spot,
    other: Spot,
}

struct Item<'a> {
    api: &'a dyn Api,
    kind: u8,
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

fn refused_for_a_good_episode(release: &Value) -> bool {
    let rejections = list(release["rejections"].clone());
    release["fullSeason"] == json!(true)
        && release["quality"]["quality"]["resolution"] == json!(FULL_HD)
        && !rejections.is_empty()
        && rejections.iter().all(|reason| {
            reason
                .as_str()
                .is_some_and(|reason| reason.starts_with(GOOD_EPISODE))
        })
}

fn items(api: &dyn Api, kind: u8) -> Result<Vec<Item<'_>>, String> {
    let scores: BTreeMap<i64, i64> = list(api.get("/qualityprofile")?)
        .iter()
        .filter(|profile| profile["upgradeAllowed"] == json!(true))
        .filter_map(|profile| {
            let score = profile["cutoffFormatScore"].as_i64().unwrap_or_default();
            Some((profile["id"].as_i64()?, score))
        })
        .collect();
    let path = if kind == MOVIE { "/movie" } else { "/series" };
    Ok(list(api.get(path)?)
        .into_iter()
        .filter(monitored)
        .filter(|value| kind == SHOW || value["hasFile"] == json!(true))
        .filter_map(|value| {
            Some(Item {
                api,
                kind,
                id: value["id"].as_i64()?,
                score: *scores.get(&value["qualityProfileId"].as_i64()?)?,
                value,
            })
        })
        .collect())
}

impl Item<'_> {
    fn is_anime(&self) -> bool {
        self.value["seriesType"] == json!("anime")
    }

    fn parts_below(&self) -> Result<BTreeSet<i64>, String> {
        let id = self.id;
        let path = if self.kind == MOVIE {
            format!("/moviefile?movieId={id}")
        } else {
            format!("/episodefile?seriesId={id}")
        };
        let files: BTreeSet<i64> = list(self.api.get(&path)?)
            .iter()
            .filter(|file| below(file, self.score))
            .filter_map(|file| file["id"].as_i64())
            .collect();
        if files.is_empty() {
            return Ok(files);
        }
        if self.kind == MOVIE {
            return Ok(BTreeSet::from([0]));
        }
        Ok(list(self.api.get(&format!("/episode?seriesId={id}"))?)
            .iter()
            .filter(|episode| monitored(episode))
            .filter(|episode| {
                episode["episodeFileId"]
                    .as_i64()
                    .is_some_and(|file| files.contains(&file))
            })
            .filter_map(|episode| episode["seasonNumber"].as_i64())
            .collect())
    }

    fn command(&self, part: i64) -> Value {
        if self.kind == MOVIE {
            json!({"name": "MoviesSearch", "movieIds": [self.id]})
        } else {
            json!({"name": "SeasonSearch", "seriesId": self.id, "seasonNumber": part})
        }
    }

    fn mixed(&self, season: i64) -> Result<bool, String> {
        if self.kind == MOVIE || self.is_anime() {
            return Ok(false);
        }
        let files = list(
            self.api
                .get(&format!("/episodefile?seriesId={}", self.id))?,
        );
        Ok(files
            .iter()
            .any(|file| file["seasonNumber"] == json!(season) && !below(file, self.score)))
    }

    fn pack(&self, season: i64) -> Result<Option<Value>, String> {
        if !self.mixed(season)? {
            return Ok(None);
        }
        let of = format!("seriesId={}&seasonNumber={season}", self.id);
        let grabs = list(
            self.api
                .get(&format!("/history/series?{of}&eventType=grabbed"))?,
        );
        if grabs
            .iter()
            .any(|grab| grab["data"]["releaseType"] == json!("SeasonPack"))
        {
            return Ok(None);
        }
        let releases = list(self.api.get(&format!("/release?{of}"))?);
        if releases
            .iter()
            .any(|release| release["rejected"] == json!(false))
        {
            return Ok(None);
        }
        Ok(releases
            .iter()
            .filter(|release| refused_for_a_good_episode(release))
            .min_by_key(|release| release["releaseWeight"].as_i64().unwrap_or(i64::MAX))
            .map(|release| json!({"guid": release["guid"], "indexerId": release["indexerId"]})))
    }

    fn grab_pack(&self, season: i64) -> Result<bool, String> {
        match self.pack(season)? {
            Some(pack) => self.api.send("POST", "/release", &pack).map(|()| true),
            None => Ok(false),
        }
    }

    fn name(&self, part: i64) -> String {
        let title = self.value["title"].as_str().unwrap_or_default();
        if self.kind == MOVIE {
            format!("{title} ({})", self.value["year"])
        } else {
            format!("{title} S{part:02}")
        }
    }
}

fn next<'a, 'b>(items: &'a [Item<'b>], last: Spot) -> Result<Option<(&'a Item<'b>, i64)>, String> {
    let ahead = items
        .iter()
        .filter(|item| (item.kind, item.id) >= (last.0, last.1));
    for item in ahead {
        let parts = item.parts_below()?;
        let found = parts
            .into_iter()
            .find(|part| (item.kind, item.id, *part) > last);
        if let Some(part) = found {
            return Ok(Some((item, part)));
        }
    }
    let behind = items
        .iter()
        .filter(|item| (item.kind, item.id) <= (last.0, last.1));
    for item in behind {
        if let Some(part) = item.parts_below()?.into_iter().next() {
            return Ok(Some((item, part)));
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
    let queue = sonarr.get("/queue?pageSize=1000")?;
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

pub fn search(
    radarr: Option<&dyn Api>,
    sonarr: Option<&dyn Api>,
    book: &mut Book,
) -> Result<Option<String>, String> {
    let mut found = vec![];
    for (api, kind) in [(radarr, MOVIE), (sonarr, SHOW)] {
        if let Some(api) = api {
            found.extend(items(api, kind)?);
        }
    }
    found.sort_by_key(|item| (item.kind, item.id));
    let (anime, other): (Vec<Item>, Vec<Item>) = found.into_iter().partition(Item::is_anime);
    let mut picked = None;
    if book.turn.is_multiple_of(ANIME_TURN) {
        picked = next(&anime, book.anime)?;
    }
    if picked.is_none() {
        picked = next(&other, book.other)?;
    }
    let name = match picked {
        Some((item, part)) => {
            let grabbed = item.grab_pack(part).unwrap_or_else(|error| {
                eprintln!("Cannot grab a pack of {}: {error}", item.name(part));
                false
            });
            if !grabbed {
                item.api.send("POST", "/command", &item.command(part))?;
            }
            let spot = (item.kind, item.id, part);
            if item.is_anime() {
                book.anime = spot;
            } else {
                book.other = spot;
            }
            Some(item.name(part))
        }
        None => None,
    };
    book.turn += 1;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;

    fn profiles() -> Value {
        json!([
            {"id": 1, "upgradeAllowed": false, "cutoffFormatScore": 100000},
            {"id": 2, "upgradeAllowed": true, "cutoffFormatScore": 10000},
        ])
    }

    fn episode(id: i64, season: i64, file: i64) -> Value {
        json!({"id": id, "seasonNumber": season, "episodeFileId": file, "monitored": true})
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
            ("/qualityprofile".to_string(), profiles()),
            ("/series".to_string(), json!(list)),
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
                    episode(4, 3, 3),
                    episode(3, 2, 2),
                    episode(2, 1, 1),
                    episode(1, 1, 1)
                ]),
            );
        }
        pages
    }

    fn radarr() -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("/qualityprofile".to_string(), profiles()),
            (
                "/movie".to_string(),
                json!([
                    {"id": 7, "title": "Suzume", "year": 2022, "qualityProfileId": 2,
                     "monitored": true, "hasFile": true},
                    {"id": 8, "title": "Dune", "year": 2021, "qualityProfileId": 2,
                     "monitored": true, "hasFile": false},
                    {"id": 9, "title": "Heat", "year": 1995, "qualityProfileId": 2,
                     "monitored": false, "hasFile": true},
                ]),
            ),
            (
                "/moviefile?movieId=7".to_string(),
                json!([{"id": 70, "qualityCutoffNotMet": false, "customFormatScore": 1100}]),
            ),
        ])
    }

    fn turns(pages: &BTreeMap<String, Value>, book: &mut Book, count: usize) -> Vec<String> {
        let fake = Fake::new(pages.clone());
        (0..count)
            .filter_map(|_| search(None, Some(&fake), book).unwrap())
            .collect()
    }

    #[test]
    fn each_turn_searches_the_next_season_below_the_cutoff_then_starts_over() {
        let fake = Fake::new(sonarr(&[(5, "standard"), (1, "standard")]));
        let mut book = Book::default();
        let mut found = vec![];
        for _ in 0..5 {
            found.extend(search(None, Some(&fake), &mut book).unwrap());
        }
        assert_eq!(
            vec![
                "Show 1 S01",
                "Show 1 S02",
                "Show 5 S01",
                "Show 5 S02",
                "Show 1 S01"
            ],
            found
        );
        assert_eq!(vec!["POST /command"; 5], fake.paths());
        assert_eq!(
            json!({"name": "SeasonSearch", "seriesId": 1, "seasonNumber": 1}),
            fake.body(0)
        );
    }

    #[test]
    fn one_turn_in_three_goes_to_an_anime() {
        let pages = sonarr(&[(1, "anime"), (2, "standard")]);
        assert_eq!(
            vec![
                "Show 1 S01",
                "Show 2 S01",
                "Show 2 S02",
                "Show 1 S02",
                "Show 2 S01",
                "Show 2 S02"
            ],
            turns(&pages, &mut Book::default(), 6)
        );
    }

    #[test]
    fn an_anime_never_takes_the_turn_of_another_show() {
        let pages = sonarr(&[(1, "anime")]);
        assert_eq!(
            vec!["Show 1 S01", "Show 1 S02"],
            turns(&pages, &mut Book::default(), 6)
        );
    }

    #[test]
    fn the_turn_of_an_anime_goes_to_a_show_when_none_is_left() {
        let pages = sonarr(&[(2, "standard")]);
        assert_eq!(1, turns(&pages, &mut Book::default(), 1).len());
    }

    #[test]
    fn a_movie_below_the_cutoff_takes_its_turn_among_the_shows() {
        let movies = Fake::new(radarr());
        let shows = Fake::new(sonarr(&[(1, "standard")]));
        let mut book = Book::default();
        let mut next = || search(Some(&movies), Some(&shows), &mut book).unwrap();
        assert_eq!(Some("Suzume (2022)".into()), next());
        assert_eq!(Some("Show 1 S01".into()), next());
        assert_eq!(Some("Show 1 S02".into()), next());
        assert_eq!(Some("Suzume (2022)".into()), next());
        assert_eq!(
            json!({"name": "MoviesSearch", "movieIds": [7]}),
            movies.body(0)
        );
    }

    #[test]
    fn what_is_not_monitored_or_allows_no_upgrade_is_left_alone() {
        let mut pages = sonarr(&[(1, "standard"), (2, "standard"), (3, "standard")]);
        pages.get_mut("/series").unwrap()[0]["monitored"] = json!(false);
        pages.get_mut("/series").unwrap()[1]["qualityProfileId"] = json!(1);
        for index in 0..4 {
            pages.get_mut("/episode?seriesId=3").unwrap()[index]["monitored"] = json!(false);
        }
        assert!(turns(&pages, &mut Book::default(), 3).is_empty());
    }

    #[test]
    fn a_search_that_fails_is_tried_again() {
        let mut pages = sonarr(&[(1, "standard")]);
        pages.remove("/episode?seriesId=1");
        let mut book = Book::default();
        assert!(search(None, Some(&Fake::new(pages)), &mut book).is_err());
        assert_eq!(Book::default(), book);
    }

    #[test]
    fn the_position_survives_a_restart_and_the_old_book_keeps_its_named_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("upgrades.json");
        assert_eq!(Book::default(), load(&path));
        std::fs::write(
            &path,
            r#"{"Sonarr": {"todo": {"episode 1": "x"}}, "judged-full": {"EpisodeFiles": 12}, "updated": "2026"}"#,
        )
        .unwrap();
        let mut book = load(&path);
        assert_eq!(12, book.named["EpisodeFiles"]);
        let pages = sonarr(&[(1, "standard")]);
        assert_eq!(vec!["Show 1 S01"], turns(&pages, &mut book, 1));
        save(&path, &book).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("todo"));
        assert_eq!(vec!["Show 1 S02"], turns(&pages, &mut load(&path), 1));
    }

    const MEETS: &str = "Existing file meets cutoff: 1080p (WEBDL-1080p, Bluray-1080p)";

    fn release(weight: i64, resolution: i64, full: bool, rejections: &[&str]) -> Value {
        json!({"guid": format!("guid {weight}"), "indexerId": 3, "releaseWeight": weight,
               "quality": {"quality": {"resolution": resolution}}, "fullSeason": full,
               "rejected": !rejections.is_empty(), "rejections": rejections})
    }

    fn mixed(kind: &str, releases: Value, history: Value) -> BTreeMap<String, Value> {
        let mut pages = sonarr(&[(1, kind)]);
        pages.insert(
            "/episodefile?seriesId=1".into(),
            json!([
                {"id": 1, "seasonNumber": 1, "qualityCutoffNotMet": true, "customFormatScore": -9900},
                {"id": 2, "seasonNumber": 1, "qualityCutoffNotMet": false, "customFormatScore": 101000},
            ]),
        );
        pages.insert(
            "/episode?seriesId=1".into(),
            json!([episode(1, 1, 1), episode(2, 1, 2)]),
        );
        pages.insert("/release?seriesId=1&seasonNumber=1".into(), releases);
        pages.insert(
            "/history/series?seriesId=1&seasonNumber=1&eventType=grabbed".into(),
            history,
        );
        pages
    }

    fn sent(pages: BTreeMap<String, Value>) -> (Vec<String>, Value) {
        let fake = Fake::new(pages);
        let name = search(None, Some(&fake), &mut Book::default()).unwrap();
        assert_eq!(Some("Show 1 S01".into()), name);
        (fake.paths(), fake.body(0))
    }

    #[test]
    fn a_pack_refused_for_one_good_episode_is_grabbed() {
        let releases = json!([
            release(5, 1080, true, &[MEETS]),
            release(4, 1080, true, &[MEETS]),
            release(3, 720, true, &[MEETS]),
            release(2, 1080, false, &[MEETS]),
            release(
                1,
                1080,
                true,
                &["30.6 GB is larger than maximum allowed", MEETS]
            ),
        ]);
        assert_eq!(
            (
                vec!["POST /release".to_string()],
                json!({"guid": "guid 4", "indexerId": 3})
            ),
            sent(mixed("standard", releases, json!([])))
        );
    }

    #[test]
    fn a_mixed_season_is_searched_as_usual_without_a_pack_to_take() {
        let pack = || release(4, 1080, true, &[MEETS]);
        let grabbed = json!([{"data": {"releaseType": "SeasonPack"}}]);
        let single = json!([{"data": {"releaseType": "SingleEpisode"}}]);
        for pages in [
            mixed("standard", json!([]), json!([])),
            mixed("standard", json!([pack()]), grabbed),
            mixed(
                "standard",
                json!([pack(), release(9, 1080, false, &[])]),
                single,
            ),
            mixed("anime", json!([pack()]), json!([])),
        ] {
            assert_eq!(vec!["POST /command"], sent(pages).0);
        }
    }

    #[test]
    fn a_mixed_season_whose_releases_cannot_be_read_is_searched_as_usual() {
        let mut pages = mixed("standard", json!([]), json!([]));
        pages.remove("/release?seriesId=1&seasonNumber=1");
        assert_eq!(vec!["POST /command"], sent(pages).0);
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
            "/queue?pageSize=1000".to_string(),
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
            "/queue?pageSize=1000".to_string(),
            json!({"records": []}),
        )]));
        assert_eq!(Ok(0), clear(&fake));
        assert!(fake.paths().is_empty());
    }
}
