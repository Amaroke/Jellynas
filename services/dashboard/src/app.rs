use crate::cards::{self, Service, State};
use crate::credit_post;
use crate::docker::Docker;
use crate::farm_post::{self, Poster};
use crate::icons::Icons;
use crate::shutdown::{self, Shutdown};
use crate::speeds::Speeds;
use crate::stats::{self, History, Sample};
use crate::widgets::{self, Board, Client, Panel};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pass {
    Full,
    Stats,
}

fn due(
    opened: bool,
    watched: bool,
    read: Option<Duration>,
    measured: Option<Duration>,
) -> Option<Pass> {
    let (refresh, stats) = if watched {
        (REFRESH, STATS)
    } else {
        (IDLE_REFRESH, IDLE_STATS)
    };
    if opened || read.is_none_or(|elapsed| elapsed >= refresh) {
        Some(Pass::Full)
    } else if measured.is_none_or(|elapsed| elapsed >= stats) {
        Some(Pass::Stats)
    } else {
        None
    }
}

fn latest_deploy(containers: &Value) -> u64 {
    containers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|container| {
            container["Labels"]["cd.doco.deployment.timestamp"]
                .as_str()
                .and_then(widgets::epoch)
        })
        .max()
        .unwrap_or(0)
}

pub type Snapshot = Arc<Vec<Service>>;

const TICK: Duration = Duration::from_secs(2);
const REFRESH: Duration = Duration::from_secs(20);
const STATS: Duration = Duration::from_secs(5);
const IDLE_REFRESH: Duration = Duration::from_secs(300);
const IDLE_STATS: Duration = Duration::from_secs(60);
const FEEDS: Duration = Duration::from_secs(120);
const SAMPLE: Duration = Duration::from_secs(20);
const POINTS: usize = 90;
const STATS_POINTS: usize = 360;
const ARCHIVES: &str = "/backup";
const NIGHT: Duration = Duration::from_secs(300);
const NIGHT_LOGS: u32 = 20_000;

fn archives(folder: &Path) -> Vec<widgets::parse::Archive> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("appdata-") && name.ends_with(".tar.gz")
        })
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            let at = metadata
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs();
            Some(widgets::parse::Archive {
                at,
                size: metadata.len(),
            })
        })
        .collect()
}
const FARM_RETRY: Duration = Duration::from_secs(60);
const CREDIT_RETRY: Duration = Duration::from_secs(600);
const RECYCLARR_READ: Duration = Duration::from_secs(900);

pub enum Outcome {
    Done,
    Unknown,
    Invalid,
    Refused,
    Failed,
}

pub struct App {
    pub docker: Docker,
    icons: Icons,
    pub web: PathBuf,
    pub snapshot: watch::Sender<Snapshot>,
    pub board: watch::Sender<Arc<Board>>,
    pub healthy: AtomicBool,
    shutdown: Mutex<Shutdown>,
    client: Client,
    farm_changes: AtomicU64,
    farm_wake: Mutex<Option<Sender<()>>>,
    answers: AtomicU64,
    views: AtomicU64,
    samples: Mutex<HashMap<String, (String, Sample)>>,
    history: Mutex<History>,
    recorded: Mutex<Option<Instant>>,
    night_read: Mutex<Option<Instant>>,
    speeds: Mutex<Speeds>,
    speeds_file: PathBuf,
}

impl App {
    pub fn new(
        docker: Docker,
        shutdown: Shutdown,
        icons: Icons,
        web: PathBuf,
        client: Client,
        speeds_file: PathBuf,
    ) -> Self {
        App {
            docker,
            icons,
            web,
            snapshot: watch::Sender::new(Arc::new(vec![])),
            board: watch::Sender::new(Arc::new(Board::default())),
            healthy: AtomicBool::new(false),
            shutdown: Mutex::new(shutdown),
            client,
            farm_changes: AtomicU64::new(0),
            farm_wake: Mutex::new(None),
            answers: AtomicU64::new(0),
            views: AtomicU64::new(0),
            samples: Mutex::new(HashMap::new()),
            history: Mutex::new(History::default()),
            recorded: Mutex::new(None),
            night_read: Mutex::new(None),
            speeds: Mutex::new(Speeds::load(&speeds_file)),
            speeds_file,
        }
    }

