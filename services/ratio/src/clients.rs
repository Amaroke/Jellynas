use crate::http::{self, Reply};
use serde::Deserialize;
use serde_json::{Value, json};
use std::cell::Cell;
use std::fmt;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub enum Fail {
    Throttled { wait: f64, disabled: bool },
    OutOfCalls,
    Refused(String),
    Other(String),
}

impl fmt::Display for Fail {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Fail::Throttled { wait, .. } => {
                write!(formatter, "Prowlarr asks to wait {wait} seconds")
            }
            Fail::OutOfCalls => write!(formatter, "no call to the tracker left in this run"),
            Fail::Refused(why) | Fail::Other(why) => write!(formatter, "{why}"),
        }
    }
}

impl From<String> for Fail {
    fn from(why: String) -> Self {
        Fail::Other(why)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Torrent {
    pub hash: String,
    pub name: String,
    pub category: String,
    pub progress: f64,
    pub state: String,
    pub size: i64,
    pub downloaded: i64,
    pub uploaded: i64,
    pub save_path: String,
    pub tracker: String,
    pub private: Option<bool>,
    pub seeding_time: i64,
    pub added_on: i64,
    pub tags: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, serde::Serialize)]
#[serde(default)]
pub struct Account {
    pub uploaded: i64,
    pub downloaded: i64,
    pub class: Option<String>,
    pub grade: Value,
    pub allowed: bool,
}

pub trait Qbt {
    fn torrents(&self) -> Result<Vec<Torrent>, String>;
    fn delete(&self, hashes: &[String], delete_files: bool) -> Result<(), String>;
    fn start(&self, hashes: &[String]) -> Result<(), String>;
    fn set_category(&self, hashes: &[String], category: &str) -> Result<(), String>;
    fn categories(&self) -> Result<Vec<String>, String>;
    fn create_category(&self, name: &str, path: &str) -> Result<(), String>;
    fn add_tags(&self, hashes: &[String], tag: &str) -> Result<(), String>;
    fn remove_tags(&self, hashes: &[String], tag: &str) -> Result<(), String>;
    fn tags(&self) -> Result<Vec<String>, String>;
    fn delete_tags(&self, names: &[String]) -> Result<(), String>;
    fn trackers(&self, hash: &str) -> Result<Vec<String>, String>;
    fn files(&self, hash: &str) -> Result<Vec<String>, String>;
    fn keep_in_place(&self, hashes: &[String]) -> Result<(), String>;
    fn reset_share_limits(&self, hashes: &[String]) -> Result<(), String>;
    fn preferences(&self) -> Result<Value, String>;
    fn set_preferences(&self, preferences: &Value) -> Result<(), String>;
}

pub trait Indexers {
    fn hold(
        &self,
        indexer: &str,
        paused: bool,
        profile: &str,
        restore: Option<i64>,
    ) -> Result<Option<i64>, Fail>;
    fn rank(&self, indexer: &str, priority: i64) -> Result<(), Fail>;
}

pub trait Tracker {
    fn allow(&self, calls: u32);
    fn account(&self) -> Result<Account, Fail>;
}

pub struct QBittorrent {
    url: String,
    username: String,
    password: String,
    agent: ureq::Agent,
    cookie: std::cell::RefCell<Option<String>>,
}

impl QBittorrent {
    pub fn new(url: &str, username: &str, password: &str) -> Result<Self, String> {
        Ok(QBittorrent {
            url: url.trim_end_matches('/').into(),
            username: username.into(),
            password: password.into(),
            agent: http::agent(None, 30)?,
            cookie: std::cell::RefCell::new(None),
        })
    }

