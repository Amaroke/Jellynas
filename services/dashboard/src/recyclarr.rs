use crate::webhook::{self, Send};
use crate::widgets::epoch;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

const UNFINISHED: [&str; 3] = ["Queued", "Pending", "Running"];
const LONGEST: usize = 1800;
const PIPELINES: [(&str, &str); 5] = [
    ("customFormats", "custom format"),
    ("qualityProfiles", "quality profile"),
    ("qualitySizes", "quality size"),
    ("mediaNaming", "naming"),
    ("mediaManagement", "media management"),
];

pub fn created(job: &Value) -> Option<u64> {
    job["createdAt"].as_str().and_then(epoch)
}

pub fn finished(job: &Value) -> bool {
    !UNFINISHED.contains(&job["status"].as_str().unwrap_or_default())
}

pub fn scheduled(jobs: &Value) -> Vec<&Value> {
    let mut found: Vec<&Value> = jobs["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|job| job["trigger"] != "Manual" && created(job).is_some())
        .collect();
    found.sort_by_key(|job| created(job));
    found
}

pub fn alarm(jobs: &Value) -> Option<String> {
    let last = scheduled(jobs)
        .into_iter()
        .rev()
        .find(|job| finished(job))?;
    let status = last["status"].as_str().unwrap_or("unknown");
    (status != "Succeeded").then(|| {
        format!(
            "the scheduled sync of {} ended {status}",
            last["createdAt"].as_str().unwrap_or_default()
        )
    })
}

fn named(item: &Value) -> String {
    [
        &item["identity"]["name"],
        &item["quality"],
        &item["name"]["desired"],
        &item["name"],
    ]
    .into_iter()
    .find_map(Value::as_str)
    .unwrap_or("unnamed")
    .to_string()
}

pub fn changes(results: &Value) -> Vec<String> {
    let mut lines = vec![];
    for instance in results["instances"].as_array().into_iter().flatten() {
        let service = instance["service"].as_str().unwrap_or("unknown");
        for (key, kind) in PIPELINES {
            let pipeline = &instance["pipelines"][key];
            for item in pipeline["items"].as_array().into_iter().flatten() {
                let action = item["action"].as_str().unwrap_or("unchanged");
                if action != "unchanged" {
                    lines.push(format!("{service}: {action} {kind} {}", named(item)));
                }
            }
            for item in pipeline["deletes"].as_array().into_iter().flatten() {
                lines.push(format!("{service}: delete {kind} {}", named(item)));
            }
        }
    }
    lines
}

fn content(lines: &[String]) -> String {
    let mut text = String::from("**Recyclarr** changed Radarr and Sonarr in its nightly sync:");
    for (shown, line) in lines.iter().enumerate() {
        let next = format!("\n- {line}");
        if text.len() + next.len() > LONGEST {
            text.push_str(&format!("\n- and {} more", lines.len() - shown));
            break;
        }
        text.push_str(&next);
    }
    text
}

pub struct Poster {
    url: String,
    state: PathBuf,
    last: Option<u64>,
}

impl Poster {
    pub fn new(id: &str, token: &str, state: PathBuf) -> Option<Poster> {
        Some(Poster {
            url: webhook::url(id, token)?,
            last: fs::read_to_string(&state)
                .ok()
                .and_then(|saved| saved.trim().parse().ok()),
            state,
        })
    }

    pub fn post(
        &mut self,
        jobs: &Value,
        results: impl Fn(&str) -> Result<Value, String>,
    ) -> Result<Vec<String>, String> {
        let send = webhook::sender(self.url.clone());
        self.publish(jobs, results, &send)
    }

    fn publish(
        &mut self,
        jobs: &Value,
        results: impl Fn(&str) -> Result<Value, String>,
        send: &Send,
    ) -> Result<Vec<String>, String> {
        let done: Vec<&Value> = scheduled(jobs)
            .into_iter()
            .take_while(|job| finished(job))
            .collect();
        let Some(latest) = done.last().and_then(|job| created(job)) else {
            return Ok(vec![]);
        };
        let Some(last) = self.last else {
            self.keep(latest)?;
            return Ok(vec![]);
        };
        let mut posted = vec![];
        for job in done.into_iter().filter(|job| created(job) > Some(last)) {
            let id = job["id"].as_str().unwrap_or_default();
            let lines = changes(&results(id)?);
            if !lines.is_empty() {
                let body = json!({"content": content(&lines), "allowed_mentions": {"parse": []}})
                    .to_string()
                    .into_bytes();
                let (status, answer) = send("POST", "", body, "application/json")?;
                if !(200..300).contains(&status) {
                    return Err(format!("Discord answered {status}: {answer}"));
                }
                posted.push(format!(
                    "Posted the {} changes of the Recyclarr sync {id}",
                    lines.len()
                ));
            }
            self.keep(created(job).unwrap_or(last))?;
        }
        Ok(posted)
    }

    fn keep(&mut self, at: u64) -> Result<(), String> {
        common::files::replace(&self.state, at.to_string()).map_err(|error| error.to_string())?;
        self.last = Some(at);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn job(id: &str, at: &str, trigger: &str, status: &str) -> Value {
        json!({"id": id, "status": status, "trigger": trigger, "createdAt": at})
    }

    fn jobs(list: Vec<Value>) -> Value {
        json!({"jobs": list})
    }

    fn results() -> Value {
        json!({"instances": [{
            "service": "radarr",
            "pipelines": {
                "customFormats": {
                    "items": [
                        {"action": "unchanged", "identity": {"name": "x265"}},
                        {"action": "update", "identity": {"name": "VOSTFR"}},
                    ],
                    "deletes": [{"identity": {"name": "Old"}}],
                },
                "qualitySizes": {"items": [{"action": "update", "quality": "WEBDL-720p"}]},
            },
        }]})
    }

    fn state(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("recyclarr-{name}-{}", std::process::id()));
        let _ = fs::remove_file(&path);
        path
    }

    #[test]
    fn a_failed_scheduled_sync_raises_the_alarm() {
        let list = jobs(vec![
            job("a", "2026-12-10T23:00:00+00:00", "Scheduled", "Failed"),
            job("b", "2026-12-11T08:00:00+00:00", "Manual", "Succeeded"),
        ]);
        assert!(alarm(&list).is_some_and(|why| why.contains("Failed")));
    }

    #[test]
    fn a_succeeded_or_running_sync_keeps_quiet() {
        let list = jobs(vec![
            job("a", "2026-12-09T23:00:00+00:00", "Scheduled", "Succeeded"),
            job("b", "2026-12-10T23:00:00+00:00", "Scheduled", "Running"),
        ]);
        assert_eq!(None, alarm(&list));
        assert_eq!(None, alarm(&jobs(vec![])));
    }

    #[test]
    fn each_changed_item_and_delete_makes_a_line() {
        assert_eq!(
            vec![
                "radarr: update custom format VOSTFR",
                "radarr: delete custom format Old",
                "radarr: update quality size WEBDL-720p",
            ],
            changes(&results())
        );
    }

    #[test]
    fn a_long_list_is_cut() {
        let lines: Vec<String> = (0..200)
            .map(|n| format!("radarr: update thing {n}"))
            .collect();
        let text = content(&lines);
        assert!(text.len() <= LONGEST + 20);
        assert!(text.ends_with("more"));
    }

    #[test]
    fn the_first_run_only_remembers_the_last_sync() {
        let path = state("first");
        let mut poster = Poster {
            url: String::new(),
            state: path.clone(),
            last: None,
        };
        let list = jobs(vec![job(
            "a",
            "2026-12-10T23:00:00+00:00",
            "Scheduled",
            "Succeeded",
        )]);
        let send: &Send = &|_, _, _, _| panic!("nothing is posted");
        assert_eq!(Ok(vec![]), poster.publish(&list, |_| Ok(results()), send));
        assert_eq!(created(&list["jobs"][0]), poster.last);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_new_sync_with_changes_is_posted_once() {
        let path = state("new");
        let mut poster = Poster {
            url: String::new(),
            state: path.clone(),
            last: Some(0),
        };
        let list = jobs(vec![
            job("a", "2026-12-10T23:00:00+00:00", "Scheduled", "Succeeded"),
            job("b", "2026-12-11T08:00:00+00:00", "Manual", "Succeeded"),
        ]);
        let sent = RefCell::new(vec![]);
        let send: &Send = &|_, _, body, _| {
            sent.borrow_mut()
                .push(String::from_utf8(body).unwrap_or_default());
            Ok((204, Value::Null))
        };
        let read = |id: &str| {
            assert_eq!("a", id);
            Ok(results())
        };
        assert_eq!(
            1,
            poster
                .publish(&list, read, send)
                .map(|p| p.len())
                .unwrap_or(0)
        );
        assert_eq!(
            1,
            poster
                .publish(&list, read, send)
                .map(|p| p.len() + 1)
                .unwrap_or(0)
        );
        assert_eq!(1, sent.borrow().len());
        assert!(sent.borrow()[0].contains("update custom format VOSTFR"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn a_sync_without_changes_posts_nothing() {
        let path = state("quiet");
        let mut poster = Poster {
            url: String::new(),
            state: path.clone(),
            last: Some(0),
        };
        let list = jobs(vec![job(
            "a",
            "2026-12-10T23:00:00+00:00",
            "Scheduled",
            "Succeeded",
        )]);
        let send: &Send = &|_, _, _, _| panic!("nothing is posted");
        let quiet = |_: &str| Ok(json!({"instances": []}));
        assert_eq!(Ok(vec![]), poster.publish(&list, quiet, send));
        assert_eq!(created(&list["jobs"][0]), poster.last);
        let _ = fs::remove_file(path);
    }
}
