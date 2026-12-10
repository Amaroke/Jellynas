use crate::backup::backup_hour;
use crate::compose::{re, read, root};

fn table() -> Vec<Vec<String>> {
    let text = read(&root().join("README.md"));
    let start = text
        .find("\n## Scheduled tasks\n")
        .expect("a Scheduled tasks section in the README");
    let section = &text[start + 1..];
    let end = section[3..]
        .find("\n## ")
        .map_or(section.len(), |at| at + 3);
    section[..end]
        .lines()
        .filter(|line| line.starts_with('|') && !line.starts_with("| --"))
        .map(|line| {
            line.trim_matches('|')
                .split(" | ")
                .map(|cell| cell.trim().to_string())
                .collect()
        })
        .collect()
}

fn times_of(task: &str) -> Vec<String> {
    let rows = table();
    let found: Vec<String> = rows
        .iter()
        .filter(|row| row.get(1).is_some_and(|cell| cell.contains(task)))
        .map(|row| row[0].clone())
        .collect();
    assert!(!found.is_empty(), "no row for {task} in {rows:?}");
    found
}

fn clock(source: &str, pattern: &str) -> String {
    let found = re(pattern).captures(source).unwrap();
    format!("{}:{:0>2}", &found[1], &found[2])
}

#[test]
fn the_table_gives_the_time_of_the_backup() {
    let text = read(&root().join("services/backup/compose.yaml"));
    let found = re(r"BACKUP_CRON_EXPRESSION: (\d+) (\d+) \* \* \*")
        .captures(&text)
        .unwrap();
    assert_eq!(
        vec![format!("{}:{:0>2}", &found[2], &found[1])],
        times_of("[Backup](#backup)")
    );
}

#[test]
fn the_table_gives_the_hour_doco_cd_skips() {
    let hour = backup_hour();
    assert_eq!(
        vec![format!("Every minute, but {hour}:00 to {}:00", hour + 1)],
        times_of("[doco-cd](#doco-cd)")
    );
}

#[test]
fn the_table_gives_the_time_of_the_pass_of_policy() {
    let text = read(&root().join("services/policy/src/main.rs"));
    let time = clock(&text, r"const PASS_AT: Time = time\((\d+), (\d+),");
    assert_eq!(vec![time], times_of("Pass of [policy](#policy)"));
}

#[test]
fn the_table_gives_the_time_of_the_discord_messages() {
    let text = read(&root().join("services/discord-posts/src/main.rs"));
    let time = clock(&text, r"PUBLISH_AT: Time = Time::constant\((\d+), (\d+),");
    assert_eq!(
        vec![time],
        times_of("[Discord messages](#discord-messages)")
    );
}

#[test]
fn the_table_gives_the_time_of_the_list_of_issues() {
    let text = read(&root().join("services/discord-posts/src/main.rs"));
    let time = clock(&text, r"SUMMARY_AT: Time = Time::constant\((\d+), (\d+),");
    assert_eq!(
        vec!["Every hour".to_string(), time],
        times_of("[Issues on Discord](#issues-on-discord)")
    );
}
