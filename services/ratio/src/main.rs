mod clients;
mod farm;
mod http;
mod ledger;
mod links;
mod state;
mod unblock;

use clients::{Indexers, Prowlarr, QBittorrent, Qbt, Tracker, TrackerClient};
use farm::{TRACKER_CALLS, Torrents};
use links::{Disk, Links, TORRENTS};
use serde_json::{Value, json};
use state::{Controls, GB, Settings, Snapshot, State};
use std::env;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracker_config::TrackerRegistry;
use unblock::{Apps, PROWLARR_URL, Servarr};

const STATE: &str = "/state/state.json";
const CONTROLS: &str = "/state/controls.json";
const CYCLE: Duration = Duration::from_secs(60);
const FILING: f64 = 3600.0;

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64())
        .unwrap_or_default()
}

fn read(name: &str) -> String {
    env::var(name).unwrap_or_default().trim().to_string()
}

fn positive(name: &str, fallback: f64) -> f64 {
    let text = read(name);
    if text.is_empty() {
        return fallback;
    }
    match text.parse::<f64>() {
        Ok(value) if value > 0.0 => value,
        _ => {
            eprintln!("Set {name} in .env to a positive number, or leave it empty");
            std::process::exit(1);
        }
    }
}

fn settings_from_env() -> Settings {
    let registry = TrackerRegistry::get().expect("tracker config");
    let farm_trackers: Vec<_> = registry.iter_farm().collect();
    let _cross_seed_trackers: Vec<_> = registry.iter_cross_seed().collect();
    let hold_trackers: Vec<_> = registry.iter_hold().collect();

    let tracker = farm_trackers
        .first()
        .map(|t| t.name.clone())
        .unwrap_or_else(|| "alpha".into());

    let hold_indexers: Vec<String> = hold_trackers
        .iter()
        .flat_map(|t| t.prowlarr_indexer_ids.iter().map(|id| id.to_string()))
        .collect();

    let cross_seed_key = read("CROSS_SEED_API_KEY");

    Settings {
        tracker,
        hold_indexers,
        cross_seed_key,
        farm_size: positive("RATIO_MAX_SIZE_GB", 100.0) * GB,
        floor: positive("RATIO_FLOOR", 1.2),
    }
}

fn make_tracker_clients(proxy: Option<&str>) -> Result<Vec<TrackerClient>, String> {
    let registry = TrackerRegistry::get().expect("tracker config");
    let hold_trackers: Vec<_> = registry.iter_hold().collect();
    let mut clients = Vec::new();
    for tracker in hold_trackers {
        let client = TrackerClient::new(&tracker.url, &tracker.api_key, proxy)?;
        clients.push(client);
    }
    Ok(clients)
}

fn listed(qbt: &dyn Qbt) -> Result<Torrents, String> {
    Ok(qbt
        .torrents()?
        .into_iter()
        .map(|mut t| {
            t.hash = t.hash.to_lowercase();
            (t.hash.clone(), t)
        })
        .collect())
}

#[allow(clippy::too_many_arguments)]
fn run_once(
    qbt: &dyn Qbt,
    prowlarr: &dyn Indexers,
    apps: &[&dyn Apps],
    trackers: &[&dyn Tracker],
    disk: &dyn Disk,
    base: &Settings,
    controls: &Snapshot,
    state: &mut State,
    now: f64,
) -> Result<Value, String> {
    let settings = base.with(controls);
    farm::prepare(qbt, &settings)?;
    for tracker in trackers {
        tracker.allow(TRACKER_CALLS);
    }
    let account =
        ledger::read_account(*trackers.first().expect("at least one tracker"), state, now);
    if let Some(read) = &account {
        state.shown_account = Some(read.clone());
    }
    farm::weigh_floor(state, account.as_ref(), &settings);
    let mut torrents = listed(qbt)?;
    ledger::record(qbt, state, &torrents, &settings, now);
    ledger::report(state, now);
    let hold = state.paused && controls.on("hold");
    if let Err(error) = farm::use_prowlarr(state, |state| {
        farm::hold_trackers(prowlarr, &settings, state, hold)
    }) {
        println!("Cannot reach Prowlarr: {error}");
    }
    unblock::lift(apps, &settings.hold_indexers, account.is_some(), now);
    if now - state.filed_at >= FILING {
        farm::file_library(qbt, disk, &settings, state, &mut torrents)?;
        state.filed_at = now;
    }
    if controls.on("clean_public") {
        farm::clean_public(qbt, &settings, state, &mut torrents)?;
    }
    farm::tag(qbt, &torrents)?;
    let torrents = listed(qbt)?;
    let seeds = ledger::seeded_on_trackers(state, &settings, &torrents);
    ledger::record_day(state, &settings, seeds, account.as_ref(), now);
    Ok(ledger::board_of(
        state,
        &settings,
        controls,
        &torrents,
        seeds,
        state.shown_account.as_ref(),
        now,
    ))
}

