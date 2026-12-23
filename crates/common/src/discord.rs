use crate::http::{self, Reply};
use serde_json::Value;
use std::thread;
use std::time::Duration;

pub const API: &str = "https://discord.com/api/v10";
const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";
const TRIES: usize = 5;

pub trait Posts {
    fn post(&self, body: &Value) -> Result<String, String>;
    fn edit(&self, message: &str, body: &Value) -> Result<(), String>;
}

pub struct Channel {
    agent: ureq::Agent,
    messages: String,
    authorization: String,
}

impl Channel {
    pub fn new(base: &str, token: &str, channel: u64) -> Channel {
        Channel {
            agent: http::agent(30),
            messages: format!("{base}/channels/{channel}/messages"),
            authorization: format!("Bot {token}"),
        }
    }

    fn send(&self, method: &str, url: &str, body: Option<&Value>) -> Result<Reply, String> {
        for _ in 0..TRIES {
            let headers = [
                ("Authorization", self.authorization.as_str()),
                ("User-Agent", USER_AGENT),
            ];
            let reply = http::send_json(&self.agent, method, url, &headers, body)
                .map_err(|error| format!("Discord is unreachable: {error}"))?;
            match reply.status {
                200..300 => return Ok(reply),
                404 if method != "POST" => return Ok(reply),
                429 => {
                    let wait = reply.json_or_text()["retry_after"].as_f64().unwrap_or(1.0);
                    thread::sleep(Duration::from_secs_f64(wait.clamp(0.0, 60.0)));
                }
                status => {
                    return Err(format!(
                        "HTTP {status} from Discord: {}",
                        reply.json_or_text()["message"]
                    ));
                }
            }
        }
        Err("Discord still limits the rate".into())
    }
}

impl Posts for Channel {
    fn post(&self, body: &Value) -> Result<String, String> {
        let reply = self.send("POST", &self.messages, Some(body))?;
        reply.json_or_text()["id"]
            .as_str()
            .map(str::to_string)
            .ok_or("Discord gave no id to the message".into())
    }

    fn edit(&self, message: &str, body: &Value) -> Result<(), String> {
        let url = format!("{}/{message}", self.messages);
        if self.send("PATCH", &url, Some(body))?.status == 404 {
            println!("The message {message} is gone from Discord");
        }
        Ok(())
    }
}
