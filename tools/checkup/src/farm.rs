use crate::menu::Action;
use crate::nas::{self, list};
use crate::report::{self, Report};
use crate::table;
use serde_json::{Value, json};

const FACTS: [(&str, &str); 4] = [
    ("containers", "containers"),
    ("trackers", "trackers"),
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

pub fn show(text: &str) {
    print(&parse(text));
}

pub fn actions(text: &str) -> Vec<Action> {
    offers(&parse(text))
        .into_iter()
        .map(|offer| {
            let label = offer.label();
            let Offer::Flip(name, on) = offer;
            let question = format!("Turn {name} from {} to {}?", word(on), word(!on));
            Action::new(format!("farm:{name}"), label, move || {
                match flip(&name, !on)?["switches"][&name].as_bool() {
                    Some(now) => println!("{name} is now {}.", word(now)),
                    None => println!(
                        "Sent, but ratio did not say whether {name} is on. Run the Farm check again to see it."
                    ),
                }
                Ok(())
            })
            .confirm(question)
        })
        .collect()
}

fn parse(text: &str) -> Report {
    Report::read(&nas::sections(text), &FACTS)
}

fn switchable(name: &str) -> bool {
    name == "clean_public"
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
            vec![
                table::text(&tracker["displayName"]),
                table::known(&tracker["accountRatio"]),
                table::known(&tracker["paused"]),
                table::known(&tracker["seedCount"]),
                goal(&tracker["seedingGoal"]),
                table::known(&tracker["floor"]),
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

fn print(report: &Report) {
    report.header("Farm");
    println!("Updated: {}", table::known(&report.facts()["updatedAt"]));
    table::print_known(
        "Trackers",
        &["Tracker", "Ratio", "Paused", "Seeds", "Goal", "Floor"],
        report.fact("trackers").map(tracker_rows),
    );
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
            json!({"switches": {"hold:alpha": false, "clean_public": true, "other": true}}),
        ));
        assert_eq!(
            vec![Offer::Flip("clean_public".into(), true)],
            offers(&report)
        );
        assert_eq!("Turn clean_public off", offers(&report)[0].label());
    }

    #[test]
    fn unknown_switches_are_listed_and_offer_nothing() {
        let report = parse(&output(
            json!({"containers": {}, "trackers": [], "atRisk": []}),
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
    }

    #[test]
    fn numbers_show_in_the_tables() {
        let trackers = json!([{
            "displayName": "Alpha", "accountRatio": 1.5, "paused": false, "seedCount": 12,
            "seedingGoal": {"hours": 72, "ratio": null},
            "floor": 2.0
        }]);
        assert_eq!(
            vec![vec![
                "Alpha".to_string(),
                "1.5".into(),
                "no".into(),
                "12".into(),
                "72 h".into(),
                "2.0".into()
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
    }
}
