use crate::api::{Api, fetch};
use crate::input::Input;
use crate::report::Report;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const HOUR: f64 = 3600.0;
const STOPPED: [&str; 5] = ["stopped", "paused", "queued", "error", "missing"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Goal {
    seconds: Option<f64>,
    ratio: Option<f64>,
}

fn rounded(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn goal_of(definition: &[String]) -> Goal {
    let mut goal = Goal::default();
    let mut field = None;
    for line in definition.iter().map(|line| line.trim()) {
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key != "text" {
            field = Some(key);
            continue;
        }
        let value = value.split('#').next().unwrap_or_default();
        let found = value.trim().trim_matches(['"', '\'']).parse::<f64>().ok();
        let slot = match field {
            Some("minimumseedtime") => &mut goal.seconds,
            Some("minimumratio") => &mut goal.ratio,
            _ => continue,
        };
        *slot = slot.iter().copied().chain(found).reduce(f64::max);
    }
    goal
}

fn at_risk(torrent: &Value, tracker: &str, goal: Goal) -> Option<Value> {
    let number = |field: &str| torrent[field].as_f64().unwrap_or_default();
    let downloaded = number("downloaded");
    if downloaded <= 0.0 {
        return None;
    }
    let (hours, upload) = match (goal.seconds, goal.ratio) {
        (Some(seconds), _) => (Some((seconds - number("seeding_time")) / HOUR), None),
        (None, Some(ratio)) => (None, Some((ratio * downloaded - number("uploaded")) / GB)),
        (None, None) => return None,
    };
    if hours.or(upload).is_none_or(|left| left <= 0.0) {
        return None;
    }
    let state = torrent["state"].as_str().unwrap_or_default();
    Some(json!({
        "tracker": tracker,
        "name": torrent["name"],
        "stopped": STOPPED.iter().any(|word| state.starts_with(word)),
        "state": state,
        "hoursLeft": hours.map(|left| (left * 10.0).ceil() / 10.0),
        "uploadLeftGb": upload.map(|left| (left * 100.0).ceil() / 100.0),
    }))
}

fn hit_and_runs(
    report: &mut Report,
    input: &Input,
    torrents: &Value,
    goals: &BTreeMap<String, Goal>,
) {
    let mut unplaced = 0;
    let mut found = vec![];
    for torrent in torrents.as_array().into_iter().flatten() {
        let hash = torrent["hash"].as_str().unwrap_or_default().to_lowercase();
        match input.torrents.get(&hash) {
            Some(tracker) => found.extend(
                goals
                    .get(tracker)
                    .and_then(|goal| at_risk(torrent, tracker, *goal)),
            ),
            None => unplaced += 1,
        }
    }
    let left = |entry: &Value| entry["hoursLeft"].as_f64().unwrap_or(f64::MAX);
    found.sort_by(|a, b| {
        b["stopped"]
            .as_bool()
            .cmp(&a["stopped"].as_bool())
            .then(left(b).total_cmp(&left(a)))
    });
    for (tracker, _) in goals.iter().filter(|(_, goal)| **goal == Goal::default()) {
        report.failed(
            "Hit and run",
            &format!("no Seeding goal is known for {tracker}"),
        );
    }
    if unplaced > 0 {
        report.failed(
            "Hit and run",
            &format!("ratio has not placed {unplaced} torrents on a tracker yet"),
        );
    }
    report.fact("atRisk", json!(found));
}

fn show_board(report: &mut Report, board: &Value, goals: &BTreeMap<String, Goal>) {
    let trackers: Vec<Value> = board["trackers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|tracker| {
            let name = tracker["name"].as_str().unwrap_or_default();
            let goal = goals.get(name).copied().unwrap_or_default();
            json!({
                "name": name,
                "displayName": tracker["display_name"],
                "accountRatio": tracker["account"]["ratio"],
                "paused": tracker["account"]["paused"],
                "tiers": tracker["tiers"],
                "seedCount": tracker["seeds"],
                "seedingGoal": {
                    "hours": goal.seconds.map(|seconds| seconds / HOUR),
                    "ratio": goal.ratio,
                },
            })
        })
        .collect();
    let used: f64 = board["farm"]["slices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|slice| slice["gb"].as_f64())
        .sum();
    let budget = board["farm"]["budget_gb"].as_f64();
    let used = (!board["updated_at"].is_null()).then_some(used);
    report.fact("updatedAt", board["updated_at"].clone());
    report.fact("trackers", json!(trackers));
    report.fact(
        "disk",
        json!({
            "budgetGb": budget,
            "usedGb": used.map(rounded),
            "roomGb": budget.zip(used).map(|(budget, used)| rounded(budget - used)),
        }),
    );
    report.fact("switches", board["controls"]["switches"].clone());
}

pub fn check(
    report: &mut Report,
    ratio: &impl Api,
    torrents: Result<Value, String>,
    input: &Input,
) {
    let goals: BTreeMap<String, Goal> = input
        .definitions
        .iter()
        .map(|(tracker, lines)| (tracker.clone(), goal_of(lines)))
        .collect();
    if let Some(board) = fetch(report, ratio, "/board") {
        show_board(report, &board, &goals);
    }
    match torrents {
        Ok(torrents) => hit_and_runs(report, input, &torrents, &goals),
        Err(error) => report.failed("qBittorrent", &error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use crate::input::parse;

    const FACTS: &str = "definition|alpha|    minimumratio:
definition|alpha|      text: 1.0
definition|alpha|    minimumseedtime:
definition|alpha|      # 2 days (as seconds = 2 x 24 x 60 x 60)
definition|alpha|      text: 172800
definition|beta|#    minimumseedtime:
definition|beta|#      text: 172800
definition|beta|    minimumratio:
definition|beta|      text: 1.0 # per torrent
definition|beta|    description:
definition|beta|      text: 9
definition|gamma|
torrent|a|alpha
torrent|b|alpha
torrent|c|alpha
torrent|d|alpha
torrent|e|beta
torrent|f|nyaa
torrent|g|alpha
";

    fn torrent(hash: &str, downloaded: f64, hours: f64, state: &str) -> Value {
        json!({
            "hash": hash,
            "name": hash,
            "downloaded": downloaded * GB,
            "uploaded": 0,
            "seeding_time": hours * HOUR,
            "state": state,
        })
    }

    fn run(board: Value, torrents: Result<Value, String>) -> Report {
        let mut report = Report::default();
        let api = Fake::new(&[("/board", board)]);
        check(&mut report, &api, torrents, &parse(FACTS));
        report
    }

    #[test]
    fn a_torrent_short_of_its_seeding_goal_is_at_risk() {
        let report = run(
            json!({}),
            Ok(json!([
                torrent("A", 1.0, 40.0, "stalledUP"),
                torrent("b", 1.0, 47.0, "stoppedUP"),
                torrent("c", 1.0, 48.0, "stalledUP"),
                torrent("d", 0.0, 1.0, "stalledUP"),
                torrent("e", 2.0, 90.0, "uploading"),
                torrent("f", 2.0, 1.0, "uploading"),
                torrent("g", 0.5, 0.0, "downloading"),
            ])),
        );
        let found: Vec<Value> = report.facts["atRisk"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| json!([t["name"], t["stopped"], t["hoursLeft"], t["uploadLeftGb"]]))
            .collect();
        assert_eq!(
            vec![
                json!(["b", true, 1.0, null]),
                json!(["e", false, null, 2.0]),
                json!(["g", false, 48.0, null]),
                json!(["A", false, 8.0, null]),
            ],
            found
        );
        assert_eq!(
            vec!["Hit and run: no Seeding goal is known for gamma"],
            report.errors
        );
    }

    #[test]
    fn a_torrent_ratio_has_not_placed_is_reported() {
        let new = torrent("new", 1.0, 0.0, "stalledUP");
        let report = run(json!({}), Ok(json!([new])));
        assert_eq!(json!([]), report.facts["atRisk"]);
        assert!(report.errors[1].contains("1 torrents"));
    }

    #[test]
    fn an_unreadable_qbittorrent_leaves_the_risk_unknown() {
        let report = run(json!({}), Err("down".into()));
        assert!(!report.facts.contains_key("atRisk"));
        assert_eq!(vec!["qBittorrent: down"], report.errors);
    }

    fn farm(updated_at: Value) -> Value {
        json!({
            "updated_at": updated_at,
            "controls": {"switches": {"clean_public": true, "hold:alpha": false}},
            "farm": {"budget_gb": 100.0, "slices": [{"gb": 20.5}, {"gb": 10.0}]},
            "trackers": [{
                "name": "alpha",
                "display_name": "Alpha",
                "account": {"ratio": 1.1, "paused": true},
                "tiers": [{"name": "floor", "ratio": 1.2, "gap_gb": 5.0}],
                "seeds": 12,
                "history": [{"day": "2026-12-04"}],
            }],
        })
    }

    #[test]
    fn the_board_gives_each_tracker_and_the_room_left() {
        let report = run(farm(json!("2026-12-04T10:00:00+00:00")), Ok(json!([])));
        assert_eq!(
            json!([{
                "name": "alpha",
                "displayName": "Alpha",
                "accountRatio": 1.1,
                "paused": true,
                "tiers": [{"name": "floor", "ratio": 1.2, "gap_gb": 5.0}],
                "seedCount": 12,
                "seedingGoal": {"hours": 48.0, "ratio": 1.0},
            }]),
            report.facts["trackers"]
        );
        assert_eq!(
            json!({"budgetGb": 100.0, "usedGb": 30.5, "roomGb": 69.5}),
            report.facts["disk"]
        );
        assert_eq!(json!(false), report.facts["switches"]["hold:alpha"]);
    }

    #[test]
    fn a_board_ratio_has_not_filled_yet_leaves_the_room_unknown() {
        let report = run(farm(Value::Null), Ok(json!([])));
        assert_eq!(
            json!({"budgetGb": 100.0, "usedGb": null, "roomGb": null}),
            report.facts["disk"]
        );
    }
}