    fn login(&self) -> Result<(), String> {
        let body = http::form(&[
            ("username", self.username.clone()),
            ("password", self.password.clone()),
        ]);
        let reply = http::call(
            &self.agent,
            "POST",
            &format!("{}/api/v2/auth/login", self.url),
            &[],
            Some(("application/x-www-form-urlencoded", body)),
        )?;
        let accepted = reply.status == 204 || (reply.ok() && reply.text().trim() == "Ok.");
        match (accepted, reply.cookie) {
            (true, Some(cookie)) => {
                *self.cookie.borrow_mut() = Some(cookie);
                Ok(())
            }
            (true, None) => Ok(()),
            _ => {
                *self.cookie.borrow_mut() = None;
                Err("qBittorrent refused the login, check QBITTORRENT_USER and QBITTORRENT_PASSWORD".into())
            }
        }
    }

    fn open(&self, path: &str, body: Option<(&str, Vec<u8>)>) -> Result<Reply, String> {
        let headers: Vec<(&str, String)> = self
            .cookie
            .borrow()
            .iter()
            .map(|cookie| ("cookie", cookie.clone()))
            .collect();
        let method = if body.is_some() { "POST" } else { "GET" };
        http::call(
            &self.agent,
            method,
            &format!("{}{path}", self.url),
            &headers,
            body,
        )
    }

    fn send(&self, path: &str, body: Option<(&str, Vec<u8>)>) -> Result<Vec<u8>, String> {
        if self.cookie.borrow().is_none() {
            self.login()?;
        }
        let mut reply = self.open(path, body.clone())?;
        if reply.status == 403 {
            self.login()?;
            reply = self.open(path, body)?;
        }
        if !reply.ok() {
            return Err(format!("qBittorrent answered {} to {path}", reply.status));
        }
        Ok(reply.body)
    }

    fn post(&self, path: &str, fields: &[(&str, String)]) -> Result<Vec<u8>, String> {
        self.send(
            path,
            Some(("application/x-www-form-urlencoded", http::form(fields))),
        )
    }

    fn json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        serde_json::from_slice(&self.send(path, None)?).map_err(|error| error.to_string())
    }
}

fn joined(hashes: &[String]) -> String {
    hashes.join("|")
}

impl Qbt for QBittorrent {
    fn torrents(&self) -> Result<Vec<Torrent>, String> {
        self.json("/api/v2/torrents/info")
    }

    fn delete(&self, hashes: &[String], delete_files: bool) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/delete",
            &[
                ("hashes", joined(hashes)),
                ("deleteFiles", delete_files.to_string()),
            ],
        )
        .map(|_| ())
    }

    fn start(&self, hashes: &[String]) -> Result<(), String> {
        self.post("/api/v2/torrents/start", &[("hashes", joined(hashes))])
            .map(|_| ())
    }

    fn set_category(&self, hashes: &[String], category: &str) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/setCategory",
            &[("hashes", joined(hashes)), ("category", category.into())],
        )
        .map(|_| ())
    }

    fn categories(&self) -> Result<Vec<String>, String> {
        let found: serde_json::Map<String, Value> = self.json("/api/v2/torrents/categories")?;
        Ok(found.keys().cloned().collect())
    }

    fn create_category(&self, name: &str, path: &str) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/createCategory",
            &[("category", name.into()), ("savePath", path.into())],
        )
        .map(|_| ())
    }

    fn add_tags(&self, hashes: &[String], tag: &str) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/addTags",
            &[("hashes", joined(hashes)), ("tags", tag.into())],
        )
        .map(|_| ())
    }

    fn remove_tags(&self, hashes: &[String], tag: &str) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/removeTags",
            &[("hashes", joined(hashes)), ("tags", tag.into())],
        )
        .map(|_| ())
    }

    fn tags(&self) -> Result<Vec<String>, String> {
        self.json("/api/v2/torrents/tags")
    }

    fn delete_tags(&self, names: &[String]) -> Result<(), String> {
        self.post("/api/v2/torrents/deleteTags", &[("tags", names.join(","))])
            .map(|_| ())
    }

    fn trackers(&self, hash: &str) -> Result<Vec<String>, String> {
        let found: Vec<Value> = self.json(&format!("/api/v2/torrents/trackers?hash={hash}"))?;
        Ok(found
            .iter()
            .filter_map(|tracker| tracker["url"].as_str().map(str::to_string))
            .collect())
    }

    fn files(&self, hash: &str) -> Result<Vec<String>, String> {
        let found: Vec<Value> = self.json(&format!("/api/v2/torrents/files?hash={hash}"))?;
        Ok(found
            .iter()
            .filter_map(|file| file["name"].as_str().map(str::to_string))
            .collect())
    }

    fn keep_in_place(&self, hashes: &[String]) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/setAutoManagement",
            &[("hashes", joined(hashes)), ("enable", "false".into())],
        )
        .map(|_| ())
    }

    fn reset_share_limits(&self, hashes: &[String]) -> Result<(), String> {
        self.post(
            "/api/v2/torrents/setShareLimits",
            &[
                ("hashes", joined(hashes)),
                ("ratioLimit", "-2".into()),
                ("seedingTimeLimit", "-2".into()),
                ("inactiveSeedingTimeLimit", "-2".into()),
                ("shareLimitAction", "Default".into()),
                ("shareLimitsMode", "Default".into()),
            ],
        )
        .map(|_| ())
    }

    fn preferences(&self) -> Result<Value, String> {
        self.json("/api/v2/app/preferences")
    }

    fn set_preferences(&self, preferences: &Value) -> Result<(), String> {
        self.post(
            "/api/v2/app/setPreferences",
            &[("json", preferences.to_string())],
        )
        .map(|_| ())
    }
}

