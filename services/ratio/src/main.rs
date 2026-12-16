mod clients;
mod credit;
mod farm;
mod http;
mod ledger;
mod links;
mod priority;
mod sources;
mod state;
mod trackers;
mod unblock;

use clients::{Indexers, Profile, Prowlarr, QBittorrent, Qbt, Tracker};
use credit::Sources;
use farm::{TRACKER_CALLS, Torrents};
use links::{Disk, Links, TORRENTS};
use serde_json::{Value, json};
use sources::{Library, Lldap};
use state::{Controls, GB, Settings, Snapshot, State, of_tracker};
use std::env;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use unblock::{Apps, PROWLARR_URL, Servarr};

const STATE: &str = "/state/state.json";
const CONTROLS: &str = "/state/controls.json";
const CYCLE: Duration = Duration::from_secs(60);
const RADARR_URL: &str = "http://radarr:7878";
const SONARR_URL: &str = "http://sonarr:8989";
const FILING: f64 = 3600.0;
const ANSWER_WITHIN: Duration = Duration::from_secs(25);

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
    let sites = trackers::from_env(&env::vars().collect(), positive("RATIO_FLOOR", 2.0))
        .unwrap_or_else(|error| {
            eprintln!("{error}");
            std::process::exit(1);
        });
    Settings {
        sites,
        cross_seed_key: read("CROSS_SEED_API_KEY"),
        farm_size: positive("RATIO_MAX_SIZE_GB", 100.0) * GB,
    }
}

fn credit_clients() -> Result<Option<(Lldap, Library)>, String> {
    let (password, seerr) = (read("LLDAP_RATIO_PASSWORD"), read("SEERR_API_KEY"));
    if password.is_empty() || seerr.is_empty() {
        return Ok(None);
    }
    let library = Library::new(
        (RADARR_URL, &read("RADARR_API_KEY")),
        (SONARR_URL, &read("SONARR_API_KEY")),
        (&read("SEERR_URL"), &seerr),
    )?;
    Ok(Some((Lldap::new("http://lldap:17170", &password), library)))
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
    sources: Option<&Sources>,
    base: &Settings,
    controls: &Snapshot,
    state: &mut State,
    now: f64,
) -> Result<Value, String> {
    let settings = base.with(controls);
    farm::prepare(qbt, &settings)?;
    let mut accounts = vec![];
    for (site, tracker) in settings.sites.iter().zip(trackers) {
        if site.by_hand() {
            accounts.push(None);
            continue;
        }
        tracker.allow(TRACKER_CALLS);
        let standing = state.trackers.entry(site.name.clone()).or_default();
        if standing.tally.take().is_some() {
            standing.shown_account = None;
            standing.received.clear();
            standing.uploaded.clear();
        }
        let account = ledger::read_account(site, *tracker, standing, now);
        if let Some(read) = &account {
            standing.shown_account = Some(read.clone());
        }
        farm::weigh_floor(site, standing, account.as_ref());
        accounts.push(account);
    }
    let mut torrents = listed(qbt)?;
    ledger::record(qbt, state, &torrents, &settings, now);
    ledger::report(state, now);
    for (site, account) in settings.sites.iter().zip(&mut accounts) {
        if !site.by_hand() {
            continue;
        }
        let totals = controls.totals.get(&of_tracker("totals", &site.name));
        *account = ledger::count_by_hand(state, &settings, &torrents, site, totals);
        let standing = state.trackers.entry(site.name.clone()).or_default();
        standing.shown_account = account.clone();
        farm::weigh_floor(site, standing, account.as_ref());
    }
    if let Some(sources) = sources {
        credit::pass(
            state, sources, &settings, controls, &torrents, &accounts, now,
        );
    }
    for (site, account) in settings.sites.iter().zip(&accounts) {
        let standing = state.trackers.entry(site.name.clone()).or_default();
        let hold = standing.paused;
        if let Err(error) = farm::use_prowlarr(standing, |standing| {
            farm::hold(prowlarr, site, standing, hold)
        }) {
            println!("Cannot reach Prowlarr: {error}");
        }
        let answers = account.is_some() && !site.by_hand();
        unblock::lift(apps, site, answers, now);
    }
    for site in &settings.sites {
        let standing = state.trackers.entry(site.name.clone()).or_default();
        let wanted = priority::of(
            standing.shown_account.as_ref(),
            site.floor,
            standing.priority,
        );
        if let Err(error) = farm::use_prowlarr(standing, |standing| {
            priority::rank(prowlarr, site, standing, wanted)
        }) {
            println!("Cannot reach Prowlarr: {error}");
        }
    }
    let filing = now - state.filed_at >= FILING;
    if filing {
        farm::file_library(qbt, disk, &settings, state, &mut torrents)?;
        state.filed_at = now;
    }
    if controls.on("clean_public") {
        farm::clean_public(qbt, &settings, state, &mut torrents)?;
    }
    farm::tag(qbt, &torrents)?;
    let torrents = listed(qbt)?;
    let farmed = torrents
        .values()
        .filter(|t| t.category == farm::FARM)
        .map(|t| &t.hash);
    if filing || !farmed.eq(state.farm_disk.keys()) {
        state.farm_disk = ledger::farm_disk(qbt, disk, &torrents);
    }
    for (site, account) in settings.sites.iter().zip(&accounts) {
        let seeds = ledger::seeded_on(state, &settings, &torrents, site);
        let standing = state.trackers.entry(site.name.clone()).or_default();
        ledger::record_day(standing, site.floor, seeds, account.as_ref(), now);
    }
    Ok(ledger::board_of(state, &settings, controls, &torrents, now))
}

