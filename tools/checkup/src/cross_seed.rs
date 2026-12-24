use crate::menu::Action;
use crate::{nas, report, table};
use serde_json::Value;
use std::collections::BTreeMap;

const STORM: u64 = 100;
const UNREADABLE: &str = "unreadable";

const READ: &str = r##"A=/mnt/tank/appdata/cross-seed
DB="file:$A/cross-seed.db?mode=ro"
echo '@@ container'
docker inspect cross-seed --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}' || echo missing
seeding=$(docker exec cross-seed sh -c 'curl -s -b "" -o /dev/null \
  --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" \
  http://gluetun:8080/api/v2/auth/login \
  --next -s -b "" "http://gluetun:8080/api/v2/torrents/info?filter=completed"' |
  jq -c '[.[] | select(.state | test("^(stopped|paused|error|missing)") | not) | .hash]' 2>/dev/null)
echo '@@ seeding'
echo "${seeding:-unreadable}" | jq -r length 2>/dev/null || echo unreadable
echo '@@ trackers'
if trackers=$(sqlite3 -readonly -json "$DB" <<SQL
with sources as (
  select distinct title from client_searchee
  where save_path not like '/data/torrents/cross-seed/%'),
seeds as (
  select distinct i.id, c.info_hash, c.title,
    c.save_path like '/data/torrents/cross-seed/%' as crossed
  from indexer i, json_each(i.trackers) a, client_searchee c, json_each(c.trackers) b
  where a.value = b.value
    and c.info_hash in (select value from json_each('${seeding:-[]}'))),
covered as (
  select seeds.id, sources.title from seeds
    join sources on sources.title = seeds.title
  union
  select seeds.id, sources.title from seeds
    join decision d on d.info_hash = seeds.info_hash
    join searchee s on s.id = d.searchee_id
    join sources on sources.title = s.name
    where seeds.crossed)
select i.name as tracker,
  (select count(*) from sources) as sources,
  (select count(distinct s.name) from searchee s
    join sources on sources.title = s.name
    join timestamp t on t.searchee_id = s.id
    where t.indexer_id = i.id) as searched,
  (select count(*) from covered where covered.id = i.id) as seeded,
  (select count(*) from seeds where seeds.id = i.id and crossed) as crossSeeds,
  case when i.retry_after > strftime('%s', 'now') * 1000
    then i.status || ' until ' || datetime(i.retry_after / 1000, 'unixepoch', 'localtime')
    else 'ok' end as state,
  (select datetime(max(last_searched) / 1000, 'unixepoch', 'localtime')
    from timestamp where indexer_id = i.id) as lastSearch
from indexer i where i.active order by i.name;
SQL
); then echo "${trackers:-[]}"; else echo unreadable; fi
echo '@@ waiting'
if [ -d "$A/cross-seeds" ]; then
  ls "$A/cross-seeds" | sed -E 's/^\[[^]]*\]\[([^]]*)\].*/\1/' | sort | uniq -c
else
  echo unreadable
fi
info=$(ls -tr "$A"/logs/info.*.log 2>/dev/null | tail -2)
logs() { echo "$info" | xargs cat; }
echo '@@ injection'
if [ -z "$info" ]; then echo unreadable; else
logs | grep -F '[inject]' | tac |
  awk '/Injected [0-9]+\//{n++} n==1' |
  grep -E '\([0-9]+/[0-9]+\) .*/cross-seeds/.*\.torrent ' |
  while IFS= read -r line; do
    hash=$(printf '%s\n' "$line" | sed -nE 's/.*\[([0-9a-f]+)\.\.\.\]\.torrent .*/\1/p')
    if [ -n "$hash" ] && ls "$A/cross-seeds" 2>/dev/null | grep -qF "[$hash"; then
      printf '%s\n' "$line"
    fi
  done |
  sed -E 's/ using stalled source .*/ using stalled source/
    s/.*\/cross-seeds\/\[[^]]*\]\[([^]]*)\](.*)\[([0-9a-f]+)\.\.\.\]\.torrent (.*)/\1 | \2 | \3 | \4/' |
  sort