pub fn wait_of(header: Option<&str>) -> f64 {
    match header
        .map(str::trim)
        .and_then(|value| value.parse::<u64>().ok())
    {
        Some(seconds) => seconds.max(60) as f64,
        None => 3600.0,
    }
}

pub struct Prowlarr {
    url: String,
    key: String,
    spacing: Duration,
    last: Cell<Option<Instant>>,
    inside: ureq::Agent,
    outside: ureq::Agent,
}

impl Prowlarr {
    pub fn new(url: &str, key: &str, proxy: Option<&str>) -> Result<Self, String> {
        Ok(Prowlarr {
            url: url.trim_end_matches('/').into(),
            key: key.into(),
            spacing: Duration::from_secs(2),
            last: Cell::new(None),
            inside: http::agent(None, 60)?,
            outside: http::agent(proxy, 60)?,
        })
    }

    fn open(
        &self,
        url: &str,
        method: &str,
        body: Option<Value>,
        headers: &[(&str, String)],
    ) -> Result<Vec<u8>, Fail> {
        if !url.starts_with(&self.url) {
            let reply = http::call(&self.outside, "GET", url, headers, None)?;
            if !reply.ok() {
                return Err(Fail::Other(format!("{url} answered {}", reply.status)));
            }
            return Ok(reply.body);
        }
        if let Some(last) = self.last.get() {
            let since = last.elapsed();
            if since < self.spacing {
                thread::sleep(self.spacing - since);
            }
        }
        let mut all = vec![("x-api-key", self.key.clone())];
        all.extend(headers.iter().cloned());
        let sent = http::call(
            &self.inside,
            method,
            url,
            &all,
            body.map(|body| ("application/json", body.to_string().into_bytes())),
        );
        self.last.set(Some(Instant::now()));
        let reply = sent?;
        if reply.status == 429 {
            return Err(Fail::Throttled {
                wait: wait_of(reply.retry_after.as_deref()),
                disabled: reply.text().contains("disabled"),
            });
        }
        if !reply.ok() {
            return Err(Fail::Other(format!("Prowlarr answered {}", reply.status)));
        }
        Ok(reply.body)
    }

    fn api(&self, path: &str, method: &str, body: Option<Value>) -> Result<Value, Fail> {
        let bytes = self.open(&format!("{}/api/v1{path}", self.url), method, body, &[])?;
        serde_json::from_slice(&bytes).map_err(|error| Fail::Other(error.to_string()))
    }
}

