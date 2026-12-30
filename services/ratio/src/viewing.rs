use crate::api::Api;
use crate::farm::DAY;
use crate::ledger::timestamp_text;
use jiff::Timestamp;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const WINDOW: f64 = 30.0 * DAY;
const PAGE: usize = 1000;
const ITEMS: usize = 50;
const TICKS: f64 = 10_000_000.0;
const LONGEST_UNKNOWN: f64 = 3.0 * 3600.0;

pub type Hours = BTreeMap<String, f64>;

pub trait Viewing {
    fn hours(&self, now: f64) -> Result<Hours, String>;
}

pub struct Jellyfin(Api);

impl Jellyfin {
    pub fn new(url: &str, key: &str) -> Jellyfin {
        let header = ("authorization", format!("MediaBrowser Token=\"{key}\""));
        Jellyfin(Api::new("Jellyfin", url, header, 60))
    }

    fn list(&self, path: &str) -> Result<Vec<Value>, String> {
        let reply = self.0.call("GET", path, None)?;
        let list = reply["Items"].as_array().cloned();
        list.ok_or(format!("Jellyfin sent no list for {path}"))
    }

    fn log(&self, now: f64) -> Result<Vec<Value>, String> {
        let since = timestamp_text(now - WINDOW).replace("+00:00", "Z");
        let mut found = vec![];
        loop {
            let page = self.list(&format!(
                "/System/ActivityLog/Entries?startIndex={}&limit={PAGE}&minDate={since}",
                found.len()
            ))?;
            let last = page.len() < PAGE;
            found.extend(page);
            if last {
                return Ok(found);
            }
        }
    }
}

impl Viewing for Jellyfin {
    fn hours(&self, now: f64) -> Result<Hours, String> {
        let users = self.0.call("GET", "/Users", None)?;
        let log = self.log(now)?;
        let ids: Vec<&str> = log
            .iter()
            .filter(|entry| entry["Type"] == "VideoPlayback")
            .filter_map(|entry| entry["ItemId"].as_str())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut items = vec![];
        for some in ids.chunks(ITEMS) {
            items.extend(self.list(&format!("/Items?ids={}", some.join(",")))?);
        }
        watched(&users, &log, &items)
    }
}

fn watched(users: &Value, log: &[Value], items: &[Value]) -> Result<Hours, String> {
    let names: BTreeMap<&str, String> = users
        .as_array()
        .ok_or("Jellyfin sent no list of users")?
        .iter()
        .filter_map(|user| Some((user["Id"].as_str()?, user["Name"].as_str()?.to_lowercase())))
        .collect();
    let lengths: BTreeMap<&str, f64> = items
        .iter()
        .filter_map(|item| {
            let ticks = item["RunTimeTicks"].as_f64().filter(|ticks| *ticks > 0.0)?;
            Some((item["Id"].as_str()?, ticks / TICKS))
        })
        .collect();
    let mut entries: Vec<(Timestamp, bool, &str, &str)> = log
        .iter()
        .filter_map(|entry| {
            let stopped = match entry["Type"].as_str()? {
                "VideoPlayback" => false,
                "VideoPlaybackStopped" => true,
                _ => return None,
            };
            let at = entry["Date"].as_str()?.parse().ok()?;
            Some((
                at,
                stopped,
                entry["UserId"].as_str()?,
                entry["ItemId"].as_str()?,
            ))
        })
        .collect();
    entries.sort();
    let mut started: BTreeMap<(&str, &str), Timestamp> = BTreeMap::new();
    let mut hours: Hours = names.values().map(|name| (name.clone(), 0.0)).collect();
    for (at, stopped, user, item) in entries {
        if !stopped {
            started.entry((user, item)).or_insert(at);
            continue;
        }
        let (Some(since), Some(name)) = (started.remove(&(user, item)), names.get(user)) else {
            continue;
        };
        let longest = lengths.get(item).copied().unwrap_or(LONGEST_UNKNOWN);
        let seconds = at.duration_since(since).as_secs_f64().min(longest);
        *hours.entry(name.clone()).or_default() += seconds / 3600.0;
    }
    Ok(hours)
}

