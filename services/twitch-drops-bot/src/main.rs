mod bot;
mod channel;
mod http;
mod message;
mod miner;
mod offers;
mod page;
#[cfg(test)]
mod tests;

use bot::Handler;
use channel::Channel;
use jiff::Timestamp;
use miner::Miner;
use offers::Offers;
use page::Page;
use serenity::all::{Client, GatewayIntents, UserId};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{env, process, thread};
use tiny_http::{Response, Server};

const DISCORD: &str = "https://discord.com/api/v10";
const INTERVAL: Duration = Duration::from_secs(60);
const PORT: u16 = 8000;
const STALE: i64 = 15 * 60;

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

fn serve(last: Arc<AtomicI64>, mut page: Page) -> Result<(), String> {
    let server = Server::http(format!("0.0.0.0:{PORT}"))
        .map_err(|error| format!("Cannot listen on port {PORT}: {error}"))?;
    thread::spawn(move || {
        for request in server.incoming_requests() {
            if let Some(response) = page.answer(request.url()) {
                let _ = request.respond(response);
                continue;
            }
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

fn watch(offers: &Mutex<Offers>, last: &AtomicI64) {
    loop {
        let refreshed = offers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .refresh(Timestamp::now().as_second());
        match refreshed {
            Ok(count) => {
                println!("Read Twitch Drops Miner, {count} game(s) offered so far");
                last.store(Timestamp::now().as_second(), Ordering::Relaxed);
            }
            Err(error) => println!("Cannot refresh: {error}"),
        }
        thread::sleep(INTERVAL);
    }
}

async fn run() -> Result<(), String> {
    let token = required("TWITCH_DROPS_BOT_TOKEN")?;
    let channel = Channel::new(DISCORD, &token, id("TWITCH_DROPS_BOT_CHANNEL_ID")?);
    let admin = UserId::new(id("TWITCH_DROPS_BOT_ADMIN_ID")?);
    let url = required("TWITCH_DROPS_MINER_URL")?;
    let password = env::var("TWITCH_DROPS_MINER_PASSWORD").unwrap_or_default();
    let miner = || Miner::new(&url, password.trim());
    let path = PathBuf::from("/state/state.json");
    let page = Page {
        miner: miner(),
        path: path.clone(),
    };
    let offers = Arc::new(Mutex::new(Offers::open(miner(), channel, path)?));
    let last = Arc::new(AtomicI64::new(0));
    serve(Arc::clone(&last), page)?;
    let handler = Handler {
        admin,
        offers: Arc::clone(&offers),
    };
    let mut client = Client::builder(&token, GatewayIntents::empty())
        .event_handler(handler)
        .await
        .map_err(|error| error.to_string())?;
    thread::spawn(move || watch(&offers, &last));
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
