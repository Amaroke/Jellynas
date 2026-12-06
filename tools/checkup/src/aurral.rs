use crate::nas::{self, CLONE, list};
use crate::{menu, report, table};
use serde_json::Value;
use std::collections::BTreeMap;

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
            Offer::Clean(count) => format!("Clean the {count} files slskd left"),
            Offer::Missing(count) => format!("Search the {count} failed and missing tracks again"),
            Offer::Upgrades(count) => format!("Search FLAC for the {count} lossy tracks"),
        }
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading Aurral on the NAS…");
    let sections = nas::sections(&nas::run(&nas::check("aurral"))?);
    let report = nas::json(&sections, "report")?;
    show(&report);
    let mut offers = offers(&report);
    while let Some(index) = menu::pick(&offers.iter().map(Offer::label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        if let Err(error) = act(&offer) {
            println!("{error}");
        }
    }
    Ok(())
}

fn count(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

fn leftovers(facts: &Value) -> u64 {
    count(&facts["slskdLeftovers"]["downloads"]["files"])
        + count(&facts["slskdLeftovers"]["incomplete"]["files"])
}

fn offers(report: &Value) -> Vec<Offer> {
    let facts = &report["facts"];
    let mut found = vec![];
    let repairable = list(&facts["broken"])
        .iter()
        .filter(|file| file["repairable"] == Value::Bool(true))
        .count();
    if repairable > 0 {
        found.push(Offer::Repair(repairable));
    }
    let left = leftovers(facts);
    if left > 0 {
        found.push(Offer::Clean(left));
    }
    let failed = count(&facts["failed"]["count"]);
    if failed > 0 {
        found.push(Offer::Missing(failed));
    }
    let lossy = count(&facts["lossy"]["count"]);
    if lossy > 0 {
        found.push(Offer::Upgrades(lossy));
    }
    found
}

fn formats(facts: &Value) -> Vec<Vec<String>> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for track in list(&facts["lossy"]["items"]) {
        *counts.entry(table::text(&track["format"])).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(format, tracks)| vec![format, tracks.to_string()])
        .collect()
}

fn show(report: &Value) {
    report::header("Aurral", report);
    let facts = &report["facts"];
    let stats = &facts["status"]["stats"];
    println!(
        "Tracks: {} done, {} downloading, {} pending, {} failed, {} in all",
        table::text(&stats["done"]),
        table::text(&stats["downloading"]),
        table::text(&stats["pending"]),
        table::text(&stats["failed"]),
        table::text(&stats["total"])
    );
    if facts["status"]["worker"]["paused"] == Value::Bool(true) {
        println!("The download worker is paused.");
    }
    let rows: Vec<Vec<String>> = list(&facts["broken"])
        .iter()
        .map(|file| {
            let problems: Vec<String> = list(&file["problems"]).iter().map(table::text).collect();
            vec![
                table::text(&file["path"]),
                problems.join(", "),
                table::text(&file["repairable"]),
            ]
        })
        .collect();
    table::print("Broken files", &["File", "Problems", "Repairable"], &rows);
    let rows: Vec<Vec<String>> = list(&facts["failed"]["items"])
        .iter()
        .map(|track| {
            vec![
                table::text(&track["artist"]),
                table::cut(&table::text(&track["track"]), 50),
                table::cut(&table::text(&track["error"]), 80),
            ]
        })
        .collect();
    table::print(
        &format!("Failed tracks ({})", table::text(&facts["failed"]["count"])),
        &["Artist", "Track", "Error"],
        &rows,
    );
    table::print(
        &format!("Lossy tracks ({})", table::text(&facts["lossy"]["count"])),
        &["Format", "Tracks"],
        &formats(facts),
    );
    println!("\nslskd leftovers: {} files", leftovers(facts));
    report::show_problems(report);
}

fn act(offer: &Offer) -> Result<(), String> {
    let script = match offer {
        Offer::Repair(_) => format!("cd {CLONE}\nsh scripts/check.sh repair-aurral < /dev/null\n"),
        Offer::Clean(_) => format!("cd {CLONE}\nsh scripts/check.sh clean-slskd < /dev/null\n"),
        Offer::Missing(_) => nas::api_call("aurral", "POST", "/playlists/research-missing", None),
        Offer::Upgrades(_) => nas::api_call("aurral", "POST", "/playlists/quality-upgrades", None),
    };
    println!("{}", nas::reply(&nas::run(&script)?).trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_offer_fits_the_report() {
        let report = json!({"facts": {
            "broken": [
                {"path": "a.flac", "repairable": true},
                {"path": "b.mp3", "repairable": false}
            ],
            "slskdLeftovers": {"downloads": {"files": 9}, "incomplete": {"files": 5}},
            "failed": {"count": 57},
            "lossy": {"count": 0}
        }});
        assert_eq!(
            vec![Offer::Repair(1), Offer::Clean(14), Offer::Missing(57)],
            offers(&report)
        );
    }

    #[test]
    fn a_clean_library_offers_nothing() {
        assert!(offers(&json!({"facts": {}})).is_empty());
    }

    #[test]
    fn the_lossy_tracks_count_by_format() {
        let facts =
            json!({"lossy": {"items": [{"format": "mp3"}, {"format": "m4a"}, {"format": "mp3"}]}});
        assert_eq!(
            vec![
                vec!["m4a".to_string(), "1".to_string()],
                vec!["mp3".to_string(), "2".to_string()]
            ],
            formats(&facts)
        );
    }
}
