use crate::compose::{all_services, doco_cd, has, re, read, root, section};
use std::collections::BTreeMap;

const REPO: &str = "https://github.com/Amaroke/Jellynas.git";

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn poll_targets() -> Vec<BTreeMap<String, String>> {
    let text = read(&doco_cd());
    let lines: Vec<&str> = text.lines().collect();
    let header = re(r"^\s+POLL_CONFIG: \|$");
    let entry = re(r"^\s*(- )?([a-z_]+): (.+)$");
    let start = lines.iter().position(|line| header.is_match(line)).unwrap();
    let inner = indent(lines[start]) + 2;
    let mut targets: Vec<BTreeMap<String, String>> = Vec::new();
    for line in &lines[start + 1..] {
        if !line.trim().is_empty() && indent(line) < inner {
            break;
        }
        let Some(found) = entry.captures(line) else {
            continue;
        };
        if found.get(1).is_some() {
            targets.push(BTreeMap::new());
        }
        targets
            .last_mut()
            .unwrap()
            .insert(found[2].to_string(), found[3].trim().to_string());
    }
    targets
}

#[test]
fn the_services_of_the_trackers_receive_the_env_file_doco_cd_reads() {
    let env = "/jellynas/.env";
    assert!(read(&doco_cd()).contains(&format!(":{env}:ro")));
    assert!(read(&root().join(".doco-cd.yml")).contains(&format!("- {env}")));
    let services = all_services();
    for service in ["ratio", "dashboard", "cross-seed"] {
        let files = section(&services[service], "env_file");
        assert!(has(&files, &format!("      - path: {env}")), "{service}");
        assert!(has(&files, "        required: false"), "{service}");
    }
}

#[test]
fn polls_main_of_the_repo_every_minute() {
    let targets = poll_targets();
    let main: Vec<_> = targets
        .iter()
        .filter(|target| {
            target.get("url").map(String::as_str) == Some(REPO)
                && target.get("reference").map(String::as_str) == Some("main")
        })
        .collect();
    assert_eq!(1, main.len(), "{targets:?}");
    assert_eq!(Some("1m"), main[0].get("interval").map(String::as_str));
}