fi
echo '@@ search'
if [ -z "$info" ]; then echo unreadable; else
logs | grep -E '\[search\] (\([0-9]+/[0-9]+\)|Found [0-9]+ cross seeds)' | tail -1 | cut -c1-160
fi
echo '@@ now'
date '+%F %T'
echo '@@ allowed'
sqlite3 -readonly "$DB" \
  "select datetime(last_run / 1000, 'unixepoch', 'localtime') from job_log where name = 'search'" || echo unreadable
echo '@@ refusals'
if [ -r "$A/logs/verbose.current.log" ]; then
  since=$(date -d "@$(( $(date +%s) - 600 ))" '+%F %T')
  tail -n 50000 "$A/logs/verbose.current.log" |
    awk -v since="$since" '($1 " " $2) >= since && /Received 403 from API/' | wc -l
else
  echo unreadable
fi
"##;

const SEARCH: &str = r#"docker exec cross-seed sh -c 'curl -s -X POST -H "X-Api-Key: $CROSS_SEED_API_KEY" \
  -d name=search http://localhost:2468/api/job'
"#;

#[derive(Debug, Default, PartialEq)]
pub struct State {
    container: Option<String>,
    seeding: Option<u64>,
    trackers: Option<Vec<Value>>,
    waiting: Option<BTreeMap<String, u64>>,
    injections: Option<Vec<Injection>>,
    search: Option<String>,
    now: Option<String>,
    allowed: Option<String>,
    refusals: Option<u64>,
}

#[derive(Debug, PartialEq)]
struct Injection {
    tracker: String,
    title: String,
    hash: String,
    reason: String,
}

#[derive(Debug, PartialEq)]
enum Offer {
    Search,
    DeadEnds(Vec<(String, String)>),
    Restart(u64),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Search => "Launch the search of the new sources".into(),
            Offer::DeadEnds(dead) => format!("Delete the {} dead ends", dead.len()),
            Offer::Restart(count) => {
                format!("Restart cross-seed, qBittorrent refused it {count} times in 10 minutes")
            }
        }
    }
}

pub fn script() -> String {
    READ.into()
}

pub fn show(text: &str) {
    print(&parse(text));
}

pub fn actions(text: &str) -> Vec<Action> {
    offers(&parse(text))
        .into_iter()
        .map(|offer| {
            let (id, question) = match &offer {
                Offer::Restart(_) => ("restart", None),
                Offer::Search => ("search", None),
                Offer::DeadEnds(dead) => {
                    let names: Vec<String> = dead
                        .iter()
                        .map(|(hash, title)| format!("  {title} ({hash})"))
                        .collect();
                    let question = format!(
                        "Dead ends:\n{}\nDelete these {} torrent files?",
                        names.join("\n"),
                        dead.len()
                    );
                    ("dead-ends", Some(question))
                }
            };
            let action = Action::new(format!("cross-seed:{id}"), offer.label(), move || {
                act(&offer)
            });
            match question {
                Some(question) => action.confirm(question),
                None => action,
            }
        })
        .collect()
}

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

fn lines<T>(text: &str, read: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(read)
        .collect()
}

fn injection(line: &str) -> Option<Injection> {
    let parts: Vec<&str> = line.split(" | ").map(str::trim).collect();
    let at = (2..parts.len().saturating_sub(1)).find(|at| {
        !parts[*at].is_empty() && parts[*at].chars().all(|letter| letter.is_ascii_hexdigit())
    })?;
    Some(Injection {
        tracker: parts[0].to_string(),
        title: parts[1..at].join(" | "),
        hash: parts[at].to_string(),
        reason: parts[at + 1..]
            .join(" | ")
            .trim_start_matches("- ")
            .to_string(),
    })
}

