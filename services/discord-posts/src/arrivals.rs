use crate::publish::Discord;
use jiff::ZonedDateTime;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

const PRIVATE: &str = "/data/media/private";
const ZONE: &str = "Europe/Paris";
const GRACE: i64 = 3600;
const COLOR: u32 = 0x00A4DC;
const DESCRIPTION_LIMIT: usize = 4000;
const TITLE_LIMIT: usize = 256;
const PROVIDERS: [&str; 3] = ["Tmdb", "Imdb", "Tvdb"];
const UNTITLED: &str = "Sans titre";
const QUERY: &str = "/Items?IncludeItemTypes=Movie,Episode&Recursive=true&IsMissing=false&Fields=Path,ProviderIds&EnableImages=false&EnableUserData=false&SortBy=SortName,Id";
const PAGE: usize = 500;

static NO_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(episode|épisode)?\s*\d*$").expect("valid regex"));

#[derive(Clone, Debug, PartialEq)]
struct Episode {
    season: i64,
    number: i64,
    last: i64,
    title: Option<String>,
}

impl Episode {
    fn json(&self) -> Value {
        json!({"season": self.season, "number": self.number, "last": self.last, "title": self.title})
    }

    fn read(value: &Value) -> Option<Episode> {
        Some(Episode {
            season: value["season"].as_i64()?,
            number: value["number"].as_i64()?,
            last: value["last"].as_i64()?,
            title: value["title"].as_str().map(str::to_string),
        })
    }
}

#[derive(Debug)]
enum Kind {
    Movie,
    Episode {
        series: String,
        show: String,
        episode: Episode,
    },
    Unplaced,
}

#[derive(Debug)]
struct Item {
    id: String,
    name: String,
    kind: Kind,
    keys: Vec<String>,
    matched: bool,
}

fn private(path: &str) -> bool {
    path == PRIVATE || path.starts_with(&format!("{PRIVATE}/"))
}

fn folder(path: &str) -> Option<String> {
    let (folder, _) = path.rsplit_once('/')?;
    (folder.split('/').filter(|part| !part.is_empty()).count() >= 4).then(|| folder.to_string())
}