enum Order {
    Wake,
    Credit {
        account: String,
        back: bool,
        reply: Sender<f64>,
    },
}

struct Shared {
    board: Mutex<Value>,
    controls: Mutex<Controls>,
    settings: Settings,
    wake: Mutex<Sender<Order>>,
}

fn obey(state: &mut State, order: Order) -> bool {
    let Order::Credit {
        account,
        back,
        reply,
    } = order
    else {
        return true;
    };
    let moved = if back {
        credit::take_back(&mut state.credit, &account)
    } else {
        credit::hand(&mut state.credit, &account)
    };
    let gb = ledger::gigabytes(moved);
    let done = if back {
        format!("{account} takes back {gb:.2} GB from the Admin")
    } else {
        format!("{account} is disabled, {gb:.2} GB go back to the Admin")
    };
    match state::write_json(Path::new(STATE), state) {
        Ok(()) => println!("Credit: {done}"),
        Err(error) => println!("Credit: {done}, but {error}"),
    }
    let _ = reply.send(gb);
    false
}

fn credit_order(shared: &Shared, mut request: tiny_http::Request, back: bool) {
    let mut body = String::new();
    let _ = request.as_reader().read_to_string(&mut body);
    let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let account = asked["account"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    if account.is_empty() {
        answer(request, 400, &json!({"error": "no account"}));
        return;
    }
    let (reply, replied) = mpsc::channel();
    let order = Order::Credit {
        account: account.clone(),
        back,
        reply,
    };
    let _ = shared.wake.lock().expect("wake lock").send(order);
    match replied.recv_timeout(ANSWER_WITHIN) {
        Ok(gb) => answer(request, 200, &json!({"account": account, "credit_gb": gb})),
        Err(_) => answer(
            request,
            503,
            &json!({"error": "the Credit is busy, try again"}),
        ),
    }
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
            let snapshot = controls.snapshot(&shared.settings);
            drop(controls);
            let mut board = shared.board.lock().expect("board lock");
            if let Some(totals) = snapshot.totals.get(name) {
                let settings = shared.settings.with(&snapshot);
                for (site, tracker) in settings
                    .sites
                    .iter()
                    .zip(board["trackers"].as_array_mut().into_iter().flatten())
                {
                    if of_tracker("totals", &site.name) == name {
                        ledger::show_entry(tracker, site, totals);
                    }
                }
            }
            let snapshot = json!(snapshot);
            board["controls"] = snapshot.clone();
            drop(board);
            let _ = shared.wake.lock().expect("wake lock").send(Order::Wake);
            answer(request, 200, &snapshot);
        }
        (tiny_http::Method::Post, "/credit/disable") => credit_order(shared, request, false),
        (tiny_http::Method::Post, "/credit/enable") => credit_order(shared, request, true),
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
    let clients = (|| -> Result<_, String> {
        Ok((
            QBittorrent::new(
                "http://gluetun:8080",
                &read("QBITTORRENT_USER"),
                &read("QBITTORRENT_PASSWORD"),
            )?,
            Prowlarr::new(PROWLARR_URL, &read("PROWLARR_API_KEY"), proxy.as_deref())?,
            settings
                .sites
                .iter()
                .map(|site| Profile::new(&site.display, &site.url, &site.key, proxy.as_deref()))
                .collect::<Result<Vec<_>, _>>()?,
        ))
    })();
    let (qbt, prowlarr, profiles) = clients.unwrap_or_else(|error| {
        eprintln!("Cannot set up the clients: {error}");
        std::process::exit(1);
    });
    let servarrs: Vec<Servarr> = [
        ("Prowlarr", PROWLARR_URL, "PROWLARR_API_KEY"),
        ("Radarr", RADARR_URL, "RADARR_API_KEY"),
        ("Sonarr", SONARR_URL, "SONARR_API_KEY"),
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
    let trackers: Vec<&dyn Tracker> = profiles.iter().map(|p| p as &dyn Tracker).collect();
    let credit = credit_clients().unwrap_or_else(|error| {
        eprintln!("Cannot set up the clients: {error}");
        std::process::exit(1);
    });
    if credit.is_none() {
        println!("No LLDAP_RATIO_PASSWORD or SEERR_API_KEY in .env, the Credit stays off");
    }
    let sources = credit.as_ref().map(|(accounts, requesters)| Sources {
        accounts,
        requesters,
    });
    let first = settings.sites.first().map(|site| site.name.as_str());
    let mut state = state::load_state(Path::new(STATE), first).unwrap_or_else(|error| {
        eprintln!("{error}");
        std::process::exit(1);
    });
    let controls = Controls::load(Path::new(CONTROLS), &settings);
    let snapshot = controls.snapshot(&settings);
    let (wake, woken): (Sender<Order>, Receiver<Order>) = mpsc::channel();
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
    let names: Vec<&str> = settings.sites.iter().map(|s| s.display.as_str()).collect();
    println!(
        "ratio runs the Farm every {} seconds for the trackers: {}",
        CYCLE.as_secs(),
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    );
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
            sources.as_ref(),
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
                ledger::show_entries(&mut board, &settings.with(&current), &current, &state);
                board["controls"] = serde_json::to_value(current).unwrap_or(Value::Null);
                *shared.board.lock().expect("board lock") = board;
            }
            Err(error) => {
                println!("Cannot run the Farm: {error}");
                let waiting = ledger::waiting_board(&state, &settings.with(&snapshot), &snapshot);
                let mut board = shared.board.lock().expect("board lock");
                board["trackers"] = waiting["trackers"].clone();
                board["credit"] = waiting["credit"].clone();
                ledger::show_entries(&mut board, &settings.with(&snapshot), &snapshot, &state);
                board["controls"] = serde_json::to_value(&snapshot).unwrap_or(Value::Null);
            }
        }
        if let Err(error) = state::write_json(Path::new(STATE), &state) {
            println!("{error}");
        }
        let until = Instant::now() + CYCLE;
        while let Ok(order) = woken.recv_timeout(until.saturating_duration_since(Instant::now())) {
            if obey(&mut state, order) {
                break;
            }
        }
        while let Ok(order) = woken.try_recv() {
            obey(&mut state, order);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use farm::fakes::*;

    fn reading(uploaded: i64, downloaded: i64) -> FakeTracker {
        FakeTracker {
            account: Some(clients::Account {
                uploaded,
                downloaded,
                allowed: true,
                ..Default::default()
            }),
        }
    }

    fn snapshot(settings: &Settings) -> Snapshot {
        Controls::load(Path::new("/nonexistent/controls.json"), settings).snapshot(settings)
    }

    fn two_trackers() -> Settings {
        let mut settings = settings();
        let mut beta = state::fakes::site("beta");
        beta.indexers = vec!["9".into()];
        settings.sites.push(beta);
        settings
    }

    #[test]
    fn a_run_reads_each_account_and_records_each_day() {
        let qbt = FakeQbt::default();
        let mut seed = torrent("A", farm::FARM);
        seed.tracker = ANNOUNCE.into();
        *qbt.torrents.borrow_mut() = vec![seed];
        let settings = two_trackers();
        let (alpha, beta) = (reading(300, 100), reading(100, 100));
        let prowlarr = FakeProwlarr::default();
        let mut state = State::default();
        let board = run_once(
            &qbt,
            &prowlarr,
            &[],
            &[&alpha, &beta],
            &FakeDisk::default(),
            None,
            &settings,
            &snapshot(&settings),
            &mut state,
            1_800_000_000.0,
        )
        .unwrap();
        assert_eq!(3.0, board["trackers"][0]["account"]["ratio"]);
        assert_eq!(1, board["trackers"][0]["seeds"]);
        assert_eq!(1.0, board["trackers"][1]["account"]["ratio"]);
        assert_eq!(0, board["trackers"][1]["seeds"]);
        assert!(!state.trackers["alpha"].paused);
        assert!(state.trackers["beta"].paused);
        assert_eq!(
            vec![
                ("3".to_string(), false, None),
                ("9".to_string(), true, None)
            ],
            *prowlarr.holds.borrow()
        );
        assert_eq!(
            vec![("3".to_string(), 8), ("9".to_string(), priority::LAST)],
            *prowlarr.ranks.borrow()
        );
        assert_eq!(8, board["trackers"][0]["priority"]);
        assert_eq!(priority::LAST, board["trackers"][1]["priority"]);
        assert!(state.transfers.contains_key("a"));
        assert_eq!(1, state.trackers["alpha"].daily.len());
        assert_eq!(1, state.trackers["beta"].daily.len());
    }

    #[test]
    fn a_run_without_trackers_still_runs_the_farm() {
        let qbt = FakeQbt::default();
        *qbt.torrents.borrow_mut() = vec![torrent("A", farm::FARM)];
        let mut settings = settings();
        settings.sites.clear();
        let mut state = State::default();
        let board = run_once(
            &qbt,
            &FakeProwlarr::default(),
            &[],
            &[],
            &FakeDisk::default(),
            None,
            &settings,
            &snapshot(&settings),
            &mut state,
            1_800_000_000.0,
        )
        .unwrap();
        assert_eq!(json!([]), board["trackers"]);
        assert!(state.transfers.contains_key("a"));
    }

    #[test]
    fn a_failed_profile_read_keeps_the_last_account_on_the_board() {
        let qbt = FakeQbt::default();
        let read = reading(300, 100);
        let mut state = State::default();
        let settings = settings();
        let controls = snapshot(&settings);
        let run = |tracker: &FakeTracker, state: &mut State, now: f64| {
            run_once(
                &qbt,
                &FakeProwlarr::default(),
                &[],
                &[tracker],
                &FakeDisk::default(),
                None,
                &settings,
                &controls,
                state,
                now,
            )
            .unwrap()
        };
        run(&read, &mut state, 1_800_000_000.0);
        let board = run(&FakeTracker::default(), &mut state, 1_800_000_060.0);
        assert_eq!(3.0, board["trackers"][0]["account"]["ratio"]);
        assert!(state.trackers["alpha"].paused);
    }

    #[test]
    fn a_tracker_without_a_key_lives_on_the_totals_entered_by_hand() {
        let folder = tempfile::tempdir().unwrap();
        let qbt = FakeQbt::default();
        let mut settings = settings();
        settings.sites[0].key.clear();
        let mut controls = Controls::load(&folder.path().join("controls.json"), &settings);
        let mut state = State::default();
        let app = unblock::fakes::FakeApp {
            held: vec![json!({"name": "Alpha (Prowlarr)"})],
            ..Default::default()
        };
        let run = |settings: &Settings, controls: &Controls, state: &mut State| {
            run_once(
                &qbt,
                &FakeProwlarr::default(),
                &[&app],
                &[&FakeTracker::default()],
                &FakeDisk::default(),
                None,
                settings,
                &controls.snapshot(settings),
                state,
                1_800_000_000.0,
            )
            .unwrap()
        };
        let board = run(&settings, &controls, &mut state);
        assert_eq!(true, board["trackers"][0]["by_hand"]);
        assert_eq!(Value::Null, board["trackers"][0]["account"]["ratio"]);
        assert!(state.trackers["alpha"].paused);
        let entry = json!({"uploaded_gb": 300, "downloaded_gb": 100});
        controls.change("totals:alpha", &entry).unwrap();
        let entered = controls.snapshot(&settings);
        let mut waiting = ledger::waiting_board(&state, &settings, &entered);
        ledger::show_entries(&mut waiting, &settings, &entered, &state);
        assert_eq!(3.0, waiting["trackers"][0]["account"]["ratio"]);
        let board = run(&settings, &controls, &mut state);
        assert_eq!(3.0, board["trackers"][0]["account"]["ratio"]);
        assert!(!state.trackers["alpha"].paused);
        assert!(app.tested.borrow().is_empty());
        settings.sites[0].key = "key".into();
        let board = run(&settings, &controls, &mut state);
        assert_eq!(Value::Null, board["trackers"][0]["account"]["ratio"]);
        assert!(state.trackers["alpha"].paused);
    }

    #[test]
    fn a_run_weighs_a_new_farm_torrent_by_its_own_files() {
        let mut cross = torrent("A", farm::FARM);
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        cross.size = 5 * state::GB as i64;
        let qbt = FakeQbt {
            files: [("a".to_string(), vec!["linked.mkv".to_string()])].into(),
            ..FakeQbt::default()
        };
        *qbt.torrents.borrow_mut() = vec![cross];
        let disk = FakeDisk {
            files: [(
                "/data/torrents/cross-seed/Alpha/linked.mkv".to_string(),
                DiskFile {
                    inode: (1, 1),
                    links: 2,
                    size: 5,
                },
            )]
            .into(),
            ..FakeDisk::default()
        };
        let mut settings = settings();
        settings.sites.clear();
        let mut state = State {
            filed_at: 1_800_000_000.0,
            ..State::default()
        };
        let board = run_once(
            &qbt,
            &FakeProwlarr::default(),
            &[],
            &[],
            &disk,
            None,
            &settings,
            &snapshot(&settings),
            &mut state,
            1_800_000_060.0,
        )
        .unwrap();
        assert_eq!(0.0, board["farm"]["slices"][0]["gb"]);
    }
}
