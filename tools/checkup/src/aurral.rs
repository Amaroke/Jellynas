use crate::menu::Action;
use crate::nas::{self, CLONE, list};
use crate::report::{self, Report};
use crate::table;
use serde_json::Value;
use std::collections::BTreeMap;

const FACTS: [(&str, &str); 6] = [
    ("containers", "containers"),
    ("status", "status of Aurral"),
    ("broken", "broken files"),
    ("failed", "failed tracks"),
    ("lossy", "lossy tracks"),
    ("slskdLeftovers", "slskd leftovers"),
];

#[derive(Debug, PartialEq)]
enum Offer {
    Repair(usize),
    Clean(u64),
    Missing(u64),
    Upgrades(u64),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Repair(count) => format!("Repair the {count} broken files"),
            Offer::Clean(count) => format!("Delete the {count} files slskd left"),
            Offer::Missing(count) => format!("Search the {count} failed and missing tracks again"),
            Offer::Upgrades(count) => format!("Search FLAC for the {count} lossy tracks"),
        }
    }
}

pub fn show(text: &str) {
    print(&parse(text));
}

pub fn actions(text: &str) -> Vec<Action> {
    offers(&parse(text))
        .into_iter()
        .map(|offer| {
            let id = match offer {
                Offer::Repair(_) => "repair",
                Offer::Clean(_) => "clean-slskd",
                Offer::Missing(_) => "missing",
                Offer::Upgrades(_) => "flac",
            };
            let clean = matches!(offer, Offer::Clean(_));
            let label = offer.label();
            let action = Action::new(format!("aurral:{id}"), label.clone(), move || act(&offer));
            if clean {
                action.confirm(format!("{label}?"))
            } else {
                action
            }
        })
        .collect()
}

fn parse(text: &str) -> Report {
    let mut report = Report::read(&nas::sections(text), &FACTS);
    if report.fact("slskdLeftovers").is_some() && leftovers(&report).is_none() {
        report.unknown("slskd leftovers: the file counts are missing".into());
    }
    report
}

fn count(value: &Value) -> Option<u64> {
    value.as_u64()
}

fn leftovers(report: &Report) -> Option<u64> {
    let left = report.fact("slskdLeftovers")?;
    Some(count(&left["downloads"]["files"])? + count(&left["incomplete"]["files"])?)
}

fn offers(report: &Report) -> Vec<Offer> {
    let mut found = vec![];
    if let Some(broken) = report.fact("broken") {
        let repairable = list(broken)
            .iter()
            .filter(|file| file["repairable"] == Value::Bool(true))
            .count();
        if repairable > 0 {
            found.push(Offer::Repair(repairable));
        }
    }
    if let Some(left) = leftovers(report).filter(|left| *left > 0) {
        found.push(Offer::Clean(left));
    }
    if let Some(failed) = report
        .fact("failed")
        .and_then(|failed| count(&failed["count"]))
        .filter(|failed| *failed > 0)
    {
        found.push(Offer::Missing(failed));
    }
    if let Some(lossy) = report
        .fact("lossy")
        .and_then(|lossy| count(&lossy["count"]))
        .filter(|lossy| *lossy > 0)
    {
        found.push(Offer::Upgrades(lossy));
    }
    found
}

fn formats(lossy: &Value) -> Vec<Vec<String>> {
    if let Some(counts) = lossy["formats"].as_object() {
        return counts
            .iter()
            .map(|(format, tracks)| vec![format.clone(), table::text(tracks)])
            .collect();
    }
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for track in list(&lossy["items"]) {
        *counts.entry(table::text(&track["format"])).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(format, tracks)| vec![format, tracks.to_string()])
        .collect()
}

fn titled(title: &str, fact: Option<&Value>) -> String {
    fact.map_or(title.to_string(), |fact| {
        format!("{title} ({})", table::known(&fact["count"]))
    })
}

