mod accounts;
mod activity;
mod agenda;
mod alerts;
mod api;
mod apps;
mod arr;
mod aurral;
mod beszel;
mod health;
mod hiding;
mod idle;
mod jellyfin;
mod kavita;
mod keeper;
mod lazylibrarian;
mod ldap;
mod nyaa;
mod proposal;
mod scene;
mod seerr;
mod shelver;
mod trash;
mod upgrades;
mod watching;

use agenda::Agenda;
use api::Http;
use apps::App;
use jiff::ZonedDateTime;
use keeper::Keeper;
use std::time::{Duration, SystemTime};
use std::{env, fs, process, thread};

const STALE: Duration = Duration::from_secs(49 * 3600);
const HEARTBEAT: &str = "/tmp/heartbeat";
const DISCORD_POSTS: &str = "http://discord-posts:8000/api";

fn healthy(last_pass: Option<SystemTime>, now: SystemTime) -> bool {
    last_pass
        .and_then(|time| now.duration_since(time).ok())
        .is_some_and(|age| age < STALE)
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
    let apps = apps::apps(|name| env::var(name).ok());
    if apps.is_empty() {
        eprintln!("No app to keep: set the API key of an app in .env");
        process::exit(1);
    }
    let directory = apps::directory(|name| env::var(name).ok());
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
    let trash = keeper::trash_of(&apps, env::var("ADMIN_BOT_TOKEN").ok());
    if trash.is_none() {
        println!("No trash proposals: set JELLYFIN_API_KEY and SEERR_API_KEY in .env");
    }
    let health: Vec<(health::Watch, &Http, Http)> = apps
        .iter()
        .filter_map(|app| match app {
            App::Arr(arr, api, Some(webhook)) => Some((arr.name, api, webhook)),
            App::Prowlarr(api, Some(webhook)) => Some(("Prowlarr", api, webhook)),
            _ => None,
        })
        .map(|(name, api, webhook)| {
            let discord = Http {
                base: webhook.clone(),
                header: None,
            };
            (health::Watch::new(name), api, discord)
        })
        .collect();
    if apps
        .iter()
        .any(|app| matches!(app, App::Arr(_, _, None) | App::Prowlarr(_, None)))
    {
        println!(
            "No webhook for the alerts: set DISCORD_ALERTS_WEBHOOK_ID and DISCORD_ALERTS_WEBHOOK_TOKEN in .env"
        );
    }
    let mut keeper = Keeper {
        apps: &apps,
        directory,
        nyaa_only: apps::nyaa_only(|name| env::var(name).ok()),
        jellyfin,
        discord: Http {
            base: DISCORD_POSTS.into(),
            header: None,
        },
        trash,
        health,
        agenda: Agenda::new(&ZonedDateTime::now()),
        last_hiding_error: None,
        last_trash_error: None,
    };
    loop {
        let (failed, accounts) = keeper.pass();
        if !failed && let Err(error) = fs::write(HEARTBEAT, b"ok") {
            eprintln!("Cannot write the heartbeat: {error}");
        }
        let next = agenda::next_pass(failed, &ZonedDateTime::now()).unwrap_or_else(|error| {
            eprintln!("Cannot plan the next pass: {error}");
            process::exit(1);
        });
        println!("Next pass at {next}");
        loop {
            keeper.turn(accounts.as_deref());
            match agenda::nap(&ZonedDateTime::now(), &next) {
                Some(nap) => thread::sleep(nap),
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_needs_a_recent_pass() {
        let now = SystemTime::now();
        assert!(!healthy(None, now));
        assert!(healthy(Some(now - Duration::from_secs(48 * 3600)), now));
        assert!(!healthy(Some(now - STALE), now));
    }
}
