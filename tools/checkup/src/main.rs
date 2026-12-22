mod arr;
mod aurral;
mod cross_seed;
mod diagnose;
mod farm;
mod lazylibrarian;
mod menu;
mod nas;
mod nas_health;
mod report;
mod seerr;
mod table;

use std::{env, process};

const USAGE: &str = "Usage: checkup all|radarr|sonarr|lazylibrarian|aurral|cross-seed|seerr|nas|farm|diagnose <container>";
const APPS: [&str; 8] = [
    "radarr",
    "sonarr",
    "lazylibrarian",
    "aurral",
    "cross-seed",
    "seerr",
    "nas",
    "farm",
];

fn check(app: &str) -> Result<(), String> {
    match app {
        "radarr" => arr::run(arr::Kind::Radarr),
        "sonarr" => arr::run(arr::Kind::Sonarr),
        "lazylibrarian" => lazylibrarian::run(),
        "aurral" => aurral::run(),
        "cross-seed" => cross_seed::run(),
        "seerr" => seerr::run(),
        "nas" => nas_health::run(),
        "farm" => farm::run(),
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
        Some("diagnose") => match env::args().nth(2) {
            Some(app) => diagnose::run(&app),
            None => Err(USAGE.into()),
        },
        Some(app) => check(app),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}
