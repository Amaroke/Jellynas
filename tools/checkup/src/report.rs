use crate::nas::list;
use crate::table;
use serde_json::Value;

pub fn header(title: &str, report: &Value) {
    let facts = &report["facts"];
    let containers: Vec<String> = facts["containers"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, state)| format!("{name} {}", table::text(state)))
        .collect();
    println!("\n{title} {}", table::text(&facts["version"]));
    println!("Containers: {}", containers.join(", "));
}

pub fn problems(report: &Value) -> Vec<String> {
    let mut found: Vec<String> = list(&report["findings"])
        .iter()
        .map(|finding| {
            format!(
                "[{}] {}: {}",
                table::text(&finding["severity"]),
                table::text(&finding["source"]),
                table::text(&finding["detail"])
            )
        })
        .collect();
    found.extend(
        list(&report["errors"])
            .iter()
            .map(|error| format!("[error] {}", table::text(error))),
    );
    found
}

pub fn show_problems(report: &Value) {
    println!("\nProblems");
    let found = problems(report);
    if found.is_empty() {
        println!("  none");
    }
    for problem in found {
        println!("  {problem}\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_problem_is_shown_whole() {
        let detail = "x".repeat(300);
        let report = json!({
            "findings": [{"severity": "medium", "source": "radarr", "detail": detail}],
            "errors": ["queue: timed out"]
        });
        assert_eq!(
            vec![
                format!("[medium] radarr: {detail}"),
                "[error] queue: timed out".to_string()
            ],
            problems(&report)
        );
    }
}