struct Shared {
    board: Mutex<Value>,
    controls: Mutex<Controls>,
    settings: Settings,
    wake: Mutex<Sender<()>>,
}

fn answer(request: tiny_http::Request, code: u16, value: &Value) {
    let header =
        tiny_http::Header::from_bytes("Content-Type", "application/json").expect("valid header");
    let response = tiny_http::Response::from_string(value.to_string())
        .with_status_code(code)
        .with_header(header);
    let _ = request.respond(response);
}

fn handle(shared: &Shared, mut request: tiny_http::Request) {
    let path = request.url().trim_end_matches('/').to_string();
    match (request.method(), path.as_str()) {
        (tiny_http::Method::Get, "/board") => {
            let board = shared.board.lock().expect("board lock").clone();
            answer(request, 200, &board);
        }
        (tiny_http::Method::Post, "/controls") => {
            let mut body = String::new();
            let _ = request.as_reader().read_to_string(&mut body);
            let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let name = asked["name"].as_str().unwrap_or_default();
            let mut controls = shared.controls.lock().expect("controls lock");
            if let Err(error) = controls.change(name, &asked["value"]) {
                drop(controls);
                answer(request, 400, &json!({"error": error}));
                return;
            }
            let snapshot =
                serde_json::to_value(controls.snapshot(&shared.settings)).unwrap_or(Value::Null);
            drop(controls);
            shared.board.lock().expect("board lock")["controls"] = snapshot.clone();
            let _ = shared.wake.lock().expect("wake lock").send(());
            answer(request, 200, &snapshot);
        }
        _ => answer(request, 404, &json!({"error": "not found"})),
    }
}

fn serve(shared: Arc<Shared>) -> Result<(), String> {
    let server = tiny_http::Server::http("0.0.0.0:8000").map_err(|error| error.to_string())?;
    thread::spawn(move || {
        for request in server.incoming_requests() {
            handle(&shared, request);
        }
    });
    Ok(())
}