    pub fn poll(&self) {
        let mut read: Option<Instant> = None;
        let mut measured: Option<Instant> = None;
        let mut seen = 0;
        loop {
            let views = self.views.load(Ordering::SeqCst);
            let opened = views != seen;
            let watched = self.board.receiver_count() > 0;
            let since = |at: Option<Instant>| at.map(|at| at.elapsed());
            match due(opened, watched, since(read), since(measured)) {
                Some(Pass::Full) => {
                    seen = views;
                    self.collect();
                    read = Some(Instant::now());
                    measured = if opened { None } else { read };
                }
                Some(Pass::Stats) => {
                    self.collect_stats();
                    measured = Some(Instant::now());
                }
                None => {}
            }
            thread::sleep(TICK);
        }
    }

    pub fn opened(&self) {
        self.views.fetch_add(1, Ordering::SeqCst);
    }

    pub fn poll_feeds(&self) {
        loop {
            let changes = self.farm_changes.load(Ordering::SeqCst);
            let farm = self.feed("RATIO", "/board", "the Farm");
            let now = now();
            let mut crossed = false;
            self.board.send_modify(|board| {
                let mut changed = (**board).clone();
                if self.farm_changes.load(Ordering::SeqCst) == changes {
                    let sides_before = Self::farm_sides(changed.farm.as_ref());
                    changed.farm = Some(widgets::settle(changed.farm.as_ref(), farm, now));
                    crossed =
                        farm_post::crossed(&sides_before, &Self::farm_sides(changed.farm.as_ref()));
                }
                *board = Arc::new(changed);
            });
            if crossed {
                println!("An Account ratio crossed its floor, the Farm board goes to Discord");
                self.wake_farm();
            }
            thread::sleep(FEEDS);
        }
    }

    fn read(&self, service: &Service) -> widgets::parse::Parsed {
        match (&service.card.widget, &service.card.monitor) {
            (Some(kind), _) if kind == "doco-cd" => {
                let containers = self.docker.containers()?;
                let since = latest_deploy(&containers).saturating_sub(60);
                let logs = self.docker.logs(&service.id, since, 1000)?;
                widgets::parse::deploy(&containers, &logs, now())
            }
            (Some(kind), _) if kind == "backup" => {
                let logs = self.docker.logs(&service.id, 0, 200)?;
                widgets::parse::backup(&logs, &archives(Path::new(ARCHIVES)), now())
            }
            (Some(kind), _) => self.client.widget(kind),
            (None, Some(url)) => self.client.monitor(url),
            (None, None) => Err("no widget".into()),
        }
    }

    fn feed(&self, prefix: &str, path: &str, what: &str) -> Result<Value, String> {
        let found = self.client.feed(prefix, path);
        if let Err(error) = &found {
            eprintln!("Cannot read {what}: {error}");
        }
        found
    }

    fn measure(&self, services: &[Service]) -> Vec<(String, String, Result<Value, String>)> {
        thread::scope(|scope| {
            let measured: Vec<_> = services
                .iter()
                .filter(|service| !service.shutdown && service.state != State::Stopped)
                .map(|service| {
                    let name = service.card.service.clone();
                    let id = service.id.clone();
                    let borrowed = service.borrowed_network;
                    (
                        name,
                        id,
                        scope.spawn(move || {
                            self.docker.stats(&service.id).map(|mut stats| {
                                if borrowed {
                                    stats["networks"] = Value::Null;
                                }
                                stats
                            })
                        }),
                    )
                })
                .collect();
            measured
                .into_iter()
                .map(|(name, id, stats)| {
                    let stats = stats
                        .join()
                        .unwrap_or_else(|_| Err("the reading crashed".to_string()));
                    (name, id, stats)
                })
                .collect()
        })
    }

    fn collect_stats(&self) {
        let services = self.snapshot.borrow().clone();
        let usage = self.measure(&services);
        let history = self.remember(&usage, &[]);
        self.board.send_modify(|board| {
            let mut changed = (**board).clone();
            changed.history = history;
            *board = Arc::new(changed);
        });
    }

