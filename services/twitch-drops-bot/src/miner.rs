use common::http::{self, Reply};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Settings {
    #[serde(rename = "games_to_watch")]
    pub listed: Vec<String>,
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
            agent: http::agent(30),
            base: base.trim_end_matches('/').into(),
            password: password.into(),
            cookie: String::new(),
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Reply, String> {
        http::send_json(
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
        self.cookie = reply
            .cookie(|_| true)
            .filter(|_| reply.status == 200)
            .ok_or(format!(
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
        serde_json::from_value(reply.json_or_text())
            .map_err(|error| format!("Twitch Drops Miner answered {path} with {error}"))
    }

    pub fn settings(&mut self) -> Result<Settings, String> {
        self.call("GET", "/api/settings", None)
    }

    pub fn campaigns(&mut self) -> Result<Vec<Campaign>, String> {
        self.call::<Inventory>("GET", "/api/campaigns", None)
            .map(|inventory| inventory.campaigns)
    }

    pub fn script(&mut self) -> Result<String, String> {
        self.call("GET", "/static/app.js", None)
    }

    fn list(&mut self, change: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
        let before = self.settings()?.listed;
        let mut listed = before.clone();
        change(&mut listed);
        if listed == before {
            return Ok(());
        }
        let body = json!({"games_to_watch": listed});
        self.call::<Value>("POST", "/api/settings", Some(&body))
            .map(|_| ())
    }

    pub fn first(&mut self, games: &[String]) -> Result<(), String> {
        self.list(|listed| {
            let keys: Vec<String> = listed.iter().map(|name| key(name)).collect();
            let new = games.iter().filter(|game| !keys.contains(&key(game)));
            listed.splice(0..0, new.cloned());
        })
    }

    pub fn last(&mut self, game: &str) -> Result<(), String> {
        self.list(|listed| {
            listed.retain(|name| key(name) != key(game));
            listed.push(game.into());
        })
    }

    pub fn remove(&mut self, game: &str) -> Result<(), String> {
        self.list(|listed| listed.retain(|name| key(name) != key(game)))
    }
}
