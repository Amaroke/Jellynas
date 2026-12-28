use crate::input::Input;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::net::IpAddr;

const LATE: i64 = 26 * 60 * 60;
const LATE_BACKUP: i64 = (7 * 24 + 2) * 60 * 60;
const FULL: u64 = 80;
const KAVITA_BACKUPS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Status {
    Problem,
    Unknown,
    Ok,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Problem => "problem",
            Status::Unknown => "unknown",
            Status::Ok => "ok",
        }
    }
}

#[derive(Debug, PartialEq)]
struct Row {
    status: Status,
    item: String,
    detail: String,
}

fn row(status: Status, item: &str, detail: impl Into<String>) -> Row {
    Row {
        status,
        item: item.into(),
        detail: detail.into(),
    }
}

fn values<'a>(input: &'a Input, key: &str) -> &'a [String] {
    input.nas.get(key).map_or(&[], Vec::as_slice)
}

fn age(seconds: i64) -> String {
    let hours = seconds.max(0) / 3600;
    if hours < 48 {
        format!("{hours} h ago")
    } else {
        format!("{} days ago", hours / 24)
    }
}

fn containers(input: &Input) -> Row {
    const ITEM: &str = "containers";
    if input.states.is_empty() {
        return row(Status::Unknown, ITEM, "Docker listed no container");
    }
    let (mut down, mut off) = (vec![], vec![]);
    for (name, state) in &input.states {
        let words: Vec<&str> = state.split_whitespace().collect();
        let running = words.first() == Some(&"running");
        if words.first() == Some(&"exited") && words.contains(&"switchable") {
            off.push(name.as_str());
        } else if !running || words.contains(&"unhealthy") {
            let word = match words.first() {
                Some(_) if running => "unhealthy",
                Some(word) => word,
                None => "unknown",
            };
            down.push(format!("{name} {word}"));
        }
    }
    if !down.is_empty() {
        return row(Status::Problem, ITEM, down.join(", "));
    }
    let mut detail = format!("{} running", input.states.len() - off.len());
    if !off.is_empty() {
        detail += &format!(", switched off: {}", off.join(", "));
    }
    row(Status::Ok, ITEM, detail)
}

fn pools(input: &Input) -> Vec<Row> {
    let rows: Vec<Row> = values(input, "pool")
        .iter()
        .filter_map(|line| {
            let mut parts = line.split('|');
            let name = format!("pool {}", parts.next()?);
            let fill: u64 = parts.next()?.parse().ok()?;
            let health = parts.next()?;
            let sound = health == "ONLINE" && fill < FULL;
            let status = if sound { Status::Ok } else { Status::Problem };
            Some(row(status, &name, format!("{health}, {fill}% full")))
        })
        .collect();
    if rows.is_empty() {
        return vec![row(Status::Unknown, "pool", "ZFS listed no pool")];
    }
    rows
}

fn snapshots(input: &Input, now: i64) -> Vec<Row> {
    let rows: Vec<Row> = values(input, "snapshot")
        .iter()
        .filter_map(|line| {
            let (dataset, last) = line.split_once('|')?;
            let item = format!("snapshot {dataset}");
            if last == "none" {
                return Some(row(Status::Problem, &item, "no snapshot at all"));
            }
            let since = now - last.parse::<i64>().ok()?;
            let status = if since > LATE {
                Status::Problem
            } else {
                Status::Ok
            };
            Some(row(status, &item, age(since)))
        })
        .collect();
    if rows.is_empty() {
        return vec![row(Status::Unknown, "snapshot", "ZFS did not answer")];
    }
    rows
}

#[derive(Clone, Debug, PartialEq)]
struct File {
    at: i64,
    bytes: u64,
    path: String,
}

fn newest_first(lines: &[String]) -> Vec<File> {
    let mut files: Vec<File> = lines
        .iter()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '|');
            Some(File {
                at: parts.next()?.parse().ok()?,
                bytes: parts.next()?.parse().ok()?,
                path: parts.next()?.into(),
            })
        })
        .collect();
    files.sort_by_key(|file| -file.at);
    files
}

