mod bot;
mod grabs;
mod message;
mod sources;
#[cfg(test)]
mod tests;
mod trash;

use bot::Handler;
use common::discord::{self, Channel};
use common::qbittorrent::Client as Qbittorrent;
use grabs::Grabs;
use jiff::Timestamp;
use serenity::all::{Client, GatewayIntents, UserId};
use sources::{Arr, Http};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{env, process, thread};
use tiny_http::{Response, Server};
use trash::Jellyfin;

const INTERVAL: Duration = Duration::from_secs(30);
const PORT: u16 = 8000;
const STALE: i64 = 5 * 60;

pub type Live = Mutex<Grabs<Http, Channel>>;

fn required(name: &str) -> Result<String, String> {
    let value = env::var(name).unwrap_or_default().trim().to_string();
    if value.is_empty() {
        Err(format!("{name} is empty in .env"))
    } else {
        Ok(value)
    }
}

fn id(name: &str) -> Result<u64, String> {
    required(name)?
        .parse()
        .ok()
        .filter(|id| *id != 0)
        .ok_or(format!("{name} must be an id of Discord"))
}

fn healthy(last: i64, now: i64) -> bool {
    now - last < STALE
}

fn serve(last: Arc<AtomicI64>) -> Result<(), String> {
    let server = Server::http(format!("0.0.0.0:{PORT}"))
        .map_err(|error| format!("Cannot listen on port {PORT}: {error}"))?;
    thread::spawn(move || {
        for request in server.incoming_requests() {
            let healthy = healthy(last.load(Ordering::Relaxed), Timestamp::now().as_second());
            let (code, body) = match request.url() {
                "/health" if healthy => (200, "ok"),
                "/health" => (503, "no recent refresh"),
                _ => (404, "not found"),
            };
            let _ = request.respond(Response::from_string(body).with_status_code(code));
        }
    });
    Ok(())
}

fn watch(grabs: &Live, last: &AtomicI64) {
    loop {
        let mut live = grabs.lock().unwrap_or_else(PoisonError::into_inner);
        match live.refresh(Timestamp::now().as_second()) {
            Ok(()) => last.store(Timestamp::now().as_second(), Ordering::Relaxed),
            Err(error) => println!("Cannot refresh: {error}"),
        }
        if let Err(error) = live.report(Timestamp::now().as_second()) {
            println!("Cannot post the report: {error}");
        }
        drop(live);
        thread::sleep(INTERVAL);
    }
}

fn sources() -> Result<Http, String> {
    let arr = |url: &str, key: &str| -> Result<Arr, String> {
        Ok(Arr {
            url: url.into(),
            key: required(key)?,
        })
    };
    Ok(Http::new(
        arr("http://radarr:7878", "RADARR_API_KEY")?,
        arr("http://sonarr:8989", "SONARR_API_KEY")?,
        Qbittorrent::new(
            "http://gluetun:8080",
            &required("QBITTORRENT_USER")?,
            &required("QBITTORRENT_PASSWORD")?,
        ),
        "http://ratio:8000".into(),
    ))
}

async fn run() -> Result<(), String> {
    let token = required("ADMIN_BOT_TOKEN")?;
    let channel = Channel::new(discord::API, &token, id("ADMIN_BOT_CHANNEL_ID")?);
    let admin = UserId::new(id("ADMIN_BOT_ADMIN_ID")?);
    let path = PathBuf::from("/state/state.json");
    let mut grabs = Grabs::open(sources()?, channel, path)?;
    grabs.auto = env::var("AUTO_LAUNCH").is_ok_and(|value| value == "true");
    let grabs = Arc::new(Mutex::new(grabs));
    let last = Arc::new(AtomicI64::new(Timestamp::now().as_second()));
    serve(Arc::clone(&last))?;
    let handler = Handler {
        admin,
        grabs: Arc::clone(&grabs),
        jellyfin: Arc::new(Jellyfin::new(
            &required("JELLYFIN_URL")?,
            &required("JELLYFIN_API_KEY")?,
        )),
    };
    let mut client = Client::builder(&token, GatewayIntents::empty())
        .event_handler(handler)
        .await
        .map_err(|error| error.to_string())?;
    thread::spawn(move || watch(&grabs, &last));
    client.start().await.map_err(|error| error.to_string())
}

fn answers() -> bool {
    ureq::get(format!("http://127.0.0.1:{PORT}/health"))
        .call()
        .is_ok()
}

#[tokio::main]
async fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        process::exit(if answers() { 0 } else { 1 });
    }
    if let Err(error) = run().await {
        eprintln!("{error}");
        process::exit(1);
    }
}