    fn night(&self) -> Option<crate::night::View> {
        {
            let mut read = self
                .night_read
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if read.is_some_and(|at| at.elapsed() < NIGHT) {
                return None;
            }
            *read = Some(Instant::now());
        }
        let zoned = jiff::ZonedDateTime::now();
        let since = crate::night::night(&zoned)
            .to_zoned_datetime(zoned.time_zone().clone())
            .map_or(0, |midnight| midnight.timestamp().as_second().max(0) as u64);
        let containers = self.docker.containers();
        let logs = |name: &str| -> Result<crate::night::Logs, String> {
            let listed = containers.as_ref().map_err(String::clone)?;
            let created = listed
                .as_array()
                .into_iter()
                .flatten()
                .find(|container| container["Names"][0] == format!("/{name}"))
                .and_then(|container| container["Created"].as_u64())
                .ok_or_else(|| format!("no container {name}"))?;
            Ok(crate::night::Logs {
                created,
                text: self.docker.stamped_logs(name, since, NIGHT_LOGS)?,
            })
        };
        let sources = thread::scope(|scope| {
            let jellyfin = scope.spawn(|| self.client.jellyfin_tasks());
            let radarr = scope.spawn(|| self.client.arr_tasks("RADARR"));
            let sonarr = scope.spawn(|| self.client.arr_tasks("SONARR"));
            let prowlarr = scope.spawn(|| self.client.arr_tasks("PROWLARR"));
            let truenas = scope.spawn(|| self.client.truenas_night());
            let recyclarr = scope.spawn(|| self.client.recyclarr_jobs());
            let seerr = scope.spawn(|| logs("seerr"));
            let kavita = scope.spawn(|| logs("kavita"));
            let policy = scope.spawn(|| logs("policy"));
            fn joined<T>(
                handle: thread::ScopedJoinHandle<'_, Result<T, String>>,
            ) -> Result<T, String> {
                handle
                    .join()
                    .unwrap_or_else(|_| Err("the reading crashed".to_string()))
            }
            crate::night::Sources {
                archives: archives(Path::new(ARCHIVES))
                    .into_iter()
                    .map(|archive| archive.at)
                    .collect(),
                jellyfin: joined(jellyfin),
                radarr: joined(radarr),
                sonarr: joined(sonarr),
                prowlarr: joined(prowlarr),
                truenas: joined(truenas),
                seerr: joined(seerr),
                kavita: joined(kavita),
                policy: joined(policy),
                recyclarr: joined(recyclarr),
            }
        });
        Some(crate::night::view(&sources, &zoned))
    }

    fn collect(&self) {
        let services = self.snapshot.borrow().clone();
        let previous = self.board.borrow().clone();
        let answered = self.answers.load(Ordering::SeqCst);
        let now = now();
        let watched = services.iter().filter(|service| {
            !service.shutdown
                && service.state != State::Stopped
                && (service.card.widget.is_some() || service.card.monitor.is_some())
        });
        fn joined<T>(handle: thread::ScopedJoinHandle<'_, Result<T, String>>) -> Result<T, String> {
            handle
                .join()
                .unwrap_or_else(|_| Err("the reading crashed".to_string()))
        }
        let (host, readings, usage, uptime, health, night) = thread::scope(|scope| {
            let night = scope.spawn(|| self.night());
            let uptime = scope.spawn(|| self.client.uptime());
            let health = scope.spawn(|| self.client.health(now));
            let usage = scope.spawn(|| self.measure(&services));
            let host = scope.spawn(|| self.client.host());
            let pending: Vec<_> = watched
                .map(|service| {
                    let name = service.card.service.clone();
                    (name, scope.spawn(move || self.read(service)))
                })
                .collect();
            let readings: Vec<_> = pending
                .into_iter()
                .map(|(name, reading)| (name, joined(reading)))
                .collect();
            let usage = usage.join().unwrap_or_default();
            (
                joined(host),
                readings,
                usage,
                joined(uptime),
                joined(health),
                night.join().ok().flatten(),
            )
        });
        let history = self.remember(&usage, &readings);
        let mut widgets: BTreeMap<String, Panel> = readings
            .into_iter()
            .map(|(name, reading)| {
                if let Err(error) = &reading {
                    eprintln!("Cannot read the widget of {name}: {error}");
                }
                let panel = widgets::settle(previous.widgets.get(&name), reading, now);
                (name, panel)
            })
            .collect();
        for service in services.iter() {
            let name = &service.card.service;
            let shown = service.card.widget.is_some() || service.card.monitor.is_some();
            if shown
                && !widgets.contains_key(name)
                && let Some(panel) = widgets::rest(previous.widgets.get(name))
            {
                widgets.insert(name.clone(), panel);
            }
        }
        if let Err(error) = &host {
            eprintln!("Cannot read the Host: {error}");
        }
        let host = Some(widgets::settle(previous.host.as_ref(), host, now));
        if let Err(error) = &health {
            eprintln!("Cannot read the health history: {error}");
        }
        let health = Some(widgets::settle(previous.health.as_ref(), health, now));
        let night = match night {
            Some(view) => Some(widgets::settle(previous.night.as_ref(), Ok(view), now)),
            None => previous.night.clone(),
        };
        let uptime = uptime.unwrap_or_else(|error| {
            eprintln!("Cannot read the uptimes: {error}");
            previous.uptime.clone()
        });
        self.board.send_modify(|board| {
            let mut widgets = widgets;
            if self.answers.load(Ordering::SeqCst) != answered {
                for service in services.iter() {
                    let name = &service.card.service;
                    if matches!(
                        service.card.widget.as_deref(),
                        Some("seerr" | "prowlarr" | "radarr" | "sonarr" | "aurral")
                    ) && let Some(panel) = board.widgets.get(name)
                    {
                        widgets.insert(name.clone(), panel.clone());
                    }
                }
            }
            *board = Arc::new(Board {
                host,
                widgets,
                farm: board.farm.clone(),
                history,
                speeds: self
                    .speeds
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .view(
                        now,
                        &self
                            .client
                            .trackers()
                            .into_iter()
                            .map(|tracker| tracker.display)
                            .collect::<Vec<_>>(),
                    ),
                health,
                night,
                uptime,
            });
        });
    }

