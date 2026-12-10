mod accounts;
mod activity;
mod alerts;
mod api;
mod arr;
mod aurral;
mod beszel;
mod hiding;
mod idle;
mod jellyfin;
mod kavita;
mod lazylibrarian;
mod ldap;
mod prowlarr;
mod seerr;
mod shelver;
mod trash;
mod watching;

use accounts::{Account, Directory, PRIVATE_ROOT};
use api::{Api, Http};
use jiff::civil::{Date, Time, Weekday, time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};
use std::{env, fs, process, thread};
use watching::Watching;

const PASS_AT: Time = time(4, 45, 0, 0);
const HOUSEKEEPING_AT: Time = time(1, 0, 0, 0);
const STALE: Duration = Duration::from_secs(49 * 3600);
const HEARTBEAT: &str = "/tmp/heartbeat";
const RETRY: i64 = 30;
const HIDING_EVERY: Duration = Duration::from_secs(60);
const SHELVING_EVERY: Duration = Duration::from_secs(15 * 60);
const TRASH_EVERY: Duration = Duration::from_secs(5 * 60);
const UPGRADE_EVERY: Duration = Duration::from_secs(5 * 60);
const EMPTYING_AT: Time = time(3, 0, 0, 0);
const EMPTYING_RETRY: Duration = Duration::from_secs(60 * 60);
const IDLE_STATE: &str = "/state/idle.json";
const UPGRADES_STATE: &str = "/state/upgrades.json";
const AURRAL_DATABASE: &str = "/sources/aurral/aurral.db";
const AUTHELIA_DATABASE: &str = "/sources/authelia/db.sqlite3";
const DISCORD_POSTS: &str = "http://discord-posts:8000/api";

enum App {
    Jellyfin(Http, Option<Watching>),
    Kavita(Http, String),
    Arr(arr::Arr, Http, Option<String>),
    Prowlarr(Http, Option<String>),
    Aurral(Http),
    Seerr(Http),
    LazyLibrarian(Http),
    Beszel(beszel::Beszel),
}

impl App {
    fn name(&self) -> &'static str {
        match self {
            App::Jellyfin(..) => "Jellyfin",
            App::Kavita(..) => "Kavita",
            App::Arr(arr, ..) => arr.name,
            App::Prowlarr(..) => "Prowlarr",
            App::Aurral(_) => "Aurral",
            App::Seerr(_) => "Seerr",
            App::LazyLibrarian(_) => "LazyLibrarian",
            App::Beszel(_) => "Beszel",
        }
    }

    fn enforce(&self, every: Option<&[Account]>) -> Result<usize, String> {
        let active: Option<Vec<Account>> = every.map(|accounts| {
            accounts
                .iter()
                .filter(|account| !account.disabled)
                .cloned()
                .collect()
        });
        let known = active.as_deref();
        let accounts = known.unwrap_or_default();
        match self {
            App::Jellyfin(api, watching) => {
                let settings = jellyfin::enforce(api, every.unwrap_or_default());
                let playbacks = match (watching, known) {
                    (Some(watching), Some(accounts)) => watching::enforce(api, accounts, watching),
                    (Some(_), None) => Err("cannot tell the Friends without the Accounts".into()),
                    (None, _) => Ok(0),
                };
                both(settings, playbacks)
            }
            App::Kavita(api, authority) => kavita::enforce(api, accounts, authority),
            App::Arr(arr, api, webhook) => {
                let settings = arr::enforce(arr, api, accounts);
                let alerts = match webhook {
                    Some(webhook) => alerts::enforce(arr.name, api, webhook),
                    None => Ok(0),
                };
                both(settings, alerts)
            }
            App::Prowlarr(api, Some(_)) => alerts::retire("Prowlarr", api),
            App::Prowlarr(_, None) => Ok(0),
            App::Aurral(api) => aurral::enforce(api),
            App::Seerr(api) => seerr::enforce(api),
            App::LazyLibrarian(api) => lazylibrarian::enforce(api),
            App::Beszel(beszel) => beszel.enforce(),
        }
    }

    fn search(&self) -> Result<(), String> {
        match self {
            App::Arr(arr, api, _) => arr::search_missing(arr, api),
            _ => Ok(()),
        }
    }

    fn upgrade(&self, ledger: &mut Map<String, Value>, now: &str) -> Result<(), String> {
        let App::Arr(arr, api, _) = self else {
            return Ok(());
        };
        let book = ledger.entry(arr.name).or_insert_with(|| json!({}));
        if !book.is_object() {
            *book = json!({});
        }
        let book = book.as_object_mut().expect("an object");
        arr::search_upgrade(arr, api, book, now, roll())
    }

    fn housekeep(&self) -> Result<(), String> {
        match self {
            App::Arr(arr, api, _) => arr::housekeep(arr.name, api, arr.daily),
            App::Prowlarr(api, _) => arr::housekeep("Prowlarr", api, &prowlarr::DAILY),
            _ => Ok(()),
        }
    }
}

