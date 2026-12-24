use crate::menu::Action;
use crate::{nas, report, table};
use std::collections::BTreeMap;

const LOGIN: &str = r#"-s -b "" -o /dev/null --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" http://gluetun:8080/api/v2/auth/login"#;
const STOPPED: &str = r#"[.[] | select(.state == "stoppedDL" or .state == "pausedDL") | {hash, size, category, name}]"#;

#[derive(Debug, PartialEq)]
pub struct Group {
    pub id: String,
    pub title: String,
    pub hashes: Vec<String>,
    pub bytes: u64,
}

#[derive(Debug, PartialEq)]
pub struct Paused {
    pub groups: Vec<Group>,
    pub others: Vec<(String, String, u64)>,
}

pub fn script() -> String {
    let queue = |app: &str, include: &str, item: &str| {
        format!(
            "{}{}",
            nas::mark(app),
            nas::read(
                app,
                &format!("/api/v3/queue?pageSize=5000&{include}=true"),
                &format!(
                    "[.records[] | {{hash: .downloadId, id: .{item}Id, title: .{item}.title}}] | unique"
                ),
            )
        )
    };
    format!(
        "{}docker exec cross-seed sh -c 'curl {LOGIN} --next -s -b \"\" \"http://gluetun:8080/api/v2/torrents/info?filter=stopped\"' | jq -c '{STOPPED}' || true\n{}{}",
        nas::mark("stopped"),
        queue("radarr", "includeMovie", "movie"),
        queue("sonarr", "includeSeries", "series"),
    )
}

pub fn parse(text: &str) -> Result<Paused, String> {
    let sections = nas::sections(text);
    let stopped = nas::json(&sections, "stopped")?;
    let mut owners: BTreeMap<String, (String, String)> = BTreeMap::new();
    for (app, kind) in [("radarr", "movie"), ("sonarr", "series")] {
        for item in nas::list(&nas::json(&sections, app)?) {
            if let (Some(hash), Some(id)) = (item["hash"].as_str(), item["id"].as_u64()) {
                owners.insert(
                    hash.to_lowercase(),
                    (format!("{kind}-{id}"), table::text(&item["title"])),
                );
            }
        }
    }
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut others = vec![];
    for torrent in nas::list(&stopped) {
        let hash = table::text(&torrent["hash"]).to_lowercase();
        let bytes = torrent["size"].as_u64().unwrap_or(0);
        let Some((id, title)) = owners.get(&hash) else {
            others.push((
                table::text(&torrent["category"]),
                table::text(&torrent["name"]),
                bytes,
            ));
            continue;
        };
        let group = groups.entry(id.clone()).or_insert_with(|| Group {
            id: id.clone(),
            title: title.clone(),
            hashes: vec![],
            bytes: 0,
        });
        group.hashes.push(hash);
        group.bytes += bytes;
    }
    let mut groups: Vec<Group> = groups.into_values().collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.bytes));
    Ok(Paused { groups, others })
}

fn size(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

fn resume(hashes: &[String], first: bool) -> String {
    let hashes = hashes.join("|");
    let top = if first {
        format!(
            " --next -sS --fail-with-body -b \"\" -d \"hashes={hashes}\" http://gluetun:8080/api/v2/torrents/topPrio"
        )
    } else {
        String::new()
    };
    format!(
        "docker exec cross-seed sh -c 'curl --fail-early {LOGIN} --next -sS --fail-with-body -b \"\" -d \"hashes={hashes}\" http://gluetun:8080/api/v2/torrents/start{top}'\n"
    )
}

pub fn actions(text: &str) -> Vec<Action> {
    let Ok(paused) = parse(text) else {
        return vec![];
    };
    let action = |id: &str, label: String, hashes: Vec<String>, first: bool| {
        Action::new(format!("downloads:{id}"), label, move || {
            nas::run(&resume(&hashes, first))?;
            println!("Resumed.");
            Ok(())
        })
    };
    let every: Vec<String> = paused
        .groups
        .iter()
        .flat_map(|group| group.hashes.clone())
        .collect();
    let mut found = vec![];
    if paused.groups.len() > 1 {
        let bytes = paused.groups.iter().map(|group| group.bytes).sum();
        found.push(action(
            "all",
            format!(
                "Resume the {} paused downloads ({})",
                every.len(),
                size(bytes)
            ),
            every,
            false,
        ));
    }
    found.extend(paused.groups.into_iter().map(|group| {
        action(
            &group.id,
            format!("Resume {} first ({})", group.title, size(group.bytes)),
            group.hashes,
            true,
        )
    }));
    found
}

pub fn show(text: &str) {
    report::banner("Paused downloads", "", None);
    let paused = parse(text);
    let rows = paused.as_ref().ok().map(|paused| {
        paused
            .groups
            .iter()
            .map(|group| {
                vec![
                    group.title.clone(),
                    group.hashes.len().to_string(),
                    size(group.bytes),
                ]
            })
            .collect()
    });
    table::print_known("Waiting for approval", &["Title", "Torrents", "Size"], rows);
    if let Ok(paused) = &paused
        && !paused.others.is_empty()
    {
        let rows: Vec<Vec<String>> = paused
            .others
            .iter()
            .map(|(category, name, bytes)| vec![category.clone(), name.clone(), size(*bytes)])
            .collect();
        table::print(
            "Paused outside Radarr and Sonarr",
            &["Category", "Name", "Size"],
            &rows,
        );
    }
    report::show_problems(&report::unknown(
        &paused.err().into_iter().collect::<Vec<_>>(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAS: &str = r#"@@ stopped
[{"hash": "aa", "size": 2000000000, "category": "shows", "name": "Lost.S01"},
 {"hash": "bb", "size": 3000000000, "category": "shows", "name": "Lost.S02"},
 {"hash": "cc", "size": 9000000000, "category": "movies", "name": "Heat.1995"},
 {"hash": "dd", "size": 1000000000, "category": "farm", "name": "Other"}]
@@ radarr
[{"hash": "CC", "id": 4, "title": "Heat"}]
@@ sonarr
[{"hash": "AA", "id": 2, "title": "Lost"}, {"hash": "BB", "id": 2, "title": "Lost"}, {"hash": "EE", "id": 3, "title": "Running"}]
"#;

    #[test]
    fn the_paused_downloads_group_by_movie_and_series_biggest_first() {
        let paused = parse(NAS).unwrap();
        assert_eq!(
            vec![
                Group {
                    id: "movie-4".into(),
                    title: "Heat".into(),
                    hashes: vec!["cc".into()],
                    bytes: 9_000_000_000
                },
                Group {
                    id: "series-2".into(),
                    title: "Lost".into(),
                    hashes: vec!["aa".into(), "bb".into()],
                    bytes: 5_000_000_000
                },
            ],
            paused.groups
        );
        assert_eq!(
            vec![("farm".to_string(), "Other".to_string(), 1_000_000_000)],
            paused.others
        );
    }

    #[test]
    fn a_refused_resume_is_never_hidden_by_the_next_call() {
        let script = resume(&["aa".into(), "bb".into()], true);
        assert!(script.contains("curl --fail-early "));
        assert_eq!(2, script.matches("--fail-with-body").count());
        assert_eq!(2, script.matches("hashes=aa|bb").count());
        assert!(!resume(&["aa".into()], false).contains("topPrio"));
    }

    #[test]
    fn an_unread_queue_is_an_error() {
        for name in ["stopped", "radarr", "sonarr"] {
            assert!(
                parse(&NAS.replace(&format!("@@ {name}"), "@@ other")).is_err(),
                "{name}"
            );
        }
    }
}