    fn remember(
        &self,
        usage: &[(String, String, Result<Value, String>)],
        readings: &[(String, widgets::parse::Parsed)],
    ) -> History {
        let mut samples = self
            .samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut history = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let due = {
            let mut recorded = self
                .recorded
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let due = !readings.is_empty() && recorded.is_none_or(|at| at.elapsed() >= SAMPLE);
            if due {
                *recorded = Some(Instant::now());
            }
            due
        };
        for (name, id, found) in usage {
            let Some(sample) = found.as_ref().ok().and_then(stats::sample) else {
                continue;
            };
            let mut metrics = vec![("memory", sample.memory as f64)];
            if let Some(share) = samples
                .get(name)
                .filter(|(before, _)| before == id)
                .and_then(|(_, before)| stats::cpu(before, &sample))
            {
                metrics.push(("cpu", share));
            }
            if let Some((received, sent)) = samples
                .get(name)
                .filter(|(before, _)| before == id)
                .and_then(|(_, before)| Some((before.network?, sample.network?)))
                .and_then(|(before, after)| stats::rates(&before, &after))
            {
                metrics.push(("received", received));
                metrics.push(("sent", sent));
            }
            history.record(name, &metrics, STATS_POINTS);
            samples.insert(name.clone(), (id.clone(), sample));
        }
        for (name, reading) in readings {
            if due && let Ok(reading) = reading {
                history.record(name, &reading.metrics, POINTS);
                if name == "qbittorrent" {
                    let uploads: Vec<(String, f64)> = reading
                        .uploads
                        .iter()
                        .map(|(tracker, speed)| (format!("upload:{tracker}"), *speed))
                        .collect();
                    let uploads: Vec<(&str, f64)> = uploads
                        .iter()
                        .map(|(key, speed)| (key.as_str(), *speed))
                        .collect();
                    history.record(name, &uploads, POINTS);
                    self.record_speeds(&reading.metrics, &reading.uploads);
                }
            }
        }
        let names: Vec<&str> = usage.iter().map(|(name, _, _)| name.as_str()).collect();
        history.keep(&names);
        samples.retain(|name, _| names.contains(&name.as_str()));
        history.clone()
    }

