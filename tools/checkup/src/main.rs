mod arr;
mod cross_seed;
mod menu;
mod nas;
mod table;

use std::{env, process};

const USAGE: &str = "Usage: checkup radarr|sonarr|cross-seed";

fn main() {
    let result = match env::args().nth(1).as_deref() {
        Some("radarr") => arr::run(arr::Kind::Radarr),
        Some("sonarr") => arr::run(arr::Kind::Sonarr),
        Some("cross-seed") => cross_seed::run(),
        _ => Err(USAGE.into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}