fn both(first: Result<usize, String>, second: Result<usize, String>) -> Result<usize, String> {
    match (first, second) {
        (Ok(first), Ok(second)) => Ok(first + second),
        (Err(error), Ok(_)) | (Ok(_), Err(error)) => Err(error),
        (Err(first), Err(second)) => Err(format!("{first}, {second}")),
    }
}

fn alerts_webhook(vars: impl Fn(&str) -> Option<String>) -> Option<String> {
    let read = |name: &str| {
        vars(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    match (
        read("DISCORD_ALERTS_WEBHOOK_ID"),
        read("DISCORD_ALERTS_WEBHOOK_TOKEN"),
    ) {
        (Some(id), Some(token)) => Some(alerts::webhook(&id, &token)),
        _ => None,
    }
}

fn apps(vars: impl Fn(&str) -> Option<String>) -> Vec<App> {
    let read = |name: &str| {
        vars(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let mut apps = vec![];
    let port = read("CADDY_HTTPS_PORT").unwrap_or_else(|| "443".into());
    let alerts = alerts_webhook(&vars);
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("JELLYFIN_API_KEY")) {
        let base = format!("https://jellyfin.{domain}:{port}");
        let watching = match (
            read("DISCORD_PLAYBACK_WEBHOOK_ID"),
            read("DISCORD_PLAYBACK_WEBHOOK_TOKEN"),
        ) {
            (Some(id), Some(token)) => Some(Watching::new(&id, &token, &base)),
            _ => None,
        };
        apps.push(App::Jellyfin(
            Http {
                base,
                header: Some(("Authorization", format!("MediaBrowser Token=\"{key}\""))),
            },
            watching,
        ));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("KAVITA_API_KEY")) {
        apps.push(App::Kavita(
            Http {
                base: format!("https://kavita.{domain}:{port}/api"),
                header: Some(("x-api-key", key)),
            },
            format!("https://auth.{domain}:{port}"),
        ));
    }
    for (arr, base, variable) in [
        (arr::radarr(), "http://radarr:7878/api/v3", "RADARR_API_KEY"),
        (arr::sonarr(), "http://sonarr:8989/api/v3", "SONARR_API_KEY"),
    ] {
        if let Some(key) = read(variable) {
            let api = Http {
                base: base.into(),
                header: Some(("X-Api-Key", key)),
            };
            apps.push(App::Arr(arr, api, alerts.clone()));
        }
    }
    if let Some(key) = read("PROWLARR_API_KEY") {
        apps.push(App::Prowlarr(
            Http {
                base: "http://prowlarr:9696/api/v1".into(),
                header: Some(("X-Api-Key", key)),
            },
            alerts.clone(),
        ));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("AURRAL_API_KEY")) {
        apps.push(App::Aurral(Http {
            base: format!("https://aurral.{domain}:{port}/api"),
            header: Some(("X-Api-Key", key)),
        }));
    }
    if let (Some(domain), Some(key)) = (read("DOMAIN"), read("SEERR_API_KEY")) {
        apps.push(App::Seerr(Http {
            base: format!("https://seerr.{domain}:{port}/api/v1"),
            header: Some(("X-Api-Key", key)),
        }));
    }
    if let Some(key) = read("LAZYLIBRARIAN_API_KEY") {
        apps.push(App::LazyLibrarian(Http {
            base: format!("http://lazylibrarian:5299/api?apikey={key}"),
            header: None,
        }));
    }
    if let (Some(email), Some(password), Some(id), Some(token)) = (
        read("BESZEL_EMAIL"),
        read("BESZEL_PASSWORD"),
        read("DISCORD_ALERTS_WEBHOOK_ID"),
        read("DISCORD_ALERTS_WEBHOOK_TOKEN"),
    ) {
        apps.push(App::Beszel(beszel::Beszel {
            base: "http://beszel:8090/api".into(),
            email,
            password,
            webhook: beszel::webhook(&id, &token),
            disk: read("BESZEL_DISK_ALERT_PERCENT"),
            temperature: read("BESZEL_TEMPERATURE_ALERT_CELSIUS"),
            memory: read("BESZEL_MEMORY_ALERT_PERCENT"),
        }));
    }
    apps
}

fn directory(vars: impl Fn(&str) -> Option<String>) -> Option<Directory> {
    vars("LLDAP_POLICY_PASSWORD")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|password| Directory {
            base: "http://lldap:17170".into(),
            ldap: "lldap:3890".into(),
            base_dn: "dc=jellynas".into(),
            password,
        })
}

fn day(time: Timestamp) -> Date {
    time.to_zoned_datetime(TimeZone::system()).date()
}

fn activity(apps: &[App]) -> Result<HashMap<String, Date>, String> {
    let missing: Vec<&str> = ["Jellyfin", "Kavita", "Seerr"]
        .into_iter()
        .filter(|name| !apps.iter().any(|app| app.name() == *name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "no API key for {}, its activity would be missed",
            missing.join(", ")
        ));
    }
    let mut found = vec![];
    for app in apps {
        match app {
            App::Jellyfin(api, _) => found.extend(activity::jellyfin(api)?),
            App::Kavita(api, _) => found.extend(activity::kavita(api)?),
            App::Seerr(api) => found.extend(activity::seerr(api)?),
            _ => {}
        }
    }
    found.extend(activity::aurral(Path::new(AURRAL_DATABASE))?);
    found.extend(activity::authelia(Path::new(AUTHELIA_DATABASE))?);
    let mut seen: HashMap<String, Date> = HashMap::new();
    for (name, time) in found {
        let day = day(time);
        seen.entry(name)
            .and_modify(|last| *last = (*last).max(day))
            .or_insert(day);
    }
    Ok(seen)
}

fn idle_accounts(directory: &Directory, apps: &[App], discord: &Http) -> Result<usize, String> {
    let members: Vec<idle::Member> = directory
        .accounts()?
        .into_iter()
        .map(|account| idle::Member {
            created: account.created.map(day),
            id: account.id,
            name: account.name,
            admin: account.admin,
            disabled: account.disabled,
        })
        .collect();
    let seen = activity(apps)?;
    let path = Path::new(IDLE_STATE);
    let mut state = idle::load(path)?;
    idle::save(path, &state)?;
    let world = idle::World {
        directory,
        aurral: apps.iter().find_map(|app| match app {
            App::Aurral(api) => Some(api as &dyn Api),
            _ => None,
        }),
        jellyfin: apps.iter().find_map(|app| match app {
            App::Jellyfin(api, _) => Some(api as &dyn Api),
            _ => None,
        }),
        discord,
    };
    let today = ZonedDateTime::now().date();
    let outcome = idle::pass(&world, &members, &seen, &mut state, today);
    idle::save(path, &state)?;
    outcome
}

fn private_accounts(directory: &Directory) -> Result<Vec<Account>, String> {
    let accounts = directory.accounts()?;
    if !accounts.iter().any(|account| account.admin) {
        eprintln!("No Account of jellynas_users belongs to jellynas_admins in lldap");
    }
    accounts::shelve(Path::new(PRIVATE_ROOT), &accounts)?;
    Ok(accounts)
}

fn healthy(last_pass: Option<SystemTime>, now: SystemTime) -> bool {
    last_pass
        .and_then(|time| now.duration_since(time).ok())
        .is_some_and(|age| age < STALE)
}

fn next_pass(failed: bool, now: &ZonedDateTime) -> Result<ZonedDateTime, String> {
    if failed {
        return now
            .checked_add(jiff::Span::new().seconds(RETRY))
            .map_err(|error| error.to_string());
    }
    let today = now
        .with()
        .time(PASS_AT)
        .build()
        .map_err(|error| error.to_string())?;
    if today > *now {
        return Ok(today);
    }
    now.tomorrow()
        .and_then(|day| day.with().time(PASS_AT).build())
        .map_err(|error| error.to_string())
}

fn due(done: Option<Date>, now: &ZonedDateTime, at: Time) -> bool {
    now.time() >= at && done != Some(now.date())
}

fn housekept_at_start(now: &ZonedDateTime) -> Option<Date> {
    due(None, now, HOUSEKEEPING_AT).then(|| now.date())
}

fn roll() -> usize {
    let seed = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    usize::try_from(RandomState::new().hash_one(seed) >> 1).unwrap_or_default()
}

fn load_ledger(path: &Path) -> Map<String, Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

fn save_ledger(path: &Path, ledger: &mut Map<String, Value>, now: &str) -> Result<(), String> {
    ledger.insert("updated".into(), json!(now));
    let text = serde_json::to_string_pretty(ledger).map_err(|error| error.to_string())?;
    fs::write(path, text + "\n").map_err(|error| format!("{}: {error}", path.display()))
}

fn news(
    what: &str,
    last: &mut Option<String>,
    outcome: Result<usize, String>,
) -> Option<Result<String, String>> {
    match outcome {
        Ok(changed) => {
            *last = None;
            (changed > 0).then(|| Ok(format!("{what}: made {changed} changes")))
        }
        Err(error) if last.as_ref() == Some(&error) => None,
        Err(error) => {
            *last = Some(error.clone());
            Some(Err(format!("Cannot keep the {what}: {error}")))
        }
    }
}

fn hiding_news(
    last: &mut Option<String>,
    outcome: Result<usize, String>,
) -> Option<Result<String, String>> {
    news("hidden items of Jellyfin", last, outcome)
}

fn tell(news: Option<Result<String, String>>) {
    match news {
        Some(Ok(news)) => println!("{news}"),
        Some(Err(error)) => eprintln!("{error}"),
        None => {}
    }
}

fn keep_hidden(api: Option<&Http>, last: &mut Option<String>) {
    tell(api.and_then(|api| hiding_news(last, hiding::sync(api))));
}

struct Trash {
    jellyfin: Http,
    seerr: Http,
    radarr: Option<Http>,
    sonarr: Option<Http>,
    discord: Option<Http>,
}

impl Trash {
    fn world(&self) -> trash::World<'_> {
        trash::World {
            jellyfin: &self.jellyfin,
            seerr: &self.seerr,
            radarr: self.radarr.as_ref().map(|api| api as &dyn Api),
            sonarr: self.sonarr.as_ref().map(|api| api as &dyn Api),
            discord: self.discord.as_ref().map(|api| api as &dyn Api),
        }
    }
}

