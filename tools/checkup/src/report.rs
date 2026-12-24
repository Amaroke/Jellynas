use crate::nas::{self, list};
use crate::table;
use serde_json::Value;
use std::collections::BTreeMap;

const LONG: usize = 500;

pub struct Report {
    value: Value,
    expected: Vec<String>,
    unknown: Vec<String>,
}

impl Report {
    pub fn read(sections: &BTreeMap<String, String>, facts: &[(&str, &str)]) -> Report {
        Report::new(nas::json(sections, "report"), facts)
    }

    pub fn new(read: Result<Value, String>, facts: &[(&str, &str)]) -> Report {
        let expected = facts.iter().map(|(name, _)| name.to_string()).collect();
        match read {
            Ok(value) => {
                let unknown = facts
                    .iter()
                    .filter(|(name, _)| value["facts"][*name].is_null())
                    .map(|(_, label)| format!("{label}: not read on the NAS"))
                    .collect();
                Report {
                    value,
                    expected,
                    unknown,
                }
            }
            Err(error) => Report {
                value: Value::Null,
                expected,
                unknown: vec![format!("report: {error}")],
            },
        }
    }

    pub fn fact(&self, name: &str) -> Option<&Value> {
        let fact = &self.value["facts"][name];
        (!fact.is_null()).then_some(fact)
    }

    pub fn facts(&self) -> &Value {
        &self.value["facts"]
    }

    pub fn unknown(&mut self, problem: String) {
        self.unknown.push(problem);
    }

    pub fn header(&self, title: &str) {
        let facts = self.facts();
        let containers = match facts["containers"].as_object() {
            Some(found) => Some(
                found
                    .iter()
                    .map(|(name, state)| format!("{name} {}", table::text(state)))
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            None if self.expected.iter().any(|name| name == "containers") => {
                Some(table::UNKNOWN.into())
            }
            None => None,
        };
        banner(
            title,
            &table::text(&facts["version"]),
            containers.as_deref(),
        );
    }

    pub fn problems(&self) -> Vec<String> {
        let mut found: Vec<String> = list(&self.value["findings"])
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
            list(&self.value["errors"])
                .iter()
                .map(|error| format!("[error] {}", table::text(error))),
        );
        found.extend(unknown(&self.unknown));
        found
    }
}

pub fn banner(title: &str, version: &str, containers: Option<&str>) {
    if version.is_empty() {
        println!("\n{title}");
    } else {
        println!("\n{title} {version}");
    }
    if let Some(containers) = containers {
        println!("Containers: {containers}");
    }
}

pub fn unknown(problems: &[String]) -> Vec<String> {
    problems
        .iter()
        .map(|problem| format!("[unknown] {problem}"))
        .collect()
}

fn shown(problems: &[String]) -> Vec<String> {
    let mut found: Vec<(&String, usize)> = vec![];
    for problem in problems {
        match found.iter_mut().find(|(seen, _)| *seen == problem) {
            Some((_, count)) => *count += 1,
            None => found.push((problem, 1)),
        }
    }
    found
        .into_iter()
        .map(|(problem, count)| {
            let text = table::cut(problem, LONG);
            if count > 1 {
                format!("({count} times) {text}")
            } else {
                text
            }
        })
        .collect()
}

pub fn show_problems(problems: &[String]) {
    println!("\nProblems");
    if problems.is_empty() {
        println!("  none");
    }
    for problem in shown(problems) {
        println!("  {problem}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FACTS: [(&str, &str); 2] = [("missing", "missing movies"), ("queue", "queue")];

    #[test]
    fn a_repeated_problem_is_shown_once_with_its_count_and_cut() {
        let long = "x".repeat(900);
        let found = shown(&["a".into(), long.clone(), "b".into(), long]);
        assert_eq!(3, found.len());
        assert_eq!(("a", "b"), (found[0].as_str(), found[2].as_str()));
        assert!(found[1].starts_with("(2 times) xxx"));
        assert_eq!(LONG + "(2 times) ".len(), found[1].chars().count());
    }

    #[test]
    fn a_problem_is_shown_whole() {
        let detail = "x".repeat(300);
        let report = Report::new(
            Ok(json!({
                "findings": [{"severity": "medium", "source": "radarr", "detail": detail}],
                "errors": ["queue: timed out"],
                "facts": {"missing": [], "queue": []}
            })),
            &FACTS,
        );
        assert_eq!(
            vec![
                format!("[medium] radarr: {detail}"),
                "[error] queue: timed out".to_string()
            ],
            report.problems()
        );
    }

    #[test]
    fn a_fact_the_nas_did_not_read_is_unknown() {
        let report = Report::new(Ok(json!({"facts": {"missing": []}})), &FACTS);
        assert_eq!(Some(&json!([])), report.fact("missing"));
        assert_eq!(None, report.fact("queue"));
        assert_eq!(
            vec!["[unknown] queue: not read on the NAS".to_string()],
            report.problems()
        );
    }

    #[test]
    fn an_unreadable_report_leaves_every_fact_unknown() {
        let report = Report::new(Err("Cannot read the report of the NAS".into()), &FACTS);
        assert_eq!(None, report.fact("missing"));
        assert_eq!(
            vec!["[unknown] report: Cannot read the report of the NAS".to_string()],
            report.problems()
        );
    }
}
