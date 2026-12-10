mod api;
mod arr;
mod audio;
mod aurral;
mod farm;
mod gather;
mod input;
mod lazylibrarian;
mod logs;
mod nas;
mod recycled;
mod report;
mod slskd;
mod upstream;
mod verify;

use api::{Api, Http, Key, reach, torrents};
use arr::Kind;
use jiff::Timestamp;
use report::Report;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, SystemTime};
use std::{env, io, process};

const USAGE: &str = "Usage: check radarr|sonarr|lazylibrarian|aurral
       check nas|farm < facts
       check repair-aurral|clean-slskd
       check verify roots
       check verify < devices
       check api radarr|sonarr|prowlarr|lazylibrarian|aurral|seerr|discord-posts|ratio METHOD PATH [JSON|-]";
const LIBRARY: &str = "/data/media/aurral";
const AURRAL_SCAN_CACHE: &str = "/cache/aurral-scan.json";
const MEDIA: &str = "/data/media";
const UPS: &str = "http://ups:8000";
const RECYCLARR: &str = "http://recyclarr:7982";
const SOULSEEK: &str = "/data/torrents/soulseek";
const QBITTORRENT: &str = "http://gluetun:8080";
const DOCKER: &str = "http://check-socket-proxy:2375";
const CLONE: &str = "/clone";
const FACTS: &str = "/facts";
const JELLYFIN_DATABASE: &str = "/facts/jellyfin/jellyfin.db";
const AURRAL_DATABASE: &str = "/facts/aurral/aurral.db";

fn http(app: &str) -> Result<Http, String> {
    let (base, variable) = match app {
        "radarr" => ("http://radarr:7878", "RADARR_API_KEY"),
        "sonarr" => ("http://sonarr:8989", "SONARR_API_KEY"),
        "prowlarr" => ("http://prowlarr:9696", "PROWLARR_API_KEY"),
        "lazylibrarian" => ("http://lazylibrarian:5299", "LAZYLIBRARIAN_API_KEY"),
        "aurral" => ("", "AURRAL_API_KEY"),
        "seerr" => ("", "SEERR_API_KEY"),
        "discord-posts" => {
            return Ok(Http {
                base: "http://discord-posts:8000".into(),
                key: Key::None,
            });
        }
        "ratio" => {
            return Ok(Http {
                base: "http://ratio:8000".into(),
                key: Key::None,
            });
        }
        _ => return Err(format!("Unknown app {app}")),
    };
    let base = if base.is_empty() {
        let domain = env::var("DOMAIN").map_err(|_| "DOMAIN is not set in .env")?;
        let port = env::var("CADDY_HTTPS_PORT").unwrap_or_else(|_| "443".into());
        let path = if app == "aurral" { "/api" } else { "" };
        format!("https://{app}.{domain}:{port}{path}")
    } else {
        base.to_string()
    };
    let key = env::var(variable)
        .ok()
        .filter(|key| !key.is_empty())
        .ok_or(format!("{variable} is not set in .env"))?;
    Ok(Http {
        base,
        key: if app == "lazylibrarian" {
            Key::Query(key)
        } else {
            Key::Header(key)
        },
    })
}

fn piped() -> Result<input::Input, String> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    Ok(input::parse(&text))
}

fn gathered(app: &str, report: &mut Report, now: Timestamp) -> input::Input {
    let names: &[&str] = if app == "aurral" {
        &["aurral", "slskd", "gluetun"]
    } else {
        &[app, "prowlarr", "gluetun", "qbittorrent", "ratio"]
    };
    let docker = gather::Proxy(DOCKER.into());
    let mut input = input::Input::default();
    if let Err(error) = gather::containers(&docker, names, &mut input) {
        report.failed("Docker", &error);
    }
    for (name, error) in gather::logs(&docker, names, now, &mut input) {
        if input
            .states
            .get(&name)
            .is_some_and(|state| state != "missing")
        {
            report.failed(&format!("logs of {name}"), &error);
        }
    }
    match app {
        "radarr" | "sonarr" => {
            let database = Path::new(FACTS).join(app).join(format!("{app}.db"));
            input
                .indexers
                .insert(app.into(), gather::indexers(&database));
            input.audio = gather::audio(Path::new(JELLYFIN_DATABASE), app);
        }
        "aurral" => input.jobs = gather::jobs(Path::new(AURRAL_DATABASE)),
        _ => {}
    }
    input
}