fn backup(input: &Input, now: i64) -> Row {
    const ITEM: &str = "backup";
    let Some(last) = newest_first(values(input, "archive")).into_iter().next() else {
        return row(Status::Problem, ITEM, "no archive found");
    };
    let since = now - last.at;
    let status = if since > LATE_BACKUP {
        Status::Problem
    } else {
        Status::Ok
    };
    row(status, ITEM, age(since))
}

fn ups(answer: Result<Value, String>) -> Row {
    const ITEM: &str = "UPS";
    let status = match answer {
        Ok(status) => status,
        Err(error) => return row(Status::Unknown, ITEM, error),
    };
    let (Some(state), Some(charge)) = (status["state"].as_str(), status["charge"].as_f64()) else {
        return row(Status::Unknown, ITEM, "the battery cannot be read");
    };
    let found = if state == "on mains" {
        Status::Ok
    } else {
        Status::Problem
    };
    row(found, ITEM, format!("{state}, battery {charge:.0}%"))
}

fn vpn(input: &Input) -> Row {
    const ITEM: &str = "VPN";
    let address = |key: &str| {
        values(input, key)
            .first()
            .and_then(|text| text.trim().parse::<IpAddr>().ok())
    };
    match (address("home-ip"), address("vpn-ip")) {
        (Some(home), Some(vpn)) if home == vpn => {
            row(Status::Problem, ITEM, "Gluetun shows the home address")
        }
        (Some(_), Some(_)) => row(Status::Ok, ITEM, "Gluetun hides the home address"),
        (None, _) => row(Status::Unknown, ITEM, "the home address cannot be read"),
        (_, None) => row(
            Status::Unknown,
            ITEM,
            "the address of Gluetun cannot be read",
        ),
    }
}

