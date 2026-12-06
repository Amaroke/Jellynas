use crate::{menu, nas, table};
use serde_json::Value;
use std::collections::BTreeMap;

const STORM: u64 = 100;

const READ: &str = r##"A=/mnt/tank/appdata/cross-seed
DB="file:$A/cross-seed.db?mode=ro"
echo '@@ container'
docker inspect cross-seed --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}'
seeding=$(docker exec cross-seed sh -c 'curl -s -b "" -o /dev/null \
  --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" \
  http://gluetun:8080/api/v2/auth/login \
  --next -s -b "" "http://gluetun:8080/api/v2/torrents/info?filter=completed"' |
  jq -c '[.[] | select(.state | test("^(stopped|paused|error|missing)") | not) | .hash]' 2>/dev/null)
echo '@@ seeding'
echo "${seeding:-unreadable}" | jq -r length 2>/dev/null || echo unreadable
echo '@@ trackers'
sqlite3 -readonly -json "$DB" <<SQL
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
echo '@@ waiting'
ls "$A/cross-seeds" | sed -E 's/^\[[^]]*\]\[([^]]*)\].*/\1/' | sort | uniq -c
logs() { ls -tr "$A"/logs/info.*.log | tail -2 | xargs cat; }
echo '@@ injection'
logs | grep -F '[inject]' | tac |
  awk '/Injected [0-9]+\//{n++} n==1' |
  grep -E '\([0-9]+/[0-9]+\) .*/cross-seeds/.*\.torrent ' |
  sed -E 's/ using stalled source .*/ using stalled source/
    s/.*\/cross-seeds\/\[[^]]*\]\[([^]]*)\](.*)\[([0-9a-f]+)\.\.\.\]\.torrent (.*)/\1 | \2 | \3 | \4/' |
  sort
echo '@@ search'
logs | grep -E '\[search\] (\([0-9]+/[0-9]+\)|Found [0-9]+ cross seeds)' | tail -1 | cut -c1-160
echo '@@ now'
date '+%F %T'
echo '@@ allowed'
sqlite3 -readonly "$DB" \
  "select datetime(last_run / 1000, 'unixepoch', 'localtime') from job_log where name = 'search'"
echo '@@ refusals'
since=$(date -d "@$(( $(date +%s) - 600 ))" '+%F %T')
tail -n 50000 "$A/logs/verbose.current.log" |
  awk -v since="$since" '($1 " " $2) >= since && /Received 403 from API/' | wc -l
"##;

const SEARCH: &str = r#"docker exec cross-seed sh -c 'curl -s -X POST -H "X-Api-Key: $CROSS_SEED_API_KEY" \
  -d name=search http://localhost:2468/api/job'
"#;

#[derive(Debug, Default, PartialEq)]
pub struct State {
    container: String,
    seeding: Option<u64>,
    trackers: Vec<Value>,
    waiting: BTreeMap<String, u64>,
    injections: Vec<Injection>,
    search: String,
    now: String,
    allowed: String,
    refusals: u64,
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
    DeadEnds(Vec<String>),
    Restart(u64),
}

impl Offer {
    fn label(&self) -> String {
        match self {
            Offer::Search => "Launch the search of the new sources".into(),
            Offer::DeadEnds(hashes) => format!("Delete the {} dead ends", hashes.len()),
            Offer::Restart(count) => {
                format!("Restart cross-seed, qBittorrent refused it {count} times in 10 minutes")
            }
        }
    }
}

pub fn run() -> Result<(), String> {
    println!("Reading cross-seed on the NAS…");
    let state = parse(&nas::run(READ)?);
    show(&state);
    let mut offers = offers(&state);
    while let Some(index) = menu::pick(&offers.iter().map(Offer::label).collect::<Vec<_>>())? {
        let offer = offers.remove(index);
        if let Err(error) = act(&offer) {
            println!("{error}");
        }
    }
    Ok(())
}

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

pub fn parse(text: &str) -> State {
    let sections = nas::sections(text);
    let section = |name: &str| sections.get(name).map_or("", |text| text.trim());
    let waiting = section("waiting")
        .lines()
        .filter_map(|line| {
            let (count, tracker) = line.trim().split_once(' ')?;
            Some((tracker.trim().to_string(), count.parse().ok()?))
        })
        .collect();
    let injections = section("injection")
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, " | ").map(|part| part.trim().to_string());
            Some(Injection {
                tracker: parts.next()?,
                title: parts.next()?,
                hash: parts.next()?,
                reason: parts.next()?.trim_start_matches("- ").to_string(),
            })
        })
        .collect();
    State {
        container: section("container").to_string(),
        seeding: section("seeding").parse().ok(),
        trackers: serde_json::from_str(section("trackers")).unwrap_or_default(),
        waiting,
        injections,
        search: section("search").to_string(),
        now: section("now").to_string(),
        allowed: section("allowed").to_string(),
        refusals: section("refusals").parse().unwrap_or(0),
    }
}

