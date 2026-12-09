use crate::menu::{self, Done};
use crate::nas::{self, list};
use crate::report::{self, Report};
use crate::table;
use serde_json::{Value, json};

const FACTS: [(&str, &str); 5] = [
    ("containers", "containers"),
    ("trackers", "trackers"),
    ("disk", "disk budget"),
    ("atRisk", "hit and run risks"),
    ("switches", "switches"),
];

#[derive(Debug, PartialEq)]
enum Offer {
    Flip(String, bool),
}

impl Offer {
    fn label(&self) -> String {
        let Offer::Flip(name, on) = self;
        format!("Turn {name} {}", word(!on))
    }
}

fn word(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

pub fn run() -> Result<(), String> {
    println!("Reading Farm on the NAS…");
    let report = parse(&nas::run(&nas::check("farm"))?);
    show(&report);
    menu::serve(offers(&report), Offer::label, |offer, offers| {
        let Offer::Flip(name, on) = offer;
        if !menu::confirm(&format!("Turn {name} from {} to {}?", word(*on), word(!on)))? {
            return Ok(Done::Cancelled);
        }
        match flip(name, !on)?["switches"][name].as_bool() {
            Some(now) => {
                println!("{name} is now {}.", word(now));
                offers.push(Offer::Flip(name.clone(), now));
            }
            None => println!(
                "Sent, but ratio did not say whether {name} is on. Run the Farm check again to see it."
            ),
        }
        Ok(Done::Yes)
    })
}

fn parse(text: &str) -> Report {
    Report::read(&nas::sections(text), &FACTS)
}

fn switchable(name: &str) -> bool {
    (name.starts_with("hold:") || name == "clean_public")
        && name
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || ":_-.".contains(letter))
}

fn offers(report: &Report) -> Vec<Offer> {
    report
        .fact("switches")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(name, _)| switchable(name))
        .filter_map(|(name, on)| Some(Offer::Flip(name.clone(), on.as_bool()?)))
        .collect()
}

fn goal(goal: &Value) -> String {
    match (goal["hours"].is_null(), goal["ratio"].is_null()) {
        (true, true) => table::UNKNOWN.into(),
        (false, true) => format!("{} h", table::text(&goal["hours"])),
        (true, false) => format!("ratio {}", table::text(&goal["ratio"])),
        (false, false) => format!(
            "{} h / ratio {}",
            table::text(&goal["hours"]),
            table::text(&goal["ratio"])
        ),
    }
}

fn tracker_rows(trackers: &Value) -> Vec<Vec<String>> {
    list(trackers)
        .iter()
        .map(|tracker| {
            let tiers: Vec<String> = list(&tracker["tiers"])
                .iter()
                .map(|tier| {
                    format!(
                        "{} {} ({} GB)",
                        table::text(&tier["name"]),
                        table::text(&tier["ratio"]),
                        table::text(&tier["gap_gb"])
                    )
                })
                .collect();
            vec![
                table::text(&tracker["displayName"]),
                table::known(&tracker["accountRatio"]),
                table::known(&tracker["paused"]),
                table::known(&tracker["seedCount"]),
                goal(&tracker["seedingGoal"]),
                tiers.join(", "),
            ]
        })
        .collect()
}

fn risk_rows(at_risk: &Value) -> Vec<Vec<String>> {
    list(at_risk)
        .iter()
        .map(|torrent| {
            let left = if !torrent["hoursLeft"].is_null() {
                format!("{} h", table::text(&torrent["hoursLeft"]))
            } else if !torrent["uploadLeftGb"].is_null() {
                format!("{} GB to upload", table::text(&torrent["uploadLeftGb"]))
            } else {
                table::UNKNOWN.into()
            };
            vec![
                table::text(&torrent["tracker"]),
                table::text(&torrent["name"]),
                match torrent["stopped"].as_bool() {
                    Some(true) => "stopped".into(),
                    Some(false) => "running".into(),
                    None => table::UNKNOWN.into(),
                },
                left,
                table::text(&torrent["state"]),
            ]
        })
        .collect()
}