fn recyclarr(syncs: Result<Value, String>, now: i64) -> Row {
    const ITEM: &str = "recyclarr sync";
    let jobs = match syncs {
        Ok(jobs) => jobs,
        Err(error) => {
            return row(
                Status::Unknown,
                ITEM,
                format!("cannot read Recyclarr: {error}"),
            );
        }
    };
    let at = |job: &Value| {
        job["createdAt"]
            .as_str()
            .and_then(|text| text.parse::<Timestamp>().ok())
            .map(|stamp| stamp.as_second())
    };
    let mut scheduled: Vec<(i64, &str)> = jobs["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|job| job["trigger"] != "Manual")
        .filter_map(|job| Some((at(job)?, job["status"].as_str().unwrap_or("unknown"))))
        .filter(|(_, status)| !["Queued", "Pending", "Running"].contains(status))
        .collect();
    scheduled.sort();
    let Some(&(last, status)) = scheduled.last() else {
        return row(Status::Unknown, ITEM, "no scheduled sync yet");
    };
    if status != "Succeeded" {
        let detail = format!(
            "the last scheduled sync ended {status}, {}",
            age(now - last)
        );
        return row(Status::Problem, ITEM, detail);
    }
    if now - last > LATE {
        return row(
            Status::Problem,
            ITEM,
            format!("no scheduled sync since {}", age(now - last)),
        );
    }
    row(Status::Ok, ITEM, format!("succeeded {}", age(now - last)))
}

pub fn health(
    input: &Input,
    power: Result<Value, String>,
    syncs: Result<Value, String>,
    now: Timestamp,
) -> Value {
    let now = now.as_second();
    let mut rows = vec![containers(input)];
    rows.extend(pools(input));
    rows.extend(snapshots(input, now));
    rows.extend([
        backup(input, now),
        ups(power),
        vpn(input),
        recyclarr(syncs, now),
    ]);
    rows.sort_by_key(|row| row.status);
    rows.iter()
        .map(|row| json!({"item": row.item, "status": row.status.name(), "detail": row.detail}))
        .collect()
}

#[derive(Debug, PartialEq)]
pub struct Leftover {
    pub bytes: u64,
    pub path: String,
}

fn sized(lines: &[String]) -> Vec<Leftover> {
    lines
        .iter()
        .filter_map(|line| {
            let (bytes, path) = line.split_once('|')?;
            Some(Leftover {
                bytes: bytes.parse().ok()?,
                path: path.into(),
            })
        })
        .collect()
}

fn backups(input: &Input, now: i64) -> Vec<Leftover> {
    let archives = newest_first(values(input, "archive"));
    let mut spare: Vec<File> = match archives.as_slice() {
        [last, before, older @ ..] if now - last.at <= LATE_BACKUP => {
            let usual = last.bytes.max(before.bytes);
            older
                .iter()
                .filter(|file| file.bytes > 2 * usual)
                .cloned()
                .collect()
        }
        _ => vec![],
    };
    spare.extend(
        newest_first(values(input, "kavita"))
            .into_iter()
            .skip(KAVITA_BACKUPS),
    );
    spare
        .into_iter()
        .map(|file| Leftover {
            bytes: file.bytes,
            path: file.path,
        })
        .collect()
}

pub fn leftovers(input: &Input, recycled: Vec<Leftover>, now: Timestamp) -> Value {
    [
        ("docker", sized(values(input, "docker"))),
        ("temporary", sized(values(input, "temporary"))),
        ("recycled", recycled),
        ("backups", backups(input, now.as_second())),
    ]
    .into_iter()
    .filter(|(_, items)| !items.is_empty())
    .map(|(kind, items)| {
        let total: u64 = items.iter().map(|item| item.bytes).sum();
        json!({
            "kind": kind,
            "megabytes": total / 1_000_000,
            "items": items
                .iter()
                .map(|item| json!({"path": item.path, "megabytes": item.bytes / 1_000_000}))
                .collect::<Vec<_>>(),
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::parse;

    const NOW: i64 = 1_000_000_000;

    fn now() -> Timestamp {
        Timestamp::from_second(NOW).unwrap()
    }

    fn mains() -> Result<Value, String> {
        Ok(json!({"state": "on mains", "charge": 100}))
    }

    fn sound() -> String {
        format!(
            "state|radarr|running healthy\nnas|pool|tank|30|ONLINE\nnas|snapshot|tank/data|{0}\nnas|archive|{0}|5|/b/a\nnas|home-ip|192.0.2.1\nnas|vpn-ip|198.51.100.1\n",
            NOW - 3600
        )
    }

    fn synced(ago: i64, status: &str) -> Result<Value, String> {
        let at = Timestamp::from_second(NOW - ago).unwrap().to_string();
        Ok(json!({"jobs": [
            {"status": status, "trigger": "Scheduled", "createdAt": at},
            {"status": "Failed", "trigger": "Manual", "createdAt": Timestamp::from_second(NOW).unwrap().to_string()},
        ]}))
    }

    fn rows(facts: &str, power: Result<Value, String>) -> Vec<(String, String, String)> {
        let syncs = if facts.is_empty() {
            Err("no answer".into())
        } else {
            synced(3600, "Succeeded")
        };
        rows_with(facts, power, syncs)
    }

    fn rows_with(
        facts: &str,
        power: Result<Value, String>,
        syncs: Result<Value, String>,
    ) -> Vec<(String, String, String)> {
        health(&parse(facts), power, syncs, now())
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let text = |key: &str| row[key].as_str().unwrap().to_string();
                (text("item"), text("status"), text("detail"))
            })
            .collect()
    }

    fn first(facts: &str) -> (String, String) {
        let (item, status, _) = rows(facts, mains()).remove(0);
        (item, status)
    }

    #[test]
    fn a_sound_nas_has_every_row_ok() {
        let rows = rows(&sound(), mains());
        assert_eq!(7, rows.len());
        assert!(rows.iter().all(|row| row.1 == "ok"), "{rows:?}");
    }

    #[test]
    fn nothing_read_is_never_healthy() {
        let rows = rows("", Err("no answer".into()));
        assert_eq!(7, rows.len());
        assert!(rows.iter().all(|row| row.1 != "ok"), "{rows:?}");
    }

    #[test]
    fn problems_come_first() {
        for (from, to, item) in [
            ("running healthy", "running unhealthy", "containers"),
            ("running healthy", "exited", "containers"),
            ("30|ONLINE", "30|DEGRADED", "pool tank"),
            ("30|ONLINE", "85|ONLINE", "pool tank"),
            ("198.51.100.1", "192.0.2.1", "VPN"),
        ] {
            let facts = sound().replace(from, to);
            assert_eq!((item.into(), "problem".into()), first(&facts));
        }
    }

    #[test]
    fn a_late_or_missing_snapshot_or_backup_is_a_problem() {
        let fresh = (NOW - 3600).to_string();
        let facts = sound();
        let none = facts.replace(&format!("tank/data|{fresh}"), "tank/data|none");
        assert_eq!("snapshot tank/data", first(&none).0);
        let archive = |ago: i64| {
            facts.replace(
                &format!("archive|{fresh}"),
                &format!("archive|{}", NOW - ago),
            )
        };
        assert_eq!("ok", first(&archive(7 * 86_400)).1);
        assert_eq!(
            ("backup".into(), "problem".into()),
            first(&archive(LATE_BACKUP + 1))
        );
    }

    #[test]
    fn a_failed_or_late_scheduled_sync_of_recyclarr_is_a_problem() {
        for (syncs, detail) in [
            (synced(3600, "Partial"), "ended Partial"),
            (synced(LATE + 1, "Succeeded"), "no scheduled sync since"),
        ] {
            let (item, status, found) = rows_with(&sound(), mains(), syncs).remove(0);
            assert_eq!(
                ("recyclarr sync", "problem"),
                (item.as_str(), status.as_str())
            );
            assert!(found.contains(detail), "{found}");
        }
    }

    #[test]
    fn a_service_switched_off_in_the_dashboard_is_no_problem() {
        let facts = format!("{}state|slskd|exited unhealthy switchable\n", sound());
        let rows = rows(&facts, mains());
        assert_eq!("ok", rows[0].1);
        assert!(rows[0].2.contains("switched off: slskd"));
    }

    #[test]
    fn a_ups_on_battery_is_a_problem() {
        let rows = rows(
            &sound(),
            Ok(json!({"state": "on battery", "charge": 64, "threshold": 20})),
        );
        assert_eq!(
            ("UPS", "problem", "on battery, battery 64%"),
            (&*rows[0].0, &*rows[0].1, &*rows[0].2)
        );
    }

    fn paths(facts: &str, kind: &str) -> Vec<String> {
        leftovers(&parse(facts), vec![], now())
            .as_array()
            .unwrap()
            .iter()
            .filter(|group| group["kind"] == kind)
            .flat_map(|group| group["items"].as_array().unwrap().clone())
            .map(|item| item["path"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_clean_nas_has_no_leftover() {
        assert_eq!(json!([]), leftovers(&parse(&sound()), vec![], now()));
    }

    #[test]
    fn a_temporary_file_keeps_its_whole_name() {
        let facts = "nas|temporary|2000000|/tmp/a|b c\n";
        assert_eq!(vec!["/tmp/a|b c"], paths(facts, "temporary"));
    }

    #[test]
    fn archives_twice_the_usual_size_are_in_excess() {
        let day = 86_400;
        let facts = format!(
            "nas|archive|{}|3|/b/new\nnas|archive|{}|4|/b/before\nnas|archive|{}|9|/b/big\nnas|archive|{}|2|/b/old\n",
            NOW - 6 * day,
            NOW - 13 * day,
            NOW - 20 * day,
            NOW - 27 * day,
        );
        assert_eq!(vec!["/b/big"], paths(&facts, "backups"));
    }

    #[test]
    fn no_archive_goes_while_the_last_backup_is_late() {
        let day = 86_400;
        let facts = format!(
            "nas|archive|{}|3|/b/a\nnas|archive|{}|3|/b/b\nnas|archive|{}|9|/b/big\n",
            NOW - 9 * day,
            NOW - 16 * day,
            NOW - 23 * day,
        );
        assert!(paths(&facts, "backups").is_empty());
    }

    #[test]
    fn one_small_archive_alone_condemns_no_other() {
        let day = 86_400;
        let facts = format!(
            "nas|archive|{}|1|/b/broken\nnas|archive|{}|9|/b/a\nnas|archive|{}|9|/b/b\n",
            NOW - 3600,
            NOW - day,
            NOW - 2 * day,
        );
        assert!(paths(&facts, "backups").is_empty());
    }

    #[test]
    fn kavita_keeps_its_three_last_backups() {
        let facts: String = (1..=5)
            .map(|at| format!("nas|kavita|{at}|1|/k/{at}\n"))
            .collect();
        assert_eq!(vec!["/k/2", "/k/1"], paths(&facts, "backups"));
    }
}