#[cfg(test)]
pub mod fakes {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    pub struct FakeViewing(pub RefCell<Option<Hours>>);

    impl FakeViewing {
        pub fn set(&self, hours: &[(&str, f64)]) {
            let hours = hours.iter().map(|(id, hours)| (id.to_string(), *hours));
            *self.0.borrow_mut() = Some(hours.collect());
        }
    }

    impl Viewing for FakeViewing {
        fn hours(&self, _now: f64) -> Result<Hours, String> {
            self.0.borrow().clone().ok_or("Jellyfin is down".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::thread;

    fn entry(kind: &str, user: &str, item: &str, time: &str) -> Value {
        json!({"Type": kind, "UserId": user, "ItemId": item, "Date": format!("2026-12-29T{time}.3763008Z")})
    }

    fn start(user: &str, item: &str, time: &str) -> Value {
        entry("VideoPlayback", user, item, time)
    }

    fn stop(user: &str, item: &str, time: &str) -> Value {
        entry("VideoPlaybackStopped", user, item, time)
    }

    fn hours_of(log: &[Value]) -> Hours {
        let users = json!([{"Id": "1", "Name": "Renee"}, {"Id": "2", "Name": "otto"}]);
        let items = [json!({"Id": "film", "RunTimeTicks": 72_000_000_000_i64})];
        watched(&users, log, &items).unwrap()
    }

    #[test]
    fn a_playback_counts_from_its_start_to_its_stop_whatever_the_order_of_the_log() {
        let hours = hours_of(&[
            stop("1", "film", "12:30:00"),
            start("2", "film", "11:15:00"),
            stop("2", "film", "11:30:00"),
            start("1", "film", "11:00:00"),
        ]);
        assert_eq!(1.5, hours["renee"]);
        assert_eq!(0.25, hours["otto"]);
    }

    #[test]
    fn a_playback_left_paused_counts_no_more_than_the_length_of_its_item() {
        let hours = hours_of(&[
            start("1", "film", "01:00:00"),
            stop("1", "film", "23:00:00"),
            start("2", "deleted", "01:00:00"),
            stop("2", "deleted", "23:00:00"),
        ]);
        assert_eq!(2.0, hours["renee"]);
        assert_eq!(3.0, hours["otto"]);
    }

    #[test]
    fn a_stop_alone_and_a_start_alone_count_nothing() {
        let hours = hours_of(&[
            stop("1", "film", "10:00:00"),
            start("1", "film", "11:00:00"),
            entry("SessionStarted", "1", "film", "12:00:00"),
        ]);
        assert_eq!(0.0, hours["renee"]);
        assert_eq!(0.0, hours["otto"]);
    }

    #[test]
    fn the_whole_log_is_read_page_after_page() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr().to_ip().unwrap());
        let jellyfin = thread::spawn(move || {
            let mut paths = vec![];
            for _ in 0..4 {
                let request = server.recv().unwrap();
                let path = request.url().to_string();
                let reply = if path == "/Users" {
                    json!([{"Id": "1", "Name": "Renee"}])
                } else if path.contains("startIndex=0") {
                    let mut page = vec![stop("1", "film", "12:00:00")];
                    page.resize(PAGE, entry("SessionEnded", "1", "film", "11:30:00"));
                    json!({"Items": page})
                } else if path.contains("startIndex=1000") {
                    json!({"Items": [start("1", "film", "11:00:00")]})
                } else {
                    json!({"Items": [{"Id": "film", "RunTimeTicks": 72_000_000_000_i64}]})
                };
                paths.push(path);
                request
                    .respond(tiny_http::Response::from_string(reply.to_string()))
                    .unwrap();
            }
            paths
        });
        let now = "2026-12-30T00:00:00Z".parse::<Timestamp>().unwrap();
        let hours = Jellyfin::new(&url, "key").hours(now.as_second() as f64);
        assert_eq!(1.0, hours.unwrap()["renee"]);
        let paths = jellyfin.join().unwrap();
        assert!(paths[1].ends_with("minDate=2026-11-30T00:00:00Z"));
        assert_eq!("/Items?ids=film", paths[3]);
    }
}
