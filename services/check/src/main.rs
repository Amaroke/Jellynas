mod api;
mod arr;
mod audio;
mod aurral;
mod farm;
mod input;
mod lazylibrarian;
mod logs;
mod nas;
mod recycled;
mod report;
mod slskd;
mod upstream;

use api::{Api, Http, Key, reach, torrents};
use arr::Kind;
use jiff::Timestamp;
use report::Report;
use std::io::Read;
use std::path::Path;
use std::time::SystemTime;
use std::{env, io, process};

const USAGE: &str = "Usage: check radarr|sonarr|lazylibrarian|aurral|nas|farm < facts
       check repair-aurral|clean-slskd
       check api radarr|sonarr|prowlarr|lazylibrarian|aurral|discord-posts|ratio METHOD PATH [JSON|-]";
const LIBRARY: &str = "/data/media/aurral";
const AURRAL_SCAN_CACHE: &str = "/cache/aurral-scan.json";
const MEDIA: &str = "/data/media";
const UPS: &str = "http://ups:8000";
const SOULSEEK: &str = "/data/torrents/soulseek";
const QBITTORRENT: &str = "http://gluetun:8080";

fn http(app: &str) -> Result<Http, String> {
    let (base, variable) = match app {
        "radarr" => ("http://radarr:7878", "RADARR_API_KEY"),
        "sonarr" => ("http://sonarr:8989", "SONARR_API_KEY"),
        "prowlarr" => ("http://prowlarr:9696", "PROWLARR_API_KEY"),
        "lazylibrarian" => ("http://lazylibrarian:5299", "LAZYLIBRARIAN_API_KEY"),
        "aurral" => ("", "AURRAL_API_KEY"),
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
    let base = if app == "aurral" {
        let domain = env::var("DOMAIN").map_err(|_| "DOMAIN is not set in .env")?;
        let port = env::var("CADDY_HTTPS_PORT").unwrap_or_else(|_| "443".into());
        format!("https://aurral.{domain}:{port}/api")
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

fn check(app: &str) -> Result<(), String> {
    let mut text = String::new();
    io::stdin()
        .read_to_string(&mut text)
        .map_err(|error| error.to_string())?;
    let input = input::parse(&text);
    let now = Timestamp::now();
    let mut report = Report::default();
    if app == "nas" {
        let ups = Http {
            base: UPS.into(),
            key: Key::None,
        };
        report.fact("health", nas::health(&input, ups.get("/status"), now));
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

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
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
        _ => Err(USAGE.into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        process::exit(1);
    }
}
