use crate::backup::backup_hour;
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
fn polls_main_of_the_repo_every_minute_but_in_the_hour_of_the_backup() {
    let targets = poll_targets();
    let main: Vec<_> = targets
        .iter()
        .filter(|target| {
            target.get("url").map(String::as_str) == Some(REPO)
                && target.get("reference").map(String::as_str) == Some("main")
        })
        .collect();
    assert_eq!(1, main.len(), "{targets:?}");
    assert_eq!(None, main[0].get("interval"));
    let schedule = main[0]["schedule"].trim_matches('"');
    let fields: Vec<&str> = schedule.split(' ').collect();
    assert_eq!(
        ["*", "*", "*", "*"],
        [fields[0], fields[2], fields[3], fields[4]]
    );
    let polled: Vec<u32> = fields[1]
        .split(',')
        .flat_map(|range| {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            first.parse::<u32>().unwrap()..=last.parse().unwrap()
        })
        .collect();
    let others: Vec<u32> = (0..24).filter(|hour| *hour != backup_hour()).collect();
    assert_eq!(others, polled);
}

#[test]
fn doco_cd_reads_its_schedule_in_the_time_of_the_nas() {
    let text = read(&doco_cd());
    assert!(text.contains("- /etc/localtime:/etc/localtime:ro"));
    assert!(text.contains("\n      TZ: /etc/localtime\n"));
}
