use crate::backup::{backup_hour, backup_setting};
use crate::compose::{re, read, root, text, yaml};

fn table() -> Vec<Vec<String>> {
    read(&root().join("docs/agents/scheduled-tasks.md"))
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

fn daily(cron: &str) -> String {
    let found = re(r"^(\d+) (\d+) \* \* \*$").captures(cron).unwrap();
    format!("{}:{:0>2}", &found[2], &found[1])
}

fn weekly(cron: &str) -> String {
    let (time, day) = cron.rsplit_once(' ').unwrap();
    let days = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let day = days[day.parse::<usize>().unwrap()];
    format!("{day} at {}", daily(&format!("{time} *")))
}

fn clock(source: &str, pattern: &str) -> String {
    let found = re(pattern).captures(source).unwrap();
    format!("{}:{:0>2}", &found[1], &found[2])
}

#[test]
fn the_table_gives_the_time_of_the_backup() {
    let cron = backup_setting("BACKUP_CRON_EXPRESSION").unwrap();
    assert_eq!(vec![weekly(&cron)], times_of("Backup of appdata"));
}

#[test]
fn the_table_gives_the_hour_doco_cd_skips() {
    let hour = backup_hour();
    assert_eq!(
        vec![format!("Every minute, but {hour}:00 to {}:00", hour + 1)],
        times_of("Poll of doco-cd")
    );
}

#[test]
fn the_table_gives_the_time_of_the_pass_of_policy() {
    let text = read(&root().join("services/policy/src/agenda.rs"));
    let time = clock(&text, r"const PASS_AT: Time = time\((\d+), (\d+),");
    assert_eq!(vec![time], times_of("Pass of policy"));
}

#[test]
fn the_table_gives_the_time_of_the_discord_messages() {
    let text = read(&root().join("services/discord-posts/src/main.rs"));
    let time = clock(&text, r"PUBLISH_AT: Time = Time::constant\((\d+), (\d+),");
    assert_eq!(vec![time], times_of("Discord messages"));
}

#[test]
fn the_table_gives_the_time_of_the_list_of_issues() {
    let text = read(&root().join("services/discord-posts/src/main.rs"));
    let time = clock(&text, r"SUMMARY_AT: Time = Time::constant\((\d+), (\d+),");
    assert_eq!(
        vec!["Every hour".to_string(), time],
        times_of("Issues on Discord")
    );
}

fn every(source: &str, name: &str) -> String {
    let found = re(&format!(
        r"const {name}: Duration = Duration::from_secs\((\d+)(?: \* (\d+))?\);"
    ))
    .captures(source)
    .unwrap();
    let seconds: u64 = found[1].parse::<u64>().unwrap()
        * found
            .get(2)
            .map_or(1, |factor| factor.as_str().parse().unwrap());
    match seconds / 60 {
        1 => "Every minute".to_string(),
        minutes => format!("Every {minutes} minutes"),
    }
}

#[test]
fn the_table_gives_the_sync_of_the_trash_proposals() {
    let text = read(&root().join("services/policy/src/agenda.rs"));
    assert_eq!(vec![every(&text, "TRASH_EVERY")], times_of("Deletions"));
}

#[test]
fn the_table_gives_the_loop_of_the_nyaa_tags() {
    let text = read(&root().join("services/policy/src/agenda.rs"));
    assert_eq!(vec![every(&text, "NAMES_EVERY")], times_of("Nyaa tags"));
}

#[test]
fn the_table_gives_the_time_of_the_sync_of_recyclarr() {
    let settings = yaml(&root().join("services/recyclarr/settings.yml"));
    let cron = text(&settings["server"]["schedule"]["cron"]).unwrap();
    assert_eq!(vec![daily(&cron)], times_of("Sync of Recyclarr"));
}
