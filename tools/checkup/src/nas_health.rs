use crate::menu::Action;
use crate::nas::{self, CLONE, list};
use crate::report::{self, Report};
use crate::table;
use serde_json::Value;

const FACTS: [(&str, &str); 2] = [("health", "health"), ("leftovers", "leftovers")];
const CLEANED: [&str; 4] = ["docker", "temporary", "recycled", "backups"];

#[derive(Debug, PartialEq)]
enum Offer {
    Clean {
        kind: String,
        items: usize,
        megabytes: String,
    },
}

impl Offer {
    fn label(&self) -> String {
        let Offer::Clean {
            kind,
            items,
            megabytes,
        } = self;
        if kind == "docker" {
            format!(
                "Delete every unused docker image, volume and build cache ({items} listed, {megabytes} MB)"
            )
        } else {
            format!("Delete the {items} {kind} leftovers ({megabytes} MB)")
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
            let label = offer.label();
            let Offer::Clean { kind, .. } = offer;
            Action::new(format!("nas:clean-{kind}"), label.clone(), move || {
                act(&kind)
            })
            .confirm(format!("{label}?"))
        })
        .collect()
}

fn parse(text: &str) -> Report {
    Report::read(&nas::sections(text), &FACTS)
}

fn offers(report: &Report) -> Vec<Offer> {
    let mut found: Vec<Offer> = report
        .fact("leftovers")
        .map(list)
        .unwrap_or_default()
        .iter()
        .filter_map(|group| {
            let kind = group["kind"].as_str()?;
            CLEANED.contains(&kind).then(|| Offer::Clean {
                kind: kind.to_string(),
                items: list(&group["items"]).len(),
                megabytes: table::known(&group["megabytes"]),
            })
        })
        .collect();
    found.sort_by_key(|Offer::Clean { kind, .. }| kind.clone());
    found
}

fn leftover_rows(leftovers: &Value) -> Vec<Vec<String>> {
    list(leftovers)
        .iter()
        .map(|group| {
            let items: Vec<String> = list(&group["items"])
                .iter()
                .map(|item| {
                    format!(
                        "{} ({} MB)",
                        table::text(&item["path"]),
                        table::known(&item["megabytes"])
                    )
                })
                .collect();
            vec![
                table::text(&group["kind"]),
                table::known(&group["megabytes"]),
                items.join(", "),
            ]
        })
        .collect()
}

fn problems(report: &Report) -> Vec<String> {
    let mut found: Vec<String> = report
        .fact("health")
        .map(list)
        .unwrap_or_default()
        .iter()
        .filter(|row| row["status"] != "ok")
        .map(|row| {
            format!(
                "[{}] {}: {}",
                table::known(&row["status"]),
                table::text(&row["item"]),
                table::text(&row["detail"])
            )
        })
        .collect();
    found.extend(report.problems());
    found
}

fn print(report: &Report) {
    report.header("NAS");
    let rows = report.fact("health").map(|health| {
        list(health)
            .iter()
            .map(|row| {
                vec![
                    table::text(&row["item"]),
                    table::text(&row["status"]),
                    table::text(&row["detail"]),
                ]
            })
            .collect()
    });
    table::print_known("Health", &["Item", "Status", "Detail"], rows);
    table::print_known(
        "Leftovers",
        &["Kind", "MB", "Items"],
        report.fact("leftovers").map(leftover_rows),
    );
    report::show_problems(&problems(report));
}

fn act(kind: &str) -> Result<(), String> {
    let out = nas::run(&format!(
        "cd {CLONE}\nsh scripts/check.sh clean-nas {kind} < /dev/null 2>&1\n"
    ))?;
    println!("Done. The NAS answered:\n{}", nas::reply(&out).trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_nothing_when_no_leftover() {
        let report = parse("@@ report\n{\"facts\": {\"health\": [], \"leftovers\": []}}\n");
        assert!(offers(&report).is_empty());
        assert!(report.problems().is_empty());
    }

    #[test]
    fn offers_each_leftover_group_it_can_clean() {
        let report = parse(
            r#"@@ report
{"facts": {"health": [], "leftovers": [
  {"kind": "temporary", "megabytes": 100, "items": [{"path": "/tmp/a", "megabytes": 100}]},
  {"kind": "docker", "megabytes": 500, "items": [{"path": "build cache"}, {"path": "image x"}]},
  {"kind": "strange", "megabytes": 1, "items": []}
]}}"#,
        );
        assert_eq!(
            vec![
                "Delete every unused docker image, volume and build cache (2 listed, 500 MB)",
                "Delete the 1 temporary leftovers (100 MB)"
            ],
            offers(&report).iter().map(Offer::label).collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_rows_of_health_that_are_not_ok_are_problems() {
        let report = parse(
            r#"@@ report
{"facts": {"leftovers": [], "health": [
  {"item": "snapshot tank/data", "status": "problem", "detail": "41 h ago"},
  {"item": "UPS", "status": "unknown", "detail": "the battery cannot be read"},
  {"item": "VPN", "status": "ok", "detail": "Gluetun hides the home address"}
]}}"#,
        );
        assert_eq!(
            vec![
                "[problem] snapshot tank/data: 41 h ago",
                "[unknown] UPS: the battery cannot be read"
            ],
            problems(&report)
        );
    }

    #[test]
    fn unknown_leftovers_are_listed_and_offer_nothing() {
        let report = parse("@@ report\n{\"facts\": {\"health\": []}}\n");
        assert_eq!(
            vec!["[unknown] leftovers: not read on the NAS".to_string()],
            report.problems()
        );
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn a_garbled_report_offers_nothing() {
        let report = parse("@@ report\nError\n");
        assert!(report.problems()[0].starts_with("[unknown] report: "));
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn sizes_show_in_the_leftovers() {
        let leftovers = serde_json::json!([{"kind": "temporary", "megabytes": 100, "items": [{"path": "/tmp/a", "megabytes": 100}]}]);
        assert_eq!(
            vec![vec![
                "temporary".to_string(),
                "100".into(),
                "/tmp/a (100 MB)".into()
            ]],
            leftover_rows(&leftovers)
        );
    }
}