    fn record_speeds(&self, metrics: &[(&str, f64)], uploads: &[(String, f64)]) {
        let of = |wanted: &str| {
            metrics
                .iter()
                .find(|(name, _)| *name == wanted)
                .map(|(_, value)| *value)
        };
        let Some(download) = of("download") else {
            return;
        };
        let mut speeds = self
            .speeds
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if speeds.record(now(), download, uploads)
            && let Err(error) = speeds.save(&self.speeds_file)
        {
            eprintln!("Cannot save the qBittorrent speeds: {error}");
        }
    }

    pub fn farm_control(&self, control: &Value) -> Outcome {
        let valid = control["name"].is_string()
            && (control["value"].is_boolean()
                || control["value"].is_number()
                || control["value"].is_object());
        if !valid {
            return Outcome::Invalid;
        }
        let sent = self.client.send("RATIO", "/controls", control);
        let farm = self.feed("RATIO", "/board", "the Farm");
        self.board.send_modify(|board| {
            self.farm_changes.fetch_add(1, Ordering::SeqCst);
            let mut changed = (**board).clone();
            changed.farm = Some(widgets::settle(changed.farm.as_ref(), farm, now()));
            *board = Arc::new(changed);
        });
        match sent {
            Ok(()) => {
                self.wake_farm();
                Outcome::Done
            }
            Err(error) => {
                eprintln!("Cannot change {} in the Farm: {error}", control["name"]);
                Outcome::Failed
            }
        }
    }

    pub fn switch_link(&self, service: &str, kind: &str, id: u64, action: &str) -> Outcome {
        if !matches!(action, "on" | "off" | "retry") {
            return Outcome::Invalid;
        }
        let services = self.snapshot.borrow().clone();
        let Some(widget) = services
            .iter()
            .find(|found| found.card.service == service)
            .and_then(|found| found.card.widget.clone())
            .filter(|widget| {
                matches!(widget.as_str(), "prowlarr" | "radarr" | "sonarr" | "aurral")
            })
        else {
            return Outcome::Unknown;
        };
        let link = self
            .board
            .borrow()
            .widgets
            .get(service)
            .and_then(|panel| panel.reading.as_ref())
            .and_then(|reading| {
                reading
                    .links
                    .iter()
                    .find(|link| link.kind == kind && link.id == id)
                    .cloned()
            });
        let Some(link) = link else {
            return Outcome::Unknown;
        };
        if !link.allows(action) {
            return Outcome::Refused;
        }
        let sent = self.client.switch_link(&widget, kind, id, action);
        let reading = self.client.widget(&widget);
        self.board.send_modify(|board| {
            self.answers.fetch_add(1, Ordering::SeqCst);
            let mut changed = (**board).clone();
            let panel = widgets::settle(changed.widgets.get(service), reading, now());
            changed.widgets.insert(service.to_string(), panel);
            *board = Arc::new(changed);
        });
        match sent {
            Ok(()) => Outcome::Done,
            Err(error) => {
                eprintln!(
                    "Cannot {action} the {kind} {} of {service}: {error}",
                    link.name
                );
                Outcome::Failed
            }
        }
    }

    pub fn answer_request(&self, id: u64, action: &str) -> Outcome {
        if action != "approve" && action != "decline" {
            return Outcome::Invalid;
        }
        let services = self.snapshot.borrow().clone();
        let Some(service) = services
            .iter()
            .find(|service| service.card.widget.as_deref() == Some("seerr"))
        else {
            return Outcome::Unknown;
        };
        let name = service.card.service.clone();
        let listed = self
            .board
            .borrow()
            .widgets
            .get(&name)
            .and_then(|panel| panel.reading.as_ref())
            .is_some_and(|reading| reading.rows.iter().any(|row| row.id == Some(id)));
        if !listed {
            return Outcome::Unknown;
        }
        let sent = self.client.answer_request(id, action);
        let reading = self.client.widget("seerr");
        self.board.send_modify(|board| {
            self.answers.fetch_add(1, Ordering::SeqCst);
            let mut changed = (**board).clone();
            let panel = widgets::settle(changed.widgets.get(&name), reading, now());
            changed.widgets.insert(name.clone(), panel);
            *board = Arc::new(changed);
        });
        match sent {
            Ok(()) => Outcome::Done,
            Err(error) => {
                eprintln!("Cannot {action} the request {id}: {error}");
                Outcome::Failed
            }
        }
    }