fn next_profile(
    paused: bool,
    before: i64,
    held_id: i64,
    restore: Option<i64>,
    others: &[i64],
) -> Option<i64> {
    if paused == (before == held_id) {
        return None;
    }
    if paused {
        return Some(held_id);
    }
    let back = restore.unwrap_or(held_id);
    Some(
        Some(back)
            .filter(|id| others.contains(id))
            .or(others.first().copied())
            .unwrap_or(back),
    )
}

impl Indexers for Prowlarr {
    fn hold(
        &self,
        indexer: &str,
        paused: bool,
        profile: &str,
        restore: Option<i64>,
    ) -> Result<Option<i64>, Fail> {
        let profiles = self.api("/appprofile", "GET", None)?;
        let profiles = profiles.as_array().cloned().unwrap_or_default();
        let held = match profiles.iter().find(|p| p["name"] == profile) {
            Some(found) => found.clone(),
            None if !paused => return Ok(None),
            None => self.api(
                "/appprofile",
                "POST",
                Some(json!({
                    "name": profile,
                    "enableRss": false,
                    "enableAutomaticSearch": false,
                    "enableInteractiveSearch": false,
                    "minimumSeeders": 1,
                })),
            )?,
        };
        let held_id = held["id"].as_i64().unwrap_or_default();
        let mut definition = self.api(&format!("/indexer/{indexer}"), "GET", None)?;
        let before = definition["appProfileId"].as_i64().unwrap_or_default();
        let others: Vec<i64> = profiles
            .iter()
            .filter_map(|p| p["id"].as_i64())
            .filter(|id| *id != held_id)
            .collect();
        let Some(next) = next_profile(paused, before, held_id, restore, &others) else {
            return Ok(None);
        };
        if !paused && others.is_empty() {
            return Err(Fail::Other(format!(
                "Prowlarr has no sync profile other than {profile}"
            )));
        }
        definition["appProfileId"] = json!(next);
        self.api(&format!("/indexer/{indexer}"), "PUT", Some(definition))?;
        Ok(Some(before))
    }

    fn rank(&self, indexer: &str, priority: i64) -> Result<(), Fail> {
        let mut definition = self.api(&format!("/indexer/{indexer}"), "GET", None)?;
        if definition["priority"].as_i64() == Some(priority) {
            return Ok(());
        }
        definition["priority"] = json!(priority);
        self.api(&format!("/indexer/{indexer}"), "PUT", Some(definition))?;
        Ok(())
    }
}

pub struct Profile {
    name: String,
    url: String,
    profile_key: String,
    spacing: Duration,
    last: Cell<Option<Instant>>,
    calls_left: Cell<Option<u32>>,
    path: Cell<Option<&'static str>>,
    agent: ureq::Agent,
}

const PATHS: [&str; 3] = ["/api/user/profile", "/api/me", "/api/user"];

impl Profile {
    pub fn new(
        name: &str,
        url: &str,
        profile_key: &str,
        proxy: Option<&str>,
    ) -> Result<Self, String> {
        Ok(Profile {
            name: name.into(),
            url: url.trim_end_matches('/').into(),
            profile_key: profile_key.into(),
            spacing: Duration::from_secs(6),
            last: Cell::new(None),
            calls_left: Cell::new(None),
            path: Cell::new(None),
            agent: http::agent(proxy, 30)?,
        })
    }