fn check(app: &str) -> Result<(), String> {
    let now = Timestamp::now();
    let mut report = Report::default();
    let input = match app {
        "nas" | "farm" => piped()?,
        _ => gathered(app, &mut report, now),
    };
    if app == "nas" {
        let ups = Http {
            base: UPS.into(),
            key: Key::None,
        };
        let recyclarr = Http {
            base: RECYCLARR.into(),
            key: Key::Bearer(env::var("RECYCLARR_API_KEY").unwrap_or_default()),
        };
        let syncs = recyclarr.get("/api/v1/sync/jobs");
        report.fact(
            "health",
            nas::health(&input, ups.get("/status"), syncs, now),
        );
        let recycled = recycled::leftovers(Path::new(MEDIA));
        report.fact("leftovers", nas::leftovers(&input, recycled, now));
        return print(report, &input, app);
    }
    if app == "farm" {
        upstream::containers(&mut report, &input, &["ratio", "qbittorrent", "gluetun"]);
        let login = |name: &str| env::var(name).unwrap_or_default();
        let listed = torrents(
            QBITTORRENT,
            &login("QBITTORRENT_USER"),
            &login("QBITTORRENT_PASSWORD"),
        );
        farm::check(&mut report, &http("ratio")?, listed, &input);
        return print(report, &input, app);
    }
    if app == "aurral" {
        upstream::containers(&mut report, &input, &["aurral", "slskd", "gluetun"]);
        aurral::check(
            &mut report,
            &http(app)?,
            &input,
            Path::new(LIBRARY),
            Path::new(AURRAL_SCAN_CACHE),
        );
        report.fact(
            "slskdLeftovers",
            slskd::leftovers(Path::new(SOULSEEK), SystemTime::now(), false),
        );
        return print(report, &input, app);
    }
    let names = [app, "prowlarr", "gluetun", "qbittorrent", "ratio"];
    upstream::containers(&mut report, &input, &names);
    match app {
        "radarr" | "sonarr" => {
            let kind = if app == "radarr" {
                Kind::Radarr
            } else {
                Kind::Sonarr
            };
            let statuses = input.indexers.get(app).cloned().unwrap_or_default();
            arr::check(&mut report, &http(app)?, kind, now, &statuses);
            audio::quebec_only(&mut report, app, &input.audio);
        }
        _ => lazylibrarian::check(&mut report, &http(app)?, &input),
    }
    upstream::prowlarr(&mut report, &http("prowlarr")?, now);
    upstream::qbittorrent(
        &mut report,
        reach(&format!("{QBITTORRENT}/api/v2/app/version")),
    );
    upstream::ratio(&mut report, &input);
    upstream::query_limits(&mut report, &input);
    print(report, &input, app)
}

fn print(mut report: Report, input: &input::Input, app: &str) -> Result<(), String> {
    for (source, lines) in &input.logs {
        logs::summarize(&mut report, source, lines);
    }
    let out = report.into_json(app);
    println!(
        "{}",
        serde_json::to_string_pretty(&out).map_err(|error| error.to_string())?
    );
    Ok(())
}

fn call(args: &[String]) -> Result<(), String> {
    let [app, method, path, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut body = rest.first().cloned();
    if body.as_deref() == Some("-") {
        let mut text = String::new();
        io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| error.to_string())?;
        body = Some(text);
    }
    let (status, text) = http(app)?.call(method, path, body.as_deref())?;
    eprintln!("HTTP {status}");
    println!("{}", logs::mask(&text).0);
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("{app} answered {status}"))
    }
}

fn verified() -> Result<(), String> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    let seconds = env::var("VERIFY_HEALTH_TIMEOUT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(120);
    if verify::run(input::parse(&text).devices, Duration::from_secs(seconds)) {
        Ok(())
    } else {
        process::exit(1)
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let known = matches!(
        args.first().map(String::as_str),
        Some(
            "radarr"
                | "sonarr"
                | "lazylibrarian"
                | "aurral"
                | "nas"
                | "farm"
                | "repair-aurral"
                | "clean-slskd"
                | "api"
        )
    );
    let any_branch = env::var("CHECK_ANY_BRANCH").is_ok_and(|value| !value.is_empty());
    if known
        && !any_branch
        && let Err(error) = gather::clean_main(Path::new(CLONE))
    {
        eprintln!("{error}");
        process::exit(1);
    }
    let result = match args.first().map(String::as_str) {
        Some(app @ ("radarr" | "sonarr" | "lazylibrarian" | "aurral" | "nas" | "farm")) => {
            check(app)
        }
        Some("repair-aurral") => aurral::repair(Path::new(LIBRARY), Path::new(AURRAL_SCAN_CACHE))
            .map(|out| println!("{out:#}")),
        Some("clean-slskd") => {
            let out = slskd::leftovers(Path::new(SOULSEEK), SystemTime::now(), true);
            println!("{out:#}");
            Ok(())
        }
        Some("api") => call(&args[1..]),
        Some("verify") if args.get(1).map(String::as_str) == Some("roots") => {
            verify::roots().iter().for_each(|root| println!("{root}"));
            Ok(())
        }
        Some("verify") => verified(),
        _ => Err(USAGE.into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}