fn print(report: &Report) {
    report.header("Aurral");
    match report.fact("status") {
        Some(status) => {
            let stats = &status["stats"];
            println!(
                "Playlist tracks, as Aurral counts them: {} done, {} downloading, {} pending, {} failed, {} in all",
                table::known(&stats["done"]),
                table::known(&stats["downloading"]),
                table::known(&stats["pending"]),
                table::known(&stats["failed"]),
                table::known(&stats["total"])
            );
            if status["worker"]["paused"] == Value::Bool(true) {
                println!("The download worker is paused.");
            }
        }
        None => println!("Playlist tracks: {}", table::UNKNOWN),
    }
    let rows = report.fact("broken").map(|broken| {
        list(broken)
            .iter()
            .map(|file| {
                let problems: Vec<String> =
                    list(&file["problems"]).iter().map(table::text).collect();
                vec![
                    table::text(&file["path"]),
                    problems.join(", "),
                    table::text(&file["repairable"]),
                ]
            })
            .collect()
    });
    table::print_known("Broken files", &["File", "Problems", "Repairable"], rows);
    let failed = report.fact("failed");
    let rows = failed.map(|failed| {
        list(&failed["items"])
            .iter()
            .map(|track| {
                vec![
                    table::text(&track["artist"]),
                    table::cut(&table::text(&track["track"]), 50),
                    table::cut(&table::text(&track["error"]), 80),
                ]
            })
            .collect()
    });
    table::print_known(
        &titled("Failed downloads", failed),
        &["Artist", "Track", "Error"],
        rows,
    );
    let lossy = report.fact("lossy");
    table::print_known(
        &titled("Lossy downloads", lossy),
        &["Format", "Tracks"],
        lossy.map(formats),
    );
    println!(
        "\nslskd leftovers: {} files",
        leftovers(report).map_or(table::UNKNOWN.into(), |left| left.to_string())
    );
    report::show_problems(&report.problems());
}

fn act(offer: &Offer) -> Result<(), String> {
    let script = match offer {
        Offer::Repair(_) => format!("cd {CLONE}\nsh scripts/check.sh repair-aurral < /dev/null\n"),
        Offer::Clean(_) => format!("cd {CLONE}\nsh scripts/check.sh clean-slskd < /dev/null\n"),
        Offer::Missing(_) => nas::api_call("aurral", "POST", "/playlists/research-missing", None),
        Offer::Upgrades(_) => nas::api_call("aurral", "POST", "/playlists/quality-upgrades", None),
    };
    let out = nas::reply(&nas::run(&script)?);
    println!("Done. The NAS answered:\n{}", out.trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = r#"@@ report
{"facts": {
  "containers": {},
  "status": {"stats": {"done": 3}},
  "broken": [
    {"path": "a.flac", "repairable": true},
    {"path": "b.mp3", "repairable": false}
  ],
  "slskdLeftovers": {"downloads": {"files": 9}, "incomplete": {"files": 5}},
  "failed": {"count": 57, "items": []},
  "lossy": {"count": 0, "items": []}
}}
"#;

    #[test]
    fn each_offer_fits_the_report() {
        assert_eq!(
            vec![Offer::Repair(1), Offer::Clean(14), Offer::Missing(57)],
            offers(&parse(OUTPUT))
        );
    }

    #[test]
    fn a_clean_library_offers_nothing() {
        let text = r#"@@ report
{"facts": {"containers": {}, "status": {}, "broken": [], "slskdLeftovers": {"downloads": {"files": 0}, "incomplete": {"files": 0}},
 "failed": {"count": 0}, "lossy": {"count": 0}}}"#;
        let report = parse(text);
        assert!(offers(&report).is_empty());
        assert!(report.problems().is_empty());
    }

    #[test]
    fn missing_facts_are_unknown_and_offer_nothing() {
        let text = r#"@@ report
{"facts": {"containers": {}, "status": {}, "slskdLeftovers": {"downloads": {"files": 9}}}}"#;
        let report = parse(text);
        assert_eq!(
            vec![
                "[unknown] broken files: not read on the NAS",
                "[unknown] failed tracks: not read on the NAS",
                "[unknown] lossy tracks: not read on the NAS",
                "[unknown] slskd leftovers: the file counts are missing",
            ],
            report.problems()
        );
        assert_eq!(None, leftovers(&report));
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn a_garbled_report_offers_nothing() {
        let report = parse("@@ report\nnot json\n");
        assert!(report.problems()[0].starts_with("[unknown] report: "));
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn the_lossy_tracks_count_by_format() {
        let lossy =
            serde_json::json!({"items": [{"format": "mp3"}, {"format": "m4a"}, {"format": "mp3"}]});
        assert_eq!(
            vec![
                vec!["m4a".to_string(), "1".to_string()],
                vec!["mp3".to_string(), "2".to_string()]
            ],
            formats(&lossy)
        );
    }

    #[test]
    fn the_counts_of_the_nas_cover_every_lossy_track() {
        let lossy =
            serde_json::json!({"formats": {"m4a": 150, "mp3": 116}, "items": [{"format": "mp3"}]});
        assert_eq!(
            vec![
                vec!["m4a".to_string(), "150".to_string()],
                vec!["mp3".to_string(), "116".to_string()]
            ],
            formats(&lossy)
        );
    }
}
