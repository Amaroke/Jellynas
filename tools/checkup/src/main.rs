mod arr;
mod aurral;
mod cross_seed;
mod lazylibrarian;
mod menu;
mod nas;
mod report;
mod table;

use std::{env, process};

const USAGE: &str = "Usage: checkup all|radarr|sonarr|lazylibrarian|aurral|cross-seed";
const APPS: [&str; 5] = ["radarr", "sonarr", "lazylibrarian", "aurral", "cross-seed"];

fn check(app: &str) -> Result<(), String> {
    match app {
        "radarr" => arr::run(arr::Kind::Radarr),
        "sonarr" => arr::run(arr::Kind::Sonarr),
        "lazylibrarian" => lazylibrarian::run(),
        "aurral" => aurral::run(),
        "cross-seed" => cross_seed::run(),
        _ => Err(USAGE.into()),
    }
}

fn all() -> Result<(), String> {
    for app in APPS {
        println!("\n==================== {app} ====================");
        if let Err(error) = check(app) {
            println!("{error}");
        }
    }
    Ok(())
}

fn main() {
    let result = match env::args().nth(1).as_deref() {
        Some("all") | None => all(),
        Some(app) => check(app),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}
