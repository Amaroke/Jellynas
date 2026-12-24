use crate::nas;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const QUIET: SignedDuration = SignedDuration::from_hours(24);
const PROFILES: &str = "[.[] | {id, upgradeAllowed, cutoffFormatScore}]";
const MOVIES: &str = "[.[] | select(.monitored and .hasFile) | {id, profile: .qualityProfileId, searched: .lastSearchTime}]";
const SERIES: &str = "[.[] | select(.monitored and .statistics.episodeFileCount > 0) | {id, profile: .qualityProfileId}]";
const MOVIE_FILES: &str = "{id: .[0].movieId, files: [.[] | {id: .movieId, score: .customFormatScore, short: .qualityCutoffNotMet, added: .dateAdded}]}";
const EPISODE_FILES: &str = "{id: .[0].seriesId, files: [.[] | select(.monitored and .hasFile) | {id, score: .episodeFile.customFormatScore, short: .episodeFile.qualityCutoffNotMet, added: .episodeFile.dateAdded, searched: .lastSearchTime}]}";
const UPGRADED: &str = r#"[.[] | select(.data.reason == "Upgrade")] | length"#;

#[derive(Debug, PartialEq)]
pub struct Cutoff {
    pub never: usize,
    pub vain: usize,
    pub coming: usize,
    pub upgraded: u64,
    pub last: Option<Timestamp>,
}

pub fn script(app: &str) -> String {
    let (list, items, files, file_filter, deleted) = if app == "radarr" {
        ("movie", MOVIES, "moviefile?movieId=ID", MOVIE_FILES, 6)
    } else {
        (
            "series",
            SERIES,
            "episode?seriesId=ID&includeEpisodeFile=true",
            EPISODE_FILES,
            5,
        )
    };
    let base = nas::base(app);
    let (before, after) = files.split_once("ID").unwrap_or((files, ""));
    [
        nas::mark("profiles"),
        nas::read(app, "/api/v3/qualityprofile", PROFILES),
        nas::mark("items"),
        format!(
            "items=$(arr {app} <<'CALLS' | jq -c '{items}'\nurl = \"{base}/api/v3/{list}\"\nCALLS\n) || true\necho \"$items\"\n"
        ),
        nas::mark("files"),
        format!(
            "echo \"$items\" | jq -r '.[] | \"url = \\\"{base}/api/v3/{before}\\(.id){after}\\\"\"' | arr {app} | jq -c '{file_filter}' || true\n"
        ),
        nas::mark("upgraded"),
        format!(
            "echo \"url = \\\"{base}/api/v3/history/since?date=$(date -u -d '24 hours ago' +%FT%TZ)&eventType={deleted}\\\"\" | arr {app} | jq '{UPGRADED}' || true\n"
        ),
    ]
    .concat()
}

fn time(value: &Value) -> Option<Timestamp> {
    value.as_str()?.parse().ok()
}

pub fn parse(
    sections: &BTreeMap<String, String>,
    queued: &BTreeSet<u64>,
) -> Result<Cutoff, String> {
    let profiles = nas::json(sections, "profiles")?;
    let items = nas::json(sections, "items")?;
    let upgraded = nas::json(sections, "upgraded")?
        .as_u64()
        .ok_or("the upgrades of the day were not read")?;
    let answers = sections.get("files").map_or("", String::as_str);
    let files: BTreeMap<u64, Value> = serde_json::Deserializer::from_str(answers)
        .into_iter::<Value>()
        .map_while(Result::ok)
        .filter_map(|answer| Some((answer["id"].as_u64()?, answer)))
        .collect();
    let unread = nas::list(&items)
        .iter()
        .filter(|item| {
            item["id"]
                .as_u64()
                .is_none_or(|id| !files.contains_key(&id))
        })
        .count();
    if unread > 0 {
        let s = if unread == 1 { "" } else { "s" };
        return Err(format!("the files of {unread} item{s} were not read"));
    }
    let mut found = Cutoff {
        never: 0,
        vain: 0,
        coming: 0,
        upgraded,
        last: None,
    };
    for item in nas::list(&items) {
        let Some(profile) = nas::list(&profiles).iter().find(|profile| {
            profile["id"] == item["profile"] && profile["upgradeAllowed"] == Value::Bool(true)
        }) else {
            continue;
        };
        let wanted = profile["cutoffFormatScore"].as_i64().unwrap_or_default();
        let answer = item["id"].as_u64().and_then(|id| files.get(&id));
        for file in answer
            .map(|answer| nas::list(&answer["files"]))
            .unwrap_or_default()
        {
            let searched = time(&file["searched"])
                .or_else(|| time(&item["searched"]))
                .filter(|searched| time(&file["added"]).is_none_or(|added| *searched > added));
            found.last = found.last.max(searched);
            let below = file["short"] == Value::Bool(true)
                || file["score"].as_i64().is_some_and(|score| score < wanted);
            if !below {
                continue;
            }
            let part = file["id"].as_u64().or_else(|| item["id"].as_u64());
            if part.is_some_and(|id| queued.contains(&id)) {
                found.coming += 1;
            } else if searched.is_some() {
                found.vain += 1;
            } else {
                found.never += 1;
            }
        }
    }
    Ok(found)
}