pub fn parse(text: &str) -> State {
    let sections = nas::sections(text);
    let section = |name: &str| {
        sections
            .get(name)
            .map(|text| text.trim())
            .filter(|text| *text != UNREADABLE)
    };
    let filled = |name: &str| section(name).filter(|text| !text.is_empty());
    State {
        container: filled("container").map(str::to_string),
        seeding: section("seeding").and_then(|text| text.parse().ok()),
        trackers: section("trackers").and_then(|text| serde_json::from_str(text).ok()),
        waiting: section("waiting").and_then(|text| {
            lines(text, |line| {
                let (count, tracker) = line.trim().split_once(' ')?;
                Some((tracker.trim().to_string(), count.parse().ok()?))
            })
            .map(|found| found.into_iter().collect())
        }),
        injections: section("injection").and_then(|text| lines(text, injection)),
        search: section("search").map(str::to_string),
        now: filled("now").map(str::to_string),
        allowed: section("allowed").map(str::to_string),
        refusals: section("refusals").and_then(|text| text.parse().ok()),
    }
}

fn under_way(search: &str) -> bool {
    search.contains("[search] (")
}

fn cause(reason: &str) -> &str {
    if reason.contains("TORRENT_NOT_COMPLETE") || reason.contains("stalled source") {
        "source not downloaded yet, approve it in qBittorrent"
    } else if reason.contains("ALREADY_EXISTS") {
        "already in qBittorrent"
    } else if reason.contains("has no matches") {
        "dead end, the titles differ too much"
    } else {
        reason
    }
}

fn dead_ends(injections: &[Injection]) -> Vec<(String, String)> {
    injections
        .iter()
        .filter(|injection| injection.reason.contains("has no matches"))
        .map(|injection| (injection.hash.clone(), injection.title.clone()))
        .collect()
}

fn search_allowed(state: &State) -> bool {
    let (Some(trackers), Some(search), Some(now), Some(allowed)) =
        (&state.trackers, &state.search, &state.now, &state.allowed)
    else {
        return false;
    };
    let behind = trackers
        .iter()
        .any(|tracker| number(&tracker["searched"]) < number(&tracker["sources"]));
    behind && !under_way(search) && now >= allowed
}

fn offers(state: &State) -> Vec<Offer> {
    let mut found = vec![];
    if let Some(refusals) = state.refusals.filter(|count| *count >= STORM) {
        found.push(Offer::Restart(refusals));
    }
    if search_allowed(state) {
        found.push(Offer::Search);
    }
    let dead = state
        .injections
        .as_deref()
        .map(dead_ends)
        .unwrap_or_default();
    if !dead.is_empty() {
        found.push(Offer::DeadEnds(dead));
    }
    found
}

fn unknown(state: &State) -> Vec<String> {
    let facts = [
        ("container", state.container.is_none()),
        ("seeding in qBittorrent", state.seeding.is_none()),
        ("trackers", state.trackers.is_none()),
        ("waiting cross-seeds", state.waiting.is_none()),
        ("last injection", state.injections.is_none()),
        ("search", state.search.is_none()),
        ("time on the NAS", state.now.is_none()),
        ("last search run", state.allowed.is_none()),
        ("refusals of qBittorrent", state.refusals.is_none()),
    ];
    facts
        .iter()
        .filter(|(_, missing)| *missing)
        .map(|(name, _)| format!("{name}: not read on the NAS"))
        .collect()
}

fn problems(state: &State) -> Vec<String> {
    let mut found = vec![];
    if let Some(container) = state
        .container
        .as_deref()
        .filter(|state| !state.starts_with("running"))
    {
        found.push(format!("[high] cross-seed: the container is {container}"));
    }
    if let Some(refusals) = state.refusals.filter(|count| *count > 0) {
        found.push(format!(
            "[medium] qBittorrent: refused {refusals} requests of cross-seed in the last 10 minutes"
        ));
    }
    for tracker in state.trackers.iter().flatten() {
        let tracker_state = table::text(&tracker["state"]);
        if tracker_state != "ok" {
            found.push(format!(
                "[low] {}: {tracker_state}",
                table::text(&tracker["tracker"])
            ));
        }
    }
    found.extend(report::unknown(&unknown(state)));
    found
}

