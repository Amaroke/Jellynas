use crate::grabs::{App, Farm, Sources};
use common::http::{self, Reply, encode};
use jiff::Timestamp;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;

const PAGE: usize = 200;
const HISTORY: usize = 20;

pub struct Arr {
    pub url: String,
    pub key: String,
}

pub struct Http {
    pub radarr: Arr,
    pub sonarr: Arr,
    pub qbittorrent: String,
    pub user: String,
    pub password: String,
    pub ratio: String,
    agent: ureq::Agent,
    cookie: RefCell<Option<String>>,
}

pub fn queue_path(app: App, page: usize) -> String {
    let include = match app {
        App::Radarr => "includeMovie=true",
        App::Sonarr => "includeSeries=true&includeEpisode=true",
        App::Qbittorrent => "",
    };
    format!("/api/v3/queue?page={page}&pageSize={PAGE}&{include}")
}

pub fn farm_of(board: &Value) -> Farm {
    Farm {
        ratios: ratios_of(board),
        forced: board["controls"]["switches"]["force_upgrade"].as_bool() == Some(true),
    }
}

pub fn ratios_of(board: &Value) -> Vec<(String, f64)> {
    let mut found = vec![];
    for tracker in board["trackers"].as_array().into_iter().flatten() {
        let Some(ratio) = tracker["account"]["ratio"].as_f64() else {
            continue;
        };
        for key in ["display_name", "name"] {
            if let Some(name) = tracker[key].as_str().filter(|name| !name.is_empty()) {
                found.push((name.to_string(), ratio));
            }
        }
    }
    found
}

fn json(reply: &Reply, what: &str) -> Result<Value, String> {
    if !reply.ok() {
        return Err(format!("{what} answered HTTP {}", reply.status));
    }
    serde_json::from_slice(&reply.body).map_err(|error| format!("{what}: {error}"))
}

impl Http {
    pub fn new(
        radarr: Arr,
        sonarr: Arr,
        qbittorrent: (String, String, String),
        ratio: String,
    ) -> Http {
        let (url, user, password) = qbittorrent;
        Http {
            radarr,
            sonarr,
            qbittorrent: url,
            user,
            password,
            ratio,
            agent: http::agent(30),
            cookie: RefCell::new(None),
        }
    }

    fn arr(&self, app: App) -> Result<(&Arr, &'static str), String> {
        match app {
            App::Radarr => Ok((&self.radarr, "Radarr")),
            App::Sonarr => Ok((&self.sonarr, "Sonarr")),
            App::Qbittorrent => Err("qBittorrent has no Arr API".into()),
        }
    }

    fn call_arr(&self, app: App, method: &str, path: &str) -> Result<Reply, String> {
        let (arr, name) = self.arr(app)?;
        let headers = [("X-Api-Key", arr.key.clone())];
        http::call(
            &self.agent,
            method,
            &format!("{}{path}", arr.url),
            &headers,
            None,
        )
        .map_err(|error| format!("{name} is unreachable: {error}"))
    }

    fn get_arr(&self, app: App, path: &str) -> Result<Value, String> {
        json(&self.call_arr(app, "GET", path)?, self.arr(app)?.1)
    }

    fn login(&self) -> Result<(), String> {
        let body = http::form(&[
            ("username", self.user.clone()),
            ("password", self.password.clone()),
        ]);
        let url = format!("{}/api/v2/auth/login", self.qbittorrent);
        let reply = http::call(&self.agent, "POST", &url, &[], Some((http::FORM, body)))
            .map_err(|error| format!("qBittorrent is unreachable: {error}"))?;
        let accepted = reply.status == 204 || (reply.ok() && reply.text().trim() == "Ok.");
        if !accepted {
            return Err(
                "qBittorrent refused the login, check QBITTORRENT_USER and QBITTORRENT_PASSWORD"
                    .into(),
            );
        }
        *self.cookie.borrow_mut() = reply.qbittorrent_session();
        Ok(())
    }

    fn open_qbittorrent(&self, path: &str, body: Option<Vec<u8>>) -> Result<Reply, String> {
        let headers: Vec<(&str, String)> = self
            .cookie
            .borrow()
            .iter()
            .map(|cookie| ("cookie", cookie.clone()))
            .collect();
        let method = if body.is_some() { "POST" } else { "GET" };
        let url = format!("{}{path}", self.qbittorrent);
        let body = body.map(|bytes| (http::FORM, bytes));
        http::call(&self.agent, method, &url, &headers, body)
            .map_err(|error| format!("qBittorrent is unreachable: {error}"))
    }

    fn qbittorrent(&self, path: &str, body: Option<Vec<u8>>) -> Result<Reply, String> {
        if self.cookie.borrow().is_none() {
            self.login()?;
        }
        let mut reply = self.open_qbittorrent(path, body.clone())?;
        if reply.status == 403 {
            self.login()?;
            reply = self.open_qbittorrent(path, body)?;
        }
        if !reply.ok() {
            return Err(format!(
                "qBittorrent answered HTTP {} to {path}",
                reply.status
            ));
        }
        Ok(reply)
    }

    fn command(&self, verb: &str, hash: &str) -> Result<(), String> {
        let body = http::form(&[("hashes", hash.to_string())]);
        self.qbittorrent(&format!("/api/v2/torrents/{verb}"), Some(body))
            .map(|_| ())
    }
}