pub fn line(cutoff: &Cutoff, noun: &str, waiting: Option<usize>) -> String {
    let waiting = waiting.map_or("unknown".into(), |count| count.to_string());
    format!(
        "Below the cutoff: {} {noun}, {} in the queue, {} never searched since they came, {} searched in vain. Upgraded in 24 h: {}. Waiting for approval: {waiting}.",
        cutoff.coming + cutoff.never + cutoff.vain,
        cutoff.coming,
        cutoff.never,
        cutoff.vain,
        cutoff.upgraded,
    )
}

pub fn problem(cutoff: &Cutoff, now: Timestamp) -> Option<String> {
    let left = cutoff.never + cutoff.vain;
    if left == 0 {
        return None;
    }
    let since = match cutoff.last {
        None => "never searched".to_string(),
        Some(last) => {
            let quiet = now.duration_since(last);
            if quiet < QUIET {
                return None;
            }
            format!("no search for {} h", quiet.as_hours())
        }
    };
    Some(format!(
        "[medium] Upgrades: {since}, {left} still below the cutoff"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAS: &str = r#"@@ profiles
[{"id": 1, "upgradeAllowed": true, "cutoffFormatScore": 100}, {"id": 2, "upgradeAllowed": false, "cutoffFormatScore": 100}]
@@ items
[{"id": 5, "profile": 1}, {"id": 6, "profile": 2}, {"id": 7, "profile": 1, "searched": "2026-12-23T10:00:00Z"}]
@@ files
{"id": 5, "files": [
  {"id": 51, "score": 50, "short": false, "added": "2026-12-20T00:00:00Z", "searched": "2026-12-19T00:00:00Z"},
  {"id": 52, "score": 50, "short": false, "added": "2026-12-20T00:00:00Z", "searched": "2026-12-22T00:00:00Z"},
  {"id": 53, "score": 50, "short": false, "added": "2026-12-20T00:00:00Z", "searched": "2026-12-22T00:00:00Z"},
  {"score": 100, "short": true, "added": "2026-12-20T00:00:00Z", "searched": null},
  {"score": 100, "short": false, "added": "2026-12-20T00:00:00Z", "searched": null}
]}
{"id": 6, "files": [{"score": 0, "short": true, "added": "2026-12-20T00:00:00Z", "searched": null}]}
{"id": 7, "files": [{"score": 1, "short": false, "added": "2026-12-20T00:00:00Z"}]}
@@ upgraded
12
"#;

    fn read(text: &str) -> Result<Cutoff, String> {
        parse(&nas::sections(text), &BTreeSet::from([52, 7]))
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn a_file_searched_since_it_came_and_out_of_the_queue_was_searched_in_vain() {
        assert_eq!(
            Ok(Cutoff {
                never: 2,
                vain: 1,
                coming: 2,
                upgraded: 12,
                last: Some(at("2026-12-23T10:00:00Z")),
            }),
            read(NAS)
        );
    }

    #[test]
    fn an_item_the_nas_did_not_answer_for_leaves_the_cutoff_unknown() {
        let text = NAS.replace(r#"{"id": 6, "files""#, r#"{"id": 60, "files""#);
        assert_eq!(Err("the files of 1 item were not read".into()), read(&text));
    }

    #[test]
    fn an_unread_part_leaves_the_cutoff_unknown() {
        for name in ["profiles", "items", "upgraded"] {
            let text = NAS.replace(&format!("@@ {name}"), "@@ other");
            assert!(read(&text).is_err(), "{name}");
        }
    }

    #[test]
    fn a_day_without_a_search_is_a_problem_while_some_are_left() {
        let cutoff = read(NAS).unwrap();
        assert_eq!(None, problem(&cutoff, at("2026-12-24T09:00:00Z")));
        assert_eq!(
            Some("[medium] Upgrades: no search for 26 h, 3 still below the cutoff".into()),
            problem(&cutoff, at("2026-12-24T12:00:00Z"))
        );
        let done = Cutoff {
            never: 0,
            vain: 0,
            ..cutoff
        };
        assert_eq!(None, problem(&done, at("2026-12-24T12:00:00Z")));
    }

    #[test]
    fn items_never_searched_are_a_problem() {
        let cutoff = Cutoff {
            never: 3,
            vain: 0,
            coming: 0,
            upgraded: 0,
            last: None,
        };
        assert_eq!(
            Some("[medium] Upgrades: never searched, 3 still below the cutoff".into()),
            problem(&cutoff, at("2026-12-24T12:00:00Z"))
        );
    }
}