    fn get(&self, path: &str, key: &str) -> Result<Vec<u8>, Fail> {
        if let Some(left) = self.calls_left.get() {
            if left == 0 {
                return Err(Fail::OutOfCalls);
            }
            self.calls_left.set(Some(left - 1));
        }
        if let Some(last) = self.last.get() {
            let since = last.elapsed();
            if since < self.spacing {
                thread::sleep(self.spacing - since);
            }
        }
        let sent = http::call(
            &self.agent,
            "GET",
            &format!("{}{path}", self.url),
            &[
                ("authorization", format!("Bearer {key}")),
                ("user-agent", "jellynas-ratio".into()),
            ],
            None,
        );
        self.last.set(Some(Instant::now()));
        let reply = sent?;
        if (400..500).contains(&reply.status) && reply.status != 429 {
            return Err(Fail::Refused(format!(
                "{} answered {} to {path}",
                self.name, reply.status
            )));
        }
        if !reply.ok() {
            return Err(Fail::Other(format!(
                "{} answered {}",
                self.name, reply.status
            )));
        }
        Ok(reply.body)
    }
}

impl Tracker for Profile {
    fn allow(&self, calls: u32) {
        self.calls_left.set(Some(calls));
    }

    fn account(&self) -> Result<Account, Fail> {
        let known = self.path.get();
        let (path, account) = first_accepted(known.as_slice(), |path| {
            let body = self.get(path, &self.profile_key)?;
            let profile = serde_json::from_slice(&body)
                .map_err(|error| Fail::Refused(format!("{path} gives no profile: {error}")))?;
            account_of(&profile).map_err(Fail::Refused)
        })?;
        self.path.set(Some(path));
        Ok(account)
    }
}

