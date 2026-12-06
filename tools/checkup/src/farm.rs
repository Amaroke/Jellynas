use crate::{menu, nas, report, table};
use serde_json::Value;

const READ_FARM: &str = r#"set -e
cd /mnt/tank/jellynas
git -c safe.directory=/mnt/tank/jellynas pull --ff-only -q
echo '@@ report'
sh scripts/check.sh farm < /dev/null
"#;

const SWITCH_FARM: &str = r#"cd /mnt/tank/jellynas
sh scripts/check.sh api ratio POST /controls '{"name":"%s","value":%s}' < /dev/null
"#;

#[derive(Debug, PartialEq)]
enum Offer {
    ToggleHold(String, bool),
    ToggleCleanPublic(bool),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::ToggleHold(name, current) => format!(
                "Flip hold:{name} to {}",
                if *current { "off" } else { "on" }
            ),
            Offer::ToggleCleanPublic(current) => format!(
                "Flip clean_public to {}",
                if *current { "off" } else { "on" }
            ),
        }
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading Farm on the NAS…");
    let sections = nas::sections(&nas::run(READ_FARM)?);
    let report_json = nas::json(&sections, "report")?;
    show(&report_json);
    let mut offers = offers(&report_json);
    while let Some(index) = menu::pick(&offers.iter().map(Offer::label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        if let Err(error) = act(&offer) {
            println!("{error}");
        }
    }
    Ok(())
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn offers(report: &Value) -> Vec<Offer> {
    let mut found = vec![];
    let switches = &report["facts"]["switches"];
    if let Some(switches) = switches.as_object() {
        for (name, value) in switches {
            let current = value.as_bool().unwrap_or(false);
            if name.starts_with("hold:") {
                found.push(Offer::ToggleHold(name.clone(), current));
            } else if name == "clean_public" {
                found.push(Offer::ToggleCleanPublic(current));
            }
        }
    }
    found
}

fn show(report: &Value) {
    report::header("Farm", report);
    let facts = &report["facts"];

    if let Some(updated) = facts["updatedAt"].as_str() {
        println!("Updated: {updated}");
    }

    let rows: Vec<Vec<String>> = list(&facts["trackers"])
        .iter()
        .map(|tracker| {
            let name = text(tracker, "displayName");
            let ratio = text(tracker, "accountRatio");
            let paused = text(tracker, "paused");
            let seed_count = text(tracker, "seedCount");
            let goal_hours = text(&tracker["seedingGoal"], "hours");
            let goal_ratio = text(&tracker["seedingGoal"], "ratio");
            let goal = match (goal_hours.as_str(), goal_ratio.as_str()) {
                ("", "") => "unknown".to_string(),
                (h, "") => format!("{h} h"),
                ("", r) => format!("ratio {r}"),
                (h, r) => format!("{h} h / ratio {r}"),
            };
            let tiers: Vec<String> = list(&tracker["tiers"])
                .iter()
                .map(|tier| {
                    let tier_name = text(tier, "name");
                    let tier_ratio = text(tier, "ratio");
                    let gap = text(tier, "gap_gb");
                    format!("{tier_name} {tier_ratio} ({gap} GB)")
                })
                .collect();
            vec![
                name,
                ratio,
                paused,
                seed_count.to_string(),
                goal,
                tiers.join(", "),
            ]
        })
        .collect();
    table::print(
        "Trackers",
        &["Tracker", "Ratio", "Paused", "Seeds", "Goal", "Tiers"],
        &rows,
    );

    let disk = &facts["disk"];
    let budget = text(disk, "budgetGb");
    let used = text(disk, "usedGb");
    let room = text(disk, "roomGb");
    println!("\nDisk budget: {used} / {budget} GB used, {room} GB left");

    let rows: Vec<Vec<String>> = list(&facts["atRisk"])
        .iter()
        .map(|torrent| {
            let tracker = text(torrent, "tracker");
            let name = text(torrent, "name");
            let stopped = text(torrent, "stopped");
            let hours = text(torrent, "hoursLeft");
            let upload = text(torrent, "uploadLeftGb");
            let time_left = if hours != "null" && !hours.is_empty() {
                format!("{hours} h")
            } else if upload != "null" && !upload.is_empty() {
                format!("{upload} GB left")
            } else {
                "unknown".to_string()
            };
            let state = text(torrent, "state");
            vec![
                tracker,
                name,
                if stopped == "true" {
                    "stopped".to_string()
                } else {
                    "running".to_string()
                },
                time_left,
                state,
            ]
        })
        .collect();
    table::print(
        "Hit and run",
        &[
            "Tracker",
            "Torrent",
            "State",
            "Time left",
            "qBittorrent state",
        ],
        &rows,
    );
    report::show_problems(report);
}

fn act(offer: &Offer) -> Result<(), String> {
    let (name, value) = match offer {
        Offer::ToggleHold(name, current) => (name.clone(), (!*current).to_string()),
        Offer::ToggleCleanPublic(current) => ("clean_public".to_string(), (!*current).to_string()),
    };
    if !menu::confirm(&format!("Flip {name} to {value}?"))? {
        return Ok(());
    }
    let script = SWITCH_FARM.replace("%s", &name).replace("%s", &value);
    let sections = nas::sections(&nas::run(&script)?);
    let reply = nas::json(&sections, "reply")?;
    let switches = &reply["switches"];
    if let Some(new_value) = switches.get(&name) {
        println!("{} is now {}", name, new_value);
    } else {
        println!("Switch flipped (no confirmation in reply)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offers_nothing_without_switches() {
        let report = json!({"facts": {}});
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn offers_hold_and_clean_public() {
        let report = json!({"facts": {"switches": {"hold:alpha": false, "clean_public": true}}});
        let found = offers(&report);
        assert_eq!(2, found.len());
        let has_hold = found
            .iter()
            .any(|o| matches!(o, Offer::ToggleHold(_, false)));
        let has_clean = found
            .iter()
            .any(|o| matches!(o, Offer::ToggleCleanPublic(true)));
        assert!(has_hold);
        assert!(has_clean);
    }
}