fn search_line(state: &State) -> String {
    match (&state.search, &state.allowed) {
        (None, _) => table::UNKNOWN.into(),
        (Some(search), _) if under_way(search) => format!("under way, {search}"),
        (Some(_), None) => format!("done, an early search is allowed from {}", table::UNKNOWN),
        (Some(_), Some(allowed)) if allowed.is_empty() => {
            "never run, a search is allowed now".into()
        }
        (Some(_), Some(allowed)) => format!("done, an early search is allowed from {allowed}"),
    }
}

fn print(state: &State) {
    report::banner(
        "cross-seed",
        "",
        Some(&format!(
            "cross-seed {}",
            state.container.as_deref().unwrap_or(table::UNKNOWN)
        )),
    );
    println!(
        "Seeding in qBittorrent: {}",
        state
            .seeding
            .map_or(table::UNKNOWN.into(), |count| count.to_string())
    );
    let known = |value: &Value| {
        if state.seeding.is_some() {
            table::text(value)
        } else {
            table::UNKNOWN.into()
        }
    };
    let rows = state.trackers.as_ref().map(|trackers| {
        trackers
            .iter()
            .map(|tracker| {
                let name = table::text(&tracker["tracker"]);
                let sources = table::text(&tracker["sources"]);
                vec![
                    name.clone(),
                    format!("{}/{sources}", table::text(&tracker["searched"])),
                    format!("{}/{sources}", known(&tracker["seeded"])),
                    known(&tracker["crossSeeds"]),
                    state
                        .waiting
                        .as_ref()
                        .map_or(table::UNKNOWN.into(), |waiting| {
                            waiting.get(&name).map_or("0".into(), u64::to_string)
                        }),
                    table::text(&tracker["state"]),
                    table::text(&tracker["lastSearch"]),
                ]
            })
            .collect()
    });
    table::print_known(
        "Progress",
        &[
            "Tracker",
            "Searched",
            "Seeded",
            "Cross-seeds",
            "Waiting",
            "State",
            "Last search",
        ],
        rows,
    );
    let rows = state.injections.as_ref().map(|injections| {
        injections
            .iter()
            .map(|injection| {
                vec![
                    injection.tracker.clone(),
                    injection.title.clone(),
                    injection.hash.clone(),
                    cause(&injection.reason).to_string(),
                ]
            })
            .collect()
    });
    table::print_known(
        "Last injection",
        &["Tracker", "Title", "Hash", "Cause"],
        rows,
    );
    println!("\nSearch: {}", search_line(state));
    report::show_problems(&problems(state));
}

