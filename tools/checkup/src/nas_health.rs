use crate::{menu, nas, report, table};
use serde_json::Value;

const READ_NAS: &str = r#"set -e
cd /mnt/tank/jellynas
git -c safe.directory=/mnt/tank/jellynas pull --ff-only -q
echo '@@ report'
sh scripts/check.sh nas < /dev/null
"#;

const CLEAN_NAS: &str = "cd /mnt/tank/jellynas\nsh scripts/check.sh clean-nas %s < /dev/null\n";

#[derive(Debug, PartialEq)]
enum Offer {
    Clean(Vec<String>),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Clean(groups) => format!("Clean: {}", groups.join(", ")),
        }
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading NAS health on the NAS…");
    let sections = nas::sections(&nas::run(READ_NAS)?);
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
    let leftovers = &report["facts"]["leftovers"];
    let mut groups: Vec<String> = list(leftovers)
        .iter()
        .map(|item| {
            let kind = text(item, "kind");
            let mb = text(item, "megabytes");
            format!("{kind} ({mb} MB)")
        })
        .collect();
    if groups.is_empty() {
        return vec![];
    }
    groups.sort();
    vec![Offer::Clean(groups)]
}

fn show(report: &Value) {
    report::header("NAS", report);
    let facts = &report["facts"];

    let rows: Vec<Vec<String>> = list(&facts["health"])
        .iter()
        .map(|row| vec![text(row, "item"), text(row, "status"), text(row, "detail")])
        .collect();
    table::print("Health", &["Item", "Status", "Detail"], &rows);

    let leftovers = &facts["leftovers"];
    if list(leftovers).is_empty() {
        println!("\nLeftovers: none");
    } else {
        let rows: Vec<Vec<String>> = list(leftovers)
            .iter()
            .map(|group| {
                let kind = text(group, "kind");
                let mb = text(group, "megabytes");
                let items: Vec<String> = list(&group["items"])
                    .iter()
                    .map(|item| {
                        let path = text(item, "path");
                        let item_mb = text(item, "megabytes");
                        format!("{path} ({item_mb} MB)")
                    })
                    .collect();
                vec![kind, mb, items.join(", ")]
            })
            .collect();
        table::print("Leftovers", &["Kind", "MB", "Items"], &rows);
    }
    report::show_problems(report);
}

fn act(offer: &Offer) -> Result<(), String> {
    let Offer::Clean(groups) = offer;
    let kinds: Vec<String> = groups
        .iter()
        .map(|g| g.split(' ').next().unwrap_or("").to_string())
        .collect();
    if !menu::confirm(&format!("Delete {}?", kinds.join(" ")))? {
        return Ok(());
    }
    let script = CLEAN_NAS.replace("%s", &kinds.join(" "));
    let out = nas::run(&script)?;
    println!("{}", nas::reply(&out).trim());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offers_nothing_when_no_leftover() {
        let report = json!({"facts": {"leftovers": []}});
        assert!(offers(&report).is_empty());
    }

    #[test]
    fn offers_all_leftover_groups() {
        let report = json!({"facts": {"leftovers": [
            {"kind": "docker", "megabytes": 500, "items": []},
            {"kind": "temporary", "megabytes": 100, "items": []},
        ]}});
        let found = offers(&report);
        assert_eq!(1, found.len());
        assert!(found[0].label().contains("docker"));
        assert!(found[0].label().contains("temporary"));
    }
}
