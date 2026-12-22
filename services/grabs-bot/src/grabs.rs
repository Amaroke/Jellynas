use crate::message::{self, Info, LAUNCH, PAUSE, REFUSE, RESUME, Release, Report, Stage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

const GONE_AFTER: i64 = 3600;
const DAY: i64 = 86_400;
const REPORT_AT: i64 = 8 * 3600;
const KEPT: i64 = 30 * 86_400;
const STYLE: u32 = 1;
const NYAA: &str = "Nyaa";
const BLOCKED: [&str; 3] = ["importBlocked", "importFailed", "failedPending"];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "lowercase")]
pub enum App {
    Radarr,
    Sonarr,
    Qbittorrent,
}

#[derive(Default)]
pub struct Farm {
    pub ratios: Vec<(String, f64)>,
    pub forced: bool,
}

pub trait Sources {
    fn queue(&self, app: App) -> Result<Vec<Value>, String>;
    fn file(&self, app: App, record: &Value) -> Result<Option<Value>, String>;
    fn history(&self, app: App, hash: &str) -> Result<Vec<Value>, String>;
    fn remove(&self, app: App, id: i64) -> Result<(), String>;
    fn states(&self, hashes: &[String]) -> Result<BTreeMap<String, String>, String>;
    fn start(&self, hash: &str) -> Result<(), String>;
    fn stop(&self, hash: &str) -> Result<(), String>;
    fn rename(&self, hash: &str, name: &str) -> Result<(), String>;
    fn loose(&self) -> Result<Vec<Value>, String>;
    fn farm(&self) -> Farm;
    fn wanted(&self, app: App, list: &str) -> Result<u64, String>;
    fn since(&self, app: App, since: i64) -> Result<Vec<Value>, String>;
    fn cutoff(&self, app: App, profile: i64) -> Result<Option<i64>, String>;
}

pub trait Posts {
    fn post(&self, body: &Value) -> Result<String, String>;
    fn edit(&self, message: &str, body: &Value) -> Result<(), String>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Button {
    Launch,
    Refuse,
    Pause,
    Resume,
}

impl Button {
    pub fn id(self) -> &'static str {
        match self {
            Button::Launch => LAUNCH,
            Button::Refuse => REFUSE,
            Button::Pause => PAUSE,
            Button::Resume => RESUME,
        }
    }

    pub fn from_id(id: &str) -> Option<Button> {
        [
            Button::Launch,
            Button::Refuse,
            Button::Pause,
            Button::Resume,
        ]
        .into_iter()
        .find(|button| button.id() == id)
    }
}

#[derive(Serialize, Deserialize)]
struct Entry {
    message: String,
    app: App,
    ids: Vec<i64>,
    info: Info,
    stage: Stage,
    seen: i64,
    #[serde(default)]
    arrived: i64,
}

#[derive(Serialize, Deserialize, Default)]
struct State {
    grabs: BTreeMap<String, Entry>,
    #[serde(default = "already")]
    primed: bool,
    #[serde(default)]
    reported: i64,
    #[serde(default)]
    style: u32,
}

fn already() -> bool {
    true
}

pub struct Grabs<S, P> {
    sources: S,
    posts: P,
    path: PathBuf,
    state: State,
}

fn stopped(state: &str) -> bool {
    (state.starts_with("stopped") || state.starts_with("paused")) && !state.ends_with("UP")
}

fn hash_of(record: &Value) -> Option<String> {
    record["downloadId"]
        .as_str()
        .filter(|hash| !hash.is_empty())
        .map(str::to_lowercase)
}

fn ids(records: &[Value]) -> Vec<i64> {
    records
        .iter()
        .filter_map(|record| record["id"].as_i64())
        .collect()
}

fn has_file(record: &Value) -> bool {
    record["movie"]["movieFileId"].as_i64().unwrap_or(0) > 0
        || record["episode"]["hasFile"].as_bool().unwrap_or(false)
}