fn trash_of(apps: &[App], alerts: Option<String>) -> Option<Trash> {
    let mut found = Trash {
        jellyfin: apps.iter().find_map(|app| match app {
            App::Jellyfin(api, _) => Some(api.clone()),
            _ => None,
        })?,
        seerr: apps.iter().find_map(|app| match app {
            App::Seerr(api) => Some(api.clone()),
            _ => None,
        })?,
        radarr: None,
        sonarr: None,
        discord: alerts.map(|base| Http { base, header: None }),
    };
    for app in apps {
        if let App::Arr(arr, api, _) = app {
            match arr.name {
                "Radarr" => found.radarr = Some(api.clone()),
                _ => found.sonarr = Some(api.clone()),
            }
        }
    }
    Some(found)
}

fn emptying_due(done: Option<Date>, now: &ZonedDateTime) -> bool {
    now.weekday() == Weekday::Sunday && due(done, now, EMPTYING_AT)
}

fn emptied_at_start(now: &ZonedDateTime) -> Option<Date> {
    emptying_due(None, now).then(|| now.date())
}

fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        let last_pass = fs::metadata(HEARTBEAT)
            .and_then(|meta| meta.modified())
            .ok();
        process::exit(if healthy(last_pass, SystemTime::now()) {
            0
        } else {
            1
        });
    }
    let apps = apps(|name| env::var(name).ok());
    if apps.is_empty() {
        eprintln!("No app to keep: set the API key of an app in .env");
        process::exit(1);
    }
    let directory = directory(|name| env::var(name).ok());
    let names: Vec<&str> = apps.iter().map(App::name).collect();
    println!("Keeping the settings of {}", names.join(", "));
    if apps.iter().any(|app| matches!(app, App::Jellyfin(_, None))) {
        println!(
            "No webhook for the Playbacks: set DISCORD_PLAYBACK_WEBHOOK_ID and DISCORD_PLAYBACK_WEBHOOK_TOKEN in .env"
        );
    }
    let jellyfin = apps.iter().find_map(|app| match app {
        App::Jellyfin(api, _) => Some(api),
        _ => None,
    });
    let mut last_hiding_error = None;
    let trash = trash_of(&apps, alerts_webhook(|name| env::var(name).ok()));
    if trash.is_none() {
        println!("No trash proposals: set JELLYFIN_API_KEY and SEERR_API_KEY in .env");
    }
    let mut last_trash_error = None;
    let mut trashed: Option<Instant> = None;
    let mut emptied = emptied_at_start(&ZonedDateTime::now());
    let mut emptying: Option<Instant> = None;
    let health = apps.iter().find_map(|app| match app {
        App::Prowlarr(api, Some(webhook)) => Some((
            api,
            Http {
                base: webhook.clone(),
                header: None,
            },
        )),
        _ => None,
    });
    let mut watch = prowlarr::Watch::default();
    if apps
        .iter()
        .any(|app| matches!(app, App::Arr(_, _, None) | App::Prowlarr(_, None)))
    {
        println!(
            "No webhook for the alerts: set DISCORD_ALERTS_WEBHOOK_ID and DISCORD_ALERTS_WEBHOOK_TOKEN in .env"
        );
    }
    let mut searched = Some(ZonedDateTime::now().date());
    let mut idled: Option<Date> = None;
    let mut shelved: Option<Instant> = None;
    let mut upgraded: Option<Instant> = None;
    let mut housekept = housekept_at_start(&ZonedDateTime::now());
    let discord = Http {
        base: DISCORD_POSTS.into(),
        header: None,
    };
    loop {
        let mut failed = false;
        let today = ZonedDateTime::now().date();
        if let Some(directory) = &directory
            && idled != Some(today)
        {
            match idle_accounts(directory, &apps, &discord) {
                Ok(_) => idled = Some(today),
                Err(error) => eprintln!("Cannot keep the idle Accounts: {error}"),
            }
        }
        let accounts = match &directory {
            Some(directory) => match private_accounts(directory) {
                Ok(accounts) => Some(accounts),
                Err(error) => {
                    eprintln!("Cannot prepare the private libraries: {error}");
                    failed = true;
                    None
                }
            },
            None => Some(vec![]),
        };
        for app in &apps {
            if let Err(error) = app.enforce(accounts.as_deref()) {
                eprintln!("Cannot keep the settings of {}: {error}", app.name());
                failed = true;
            }
        }
        if searched != Some(today) {
            for app in &apps {
                if let Err(error) = app.search() {
                    eprintln!("Cannot search the missing items of {}: {error}", app.name());
                }
            }
            searched = Some(today);
        }
        if !failed && let Err(error) = fs::write(HEARTBEAT, b"ok") {
            eprintln!("Cannot write the heartbeat: {error}");
        }
        let now = ZonedDateTime::now();
        let next = next_pass(failed, &now).unwrap_or_else(|error| {
            eprintln!("Cannot plan the next pass: {error}");
            process::exit(1);
        });
        println!("Next pass at {next}");
        loop {
            keep_hidden(jellyfin, &mut last_hiding_error);
            if let Some((api, discord)) = &health {
                watch.tend(*api, discord, Instant::now());
            }
            if shelved.is_none_or(|last| last.elapsed() >= SHELVING_EVERY) {
                shelver::shelve();
                shelved = Some(Instant::now());
            }
            if upgraded.is_none_or(|last| last.elapsed() >= UPGRADE_EVERY) {
                let path = Path::new(UPGRADES_STATE);
                let mut ledger = load_ledger(path);
                let now = Timestamp::now().to_string();
                for app in &apps {
                    if let Err(error) = app.upgrade(&mut ledger, &now) {
                        eprintln!("Cannot search an upgrade of {}: {error}", app.name());
                    }
                }
                if let Err(error) = save_ledger(path, &mut ledger, &now) {
                    eprintln!("Cannot save the upgrades: {error}");
                }
                upgraded = Some(Instant::now());
            }
            let now = ZonedDateTime::now();
            if let Some(trash) = &trash {
                if trashed.is_none_or(|last| last.elapsed() >= TRASH_EVERY) {
                    tell(news(
                        "trash proposals",
                        &mut last_trash_error,
                        trash::sync(&trash.world()),
                    ));
                    trashed = Some(Instant::now());
                }
                if emptying_due(emptied, &now)
                    && emptying.is_none_or(|last| last.elapsed() >= EMPTYING_RETRY)
                {
                    match trash::empty(&trash.world()) {
                        Ok(removed) => {
                            println!("Trash: removed {removed} approved items");
                            emptied = Some(now.date());
                        }
                        Err(error) => eprintln!("Cannot empty the trash: {error}"),
                    }
                    emptying = Some(Instant::now());
                }
            }
            if due(housekept, &now, HOUSEKEEPING_AT) {
                for app in &apps {
                    if let Err(error) = app.housekeep() {
                        eprintln!("Cannot start the daily tasks of {}: {error}", app.name());
                    }
                }
                housekept = Some(now.date());
            }
            let left =
                Duration::try_from(ZonedDateTime::now().duration_until(&next)).unwrap_or_default();
            if left.is_zero() {
                break;
            }
            thread::sleep(left.min(HIDING_EVERY));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    fn secret(api: &Http) -> Option<&str> {
        api.header.as_ref().map(|(_, value)| value.as_str())
    }

    #[test]
    fn the_activity_is_not_read_without_every_app_that_records_it() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("CADDY_HTTPS_PORT", "50000"),
            ("JELLYFIN_API_KEY", "j"),
            ("KAVITA_API_KEY", "k"),
        ]));
        let error = activity(&found).unwrap_err();
        assert!(error.contains("Seerr"), "{error}");
    }

    #[test]
    fn every_app_with_a_key_is_kept() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("CADDY_HTTPS_PORT", "50000"),
            ("JELLYFIN_API_KEY", "j"),
            ("DISCORD_PLAYBACK_WEBHOOK_ID", "w"),
            ("DISCORD_PLAYBACK_WEBHOOK_TOKEN", "t"),
            ("KAVITA_API_KEY", "k"),
            ("RADARR_API_KEY", "r"),
            ("SONARR_API_KEY", "s"),
            ("PROWLARR_API_KEY", "p"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
            ("AURRAL_API_KEY", "a"),
            ("SEERR_API_KEY", "e"),
            ("LAZYLIBRARIAN_API_KEY", "l"),
            ("BESZEL_EMAIL", "admin@example.org"),
            ("BESZEL_PASSWORD", "b"),
            ("BESZEL_DISK_ALERT_PERCENT", "90"),
            ("BESZEL_MEMORY_ALERT_PERCENT", ""),
        ]));
        let names: Vec<&str> = found.iter().map(App::name).collect();
        let expected = [
            "Jellyfin",
            "Kavita",
            "Radarr",
            "Sonarr",
            "Prowlarr",
            "Aurral",
            "Seerr",
            "LazyLibrarian",
            "Beszel",
        ];
        assert_eq!(expected.to_vec(), names);
        let App::Jellyfin(api, watching) = &found[0] else {
            panic!("Jellyfin comes first")
        };
        let watching = watching.as_ref().unwrap();
        assert_eq!("https://discord.com/api/webhooks/w/t", watching.webhook);
        assert_eq!("https://jellyfin.example.org:50000", watching.server);
        assert_eq!("https://jellyfin.example.org:50000", api.base);
        assert_eq!(Some("MediaBrowser Token=\"j\""), secret(api));
        let App::Kavita(api, authority) = &found[1] else {
            panic!("Kavita comes second")
        };
        assert_eq!("https://kavita.example.org:50000/api", api.base);
        assert_eq!(Some("k"), secret(api));
        assert_eq!("https://auth.example.org:50000", authority);
        let hook = "https://discord.com/api/webhooks/1/secret";
        let App::Arr(_, api, alerts) = &found[2] else {
            panic!("Radarr comes third")
        };
        assert_eq!("http://radarr:7878/api/v3", api.base);
        assert_eq!(Some("r"), secret(api));
        assert_eq!(Some(hook), alerts.as_deref());
        let App::Prowlarr(api, alerts) = &found[4] else {
            panic!("Prowlarr comes fifth")
        };
        assert_eq!("http://prowlarr:9696/api/v1", api.base);
        assert_eq!(Some("p"), secret(api));
        assert_eq!(Some(hook), alerts.as_deref());
        let App::Aurral(api) = &found[5] else {
            panic!("Aurral comes sixth")
        };
        assert_eq!("https://aurral.example.org:50000/api", api.base);
        assert_eq!(Some("a"), secret(api));
        let App::Seerr(api) = &found[6] else {
            panic!("Seerr comes seventh")
        };
        assert_eq!("https://seerr.example.org:50000/api/v1", api.base);
        assert_eq!(Some("e"), secret(api));
        let App::LazyLibrarian(api) = &found[7] else {
            panic!("LazyLibrarian comes eighth")
        };
        assert_eq!("http://lazylibrarian:5299/api?apikey=l", api.base);
        assert_eq!(None, secret(api));
        let App::Beszel(beszel) = &found[8] else {
            panic!("Beszel comes ninth")
        };
        assert_eq!("http://beszel:8090/api", beszel.base);
        assert_eq!("discord://secret@1", beszel.webhook);
        assert_eq!(Some("90"), beszel.disk.as_deref());
        assert_eq!(None, beszel.memory);
    }

    #[test]
    fn an_app_without_a_key_is_skipped() {
        let found = apps(vars(&[("DOMAIN", "example.org"), ("SONARR_API_KEY", " ")]));
        assert!(found.is_empty());
    }

    #[test]
    fn prowlarr_without_the_alerts_webhook_keeps_nothing() {
        let found = apps(vars(&[("PROWLARR_API_KEY", "p"), ("RADARR_API_KEY", "r")]));
        let names: Vec<&str> = found.iter().map(App::name).collect();
        assert_eq!(vec!["Radarr", "Prowlarr"], names);
        assert_eq!(Ok(0), found[1].enforce(Some(&[])));
    }

    #[test]
    fn beszel_needs_the_alerts_webhook() {
        let found = apps(vars(&[("BESZEL_EMAIL", "e"), ("BESZEL_PASSWORD", "p")]));
        assert!(found.is_empty());
    }

    #[test]
    fn jellyfin_defaults_to_the_https_port() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
        ]));
        let App::Jellyfin(api, watching) = &found[0] else {
            panic!("Jellyfin is kept")
        };
        assert_eq!("https://jellyfin.example.org:443", api.base);
        assert!(watching.is_none());
    }

    #[test]
    fn the_private_libraries_need_the_password_of_policy_in_lldap() {
        assert!(directory(vars(&[("LLDAP_POLICY_PASSWORD", " ")])).is_none());
        let found = directory(vars(&[("LLDAP_POLICY_PASSWORD", "p")])).unwrap();
        assert_eq!("http://lldap:17170", found.base);
        assert_eq!("lldap:3890", found.ldap);
        assert_eq!("dc=jellynas", found.base_dn);
        assert_eq!("p", found.password);
    }

    #[test]
    fn hiding_speaks_only_when_something_changed() {
        let mut last = None;
        assert_eq!(None, hiding_news(&mut last, Ok(0)));
        assert_eq!(
            Some(Ok("hidden items of Jellyfin: made 2 changes".to_string())),
            hiding_news(&mut last, Ok(2))
        );
    }

    #[test]
    fn a_hiding_error_is_told_once_until_it_changes() {
        let mut last = None;
        let told = Some(Err(
            "Cannot keep the hidden items of Jellyfin: down".to_string()
        ));
        assert_eq!(told, hiding_news(&mut last, Err("down".into())));
        assert_eq!(None, hiding_news(&mut last, Err("down".into())));
        assert_eq!(None, hiding_news(&mut last, Ok(0)));
        assert_eq!(told, hiding_news(&mut last, Err("down".into())));
    }

    #[test]
    fn health_needs_a_recent_pass() {
        let now = SystemTime::now();
        assert!(!healthy(None, now));
        assert!(healthy(Some(now - Duration::from_secs(48 * 3600)), now));
        assert!(!healthy(Some(now - STALE), now));
    }

    fn at(moment: &str) -> ZonedDateTime {
        moment.parse().unwrap()
    }

    #[test]
    fn a_pass_before_a_quarter_to_five_waits_for_the_same_night() {
        assert_eq!(
            at("2026-11-21T04:45:00+01:00[Europe/Paris]"),
            next_pass(false, &at("2026-11-21T01:00:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn a_pass_from_a_quarter_to_five_waits_for_the_next_night() {
        assert_eq!(
            at("2026-11-22T04:45:00+01:00[Europe/Paris]"),
            next_pass(false, &at("2026-11-21T04:45:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn the_upgrades_are_kept_between_turns() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("upgrades.json");
        assert!(load_ledger(&path).is_empty());
        let mut ledger = Map::new();
        ledger.insert(
            "Sonarr".into(),
            json!({"todo": {"episode 1": "Anime S01E01"}}),
        );
        save_ledger(&path, &mut ledger, "2026-12-10T16:00:00Z").unwrap();
        let loaded = load_ledger(&path);
        assert_eq!(json!("Anime S01E01"), loaded["Sonarr"]["todo"]["episode 1"]);
        assert_eq!(json!("2026-12-10T16:00:00Z"), loaded["updated"]);
    }

    #[test]
    fn the_housekeeping_is_due_once_a_night_from_one_oclock() {
        let night = at("2026-11-21T01:00:00+01:00[Europe/Paris]");
        assert!(due(None, &night, HOUSEKEEPING_AT));
        assert!(!due(Some(night.date()), &night, HOUSEKEEPING_AT));
        let before = at("2026-11-21T00:59:00+01:00[Europe/Paris]");
        assert!(!due(None, &before, HOUSEKEEPING_AT));
        let yesterday = at("2026-11-20T01:00:00+01:00[Europe/Paris]").date();
        assert!(due(Some(yesterday), &night, HOUSEKEEPING_AT));
    }

    #[test]
    fn a_start_in_the_day_waits_for_the_next_night_to_housekeep() {
        let afternoon = at("2026-11-21T14:00:00+01:00[Europe/Paris]");
        let done = housekept_at_start(&afternoon);
        assert!(!due(done, &afternoon, HOUSEKEEPING_AT));
        let after_midnight = at("2026-11-21T00:30:00+01:00[Europe/Paris]");
        let done = housekept_at_start(&after_midnight);
        assert!(due(
            done,
            &at("2026-11-21T01:00:00+01:00[Europe/Paris]"),
            HOUSEKEEPING_AT
        ));
    }

    #[test]
    fn a_failed_pass_tries_again_half_a_minute_later() {
        assert_eq!(
            at("2026-11-21T15:10:30+01:00[Europe/Paris]"),
            next_pass(true, &at("2026-11-21T15:10:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn the_pass_keeps_local_time_across_a_change_of_hour() {
        assert_eq!(
            at("2026-03-29T04:45:00+02:00[Europe/Paris]"),
            next_pass(false, &at("2026-03-28T12:00:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn the_trash_is_emptied_once_on_sunday_from_three_oclock() {
        let sunday = at("2026-12-13T03:00:00+01:00[Europe/Paris]");
        assert!(emptying_due(None, &sunday));
        assert!(!emptying_due(Some(sunday.date()), &sunday));
        assert!(!emptying_due(
            None,
            &at("2026-12-13T02:59:00+01:00[Europe/Paris]")
        ));
        assert!(!emptying_due(
            None,
            &at("2026-12-12T03:00:00+01:00[Europe/Paris]")
        ));
    }

    #[test]
    fn a_start_on_sunday_after_three_waits_for_the_next_sunday_to_empty() {
        let afternoon = at("2026-12-13T14:00:00+01:00[Europe/Paris]");
        assert!(!emptying_due(emptied_at_start(&afternoon), &afternoon));
        let night = at("2026-12-13T01:00:00+01:00[Europe/Paris]");
        assert!(emptying_due(
            emptied_at_start(&night),
            &at("2026-12-13T03:00:00+01:00[Europe/Paris]")
        ));
    }

    #[test]
    fn the_trash_needs_jellyfin_and_seerr() {
        let only_jellyfin = vars(&[("DOMAIN", "example.org"), ("JELLYFIN_API_KEY", "j")]);
        assert!(trash_of(&apps(only_jellyfin), None).is_none());
        let every = vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
            ("SEERR_API_KEY", "e"),
            ("RADARR_API_KEY", "r"),
            ("SONARR_API_KEY", "s"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
        ]);
        let found = trash_of(&apps(&every), alerts_webhook(&every)).unwrap();
        assert_eq!("https://seerr.example.org:443/api/v1", found.seerr.base);
        assert_eq!(Some("r"), found.radarr.as_ref().and_then(secret));
        assert_eq!(Some("s"), found.sonarr.as_ref().and_then(secret));
        assert_eq!(
            Some("https://discord.com/api/webhooks/1/secret"),
            found.discord.as_ref().map(|api| api.base.as_str())
        );
    }

    #[test]
    fn the_trash_tells_the_admin_without_radarr_or_sonarr() {
        let some = vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
            ("SEERR_API_KEY", "e"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
        ]);
        let found = trash_of(&apps(&some), alerts_webhook(&some)).unwrap();
        assert!(found.radarr.is_none());
        assert!(found.discord.is_some());
    }
}
