use crate::http::{self, Reply};
use serde_json::{Value, json};
use std::thread;
use std::time::Duration;

const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";
const TRIES: usize = 5;
const SUPPRESS_NOTIFICATIONS: u64 = 1 << 12;

pub struct Channel {
    agent: ureq::Agent,
    messages: String,
    authorization: String,
}

impl Channel {
    pub fn new(base: &str, token: &str, channel: u64) -> Channel {
        Channel {
            agent: http::agent(),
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
            let reply = http::send(&self.agent, method, url, &headers, body)
                .map_err(|error| format!("Discord is unreachable: {error}"))?;
            match reply.status {
                200..300 => return Ok(reply),
                404 if method != "POST" => return Ok(reply),
                429 => {
                    let wait = reply.body["retry_after"].as_f64().unwrap_or(1.0);
                    thread::sleep(Duration::from_secs_f64(wait.clamp(0.0, 60.0)));
                }
                status => {
                    return Err(format!(
                        "HTTP {status} from Discord: {}",
                        reply.body["message"]
                    ));
                }
            }
        }
        Err("Discord still limits the rate".into())
    }

    pub fn post(&self, body: &Value, quiet: bool) -> Result<String, String> {
        let mut body = body.clone();
        if quiet {
            body["flags"] = json!(SUPPRESS_NOTIFICATIONS);
        }
        let reply = self.send("POST", &self.messages, Some(&body))?;
        reply.body["id"]
            .as_str()
            .map(str::to_string)
            .ok_or("Discord gave no id to the message".into())
    }

    pub fn edit(&self, message: &str, body: &Value) -> Result<bool, String> {
        let url = format!("{}/{message}", self.messages);
        Ok(self.send("PATCH", &url, Some(body))?.status != 404)
    }

    pub fn delete(&self, message: &str) -> Result<(), String> {
        let url = format!("{}/{message}", self.messages);
        self.send("DELETE", &url, None).map(|_| ())
    }
}