    pub fn answer_trash(&self, target: &str, action: &str) -> Outcome {
        if action != "approve" && action != "decline" {
            return Outcome::Invalid;
        }
        let services = self.snapshot.borrow().clone();
        let Some(service) = services
            .iter()
            .find(|service| service.card.widget.as_deref() == Some("seerr"))
        else {
            return Outcome::Unknown;
        };
        let name = service.card.service.clone();
        let listed = self
            .board
            .borrow()
            .widgets
            .get(&name)
            .and_then(|panel| panel.reading.as_ref())
            .is_some_and(|reading| reading.trash.iter().any(|kept| kept.target == target));
        if !listed {
            return Outcome::Unknown;
        }
        let sent = self.client.answer_trash(target, action);
        let reading = self.client.widget("seerr");
        self.board.send_modify(|board| {
            self.answers.fetch_add(1, Ordering::SeqCst);
            let mut changed = (**board).clone();
            let panel = widgets::settle(changed.widgets.get(&name), reading, now());
            changed.widgets.insert(name.clone(), panel);
            *board = Arc::new(changed);
        });
        match sent {
            Ok(()) => Outcome::Done,
            Err(error) => {
                eprintln!("Cannot {action} the deletion of {target}: {error}");
                Outcome::Failed
            }
        }
    }

    fn farm_sides(panel: Option<&Panel<Value>>) -> farm_post::Sides {
        panel
            .and_then(|panel| panel.reading.as_ref())
            .map(farm_post::sides_of)
            .unwrap_or_default()
    }

