use crate::http::{self, Reply};
use serde_json::Value;
use std::thread;
use std::time::Duration;

pub const API: &str = "https://discord.com/api/v10";
pub const WEBHOOKS: &str = "https://discord.com/api/webhooks";
pub const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";
const TRIES: usize = 5;

pub trait Posts {
    fn post(&self, body: &Value) -> Result<String, String>;
    fn edit(&self, message: &str, body: &Value) -> Result<bool, String>;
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

    pub fn delete(&self, message: &str) -> Result<(), String> {
        let url = format!("{}/{message}", self.messages);
        self.send("DELETE", &url, None).map(drop)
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

    fn edit(&self, message: &str, body: &Value) -> Result<bool, String> {
        let url = format!("{}/{message}", self.messages);
        let exists = self.send("PATCH", &url, Some(body))?.status != 404;
        if !exists {
            println!("The message {message} is gone from Discord");
        }
        Ok(exists)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tiny_http::{Response, Server};

    fn channel(replies: Vec<(u16, Value)>) -> (Channel, Arc<Mutex<Vec<String>>>) {
        let server = Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let calls = Arc::new(Mutex::new(vec![]));
        let kept = Arc::clone(&calls);
        thread::spawn(move || {
            for (status, reply) in replies {
                let request = server.recv().unwrap();
                let header = |name: &'static str| {
                    request
                        .headers()
                        .iter()
                        .find(|header| header.field.equiv(name))
                        .map(|header| header.value.to_string())
                };
                assert_eq!(Some(USER_AGENT.to_string()), header("User-Agent"));
                assert_eq!(Some("Bot token".to_string()), header("Authorization"));
                let call = format!("{} {}", request.method(), request.url());
                kept.lock().unwrap().push(call);
                let response = Response::from_string(reply.to_string()).with_status_code(status);
                let _ = request.respond(response);
            }
        });
        (Channel::new(&base, "token", 7), calls)
    }

    #[test]
    fn a_post_waits_out_the_rate_limit_and_gives_the_id() {
        let (channel, calls) = channel(vec![
            (429, json!({"retry_after": 0.01})),
            (200, json!({"id": "12"})),
        ]);
        assert_eq!(Ok("12".to_string()), channel.post(&json!({})));
        assert_eq!(["POST /channels/7/messages"; 2], calls.lock().unwrap()[..]);
    }

    #[test]
    fn an_edit_tells_whether_the_message_still_exists() {
        let gone = json!({"message": "Unknown Message"});
        let (channel, calls) = channel(vec![
            (200, json!({"id": "12"})),
            (404, gone.clone()),
            (403, json!({"message": "Missing Access"})),
            (404, gone),
        ]);
        assert_eq!(Ok(true), channel.edit("12", &json!({})));
        assert_eq!(Ok(false), channel.edit("12", &json!({})));
        assert_eq!(
            Err("HTTP 403 from Discord: \"Missing Access\"".to_string()),
            channel.edit("12", &json!({}))
        );
        assert_eq!(Ok(()), channel.delete("12"));
        assert_eq!(
            Some("DELETE /channels/7/messages/12"),
            calls.lock().unwrap().last().map(String::as_str)
        );
    }

    #[test]
    fn a_missing_channel_refuses_a_post() {
        let (channel, _) = channel(vec![(404, json!({"message": "Unknown Channel"}))]);
        assert!(channel.post(&json!({})).is_err());
    }
}