fn item(value: &Value) -> Option<Item> {
    let id = value["Id"].as_str()?.to_string();
    let path = value["Path"].as_str().unwrap_or_default();
    if private(path) {
        return None;
    }
    let name = value["Name"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_string();
    match value["Type"].as_str()? {
        "Movie" => {
            let mut keys: Vec<String> = PROVIDERS
                .iter()
                .filter_map(|provider| {
                    value["ProviderIds"][provider]
                        .as_str()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(|id| format!("movie:{}:{id}", provider.to_lowercase()))
                })
                .collect();
            let matched = !keys.is_empty();
            keys.extend(folder(path).map(|folder| format!("movie:folder:{folder}")));
            let year = value["ProductionYear"].as_i64();
            Some(Item {
                id,
                name: match year {
                    Some(year) => format!("{name} ({year})"),
                    None => name,
                },
                kind: Kind::Movie,
                keys,
                matched,
            })
        }
        "Episode" => {
            let series = value["SeriesId"].as_str().map(str::to_string);
            let season = value["ParentIndexNumber"].as_i64();
            let number = value["IndexNumber"].as_i64();
            let (Some(series), Some(season), Some(number)) = (series, season, number) else {
                return Some(Item {
                    id,
                    name,
                    kind: Kind::Unplaced,
                    keys: vec![],
                    matched: false,
                });
            };
            let last = value["IndexNumberEnd"]
                .as_i64()
                .filter(|last| *last > number)
                .unwrap_or(number);
            let keys = (number..=last)
                .map(|index| format!("episode:{series}:{season}:{index}"))
                .collect();
            let show = value["SeriesName"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            Some(Item {
                id,
                matched: !show.is_empty(),
                kind: Kind::Episode {
                    show: Some(show)
                        .filter(|show| !show.is_empty())
                        .unwrap_or(UNTITLED.into()),
                    series,
                    episode: Episode {
                        season,
                        number,
                        last,
                        title: Some(name.clone()).filter(|name| !NO_TITLE.is_match(name)),
                    },
                },
                name,
                keys,
            })
        }
        _ => None,
    }
}

fn code(season: i64, number: i64) -> String {
    format!("S{season:02}E{number:02}")
}

fn lines(episodes: &[Episode]) -> Vec<String> {
    let mut groups: Vec<Vec<&Episode>> = Vec::new();
    for episode in episodes {
        match groups.last_mut() {
            Some(group)
                if group.last().is_some_and(|previous| {
                    previous.season == episode.season && episode.number == previous.last + 1
                }) =>
            {
                group.push(episode)
            }
            _ => groups.push(vec![episode]),
        }
    }
    groups
        .iter()
        .map(|group| {
            let first = group[0];
            let end = group[group.len() - 1].last;
            let range = if first.number == end {
                code(first.season, first.number)
            } else {
                format!(
                    "{} à {}",
                    code(first.season, first.number),
                    code(first.season, end)
                )
            };
            match (group.len(), &first.title) {
                (1, Some(title)) => format!("{range} · {title}"),
                _ => range,
            }
        })
        .collect()
}

fn fit(lines: &[String]) -> String {
    let mut text = String::new();
    let mut length = 0;
    for (index, line) in lines.iter().enumerate() {
        length += line.chars().count() + 1;
        if length > DESCRIPTION_LIMIT {
            text.push_str(&format!("… et {} autres", lines.len() - index));
            return text;
        }
        text.push_str(line);
        text.push('\n');
    }
    text.trim_end().to_string()
}

fn short(title: &str) -> String {
    if title.chars().count() <= TITLE_LIMIT {
        return title.to_string();
    }
    let kept: String = title.chars().take(TITLE_LIMIT - 1).collect();
    format!("{kept}…")
}

pub struct Arrivals<'a> {
    pub jellyfin: String,
    pub key: Option<String>,
    pub hook: Option<String>,
    pub state: PathBuf,
    pub http: &'a dyn Discord,
}

struct State {
    fresh: bool,
    seen: HashSet<String>,
    pending: Map<String, Value>,
    shows: Map<String, Value>,
}

impl State {
    fn knows(&self, item: &Item) -> bool {
        self.seen.contains(&item.id) || item.keys.iter().any(|key| self.seen.contains(key))
    }

    fn record(&mut self, item: &Item) {
        self.seen.insert(item.id.clone());
        self.seen.extend(item.keys.iter().cloned());
        self.pending.remove(&item.id);
    }
}

impl Arrivals<'_> {
    fn load(&self) -> State {
        let saved = fs::read(&self.state)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .unwrap_or_default();
        let object = |name: &str| saved[name].as_object().cloned().unwrap_or_default();
        State {
            fresh: !saved["seen"].is_array(),
            seen: saved["seen"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            pending: object("pending"),
            shows: object("shows"),
        }
    }

    fn save(&self, state: &State) -> Result<(), String> {
        if let Some(parent) = self.state.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut seen: Vec<&String> = state.seen.iter().collect();
        seen.sort();
        let text = serde_json::to_string_pretty(&json!({
            "seen": seen,
            "pending": state.pending,
            "shows": state.shows,
        }))
        .map_err(|error| error.to_string())?;
        common::files::replace(&self.state, text + "\n").map_err(|error| error.to_string())
    }

    fn fetch(&self, key: &str) -> Result<Vec<Item>, String> {
        let mut items = Vec::new();
        let mut start = 0;
        loop {
            let url = format!("{}{QUERY}&StartIndex={start}&Limit={PAGE}", self.jellyfin);
            let (status, reply) = self
                .http
                .get(&url, &format!("MediaBrowser Token=\"{key}\""))?;
            if !(200..300).contains(&status) {
                return Err(format!("Jellyfin answered {status} to the list of items"));
            }
            let list = reply["Items"]
                .as_array()
                .ok_or("Jellyfin answered no list of items")?;
            items.extend(list.iter().filter_map(item));
            if list.len() < PAGE {
                return Ok(items);
            }
            start += PAGE;
        }
    }

    fn link(&self, id: &str) -> String {
        format!("{}/web/#/details?id={id}", self.jellyfin)
    }

    fn body(&self, id: &str, title: &str, description: &str) -> Value {
        json!({
            "content": "",
            "embeds": [{
                "title": short(title),
                "url": self.link(id),
                "description": description,
                "color": COLOR,
                "thumbnail": {"url": format!("{}/Items/{id}/Images/Primary?maxHeight=600", self.jellyfin)},
            }],
            "allowed_mentions": {"parse": []},
        })
    }

    fn post(&self, hook: &str, body: &Value) -> Result<String, String> {
        let (status, reply) = self
            .http
            .send("POST", &format!("{hook}?wait=true"), Some(body))?;
        match (status, reply["id"].as_str()) {
            (200..300, Some(id)) => Ok(id.to_string()),
            _ => Err(format!("Discord answered {status} to the post: {reply}")),
        }
    }

    fn show(
        &self,
        hook: &str,
        series: &str,
        show: &str,
        fresh: &[Episode],
        today: &str,
        state: &mut State,
    ) -> Result<&'static str, String> {
        let before = state
            .shows
            .get(series)
            .filter(|saved| saved["day"] == today)
            .cloned();
        let mut episodes: Vec<Episode> = before
            .as_ref()
            .and_then(|saved| saved["episodes"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(Episode::read)
            .chain(fresh.iter().cloned())
            .collect();
        episodes.sort_by_key(|episode| (episode.season, episode.number));
        episodes.dedup_by_key(|episode| (episode.season, episode.number));
        let body = self.body(series, show, &fit(&lines(&episodes)));
        let message = before
            .as_ref()
            .and_then(|saved| saved["message"].as_str().map(str::to_string));
        let (id, outcome) = match message {
            Some(id) => {
                let (status, reply) =
                    self.http
                        .send("PATCH", &format!("{hook}/messages/{id}"), Some(&body))?;
                match status {
                    200..300 => (id, "Edited the Arrival of"),
                    404 => (self.post(hook, &body)?, "Posted again the Arrival of"),
                    _ => return Err(format!("Discord answered {status} to the edit: {reply}")),
                }
            }
            None => (self.post(hook, &body)?, "Posted the Arrival of"),
        };
        let saved: Vec<Value> = episodes.iter().map(Episode::json).collect();
        state.shows.insert(
            series.to_string(),
            json!({"day": today, "message": id, "episodes": saved}),
        );
        Ok(outcome)
    }

    pub fn run(&self, now: &ZonedDateTime) -> Result<Vec<String>, String> {
        let key = self
            .key
            .as_deref()
            .ok_or("JELLYFIN_API_KEY or DOMAIN is not set in .env")?;
        let items = self.fetch(key)?;
        let mut state = self.load();
        if state.fresh {
            items.iter().for_each(|item| state.record(item));
            self.save(&state)?;
            return Ok(vec![format!(
                "Recorded the {} items of the Library without announcing them",
                items.len()
            )]);
        }
        let second = now.timestamp().as_second();
        let today = now
            .in_tz(ZONE)
            .map_err(|error| error.to_string())?
            .date()
            .to_string();
        let mut movies: Vec<&Item> = Vec::new();
        let mut shows: BTreeMap<(String, String), Vec<&Item>> = BTreeMap::new();
        for item in &items {
            if state.knows(item) {
                state.record(item);
                continue;
            }
            if !item.matched {
                let first = state
                    .pending
                    .entry(item.id.clone())
                    .or_insert(json!(second))
                    .as_i64()
                    .unwrap_or(second);
                if second - first < GRACE {
                    continue;
                }
            }
            match &item.kind {
                Kind::Movie => movies.push(item),
                Kind::Episode { series, show, .. } => shows
                    .entry((show.clone(), series.clone()))
                    .or_default()
                    .push(item),
                Kind::Unplaced => state.record(item),
            }
        }
        let present: HashSet<&str> = items.iter().map(|item| item.id.as_str()).collect();
        state.pending.retain(|id, _| present.contains(id.as_str()));
        state
            .shows
            .retain(|_, saved| saved["day"] == today.as_str());
        movies.sort_by(|left, right| left.name.cmp(&right.name));
        let mut log = Vec::new();
        let result = (|| {
            for movie in movies {
                if let Some(hook) = &self.hook {
                    self.post(hook, &self.body(&movie.id, &movie.name, "🎬 Film"))?;
                    log.push(format!("Posted the Arrival of {}", movie.name));
                }
                state.record(movie);
            }
            for ((show, series), found) in &shows {
                if let Some(hook) = &self.hook {
                    let fresh: Vec<Episode> = found
                        .iter()
                        .filter_map(|item| match &item.kind {
                            Kind::Episode { episode, .. } => Some(episode.clone()),
                            Kind::Movie | Kind::Unplaced => None,
                        })
                        .collect();
                    let outcome = self.show(hook, series, show, &fresh, &today, &mut state)?;
                    log.push(format!("{outcome} {show}"));
                }
                found.iter().for_each(|item| state.record(item));
            }
            Ok::<(), String>(())
        })();
        self.save(&state)?;
        result.map(|()| log)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tempfile::TempDir;

    const JELLYFIN: &str = "https://jellyfin.example.com:443";
    const HOOK: &str = "https://discord/1/a";

    #[derive(Default)]
    struct Fake {
        items: Mutex<Vec<Value>>,
        calls: Mutex<Vec<(String, String, Option<Value>)>>,
        authorization: Mutex<String>,
        gone: Mutex<bool>,
    }

    impl Discord for Fake {
        fn send(
            &self,
            method: &str,
            url: &str,
            body: Option<&Value>,
        ) -> Result<(u16, Value), String> {
            let mut calls = self.calls.lock().unwrap();
            calls.push((method.into(), url.into(), body.cloned()));
            if method == "PATCH" && *self.gone.lock().unwrap() {
                return Ok((404, json!({})));
            }
            Ok((200, json!({"id": format!("m{}", calls.len())})))
        }

        fn get(&self, url: &str, authorization: &str) -> Result<(u16, Value), String> {
            let (query, page) = url.split_once("&StartIndex=").unwrap();
            assert_eq!(format!("{JELLYFIN}{QUERY}"), query);
            let (start, limit) = page.split_once("&Limit=").unwrap();
            let (start, limit): (usize, usize) = (start.parse().unwrap(), limit.parse().unwrap());
            *self.authorization.lock().unwrap() = authorization.into();
            let items = self.items.lock().unwrap();
            let end = items.len().min(start + limit);
            Ok((200, json!({"Items": items[start.min(end)..end].to_vec()})))
        }
    }

    struct Setup {
        folder: TempDir,
        fake: Fake,
        hook: Option<String>,
    }

    fn movie(id: &str, name: &str, tmdb: Option<&str>) -> Value {
        let ids = tmdb.map(|tmdb| json!({"Tmdb": tmdb})).unwrap_or(json!({}));
        json!({"Id": id, "Name": name, "Type": "Movie", "ProductionYear": 2024,
            "ProviderIds": ids, "Path": format!("/data/media/movies/{name}/{id}.mkv")})
    }

    fn episode(id: &str, series: &str, season: i64, number: i64, name: &str) -> Value {
        json!({"Id": id, "Name": name, "Type": "Episode", "SeriesId": series,
            "SeriesName": format!("Show {series}"), "ParentIndexNumber": season,
            "IndexNumber": number, "ProviderIds": {},
            "Path": format!("/data/media/tv/{series}/{id}.mkv")})
    }

    fn at(time: &str) -> ZonedDateTime {
        time.parse().unwrap()
    }

    impl Setup {
        fn new() -> Setup {
            Setup {
                folder: TempDir::new().unwrap(),
                fake: Fake::default(),
                hook: Some(HOOK.into()),
            }
        }

        fn arrivals(&self) -> Arrivals<'_> {
            Arrivals {
                jellyfin: JELLYFIN.into(),
                key: Some("k".into()),
                hook: self.hook.clone(),
                state: self.folder.path().join("arrivals.json"),
                http: &self.fake,
            }
        }

        fn add(&self, item: Value) {
            self.fake.items.lock().unwrap().push(item);
        }

        fn run_at(&self, time: &str) -> Vec<(String, String, Value)> {
            self.fake.calls.lock().unwrap().clear();
            self.arrivals().run(&at(time)).unwrap();
            self.fake
                .calls
                .lock()
                .unwrap()
                .iter()
                .map(|(method, url, body)| {
                    (
                        method.clone(),
                        url.clone(),
                        body.clone().unwrap_or_default()["embeds"][0].clone(),
                    )
                })
                .collect()
        }

        fn run(&self) -> Vec<(String, String, Value)> {
            self.run_at("2026-12-02T20:00[Europe/Paris]")
        }

        fn started(&self) -> &Setup {
            self.add(movie("old", "Old", Some("1")));
            self.add(episode("e0", "s1", 1, 1, "Pilot"));
            assert!(self.run().is_empty());
            self
        }
    }

    #[test]
    fn the_first_run_records_the_library_and_posts_nothing() {
        let setup = Setup::new();
        setup.started();
        assert_eq!(
            "MediaBrowser Token=\"k\"",
            *setup.fake.authorization.lock().unwrap()
        );
        assert!(setup.run().is_empty());
    }

    #[test]
    fn a_new_movie_is_posted_once_with_its_poster_and_link() {
        let setup = Setup::new();
        setup.started();
        setup.add(movie("m1", "Dune", Some("438631")));
        let calls = setup.run();
        assert_eq!(1, calls.len());
        assert_eq!(
            ("POST", format!("{HOOK}?wait=true")),
            (calls[0].0.as_str(), calls[0].1.clone())
        );
        assert_eq!(
            json!({
                "title": "Dune (2024)",
                "url": format!("{JELLYFIN}/web/#/details?id=m1"),
                "description": "🎬 Film",
                "color": COLOR,
                "thumbnail": {"url": format!("{JELLYFIN}/Items/m1/Images/Primary?maxHeight=600")},
            }),
            calls[0].2
        );
        assert!(setup.run().is_empty());
    }

    #[test]
    fn an_upgrade_or_a_reencode_is_never_announced_again() {
        let setup = Setup::new();
        setup.started();
        setup.fake.items.lock().unwrap().clear();
        setup.add(movie("old-upgraded", "Old", Some("1")));
        setup.add(episode("e0-upgraded", "s1", 1, 1, "Pilot"));
        assert!(setup.run().is_empty());
    }

    #[test]
    fn the_private_library_has_no_arrival() {
        let setup = Setup::new();
        setup.started();
        let mut secret = movie("p1", "Secret", Some("9"));
        secret["Path"] = json!("/data/media/private/amaroke/videos/Secret/p1.mkv");
        setup.add(secret);
        assert!(setup.run().is_empty());
    }

    #[test]
    fn a_movie_waits_for_its_metadata_then_an_hour_at_most() {
        let setup = Setup::new();
        setup.started();
        setup.add(movie("m2", "m2.file", None));
        assert!(setup.run_at("2026-12-02T20:00[Europe/Paris]").is_empty());
        assert!(setup.run_at("2026-12-02T20:30[Europe/Paris]").is_empty());
        setup.fake.items.lock().unwrap()[2] = movie("m2", "Matched", Some("5"));
        let calls = setup.run_at("2026-12-02T20:40[Europe/Paris]");
        assert_eq!("Matched (2024)", calls[0].2["title"]);
        setup.add(movie("m3", "Never", None));
        assert!(setup.run_at("2026-12-02T20:50[Europe/Paris]").is_empty());
        let calls = setup.run_at("2026-12-02T21:50[Europe/Paris]");
        assert_eq!("Never (2024)", calls[0].2["title"]);
    }

    #[test]
    fn episodes_of_a_show_share_one_message_per_day() {
        let setup = Setup::new();
        setup.started();
        for number in 1..=3 {
            setup.add(episode(
                &format!("a{number}"),
                "s2",
                2,
                number,
                &format!("Ep {number}"),
            ));
        }
        let calls = setup.run_at("2026-12-02T09:00[Europe/Paris]");
        assert_eq!(1, calls.len());
        assert_eq!("Show s2", calls[0].2["title"]);
        assert_eq!("S02E01 à S02E03", calls[0].2["description"]);
        assert_eq!(format!("{JELLYFIN}/web/#/details?id=s2"), calls[0].2["url"]);
        setup.add(episode("a5", "s2", 2, 5, "Le retour"));
        let calls = setup.run_at("2026-12-02T23:00[Europe/Paris]");
        assert_eq!(
            ("PATCH", format!("{HOOK}/messages/m1")),
            (calls[0].0.as_str(), calls[0].1.clone())
        );
        assert_eq!(
            "S02E01 à S02E03\nS02E05 · Le retour",
            calls[0].2["description"]
        );
        setup.add(episode("a6", "s2", 2, 6, "Suite"));
        let calls = setup.run_at("2026-12-03T00:10[Europe/Paris]");
        assert_eq!("POST", calls[0].0);
        assert_eq!("S02E06 · Suite", calls[0].2["description"]);
    }

    #[test]
    fn a_deleted_message_of_the_day_is_posted_again() {
        let setup = Setup::new();
        setup.started();
        setup.add(episode("b1", "s3", 0, 1, "Special"));
        setup.run();
        *setup.fake.gone.lock().unwrap() = true;
        setup.add(episode("b2", "s3", 1, 1, "Episode 1"));
        let calls = setup.run();
        assert_eq!(
            vec!["PATCH", "POST"],
            calls.iter().map(|call| call.0.as_str()).collect::<Vec<_>>()
        );
        assert_eq!("S00E01 · Special\nS01E01", calls[1].2["description"]);
    }

    #[test]
    fn without_the_webhook_it_records_and_posts_nothing() {
        let mut setup = Setup::new();
        setup.hook = None;
        setup.started();
        setup.add(movie("m4", "Quiet", Some("4")));
        assert!(setup.run().is_empty());
        setup.hook = Some(HOOK.into());
        assert!(setup.run().is_empty());
    }

    #[test]
    fn a_failed_post_is_tried_again() {
        struct Down;
        impl Discord for Down {
            fn send(&self, _: &str, _: &str, _: Option<&Value>) -> Result<(u16, Value), String> {
                Ok((500, json!({})))
            }
            fn get(&self, _: &str, _: &str) -> Result<(u16, Value), String> {
                Ok((
                    200,
                    json!({"Items": [movie("old", "Old", Some("1")), movie("m5", "Late", Some("5"))]}),
                ))
            }
        }
        let setup = Setup::new();
        setup.started();
        let down = Down;
        let arrivals = Arrivals {
            http: &down,
            ..setup.arrivals()
        };
        assert!(arrivals.run(&at("2026-12-02T20:00[Europe/Paris]")).is_err());
        setup.add(movie("m5", "Late", Some("5")));
        assert_eq!(1, setup.run().len());
    }

    #[test]
    fn a_multi_episode_file_shows_its_range_and_titles_skip_placeholders() {
        let mut double = episode("d1", "s4", 1, 1, "Episode 1");
        double["IndexNumberEnd"] = json!(2);
        assert_eq!(
            vec!["S01E01 à S01E02".to_string(), "S01E04".to_string()],
            lines(&[
                match item(&double).unwrap().kind {
                    Kind::Episode { episode, .. } => episode,
                    _ => unreachable!(),
                },
                Episode {
                    season: 1,
                    number: 4,
                    last: 4,
                    title: None
                },
            ])
        );
    }

    #[test]
    fn a_movie_of_a_known_saga_is_still_an_arrival() {
        let setup = Setup::new();
        let mut first = movie("old", "Old", Some("1"));
        first["ProviderIds"]["TmdbCollection"] = json!("77");
        setup.add(first);
        setup.run();
        let mut second = movie("m6", "Sequel", Some("2"));
        second["ProviderIds"]["TmdbCollection"] = json!("77");
        setup.add(second);
        assert_eq!(1, setup.run().len());
    }

    #[test]
    fn an_unmatched_movie_replaced_in_its_folder_is_not_announced_again() {
        let setup = Setup::new();
        setup.started();
        setup.add(movie("m7", "Home", None));
        setup.run_at("2026-12-02T20:00[Europe/Paris]");
        assert_eq!(1, setup.run_at("2026-12-02T21:00[Europe/Paris]").len());
        setup.fake.items.lock().unwrap().pop();
        let mut again = movie("m7-new", "Home", None);
        again["Path"] = json!("/data/media/movies/Home/m7-reencoded.mkv");
        setup.add(again);
        assert!(setup.run_at("2026-12-02T23:00[Europe/Paris]").is_empty());
    }

    #[test]
    fn an_episode_waits_for_the_name_of_its_show() {
        let setup = Setup::new();
        setup.started();
        let mut early = episode("c1", "s5", 1, 1, "Pilote");
        early["SeriesName"] = json!("");
        setup.add(early);
        assert!(setup.run_at("2026-12-02T20:00[Europe/Paris]").is_empty());
        setup.fake.items.lock().unwrap()[2]["SeriesName"] = json!("Arcane");
        let calls = setup.run_at("2026-12-02T20:10[Europe/Paris]");
        assert_eq!("Arcane", calls[0].2["title"]);
        assert_eq!("S01E01 · Pilote", calls[0].2["description"]);
    }

    #[test]
    fn a_big_library_is_read_page_by_page() {
        let setup = Setup::new();
        for index in 0..(PAGE * 2) {
            setup.add(episode(&format!("x{index}"), "s9", 1, index as i64 + 1, ""));
        }
        assert!(setup.run().is_empty());
        setup.add(movie("m8", "Last", Some("8")));
        assert_eq!(1, setup.run().len());
    }

    #[test]
    fn a_long_list_stays_within_discord() {
        let many: Vec<Episode> = (1..2000)
            .map(|number| Episode {
                season: 1,
                number: number * 2,
                last: number * 2,
                title: Some("Un titre assez long".into()),
            })
            .collect();
        let text = fit(&lines(&many));
        assert!(text.chars().count() <= 4096);
        assert!(text.ends_with("autres"));
    }

    #[test]
    fn refuses_to_run_without_the_key() {
        let setup = Setup::new();
        let arrivals = Arrivals {
            key: None,
            ..setup.arrivals()
        };
        assert!(
            arrivals
                .run(&at("2026-12-02T20:00[Europe/Paris]"))
                .unwrap_err()
                .contains("JELLYFIN_API_KEY")
        );
    }
}