fn first_accepted(
    known: &[&'static str],
    read: impl Fn(&str) -> Result<Account, Fail>,
) -> Result<(&'static str, Account), Fail> {
    let paths = if known.is_empty() { &PATHS[..] } else { known };
    let mut refused = vec![];
    for path in paths {
        match read(path) {
            Ok(account) => return Ok((path, account)),
            Err(Fail::Refused(why)) => refused.push(why),
            Err(error) => return Err(error),
        }
    }
    Err(Fail::Refused(refused.join(", ")))
}

fn bytes_of(size: &str) -> Option<f64> {
    let (number, unit) = size.trim().split_once(char::is_whitespace)?;
    let power = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"]
        .iter()
        .position(|known| *known == unit.trim())?;
    Some(number.parse::<f64>().ok()? * 1024_f64.powi(power as i32))
}

fn me_account(me: &Value) -> Result<Account, String> {
    let total = |side: &str| {
        me[side]
            .as_f64()
            .or_else(|| bytes_of(me[side].as_str()?))
            .map(|value| value as i64)
            .ok_or_else(|| format!("the profile has no {side} total"))
    };
    Ok(Account {
        uploaded: total("uploaded")?,
        downloaded: total("downloaded")?,
        class: me["role"]
            .as_str()
            .or(me["group"].as_str())
            .map(str::to_string),
        grade: if me["level"].is_number() {
            json!([me["prestige"], me["level"]])
        } else {
            Value::Null
        },
        allowed: me["ratioFloor"]["level"] != "limited",
    })
}

pub fn account_of(profile: &Value) -> Result<Account, String> {
    if profile.get("transfer").is_none() && profile.get("uploaded").is_some() {
        return me_account(profile);
    }
    let transfer = &profile["transfer"];
    let total = |side: &str| {
        transfer[side]["total"]
            .as_f64()
            .map(|value| value as i64)
            .ok_or_else(|| format!("the profile has no {side} total"))
    };
    let kind = &profile["class"];
    let grade = &kind["progress"]["grade"];
    Ok(Account {
        uploaded: total("uploaded")?,
        downloaded: total("downloaded")?,
        class: kind["slug"].as_str().map(str::to_string),
        grade: if grade.is_object() {
            json!([grade["tier"], grade["level"]])
        } else {
            Value::Null
        },
        allowed: profile["download"]["allowed"].as_bool().unwrap_or(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tracker_is_held_on_the_paused_profile() {
        assert_eq!(Some(2), next_profile(true, 1, 2, None, &[1]));
        assert_eq!(None, next_profile(true, 2, 2, None, &[1]));
    }

    #[test]
    fn a_tracker_held_by_ratio_goes_back_to_its_profile() {
        assert_eq!(Some(3), next_profile(false, 2, 2, Some(3), &[1, 3]));
        assert_eq!(Some(1), next_profile(false, 2, 2, Some(9), &[1, 3]));
    }

    #[test]
    fn a_paused_tracker_without_a_former_profile_opens_on_the_first_other() {
        assert_eq!(Some(1), next_profile(false, 2, 2, None, &[1, 3]));
    }

    #[test]
    fn a_tracker_profile_becomes_an_account() {
        let profile = json!({
            "transfer": {"uploaded": {"total": 300}, "downloaded": {"total": 150}},
            "class": {"slug": "elite", "progress": {"grade": {"tier": 2, "level": 3}}},
            "download": {"allowed": false},
        });
        let account = account_of(&profile).unwrap();
        assert_eq!(300, account.uploaded);
        assert_eq!(json!([2, 3]), account.grade);
        assert!(!account.allowed);
    }

    #[test]
    fn a_flat_me_profile_becomes_an_account() {
        let me = json!({
            "role": "user", "uploaded": 161061273600_i64, "downloaded": 1073741824,
            "ratio": 150, "bonusPoints": 870, "level": 2, "prestige": 0,
            "ratioFloor": {"floor": 0.5, "warnAt": 0.7, "level": "limited"},
        });
        let account = account_of(&me).unwrap();
        assert_eq!(161061273600, account.uploaded);
        assert_eq!(1073741824, account.downloaded);
        assert_eq!(Some("user".to_string()), account.class);
        assert_eq!(json!([0, 2]), account.grade);
        assert!(!account.allowed);
    }

    #[test]
    fn a_me_profile_without_floor_level_is_allowed() {
        let me = json!({"uploaded": 10, "downloaded": 5, "bonusPoints": 0});
        assert!(account_of(&me).unwrap().allowed);
    }

    #[test]
    fn a_unit3d_profile_tells_its_totals_as_text() {
        let user = json!({
            "username": "someone", "group": "PowerUser", "uploaded": "50 GiB",
            "downloaded": "1.5 TiB", "ratio": "0.03", "buffer": "0 B", "seeding": 4,
        });
        let account = account_of(&user).unwrap();
        assert_eq!(50 * 1024_i64.pow(3), account.uploaded);
        assert_eq!(1536 * 1024_i64.pow(3), account.downloaded);
        assert_eq!(Some("PowerUser".to_string()), account.class);
        assert!(account.allowed);
        assert_eq!(Some(0.0), bytes_of("0 B"));
        assert_eq!(Some(2048.0), bytes_of("2\u{a0}KiB"));
        assert_eq!(None, bytes_of("50"));
        assert_eq!(None, bytes_of("50 apples"));
        let odd = json!({"uploaded": "many", "downloaded": "1 GiB"});
        assert!(account_of(&odd).is_err());
    }

    #[test]
    fn the_first_profile_path_the_tracker_accepts_is_read() {
        let refuse = |why: &str| Err(Fail::Refused(why.into()));
        let unit3d = |path: &str| match path {
            "/api/user" => Ok(Account::default()),
            _ => refuse(path),
        };
        let (path, _) = first_accepted(&[], unit3d).unwrap();
        assert_eq!("/api/user", path);
        assert!(first_accepted(&["/api/me"], unit3d).is_err());
        let down = |path: &str| match path {
            "/api/user/profile" => Err(Fail::Other("down".into())),
            _ => Ok(Account::default()),
        };
        assert_eq!(Err(Fail::Other("down".into())), first_accepted(&[], down));
    }

    #[test]
    fn retry_after_waits_a_minute_at_least_and_an_hour_without_it() {
        assert_eq!(60.0, wait_of(Some("5")));
        assert_eq!(120.0, wait_of(Some("120")));
        assert_eq!(3600.0, wait_of(None));
    }
}
