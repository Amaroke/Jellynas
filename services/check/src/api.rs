use crate::logs::mask;
use crate::report::Report;
use common::http;
use common::qbittorrent::Client;
use serde_json::Value;

pub trait Api {
    fn call(&self, method: &str, path: &str, body: Option<&str>) -> Result<(u16, String), String>;

    fn get(&self, path: &str) -> Result<Value, String> {
        let (status, text) = self.call("GET", path, None)?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "HTTP {status}: {}",
                text.chars().take(200).collect::<String>()
            ));
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }
}

pub fn fetch(report: &mut Report, api: &impl Api, path: &str) -> Option<Value> {
    match api.get(path) {
        Ok(value) => Some(value),
        Err(error) => {
            report.failed(path, &error);
            None
        }
    }
}

pub enum Key {
    Header(String),
    Query(String),
    Bearer(String),
    None,
}

pub struct Http {
    pub base: String,
    pub key: Key,
}

pub fn agent() -> ureq::Agent {
    http::agent(30)
}

pub fn clean(error: impl ToString) -> String {
    mask(&error.to_string()).0
}

impl Api for Http {
    fn call(&self, method: &str, path: &str, body: Option<&str>) -> Result<(u16, String), String> {
        let url = match &self.key {
            Key::Header(_) | Key::Bearer(_) | Key::None => format!("{}{path}", self.base),
            Key::Query(key) => format!("{}/api?apikey={key}&{path}", self.base),
        };
        let headers = match &self.key {
            Key::Header(key) => vec![("X-Api-Key", key.clone())],
            Key::Bearer(key) => vec![("Authorization", format!("Bearer {key}"))],
            Key::Query(_) | Key::None => vec![],
        };
        let body = body.map(|body| (http::JSON, body.as_bytes().to_vec()));
        let reply = http::call(&agent(), method, &url, &headers, body).map_err(clean)?;
        Ok((reply.status, reply.text()))
    }
}

pub fn torrents(base: &str, user: &str, password: &str) -> Result<Value, String> {
    Client::new(base, user, password)
        .json("/api/v2/torrents/info")
        .map_err(|error| {
            clean(error.replace("QBITTORRENT_PASSWORD", "QBITTORRENT_PASSWORD in .env"))
        })
}

pub fn reach(url: &str) -> Result<u16, String> {
    agent()
        .get(url)
        .call()
        .map(|response| response.status().as_u16())
        .map_err(clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_login_of_qbittorrent_points_at_the_env_file() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        std::thread::spawn(move || {
            for request in server.incoming_requests() {
                let _ = request.respond(tiny_http::Response::from_string("Fails."));
            }
        });
        let error = torrents(&base, "admin", "wrong").unwrap_err();
        assert!(error.contains("QBITTORRENT_PASSWORD in .env"), "{error}");
    }
}

#[cfg(test)]
pub mod fake {
    use super::Api;
    use serde_json::Value;
    use std::collections::BTreeMap;

    pub struct Fake(pub BTreeMap<String, Value>);

    impl Fake {
        pub fn new(pages: &[(&str, Value)]) -> Self {
            Fake(
                pages
                    .iter()
                    .map(|(path, value)| (path.to_string(), value.clone()))
                    .collect(),
            )
        }
    }

    impl Api for Fake {
        fn call(&self, _: &str, path: &str, _: Option<&str>) -> Result<(u16, String), String> {
            match self.0.get(path) {
                Some(Value::String(text)) => Ok((200, text.clone())),
                Some(value) => Ok((200, value.to_string())),
                None => Ok((404, "not found".into())),
            }
        }
    }
}
