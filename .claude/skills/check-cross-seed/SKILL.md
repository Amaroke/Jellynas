---
name: check-cross-seed
description: Show the progress of cross-seed on each private tracker of the NAS as a table, say why the matches still waiting are not seeded, and offer to launch its search or delete its dead ends. Use when asked for the state, a check, the progress or a search of cross-seed or of the cross-seeds.
---

# Check cross-seed

The check reads, then offers the actions of step 4. Keep to the NAS budget of
[the automation check](../../../docs/agents/automation-check.md).

## 1. Read the progress

Run this once, as it is:

```sh
ssh jellynas sudo sh -s <<'NAS'
A=/mnt/tank/appdata/cross-seed
DB="file:$A/cross-seed.db?mode=ro"
echo "== container"
docker inspect cross-seed --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}'
seeding=$(docker exec cross-seed sh -c 'curl -s -b "" -o /dev/null \
  --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" \
  http://gluetun:8080/api/v2/auth/login \
  --next -s -b "" "http://gluetun:8080/api/v2/torrents/info?filter=completed"' |
  jq -c '[.[] | select(.state | test("^(stopped|paused|error|missing)") | not) | .hash]')
echo "== seeding in qBittorrent"
echo "${seeding:-unreadable}" | jq -r length
echo "== trackers"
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
echo "== waiting"
ls "$A/cross-seeds" | sed -E 's/^\[[^]]*\]\[([^]]*)\].*/\1/' | sort | uniq -c
logs() { ls -tr "$A"/logs/info.*.log | tail -2 | xargs cat; }
echo "== last injection"
logs | grep -F '[inject]' | tac |
  awk '/Injected [0-9]+\//{n++} n==1' |
  grep -E '\([0-9]+/[0-9]+\) .*/cross-seeds/.*\.torrent ' |
  sed -E 's/ using stalled source .*/ using stalled source/
    s/.*\/cross-seeds\/\[[^]]*\]\[([^]]*)\](.*)\[([0-9a-f]+)\.\.\.\]\.torrent (.*)/\1 | \2 | \3 | \4/' |
  sort
echo "== last search"
logs | grep -E '\[search\] (\([0-9]+/[0-9]+\)|Found [0-9]+ cross seeds)' | tail -1 | cut -c1-160
echo "== now, then when an early search is allowed"
date '+%F %T'
sqlite3 -readonly "$DB" \
  "select datetime(last_run / 1000, 'unixepoch', 'localtime') from job_log where name = 'search'"
NAS
```

The database needs `mode=ro`: with `immutable=1`, SQLite skips the latest writes
of the running cross-seed.

- `sources`: the torrents of qBittorrent cross-seed looks for elsewhere, without
  the cross-seeds it made itself.
- `searched`: the sources already searched on that tracker. The search runs once
  a day, so a new source waits for the next one.
- `seeded`: the sources seeding on that tracker now, whether they came from it or
  cross-seed added them. It stays under `sources`, since no tracker has them all.
  When **seeding in qBittorrent** is not a number, `seeded` and `crossSeeds` are
  unknown rather than 0.
- `crossSeeds`: the torrents cross-seed added on that tracker, seeding now.
- **waiting**: the matches it found there and has yet to inject. It tries them
  again every hour.
- **last injection**: one line per waiting match, with its tracker, title, hash
  and reason.
- **last search**: `(n/total)` is a search under way, `Found` one that ended.

## 2. Explain what waits

Give each reason of the last injection a cause:

- `TORRENT_NOT_COMPLETE` or `using stalled source`: the source is not downloaded
  yet. Most often it is a private tracker grab, stopped in qBittorrent until the
  Admin approves it.
- `has no matches`: a **dead end**. The titles differ too much, so cross-seed
  never seeds it and never deletes it.

A `RATE_LIMITED` state that lasts minutes is normal: cross-seed resumes on its
own.

Done when every waiting match has a cause.

## 3. Write the report

In the language of the conversation:

1. **Verdict**: one line, whether cross-seed runs and whether its search is under
   way or done.
2. **Progress**: one row per tracker, with the share searched and the share
   seeded (`searched` and `seeded` over `sources`), cross-seeds, waiting, state
   and last search.
3. **Waiting**: one row per movie or show, its seasons and its French and English
   titles together, with the cause, the count and the trackers. Say which ones
   the Admin has to approve in qBittorrent.
4. **Problems**: what keeps cross-seed from searching or seeding, each with its
   cause and evidence. Say "none" when there is none.

## 4. Offer the actions

Offer each action that applies as a button, and run only the ones the Admin
picks. When none applies, end on the report.

**Launch the search**, when `searched` is under `sources` on a tracker, no search
is under way and an early search is allowed by now. It searches the new sources
only:

```sh
ssh jellynas sudo sh -s <<'NAS'
docker exec cross-seed sh -c 'curl -s -X POST -H "X-Api-Key: $CROSS_SEED_API_KEY" \
  -d name=search http://localhost:2468/api/job'
NAS
```

**Delete the dead ends**, when there are any. Name them in the button, then pass
their hashes as the last injection shows them:

```sh
ssh jellynas sudo sh -s <<'NAS'
for hash in <hash> <hash>; do
  find /mnt/tank/appdata/cross-seed/cross-seeds -maxdepth 1 \
    -name "*\[$hash*\].torrent" -print -delete
done
NAS
```