    fn wake_farm(&self) {
        if let Some(wake) = self
            .farm_wake
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            let _ = wake.send(());
        }
    }

    pub fn listen_farm(&self, wake: Sender<()>) {
        *self
            .farm_wake
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(wake);
    }

    pub fn post_farm(&self, poster: Poster, woken: Receiver<()>) {
        loop {
            let board = self.client.feed("RATIO", "/board");
            let wait = match board {
                Ok(board) if farm_post::ready(&board) => {
                    match poster.post(&board, &jiff::ZonedDateTime::now()) {
                        Ok(done) => println!("{done}"),
                        Err(error) => {
                            println!(
                                "Cannot publish the Farm board, the next try is in one hour: {error}"
                            )
                        }
                    }
                    farm_post::until_next_hour(&jiff::ZonedDateTime::now())
                }
                Ok(_) => {
                    println!("ratio has not filled its board yet, the next try is in one minute");
                    FARM_RETRY
                }
                Err(_) => FARM_RETRY,
            };
            let _ = woken.recv_timeout(wait);
            while woken.try_recv().is_ok() {}
        }
    }

    pub fn post_credit(&self, mut poster: credit_post::Poster) {
        loop {
            let credit = self
                .board
                .borrow()
                .farm
                .as_ref()
                .and_then(|panel| panel.reading.as_ref())
                .map(|board| board["credit"].clone())
                .unwrap_or_default();
            let wait = match poster.post(&credit) {
                Ok(done) => {
                    if let Some(done) = done {
                        println!("{done}");
                    }
                    FARM_RETRY
                }
                Err(error) => {
                    println!(
                        "Cannot publish the Credit message, the next try is in ten minutes: {error}"
                    );
                    CREDIT_RETRY
                }
            };
            thread::sleep(wait);
        }
    }

    pub fn recyclarr_alarm(&self) -> Result<Option<String>, String> {
        self.client
            .recyclarr_jobs()
            .map(|jobs| crate::recyclarr::alarm(&jobs))
    }

    pub fn post_recyclarr(&self, mut poster: crate::recyclarr::Poster) {
        loop {
            let posted = self
                .client
                .recyclarr_jobs()
                .and_then(|jobs| poster.post(&jobs, |id| self.client.recyclarr_results(id)));
            match posted {
                Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
                Err(error) => println!("Cannot post the changes of Recyclarr: {error}"),
            }
            thread::sleep(RECYCLARR_READ);
        }
    }

    fn shutdown(&self) -> MutexGuard<'_, Shutdown> {
        self.shutdown
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn stop(&self, id: &str) {
        if let Err(error) = self.docker.act(id, "stop") {
            eprintln!("Cannot stop the Shut down container {id}: {error}");
        }
    }

    pub fn refresh(&self) {
        let containers = match self.docker.containers() {
            Ok(containers) => containers,
            Err(error) => {
                eprintln!("Cannot list the containers: {error}");
                self.healthy.store(false, Ordering::Relaxed);
                return;
            }
        };
        for id in shutdown::unstarted(&containers, self.shutdown().services()) {
            println!("Starting the container {id} the deploy left unstarted");
            if let Err(error) = self.docker.act(&id, "start") {
                eprintln!("Cannot start the container {id}: {error}");
            }
        }
        let services = cards::services(&containers, self.shutdown().services());
        for id in shutdown::strays(&services) {
            println!("Stopping the Shut down container {id}");
            self.stop(&id);
        }
        self.healthy.store(true, Ordering::Relaxed);
        self.snapshot.send_replace(Arc::new(services));
    }

    fn enforced(&self) -> BTreeSet<String> {
        let listed = self.shutdown().services().clone();
        self.snapshot
            .borrow()
            .iter()
            .filter(|service| service.card.switchable && listed.contains(&service.card.service))
            .map(|service| service.card.service.clone())
            .collect()
    }

    pub fn watch(&self) {
        loop {
            match self.docker.events() {
                Ok(events) => {
                    self.refresh();
                    for event in events {
                        if let Some(id) = shutdown::to_stop(&event, &self.enforced()) {
                            println!("Stopping the Shut down container {id} that started again");
                            self.stop(&id);
                        }
                        self.refresh();
                    }
                }
                Err(error) => {
                    eprintln!("Cannot follow the Docker events: {error}");
                    self.healthy.store(false, Ordering::Relaxed);
                    thread::sleep(Duration::from_secs(5));
                }
            }
        }
    }

    pub fn icon(&self, file: &str) -> Option<(&'static str, Vec<u8>)> {
        let named = self.snapshot.borrow().iter().any(|service| {
            service.card.icon.as_deref() == Some(file)
                || service.card.icon_dark.as_deref() == Some(file)
        });
        if !named {
            return None;
        }
        self.icons.get(file)
    }

    pub fn control(&self, service: &str, action: &str) -> Outcome {
        let found = self
            .snapshot
            .borrow()
            .iter()
            .find(|found| found.card.service == service && found.card.switchable)
            .map(|found| found.id.clone());
        let Some(id) = found else {
            return Outcome::Unknown;
        };
        let result = match action {
            "off" => {
                let listed = self.shutdown().turn_off(service);
                listed.and_then(|()| self.docker.act(&id, "stop"))
            }
            "on" => {
                let listed = self.shutdown().turn_on(service);
                listed.and_then(|()| self.docker.act(&id, "start"))
            }
            "restart" => {
                if self.shutdown().services().contains(service) {
                    return Outcome::Refused;
                }
                self.docker.act(&id, "restart")
            }
            _ => return Outcome::Unknown,
        };
        self.refresh();
        match result {
            Ok(()) => {
                println!("{service}: {action} done");
                Outcome::Done
            }
            Err(error) => {
                eprintln!("Cannot turn {action} {service}: {error}");
                Outcome::Failed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(seconds: u64) -> Option<Duration> {
        Some(Duration::from_secs(seconds))
    }

    #[test]
    fn opening_the_dashboard_reads_everything_at_once() {
        assert_eq!(Some(Pass::Full), due(true, false, secs(2), secs(2)));
        assert_eq!(Some(Pass::Full), due(true, true, secs(2), secs(2)));
    }

    #[test]
    fn a_watcher_gets_docker_stats_every_5_seconds_and_widgets_every_20() {
        assert_eq!(None, due(false, true, secs(4), secs(4)));
        assert_eq!(Some(Pass::Stats), due(false, true, secs(5), secs(5)));
        assert_eq!(Some(Pass::Stats), due(false, true, secs(19), None));
        assert_eq!(Some(Pass::Full), due(false, true, secs(20), secs(1)));
    }

    #[test]
    fn nobody_watching_gets_docker_stats_every_minute_and_widgets_every_5_minutes() {
        assert_eq!(None, due(false, false, secs(59), secs(59)));
        assert_eq!(Some(Pass::Stats), due(false, false, secs(60), secs(60)));
        assert_eq!(None, due(false, false, secs(299), secs(30)));
        assert_eq!(Some(Pass::Full), due(false, false, secs(300), secs(30)));
    }
}
