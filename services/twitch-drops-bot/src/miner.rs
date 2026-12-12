use crate::http::{self, Reply};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Settings {
    #[serde(rename = "games_to_watch")]
    pub listed: Vec<String>,
    #[serde(rename = "games_available")]
    pub available: Vec<String>,
}

#[derive(Deserialize)]
pub struct Campaign {
    pub id: String,
    pub name: String,
    pub game_name: String,
    pub game_box_art_url: Option<String>,
    pub starts_at: String,
    pub ends_at: String,
    pub linked: bool,
    pub finished: bool,
    pub drops: Vec<Drop>,
}

#[derive(Deserialize)]
pub struct Drop {
    pub name: String,
    pub required_minutes: u64,
    pub benefits: Vec<Benefit>,
}

#[derive(Deserialize)]
pub struct Benefit {
    pub name: String,
}

#[derive(Deserialize)]
struct Inventory {
    campaigns: Vec<Campaign>,
}

pub struct Miner {
    agent: ureq::Agent,
    base: String,
    password: String,
    cookie: String,
}

pub fn key(game: &str) -> String {
    game.to_lowercase()
}

impl Miner {
    pub fn new(base: &str, password: &str) -> Miner {
        Miner {
            agent: http::agent(),
            base: base.trim_end_matches('/').into(),
            password: password.into(),
            cookie: String::new(),
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Reply, String> {
        http::send(
            &self.agent,
            method,
            &format!("{}{path}", self.base),
            &[("Cookie", &self.cookie), ("X-TDM-Request", "1")],
            body,
        )
        .map_err(|error| format!("Twitch Drops Miner is unreachable: {error}"))
    }

    fn login(&mut self) -> Result<(), String> {
        let body = json!({"password": self.password, "remember": true});
        let reply = self.send("POST", "/api/auth/login", Some(&body))?;
        self.cookie = reply.cookie.filter(|_| reply.status == 200).ok_or(format!(
            "HTTP {} from the login of Twitch Drops Miner, check TWITCH_DROPS_MINER_PASSWORD",
            reply.status
        ))?;
        Ok(())
    }

    fn call<T: DeserializeOwned>(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, String> {
        let mut reply = self.send(method, path, body)?;
        if reply.status == 401 {
            self.login()?;
            reply = self.send(method, path, body)?;
        }
        if reply.status != 200 {
            return Err(format!(
                "HTTP {} from {path} of Twitch Drops Miner",
                reply.status
            ));
        }
        serde_json::from_value(reply.body)
            .map_err(|error| format!("Twitch Drops Miner answered {path} with {error}"))
    }

    pub fn settings(&mut self) -> Result<Settings, String> {
        self.call("GET", "/api/settings", None)
    }

    pub fn campaigns(&mut self) -> Result<Vec<Campaign>, String> {
        self.call::<Inventory>("GET", "/api/campaigns", None)
            .map(|inventory| inventory.campaigns)
    }

    fn list(&mut self, games: &[String]) -> Result<(), String> {
        let body = json!({"games_to_watch": games});
        self.call::<Value>("POST", "/api/settings", Some(&body))
            .map(|_| ())
    }

    pub fn add(&mut self, game: &str) -> Result<(), String> {
        let mut listed = self.settings()?.listed;
        if listed.iter().any(|name| key(name) == key(game)) {
            return Ok(());
        }
        listed.push(game.into());
        self.list(&listed)
    }

    pub fn remove(&mut self, game: &str) -> Result<(), String> {
        let mut listed = self.settings()?.listed;
        let before = listed.len();
        listed.retain(|name| key(name) != key(game));
        if listed.len() == before {
            return Ok(());
        }
        self.list(&listed)
    }
}