fn under_way(state: &State) -> bool {
    state.search.contains("[search] (")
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

fn dead_ends(state: &State) -> Vec<String> {
    state
        .injections
        .iter()
        .filter(|injection| injection.reason.contains("has no matches"))
        .map(|injection| injection.hash.clone())
        .collect()
}

fn offers(state: &State) -> Vec<Offer> {
    let mut found = vec![];
    if state.refusals >= STORM {
        found.push(Offer::Restart(state.refusals));
    }
    let behind = state
        .trackers
        .iter()
        .any(|tracker| number(&tracker["searched"]) < number(&tracker["sources"]));
    if behind && !under_way(state) && state.now >= state.allowed {
        found.push(Offer::Search);
    }
    let dead = dead_ends(state);
    if !dead.is_empty() {
        found.push(Offer::DeadEnds(dead));
    }
    found
}

fn show(state: &State) {
    println!("\ncross-seed: {}", state.container);
    println!(
        "Seeding in qBittorrent: {}",
        state
            .seeding
            .map_or("unreadable".to_string(), |count| count.to_string())
    );
    let known = |value: &Value| {
        if state.seeding.is_some() {
            table::text(value)
        } else {
            "?".into()
        }
    };
    let rows: Vec<Vec<String>> = state
        .trackers
        .iter()
        .map(|tracker| {
            let name = table::text(&tracker["tracker"]);
            let sources = table::text(&tracker["sources"]);
            vec![
                name.clone(),
                format!("{}/{sources}", table::text(&tracker["searched"])),
                format!("{}/{sources}", known(&tracker["seeded"])),
                known(&tracker["crossSeeds"]),
                state.waiting.get(&name).map_or("0".into(), u64::to_string),
                table::text(&tracker["state"]),
                table::text(&tracker["lastSearch"]),
            ]
        })
        .collect();
    table::print(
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
        &rows,
    );
    let rows: Vec<Vec<String>> = state
        .injections
        .iter()
        .map(|injection| {
            vec![
                injection.tracker.clone(),
                injection.title.clone(),
                injection.hash.clone(),
                cause(&injection.reason).to_string(),
            ]
        })
        .collect();
    table::print(
        "Last injection",
        &["Tracker", "Title", "Hash", "Cause"],
        &rows,
    );
    println!(
        "\nSearch: {}",
        if under_way(state) {
            format!("under way, {}", state.search)
        } else {
            format!("done, an early search is allowed from {}", state.allowed)
        }
    );
    let mut problems = vec![];
    if !state.container.starts_with("running") {
        problems.push(format!("cross-seed is {}", state.container));
    }
    if state.refusals > 0 {
        problems.push(format!(
            "qBittorrent refused {} requests of cross-seed in the last 10 minutes",
            state.refusals
        ));
    }
    println!("\nProblems");
    if problems.is_empty() {
        println!("  none");
    }
    for problem in problems {
        println!("  {problem}");
    }
}

fn act(offer: &Offer) -> Result<(), String> {
    let script = match offer {
        Offer::Search => SEARCH.to_string(),
        Offer::DeadEnds(hashes) => {
            if !menu::confirm(&format!("Delete {}?", hashes.join(" ")))? {
                return Ok(());
            }
            format!(
                "for hash in {}; do\n  find /mnt/tank/appdata/cross-seed/cross-seeds -maxdepth 1 -name \"*\\[$hash*\\].torrent\" -print -delete\ndone\n",
                hashes.join(" ")
            )
        }
        Offer::Restart(_) => "docker restart cross-seed\n".into(),
    };
    let out = nas::run(&script)?;
    println!("{}", out.trim());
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

    #[test]
    fn the_output_reads_as_a_state() {
        let state = parse(OUTPUT);
        assert_eq!("running healthy", state.container);
        assert_eq!(Some(120), state.seeding);
        assert_eq!(1, state.trackers.len());
        assert_eq!(Some(&2), state.waiting.get("ALPHA"));
        assert_eq!(
            Injection {
                tracker: "ALPHA".into(),
                title: "Heat 1995".into(),
                hash: "0a1b2c3d".into(),
                reason: "has no matches".into(),
            },
            state.injections[0]
        );
        assert_eq!("TORRENT_NOT_COMPLETE", state.injections[1].reason);
        assert_eq!(240, state.refusals);
        assert!(!under_way(&state));
    }

    #[test]
    fn an_unreadable_qbittorrent_leaves_the_seeding_unknown() {
        let state = parse("@@ seeding\nunreadable\n@@ trackers\n");
        assert_eq!(None, state.seeding);
        assert!(state.trackers.is_empty());
    }

    #[test]
    fn it_offers_a_restart_a_search_and_the_dead_ends() {
        assert_eq!(
            vec![
                Offer::Restart(240),
                Offer::Search,
                Offer::DeadEnds(vec!["0a1b2c3d".into()])
            ],
            offers(&parse(OUTPUT))
        );
    }

    #[test]
    fn no_search_is_offered_while_one_runs() {
        let mut state = parse(OUTPUT);
        state.search = "2026-12-06 09:22:35 info: [search] (182/199) Searching for Heat".into();
        state.refusals = 0;
        state.injections.clear();
        assert!(offers(&state).is_empty());
    }

    #[test]
    fn no_search_is_offered_before_an_early_search_is_allowed() {
        let mut state = parse(OUTPUT);
        state.allowed = "2026-12-07 08:06:41".into();
        assert!(!offers(&state).contains(&Offer::Search));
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