impl Sources for Http {
    fn queue(&self, app: App) -> Result<Vec<Value>, String> {
        let mut records = vec![];
        for page in 1.. {
            let found = self.get_arr(app, &queue_path(app, page))?;
            let batch = found["records"].as_array().cloned().unwrap_or_default();
            let total = found["totalRecords"].as_u64().unwrap_or_default() as usize;
            let empty = batch.is_empty();
            records.extend(batch);
            if empty || records.len() >= total {
                break;
            }
        }
        Ok(records)
    }

    fn file(&self, app: App, record: &Value) -> Result<Option<Value>, String> {
        let path = match app {
            App::Radarr => format!("/api/v3/moviefile?movieId={}", record["movie"]["id"]),
            App::Sonarr => format!("/api/v3/episodefile/{}", record["episode"]["episodeFileId"]),
            App::Qbittorrent => return Ok(None),
        };
        let found = self.get_arr(app, &path)?;
        Ok(match found {
            Value::Array(files) => files.into_iter().next(),
            Value::Object(_) => Some(found),
            _ => None,
        })
    }

    fn history(&self, app: App, hash: &str) -> Result<Vec<Value>, String> {
        let path = format!(
            "/api/v3/history?page=1&pageSize={HISTORY}&sortKey=date&sortDirection=descending&downloadId={}",
            encode(&hash.to_uppercase())
        );
        let found = self.get_arr(app, &path)?;
        Ok(found["records"].as_array().cloned().unwrap_or_default())
    }

    fn remove(&self, app: App, id: i64) -> Result<(), String> {
        let path = format!("/api/v3/queue/{id}?removeFromClient=true&blocklist=true");
        let reply = self.call_arr(app, "DELETE", &path)?;
        if reply.ok() || reply.status == 404 {
            Ok(())
        } else {
            Err(format!(
                "{} answered HTTP {} to {path}",
                self.arr(app)?.1,
                reply.status
            ))
        }
    }

    fn states(&self, hashes: &[String]) -> Result<BTreeMap<String, String>, String> {
        if hashes.is_empty() {
            return Ok(BTreeMap::new());
        }
        let path = format!("/api/v2/torrents/info?hashes={}", encode(&hashes.join("|")));
        let found = json(&self.qbittorrent(&path, None)?, "qBittorrent")?;
        Ok(found
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|torrent| {
                let hash = torrent["hash"].as_str()?.to_lowercase();
                Some((hash, torrent["state"].as_str()?.to_string()))
            })
            .collect())
    }

    fn start(&self, hash: &str) -> Result<(), String> {
        self.command("start", hash)
    }

    fn stop(&self, hash: &str) -> Result<(), String> {
        self.command("stop", hash)
    }

    fn rename(&self, hash: &str, name: &str) -> Result<(), String> {
        let body = http::form(&[("hash", hash.to_string()), ("name", name.to_string())]);
        self.qbittorrent("/api/v2/torrents/rename", Some(body))
            .map(|_| ())
    }

    fn loose(&self) -> Result<Vec<Value>, String> {
        let reply = self.qbittorrent("/api/v2/torrents/info?filter=stopped", None)?;
        let found = json(&reply, "qBittorrent")?;
        Ok(found.as_array().cloned().unwrap_or_default())
    }

    fn farm(&self) -> Farm {
        let url = format!("{}/board", self.ratio);
        match http::call(&self.agent, "GET", &url, &[], None)
            .and_then(|reply| json(&reply, "ratio"))
        {
            Ok(board) => farm_of(&board),
            Err(error) => {
                println!("No Account ratio and no forced upgrades: {error}");
                Farm::default()
            }
        }
    }

    fn wanted(&self, app: App, list: &str) -> Result<u64, String> {
        let path = format!("/api/v3/wanted/{list}?page=1&pageSize=1&monitored=true");
        let found = self.get_arr(app, &path)?;
        Ok(found["totalRecords"].as_u64().unwrap_or_default())
    }

    fn cutoff(&self, app: App, profile: i64) -> Result<Option<i64>, String> {
        let found = self.get_arr(app, &format!("/api/v3/qualityprofile/{profile}"))?;
        Ok(found["cutoffFormatScore"].as_i64())
    }

    fn since(&self, app: App, since: i64) -> Result<Vec<Value>, String> {
        let date = Timestamp::from_second(since)
            .map_err(|error| error.to_string())?
            .to_string();
        let path = format!("/api/v3/history/since?date={}", encode(&date));
        Ok(self
            .get_arr(app, &path)?
            .as_array()
            .cloned()
            .unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_app_includes_what_names_its_grabs() {
        assert_eq!(
            "/api/v3/queue?page=2&pageSize=200&includeMovie=true",
            queue_path(App::Radarr, 2)
        );
        assert!(queue_path(App::Sonarr, 1).ends_with("includeSeries=true&includeEpisode=true"));
    }

    #[test]
    fn the_upgrades_are_forced_only_while_the_switch_of_the_farm_is_on() {
        let on = json!({"controls": {"switches": {"force_upgrade": true}}});
        assert!(farm_of(&on).forced);
        let off = json!({"controls": {"switches": {"force_upgrade": false}}});
        assert!(!farm_of(&off).forced);
        assert!(!farm_of(&json!({})).forced);
    }

    #[test]
    fn a_tracker_without_an_account_ratio_is_left_out() {
        let board = json!({"trackers": [
            {"name": "alpha", "display_name": "Alpha", "account": {"ratio": 2.35}},
            {"name": "beta", "display_name": "Beta", "account": {"ratio": null}},
        ]});
        assert_eq!(
            vec![("Alpha".to_string(), 2.35), ("alpha".to_string(), 2.35)],
            ratios_of(&board)
        );
    }
}