fn disk_line(report: &Report) -> String {
    match report.fact("disk") {
        Some(disk) => format!(
            "Disk budget: {} of {} GB used, {} GB left",
            table::known(&disk["usedGb"]),
            table::known(&disk["budgetGb"]),
            table::known(&disk["roomGb"])
        ),
        None => format!("Disk budget: {}", table::UNKNOWN),
    }
}

fn show(report: &Report) {
    report.header("Farm");
    println!("Updated: {}", table::known(&report.facts()["updatedAt"]));
    table::print_known(
        "Trackers",
        &["Tracker", "Ratio", "Paused", "Seeds", "Goal", "Tiers"],
        report.fact("trackers").map(tracker_rows),
    );
    println!("\n{}", disk_line(report));
    table::print_known(
        "Hit and run",
        &["Tracker", "Torrent", "State", "Left", "qBittorrent state"],
        report.fact("atRisk").map(risk_rows),
    );
    report::show_problems(&report.problems());
}

fn flip(name: &str, on: bool) -> Result<Value, String> {
    nas::api(
        "ratio",
        "POST",
        "/controls",
        Some(&json!({"name": name, "value": on}).to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(facts: Value) -> String {
        format!("@@ report\n{}\n", json!({"facts": facts}))
    }

    #[test]
    fn each_known_switch_is_offered() {
        let report = parse(&output(
            json!({"switches": {"hold:alpha": false, "clean_public": true, "other": true, "hold:x'y": true}}),
        ));
        assert_eq!(
            vec![
                Offer::Flip("clean_public".into(), true),
                Offer::Flip("hold:alpha".into(), false)
            ],
            offers(&report)
        );
        assert_eq!("Turn clean_public off", offers(&report)[0].label());
    }

    #[test]
    fn unknown_switches_are_listed_and_offer_nothing() {
        let report = parse(&output(
            json!({"containers": {}, "trackers": [], "disk": {}, "atRisk": []}),
        ));
        assert_eq!(
            vec!["[unknown] switches: not read on the NAS".to_string()],
            report.problems()
        );
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn a_garbled_report_offers_nothing() {
        let report = parse("@@ report\n{\n");
        assert!(report.problems()[0].starts_with("[unknown] report: "));
        assert!(offers(&report).is_empty());
        assert_eq!("Disk budget: unknown", disk_line(&report));
    }

    #[test]
    fn numbers_show_in_the_tables() {
        let trackers = json!([{
            "displayName": "Alpha", "accountRatio": 1.5, "paused": false, "seedCount": 12,
            "seedingGoal": {"hours": 72, "ratio": null},
            "tiers": [{"name": "floor", "ratio": 1.2, "gap_gb": 5.0}]
        }]);
        assert_eq!(
            vec![vec![
                "Alpha".to_string(),
                "1.5".into(),
                "no".into(),
                "12".into(),
                "72 h".into(),
                "floor 1.2 (5.0 GB)".into()
            ]],
            tracker_rows(&trackers)
        );
        let at_risk = json!([{"tracker": "alpha", "name": "Heat", "stopped": true, "state": "stoppedUP", "hoursLeft": 4.5}]);
        assert_eq!(
            vec![vec![
                "alpha".to_string(),
                "Heat".into(),
                "stopped".into(),
                "4.5 h".into(),
                "stoppedUP".into()
            ]],
            risk_rows(&at_risk)
        );
        let report = parse(&output(
            json!({"disk": {"budgetGb": 500.0, "usedGb": 120.5, "roomGb": 379.5}}),
        ));
        assert_eq!(
            "Disk budget: 120.5 of 500.0 GB used, 379.5 GB left",
            disk_line(&report)
        );
    }
}
