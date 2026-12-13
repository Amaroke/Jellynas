mod ahead;
mod aurral;
mod bot;
mod commands;
mod help;
mod links;
mod matching;
mod player;
mod rules;
mod status;
mod youtube;

use aurral::Aurral;
use bot::{Bot, Handler};
use help::Help;
use serenity::all::{Client, GatewayIntents, GuildId};
use songbird::{SerenityInit, Songbird};
use status::Status;
use std::env;
use std::process;
use std::sync::Arc;

const PORT: u16 = 8000;

fn optional(name: &str) -> String {
    env::var(name).unwrap_or_default().trim().to_string()
}

fn required(name: &str) -> Result<String, String> {
    let value = optional(name);
    if value.is_empty() {
        Err(format!("{name} is empty in .env"))
    } else {
        Ok(value)
    }
}

fn healthy() -> bool {
    ureq::get(format!("http://127.0.0.1:{PORT}/health"))
        .call()
        .is_ok()
}

async fn run() -> Result<(), String> {
    let token = required("DISCORD_TOKEN")?;
    let guild = required("DISCORD_GUILD_ID")?
        .parse()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("DISCORD_GUILD_ID must be the number of the Discord server")?;
    let aurral = Aurral::new(
        &required("MUSIC_BOT_AURRAL_URL")?,
        &required("MUSIC_BOT_AURRAL_USERNAME")?,
        &required("MUSIC_BOT_AURRAL_PASSWORD")?,
    );
    let help = Help::new(
        &optional("DISCORD_MUSIC_WEBHOOK_ID"),
        &optional("DISCORD_MUSIC_WEBHOOK_TOKEN"),
    );
    let status = Arc::new(Status::new());
    status::serve(status.clone(), &format!("0.0.0.0:{PORT}"))?;
    let songbird = Songbird::serenity();
    let bot = Arc::new(Bot::new(
        GuildId::new(guild),
        required("DOMAIN")?,
        aurral,
        help,
        status,
        songbird.clone(),
    ));
    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_VOICE_STATES
        | GatewayIntents::GUILD_MESSAGES;
    let mut client = Client::builder(&token, intents)
        .event_handler(Handler(bot.clone()))
        .register_songbird_with(songbird)
        .await
        .map_err(|error| error.to_string())?;
    let shards = client.shard_manager.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            bot.halt().await;
            shards.shutdown_all().await;
        }
    });
    client.start().await.map_err(|error| error.to_string())
}

fn install_crypto() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

#[tokio::main]
async fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        process::exit(if healthy() { 0 } else { 1 });
    }
    install_crypto();
    if let Err(error) = run().await {
        eprintln!("{error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::install_crypto;

    #[test]
    fn tls_clients_find_a_crypto_provider() {
        install_crypto();
        let provider = rustls::crypto::CryptoProvider::get_default()
            .expect("no crypto provider installed")
            .clone();
        let roots = rustls::RootCertStore::empty();
        rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
    }
}