fn title(app: App, records: &[Value]) -> String {
    let first = &records[0];
    if app == App::Radarr {
        let movie = &first["movie"];
        return format!(
            "{} ({})",
            movie["title"].as_str().unwrap_or("?"),
            movie["year"]
        );
    }
    let series = first["series"]["title"].as_str().unwrap_or("?");
    let season = first["episode"]["seasonNumber"]
        .as_i64()
        .unwrap_or_default();
    if records.len() > 1 {
        return format!("{series} S{season:02} ({} épisodes)", records.len());
    }
    let number = first["episode"]["episodeNumber"]
        .as_i64()
        .unwrap_or_default();
    format!("{series} S{season:02}E{number:02}")
}

fn blocked(records: &[Value]) -> Option<String> {
    let record = records.iter().find(|record| {
        record["trackedDownloadState"]
            .as_str()
            .is_some_and(|state| BLOCKED.contains(&state))
    })?;
    let messages: Vec<&str> = record["statusMessages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|status| status["messages"].as_array())
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let state = record["trackedDownloadState"].as_str().unwrap_or_default();
    Some(if messages.is_empty() {
        state.to_string()
    } else {
        messages.join(" · ")
    })
}

fn closing(events: &[Value]) -> Option<Stage> {
    events
        .iter()
        .find_map(|event| match event["eventType"].as_str()? {
            "downloadFolderImported" | "movieFileImported" => Some(Stage::Imported),
            "downloadFailed" => Some(Stage::Failed(
                event["data"]["message"]
                    .as_str()
                    .unwrap_or("téléchargement échoué")
                    .to_string(),
            )),
            "downloadIgnored" => Some(Stage::Gone),
            _ => None,
        })
}

impl<S: Sources, P: Posts> Grabs<S, P> {
    pub fn open(sources: S, posts: P, path: PathBuf) -> Result<Grabs<S, P>, String> {
        let state = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|error| format!("{} is broken: {error}", path.display()))?,
            Err(_) => State::default(),
        };
        Ok(Grabs {
            sources,
            posts,
            path,
            state,
        })
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(&self.state).map_err(|error| error.to_string())?;
        common::files::replace(&self.path, text)
            .map_err(|error| format!("Cannot write {}: {error}", self.path.display()))
    }

    fn info(
        &self,
        grabbed: Option<&Value>,
        app: App,
        records: &[Value],
        ratios: &[(String, f64)],
    ) -> Result<Info, String> {
        let first = &records[0];
        let upgrade = records.iter().all(has_file);
        let mut current: Option<Release> = None;
        for record in records.iter().filter(|record| has_file(record)) {
            let Some(file) = self.sources.file(app, record)? else {
                continue;
            };
            let found = Release::of(&file);
            match current.as_mut() {
                Some(sum) => sum.size += found.size,
                None => current = Some(found),
            }
        }
        let indexer = first["indexer"].as_str().unwrap_or("?").to_string();
        let lowered = indexer.to_lowercase();
        let ratio = ratios
            .iter()
            .find(|(name, _)| !name.is_empty() && lowered.contains(&name.to_lowercase()))
            .map(|(_, ratio)| *ratio);
        let size = records
            .iter()
            .map(|record| record["size"].as_f64().unwrap_or_default())
            .fold(0.0, f64::max);
        let mut proposed = Release::of(first);
        proposed.size = size as u64;
        if upgrade {
            let score = grabbed.and_then(|event| event["customFormatScore"].as_i64());
            proposed.score = score.or(proposed.score);
        }
        Ok(Info {
            title: title(app, records),
            upgrade,
            release: first["title"].as_str().unwrap_or_default().to_string(),
            proposed,
            current,
            indexer,
            ratio,
            loose: false,
        })
    }

    fn short(&self, app: App, records: &[Value], info: &Info) -> Result<bool, String> {
        let owner = &records[0][if app == App::Radarr {
            "movie"
        } else {
            "series"
        }];
        let Some(profile) = owner["qualityProfileId"].as_i64() else {
            return Ok(false);
        };
        let Some(cutoff) = self.sources.cutoff(app, profile)? else {
            return Ok(false);
        };
        Ok(info.proposed.score.is_some_and(|score| score < cutoff))
    }

    fn arrive(
        &mut self,
        hash: &str,
        app: App,
        records: &[Value],
        running: bool,
        farm: &Farm,
        now: i64,
    ) -> Result<(), String> {
        let grabbed = self
            .sources
            .history(app, hash)?
            .into_iter()
            .find(|event| event["eventType"].as_str() == Some("grabbed"));
        let info = self.info(grabbed.as_ref(), app, records, &farm.ratios)?;
        if !running && info.upgrade && self.short(app, records, &info)? {
            for id in ids(records) {
                self.sources.remove(app, id)?;
            }
            if let Some(entry) = self.state.grabs.get(hash) {
                if entry.stage.open() {
                    self.change(hash, Stage::Refused)?;
                }
                self.state.grabs.remove(hash);
                self.save()?;
            }
            println!("Refused {}: below the cutoff", info.release);
            return Ok(());
        }
        let title = grabbed
            .as_ref()
            .and_then(|event| event["sourceTitle"].as_str());
        if let Some(title) = title.filter(|title| *title != info.release)
            && let Err(error) = self.sources.rename(hash, title)
        {
            println!("Cannot rename {}: {error}", info.release);
        }
        let validation = info.upgrade && !info.indexer.starts_with(NYAA) && !farm.forced;
        let stage = if running {
            Stage::Running
        } else if validation {
            Stage::Waiting
        } else if !self.state.primed {
            Stage::Paused
        } else {
            self.sources.start(hash)?;
            Stage::Running
        };
        self.post(hash, app, ids(records), info, stage, now)
    }

    fn post(
        &mut self,
        hash: &str,
        app: App,
        ids: Vec<i64>,
        info: Info,
        stage: Stage,
        now: i64,
    ) -> Result<(), String> {
        let body = message::body(&info, &stage);
        let message = match self.state.grabs.get(hash) {
            Some(loose)
                if loose.app == App::Qbittorrent
                    && app != App::Qbittorrent
                    && loose.stage.open() =>
            {
                self.posts.edit(&loose.message, &body)?;
                loose.message.clone()
            }
            _ => self.posts.post(&body)?,
        };
        println!("Posted {} ({stage:?})", info.title);
        self.state.grabs.insert(
            hash.to_string(),
            Entry {
                message,
                app,
                ids,
                info,
                stage,
                seen: now,
                arrived: now,
            },
        );
        self.save()
    }

    fn arrive_loose(&mut self, hash: &str, torrent: &Value, now: i64) -> Result<(), String> {
        let name = torrent["name"].as_str().unwrap_or("?").to_string();
        let category = torrent["category"]
            .as_str()
            .filter(|category| !category.is_empty())
            .unwrap_or("sans catégorie");
        let info = Info {
            title: name.clone(),
            upgrade: false,
            release: name,
            proposed: Release {
                quality: category.to_string(),
                score: None,
                languages: vec![],
                size: torrent["size"].as_f64().unwrap_or_default() as u64,
            },
            current: None,
            indexer: "qBittorrent".into(),
            ratio: None,
            loose: true,
        };
        self.post(hash, App::Qbittorrent, vec![], info, Stage::Paused, now)
    }

    fn follow_loose(&mut self, queued: &BTreeMap<String, (App, Vec<Value>)>, now: i64) {
        let found = self.sources.loose().unwrap_or_else(|error| {
            println!("Cannot read the stopped torrents: {error}");
            vec![]
        });
        for torrent in &found {
            let Some(hash) = torrent["hash"].as_str().map(str::to_lowercase) else {
                continue;
            };
            let unfinished = torrent["progress"].as_f64().unwrap_or(1.0) < 1.0
                && !torrent["state"]
                    .as_str()
                    .unwrap_or_default()
                    .ends_with("UP");
            if !unfinished || queued.contains_key(&hash) || self.state.grabs.contains_key(&hash) {
                continue;
            }
            if let Err(error) = self.arrive_loose(&hash, torrent, now) {
                println!("Cannot take the torrent {hash}: {error}");
            }
        }
        let followed: Vec<String> = self
            .state
            .grabs
            .iter()
            .filter(|(_, entry)| entry.app == App::Qbittorrent && entry.stage.open())
            .map(|(hash, _)| hash.clone())
            .collect();
        if followed.is_empty() {
            return;
        }
        let states = match self.sources.states(&followed) {
            Ok(states) => states,
            Err(error) => {
                println!("Cannot read the followed torrents: {error}");
                return;
            }
        };
        for hash in followed {
            let next = match states.get(&hash) {
                None => Stage::Gone,
                Some(state) if state.ends_with("UP") => Stage::Done,
                Some(state) if stopped(state) => Stage::Paused,
                Some(_) => Stage::Running,
            };
            if let Some(entry) = self.state.grabs.get_mut(&hash) {
                entry.seen = now;
            }
            if let Err(error) = self.change(&hash, next) {
                println!("Cannot edit the torrent {hash}: {error}");
            }
        }
    }

    fn change(&mut self, hash: &str, stage: Stage) -> Result<(), String> {
        let Some(entry) = self.state.grabs.get_mut(hash) else {
            return Ok(());
        };
        if entry.stage == stage {
            return Ok(());
        }
        entry.stage = stage;
        self.posts
            .edit(&entry.message, &message::body(&entry.info, &entry.stage))?;
        println!("{} is now {:?}", entry.info.title, entry.stage);
        Ok(())
    }

    fn restyle(&mut self) {
        if self.state.style >= STYLE {
            return;
        }
        for entry in self.state.grabs.values() {
            let body = message::body(&entry.info, &entry.stage);
            if let Err(error) = self.posts.edit(&entry.message, &body) {
                println!("Cannot restyle {}: {error}", entry.info.title);
            }
        }
        println!("Restyled {} messages", self.state.grabs.len());
        self.state.style = STYLE;
    }

    pub fn refresh(&mut self, now: i64) -> Result<usize, String> {
        self.restyle();
        let mut grouped: BTreeMap<String, (App, Vec<Value>)> = BTreeMap::new();
        for app in [App::Radarr, App::Sonarr] {
            for record in self.sources.queue(app)? {
                if let Some(hash) = hash_of(&record) {
                    grouped.entry(hash).or_insert((app, vec![])).1.push(record);
                }
            }
        }
        let hashes: Vec<String> = grouped.keys().cloned().collect();
        let states = self.sources.states(&hashes)?;
        let farm = self.sources.farm();
        for (hash, (app, records)) in &grouped {
            let running = states.get(hash).map(|state| !stopped(state));
            let tracked = self.state.grabs.get_mut(hash);
            let Some(entry) = tracked.filter(|entry| entry.app != App::Qbittorrent) else {
                let arrived = self.arrive(hash, *app, records, running == Some(true), &farm, now);
                if let Err(error) = arrived {
                    println!("Cannot take the grab {hash}: {error}");
                }
                continue;
            };
            entry.seen = now;
            entry.ids = ids(records);
            if !entry.stage.open() {
                continue;
            }
            let next = match (blocked(records), running, &entry.stage) {
                (Some(reason), _, _) => Stage::Blocked(reason),
                (None, Some(true), _) => Stage::Running,
                (None, Some(false), Stage::Waiting) if farm.forced => {
                    match self.sources.start(hash) {
                        Ok(()) => Stage::Running,
                        Err(error) => {
                            println!("Cannot start the forced upgrade {hash}: {error}");
                            Stage::Waiting
                        }
                    }
                }
                (None, Some(false), Stage::Waiting) => Stage::Waiting,
                (None, Some(false), _) => Stage::Paused,
                (None, None, Stage::Blocked(_)) => Stage::Paused,
                (None, None, stage) => stage.clone(),
            };
            if let Err(error) = self.change(hash, next) {
                println!("Cannot edit the grab {hash}: {error}");
            }
        }
        self.follow_loose(&grouped, now);
        let left: Vec<(String, App, i64)> = self
            .state
            .grabs
            .iter()
            .filter(|(hash, entry)| {
                entry.app != App::Qbittorrent && entry.stage.open() && !grouped.contains_key(*hash)
            })
            .map(|(hash, entry)| (hash.clone(), entry.app, entry.seen))
            .collect();
        for (hash, app, seen) in left {
            let closed = self.sources.history(app, &hash).and_then(|events| {
                let next = closing(&events).or((now - seen > GONE_AFTER).then_some(Stage::Gone));
                next.map_or(Ok(()), |next| self.change(&hash, next))
            });
            if let Err(error) = closed {
                println!("Cannot close the grab {hash}: {error}");
            }
        }
        self.state
            .grabs
            .retain(|_, entry| entry.stage.open() || now - entry.seen < KEPT);
        self.state.primed = true;
        self.save()?;
        Ok(self
            .state
            .grabs
            .values()
            .filter(|entry| entry.stage.open())
            .count())
    }

    pub fn press(&mut self, message: &str, button: Button) -> Result<(), String> {
        let (hash, entry) = self
            .state
            .grabs
            .iter()
            .find(|(_, entry)| entry.message == message)
            .ok_or(format!("No grab has the message {message}"))?;
        let hash = hash.clone();
        let next = match (button, &entry.stage) {
            (Button::Launch, Stage::Waiting) | (Button::Resume, Stage::Paused) => {
                self.sources.start(&hash)?;
                Stage::Running
            }
            (Button::Pause, Stage::Running) => {
                self.sources.stop(&hash)?;
                Stage::Paused
            }
            (Button::Refuse, Stage::Waiting) => {
                for id in &entry.ids {
                    self.sources.remove(entry.app, *id)?;
                }
                Stage::Refused
            }
            _ => return Ok(()),
        };
        self.change(&hash, next)?;
        self.save()
    }

    pub fn report(&mut self, now: i64) -> Result<(), String> {
        let today = (now - REPORT_AT).div_euclid(DAY);
        if today <= self.state.reported {
            return Ok(());
        }
        let upgrades = |app| -> Result<usize, String> {
            Ok(self
                .sources
                .since(app, now - DAY)?
                .iter()
                .filter(|event| upgrade(event))
                .count())
        };
        let report = Report {
            cutoff: (
                self.sources.wanted(App::Radarr, "cutoff")?,
                self.sources.wanted(App::Sonarr, "cutoff")?,
            ),
            missing: (
                self.sources.wanted(App::Radarr, "missing")?,
                self.sources.wanted(App::Sonarr, "missing")?,
            ),
            upgrades: (upgrades(App::Radarr)?, upgrades(App::Sonarr)?),
            arrived: self
                .state
                .grabs
                .values()
                .filter(|entry| now - entry.arrived < DAY)
                .count(),
            waiting: self
                .state
                .grabs
                .values()
                .filter(|entry| entry.stage == Stage::Waiting)
                .count(),
        };
        self.posts.post(&message::report(&report))?;
        println!("Posted the daily report");
        self.state.reported = today;
        self.save()
    }
}

fn upgrade(event: &Value) -> bool {
    event["eventType"]
        .as_str()
        .is_some_and(|kind| kind.ends_with("FileDeleted"))
        && event["data"]["reason"] == "Upgrade"
}