fn act(offer: &Offer) -> Result<(), String> {
    let (script, done) = match offer {
        Offer::Search => (SEARCH.to_string(), "Search launched"),
        Offer::DeadEnds(dead) => {
            let hashes: Vec<&str> = dead.iter().map(|(hash, _)| hash.as_str()).collect();
            (
                format!(
                    "for hash in {}; do\n  find /mnt/tank/appdata/cross-seed/cross-seeds -maxdepth 1 -name \"*\\[$hash*\\].torrent\" -print -delete\ndone\n",
                    hashes.join(" ")
                ),
                "Deleted",
            )
        }
        Offer::Restart(_) => ("docker restart cross-seed\n".into(), "Restarted"),
    };
    let out = nas::run(&script)?;
    let out = out.trim();
    if out.is_empty() {
        println!("{done}, the NAS said nothing more.");
    } else {
        println!("{done}. The NAS answered:\n{out}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = "@@ container
running healthy
@@ seeding
120
@@ trackers
[{\"tracker\":\"ALPHA\",\"sources\":10,\"searched\":8,\"seeded\":4,\"crossSeeds\":2,\"state\":\"ok\",\"lastSearch\":\"2026-12-06 09:29:00\"}]
@@ waiting
      2 ALPHA
@@ injection
ALPHA | Heat 1995 | 0a1b2c3d | has no matches
ALPHA | Dune 2021 | 4e5f6a7b | - TORRENT_NOT_COMPLETE
@@ search
2026-12-06 09:29:36 info: [search] Found 2 cross seeds from 199 original torrents
@@ now
2026-12-06 10:00:00
@@ allowed
2026-12-06 09:29:36
@@ refusals
240
";

    fn without(name: &str) -> String {
        let mut kept = String::new();
        let mut skipping = false;
        for line in OUTPUT.lines() {
            if let Some(found) = line.strip_prefix("@@ ") {
                skipping = found == name;
            }
            if !skipping {
                kept += line;
                kept += "\n";
            }
        }
        kept
    }

    fn replaced(name: &str, body: &str) -> String {
        format!("{}@@ {name}\n{body}\n", without(name))
    }

    #[test]
    fn the_output_reads_as_a_state() {
        let state = parse(OUTPUT);
        assert_eq!(Some("running healthy".to_string()), state.container);
        assert_eq!(Some(120), state.seeding);
        assert_eq!(Some(1), state.trackers.as_ref().map(Vec::len));
        assert_eq!(
            Some(&2),
            state
                .waiting
                .as_ref()
                .and_then(|waiting| waiting.get("ALPHA"))
        );
        let injections = state.injections.unwrap_or_default();
        assert_eq!(
            Injection {
                tracker: "ALPHA".into(),
                title: "Heat 1995".into(),
                hash: "0a1b2c3d".into(),
                reason: "has no matches".into(),
            },
            injections[0]
        );
        assert_eq!("TORRENT_NOT_COMPLETE", injections[1].reason);
        assert_eq!(Some(240), state.refusals);
    }

    #[test]
    fn a_complete_output_has_no_unknown_fact() {
        assert!(unknown(&parse(OUTPUT)).is_empty());
    }

    #[test]
    fn an_unreadable_qbittorrent_leaves_the_seeding_unknown() {
        let state = parse(&replaced("seeding", "unreadable"));
        assert_eq!(None, state.seeding);
        assert!(
            problems(&state)
                .contains(&"[unknown] seeding in qBittorrent: not read on the NAS".to_string())
        );
    }

    #[test]
    fn it_offers_a_restart_a_search_and_the_dead_ends() {
        assert_eq!(
            vec![
                Offer::Restart(240),
                Offer::Search,
                Offer::DeadEnds(vec![("0a1b2c3d".into(), "Heat 1995".into())])
            ],
            offers(&parse(OUTPUT))
        );
    }

    #[test]
    fn unreadable_refusals_are_unknown_and_offer_no_restart() {
        for text in [without("refusals"), replaced("refusals", "unreadable")] {
            let state = parse(&text);
            assert_eq!(None, state.refusals);
            assert!(
                problems(&state).contains(
                    &"[unknown] refusals of qBittorrent: not read on the NAS".to_string()
                )
            );
            assert!(
                !offers(&state)
                    .iter()
                    .any(|offer| matches!(offer, Offer::Restart(_)))
            );
        }
    }

    #[test]
    fn garbled_trackers_are_unknown_and_offer_no_search() {
        for text in [
            without("trackers"),
            replaced("trackers", "Error: no such table"),
            replaced("trackers", "unreadable"),
        ] {
            let state = parse(&text);
            assert_eq!(None, state.trackers);
            assert!(
                problems(&state).contains(&"[unknown] trackers: not read on the NAS".to_string())
            );
            assert!(!offers(&state).contains(&Offer::Search));
        }
    }

    #[test]
    fn a_title_may_hold_the_separator() {
        assert_eq!(
            Some(Injection {
                tracker: "ALPHA".into(),
                title: "Show | Part 2".into(),
                hash: "0a1b".into(),
                reason: "has no matches".into(),
            }),
            injection("ALPHA | Show | Part 2 | 0a1b | has no matches")
        );
    }

    #[test]
    fn a_missing_container_is_a_problem() {
        assert!(
            problems(&parse(&replaced("container", "missing")))
                .contains(&"[high] cross-seed: the container is missing".to_string())
        );
    }

    #[test]
    fn no_tracker_reads_as_an_empty_list() {
        assert_eq!(Some(vec![]), parse(&replaced("trackers", "[]")).trackers);
    }

    #[test]
    fn a_garbled_injection_is_unknown_and_offers_no_dead_end() {
        for text in [
            without("injection"),
            replaced("injection", "ALPHA | Heat | not-a-hash | has no matches"),
            replaced("injection", "unreadable"),
        ] {
            let state = parse(&text);
            assert_eq!(None, state.injections);
            assert!(
                problems(&state)
                    .contains(&"[unknown] last injection: not read on the NAS".to_string())
            );
            assert!(
                !offers(&state)
                    .iter()
                    .any(|offer| matches!(offer, Offer::DeadEnds(_)))
            );
        }
    }

    #[test]
    fn unknown_times_or_search_offer_no_search() {
        for name in ["search", "now", "allowed"] {
            let state = parse(&replaced(name, "unreadable"));
            assert!(!offers(&state).contains(&Offer::Search), "{name}");
            assert!(!unknown(&state).is_empty(), "{name}");
        }
    }

    #[test]
    fn unreadable_waiting_and_container_are_unknown() {
        let state = parse(&replaced("waiting", "unreadable"));
        assert_eq!(None, state.waiting);
        assert_eq!(None, parse(&replaced("container", "")).container);
        assert_eq!(
            Some(BTreeMap::new()),
            parse(&replaced("waiting", "")).waiting
        );
    }

    #[test]
    fn a_search_never_run_is_allowed() {
        let state = parse(&replaced("allowed", ""));
        assert!(offers(&state).contains(&Offer::Search));
        assert_eq!("never run, a search is allowed now", search_line(&state));
    }

    #[test]
    fn no_search_is_offered_while_one_runs() {
        let state = parse(&replaced(
            "search",
            "2026-12-06 09:22:35 info: [search] (182/199) Searching for Heat",
        ));
        assert!(!offers(&state).contains(&Offer::Search));
    }

    #[test]
    fn no_search_is_offered_before_an_early_search_is_allowed() {
        let state = parse(&replaced("allowed", "2026-12-07 08:06:41"));
        assert!(!offers(&state).contains(&Offer::Search));
    }

    #[test]
    fn a_stopped_container_and_a_resting_tracker_are_problems() {
        let state = parse(&replaced("container", "exited"));
        let found = problems(&state);
        assert!(found.contains(&"[high] cross-seed: the container is exited".to_string()));
        let state = parse(&replaced(
            "trackers",
            "[{\"tracker\":\"ALPHA\",\"sources\":1,\"searched\":1,\"state\":\"RATE_LIMITED until 2026-12-06 11:00:00\"}]",
        ));
        assert!(
            problems(&state)
                .contains(&"[low] ALPHA: RATE_LIMITED until 2026-12-06 11:00:00".to_string())
        );
    }

    #[test]
    fn each_reason_has_a_cause() {
        assert_eq!(
            "source not downloaded yet, approve it in qBittorrent",
            cause("using stalled source")
        );
        assert_eq!(
            "dead end, the titles differ too much",
            cause("has no matches")
        );
        assert_eq!("already in qBittorrent", cause("ALREADY_EXISTS"));
        assert_eq!("OTHER", cause("OTHER"));
    }
}