fn main() {
    let settings = settings_from_env();
    let proxy = env::var("HTTPS_PROXY").ok();
    let qbt = QBittorrent::new(
        "http://gluetun:8080",
        &read("QBITTORRENT_USER"),
        &read("QBITTORRENT_PASSWORD"),
    )
    .unwrap_or_else(|error| {
        eprintln!("Cannot set up qBittorrent: {error}");
        std::process::exit(1);
    });
    let prowlarr = Prowlarr::new(PROWLARR_URL, &read("PROWLARR_API_KEY"), proxy.as_deref())
        .unwrap_or_else(|error| {
            eprintln!("Cannot set up Prowlarr: {error}");
            std::process::exit(1);
        });
    let tracker_clients = make_tracker_clients(proxy.as_deref()).unwrap_or_else(|error| {
        eprintln!("Cannot set up tracker clients: {error}");
        std::process::exit(1);
    });
    let trackers: Vec<&dyn Tracker> = tracker_clients.iter().map(|c| c as &dyn Tracker).collect();
    let servarrs: Vec<Servarr> = [
        ("Prowlarr", PROWLARR_URL, "PROWLARR_API_KEY"),
        ("Radarr", "http://radarr:7878", "RADARR_API_KEY"),
        ("Sonarr", "http://sonarr:8989", "SONARR_API_KEY"),
    ]
    .into_iter()
    .filter(|(_, _, key)| !read(key).is_empty())
    .map(|(name, url, key)| Servarr::new(name, url, &read(key)))
    .collect::<Result<_, _>>()
    .unwrap_or_else(|error| {
        eprintln!("Cannot set up the clients: {error}");
        std::process::exit(1);
    });
    let apps: Vec<&dyn Apps> = servarrs.iter().map(|app| app as &dyn Apps).collect();
    let mut state = state::load_state(Path::new(STATE)).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(1);
    });
    let controls = Controls::load(Path::new(CONTROLS));
    let snapshot = controls.snapshot(&settings);
    let (wake, woken): (Sender<()>, Receiver<()>) = mpsc::channel();
    let shared = Arc::new(Shared {
        board: Mutex::new(ledger::waiting_board(
            &state,
            &settings.with(&snapshot),
            &snapshot,
        )),
        controls: Mutex::new(controls),
        settings: settings.clone(),
        wake: Mutex::new(wake),
    });
    if let Err(error) = serve(shared.clone()) {
        eprintln!("Cannot serve the board: {error}");
        std::process::exit(1);
    }
    println!("ratio runs the Farm every {} seconds", CYCLE.as_secs());
    loop {
        let snapshot = shared
            .controls
            .lock()
            .expect("controls lock")
            .snapshot(&settings);
        match run_once(
            &qbt,
            &prowlarr,
            &apps,
            &trackers,
            &Links::new(TORRENTS),
            &settings,
            &snapshot,
            &mut state,
            now(),
        ) {
            Ok(board) => {
                let current = shared
                    .controls
                    .lock()
                    .expect("controls lock")
                    .snapshot(&settings);
                let mut board = board;
                board["controls"] = serde_json::to_value(current).unwrap_or(Value::Null);
                *shared.board.lock().expect("board lock") = board;
            }
            Err(error) => {
                println!("Cannot run the Farm: {error}");
                let mut board = shared.board.lock().expect("board lock");
                board["history"] = serde_json::to_value(&state.daily).unwrap_or(Value::Null);
                board["controls"] = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
            }
        }
        if let Err(error) = state::write_json(Path::new(STATE), &state) {
            println!("{error}");
        }
        let _ = woken.recv_timeout(CYCLE);
        while woken.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use farm::fakes::*;
    use tracker_config::test_helpers::clear_all_tracker_env;

    fn settings() -> Settings {
        clear_all_tracker_env();
        unsafe {
            std::env::set_var("TRACKER_0_NAME", "alpha");
            std::env::set_var("TRACKER_0_URL", "https://alpha.example.org");
            std::env::set_var("TRACKER_0_API_KEY", "secret123");
            std::env::set_var("TRACKER_0_PROWLARR_INDEXER_IDS", "3");
            std::env::set_var("TRACKER_0_FARM_ENABLED", "true");
            std::env::set_var("TRACKER_0_CROSS_SEED_ENABLED", "true");
            std::env::set_var("TRACKER_0_RATIO_HOLD", "true");
            std::env::set_var("TRACKER_0_CATEGORY", "alpha");
        }

        let _ = TrackerRegistry::get();

        Settings {
            tracker: "alpha".into(),
            hold_indexers: vec!["3".into()],
            cross_seed_key: "key".into(),
            farm_size: 100.0 * GB,
            floor: 2.0,
        }
    }

    #[test]
    fn a_run_reads_the_account_and_records_the_day() {
        let qbt = FakeQbt::default();
        let mut t = torrent("A", farm::FARM);
        t.tracker = "https://public.example/announce".into();
        *qbt.torrents.borrow_mut() = vec![t];
        let tracker = FakeTracker {
            account: Some(clients::Account {
                uploaded: 300,
                downloaded: 100,
                allowed: true,
                ..Default::default()
            }),
        };
        let mut state = State::default();
        let controls =
            Controls::load(Path::new("/nonexistent/controls.json")).snapshot(&settings());
        let board = run_once(
            &qbt,
            &FakeProwlarr::default(),
            &[],
            &[&tracker],
            &FakeDisk::default(),
            &settings(),
            &controls,
            &mut state,
            1_800_000_000.0,
        )
        .unwrap();
        assert_eq!(3.0, board["account"]["ratio"]);
        assert!(!state.paused);
        assert!(state.transfers.contains_key("a"));
        assert_eq!(1, state.daily.len());
        assert_eq!(0, board["seeds"]);
    }

    #[test]
    fn a_failed_profile_read_keeps_the_last_account_on_the_board() {
        let qbt = FakeQbt::default();
        let read = FakeTracker {
            account: Some(clients::Account {
                uploaded: 300,
                downloaded: 100,
                allowed: true,
                ..Default::default()
            }),
        };
        let mut state = State::default();
        let controls =
            Controls::load(Path::new("/nonexistent/controls.json")).snapshot(&settings());
        let run = |tracker: &FakeTracker, state: &mut State, now: f64| {
            run_once(
                &qbt,
                &FakeProwlarr::default(),
                &[],
                &[tracker],
                &FakeDisk::default(),
                &settings(),
                &controls,
                state,
                now,
            )
            .unwrap()
        };
        run(&read, &mut state, 1_800_000_000.0);
        let board = run(&FakeTracker::default(), &mut state, 1_800_000_060.0);
        assert_eq!(3.0, board["account"]["ratio"]);
        assert!(state.paused);
    }
}
