mod app;
mod cards;
mod credit_post;
mod docker;
mod farm_post;
mod icons;
mod night;
mod recyclarr;
mod shutdown;
mod speeds;
mod stats;
mod web;
mod webhook;
mod widgets;

use app::App;
use common::health;
use docker::Docker;
use icons::Icons;
use shutdown::Shutdown;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::{env, process, thread};

const PORT: u16 = 8000;
const STATE: &str = "/state";
const WEB: &str = "/web";

#[tokio::main]
async fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        process::exit(if health::answers(PORT, "/healthz") {
            0
        } else {
            1
        });
    }
    let host =
        env::var("DOCKER_HOST").unwrap_or_else(|_| "tcp://dashboard-socket-proxy:2375".into());
    let state = PathBuf::from(STATE);
    let shutdown = Shutdown::load(state.join("shutdown.json")).unwrap_or_else(|error| {
        eprintln!("Cannot read the Shut down services: {error}");
        process::exit(1);
    });
    let app = Arc::new(App::new(
        Docker::new(&host),
        shutdown,
        Icons::new(state.join("icons")),
        PathBuf::from(WEB),
        widgets::Client::new(env::vars().collect()),
        state.join("speeds.json"),
    ));
    let watcher = app.clone();
    thread::spawn(move || watcher.watch());
    if let Some(poster) = farm_post::Poster::new(
        &env::var("DISCORD_FARM_WEBHOOK_ID").unwrap_or_default(),
        &env::var("DISCORD_FARM_WEBHOOK_TOKEN").unwrap_or_default(),
        state.join("farm-discord.json"),
    ) {
        let (wake, woken) = std::sync::mpsc::channel();
        app.listen_farm(wake);
        let farm = app.clone();
        thread::spawn(move || farm.post_farm(poster, woken));
    } else {
        println!("No Discord webhook for the Farm, the Farm board stays off Discord");
    }
    if let Some(poster) = credit_post::Poster::new(
        &env::var("DISCORD_CREDIT_WEBHOOK_ID").unwrap_or_default(),
        &env::var("DISCORD_CREDIT_WEBHOOK_TOKEN").unwrap_or_default(),
        state.join("credit-discord.json"),
    ) {
        let credit = app.clone();
        thread::spawn(move || credit.post_credit(poster));
    } else {
        println!("No Discord webhook for the Credit, the Credit message stays off Discord");
    }
    if let Some(poster) = recyclarr::Poster::new(
        &env::var("DISCORD_ALERTS_WEBHOOK_ID").unwrap_or_default(),
        &env::var("DISCORD_ALERTS_WEBHOOK_TOKEN").unwrap_or_default(),
        state.join("recyclarr-discord.txt"),
    ) {
        let recyclarr = app.clone();
        thread::spawn(move || recyclarr.post_recyclarr(poster));
    } else {
        println!("No Discord webhook for the alerts, the changes of Recyclarr stay off Discord");
    }
    let poller = app.clone();
    thread::spawn(move || poller.poll());
    let feeds = app.clone();
    thread::spawn(move || feeds.poll_feeds());
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", PORT))
        .await
        .unwrap_or_else(|error| {
            eprintln!("Cannot listen on port {PORT}: {error}");
            process::exit(1);
        });
    println!("Serving the Dashboard on port {PORT}");
    let service = web::router(app).into_make_service_with_connect_info::<SocketAddr>();
    if let Err(error) = axum::serve(listener, service).await {
        eprintln!("The Dashboard stopped serving: {error}");
        process::exit(1);
    }
}
