---
name: check-cross-seed
description: Show the progress of cross-seed on each private tracker of the NAS as a table, and say why the matches still waiting are not seeded. Use when asked for the state, a check or the progress of cross-seed or of the cross-seeds.
---

# Check cross-seed

The check only reads. Keep to the NAS budget of
[the automation check](../../../docs/agents/automation-check.md).

## 1. Read the progress

Run this once, as it is:

```sh
ssh jellynas sudo sh -s <<'NAS'
A=/mnt/tank/appdata/cross-seed
echo "== container"
docker inspect cross-seed --format '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}'
echo "== trackers"
sqlite3 -readonly -json "file:$A/cross-seed.db?mode=ro" "
with sources as (
  select distinct title from client_searchee
  where save_path not like '/data/torrents/cross-seed/%'),
seeds as (
  select distinct i.id, c.info_hash
  from indexer i, json_each(i.trackers) a, client_searchee c, json_each(c.trackers) b
  where a.value = b.value and c.save_path like '/data/torrents/cross-seed/%')
select i.name as tracker,
  (select count(*) from sources) as sources,
  (select count(distinct s.name) from searchee s
    join sources on sources.title = s.name
    join timestamp t on t.searchee_id = s.id
    where t.indexer_id = i.id) as searched,
  (select count(*) from seeds where seeds.id = i.id) as crossSeeds,
  case when i.retry_after > strftime('%s', 'now') * 1000
    then i.status || ' until ' || datetime(i.retry_after / 1000, 'unixepoch', 'localtime')
    else 'ok' end as state,
  (select datetime(max(last_searched) / 1000, 'unixepoch', 'localtime')
    from timestamp where indexer_id = i.id) as lastSearch
from indexer i where i.active order by i.name"
echo "== waiting"
ls "$A/cross-seeds" | sed -E 's/^\[[^]]*\]\[([^]]*)\].*/\1/' | sort | uniq -c
logs() { ls -tr "$A"/logs/info.*.log | tail -2 | xargs cat; }
echo "== last injection"
logs | grep -F '[inject]' | tac |
  awk '/Injected [0-9]+\//{n++} n==1' |
  grep -E 'Injected [0-9]+/|\([0-9]+/[0-9]+\) .*\.torrent ' |
  sed -E 's/.*\/cross-seeds\/\[[^]]*\]\[([^]]*)\].*\.torrent /\1 /; s/ using stalled source .*/ using stalled source/' |
  sort | uniq -c
echo "== last search"
logs | grep -E '\[search\] (\([0-9]+/[0-9]+\)|Found [0-9]+ cross seeds)' | tail -1 | cut -c1-160
NAS
```

The database needs `mode=ro`: with `immutable=1`, SQLite skips the latest writes
of the running cross-seed.

- `sources`: the torrents of qBittorrent cross-seed looks for elsewhere, without
  the cross-seeds it made itself.
- `searched`: the sources already searched on that tracker, so the progress is
  `searched` over `sources`. The search runs once a day, so a new source waits
  for the next one.
- `crossSeeds`: the torrents cross-seed seeds on that tracker.
- **waiting**: the matches it found there and has yet to inject. It tries them
  again every hour.
- **last search**: `(n/total)` is a search under way, `Found` one that ended.

## 2. Explain what waits

Give each reason of the last injection a cause:

- `TORRENT_NOT_COMPLETE` or `using stalled source`: the source is not downloaded
  yet. Most often it is a private tracker grab, stopped in qBittorrent until the
  Admin approves it.
- `has no matches`: the titles differ too much, so it stays there for good.

A `RATE_LIMITED` state that lasts minutes is normal: cross-seed resumes on its
own.

Done when every tracker with matches waiting has a cause.

## 3. Write the report

In the language of the conversation:

1. **Verdict**: one line, whether cross-seed runs and whether its search is under
   way or done.
2. **Progress**: one row per tracker, with searched over sources and its
   percentage, cross-seeds, waiting, state and last search.
3. **Waiting**: one line per cause, with its count and the trackers it touches.
   Name the titles only when they are few or share a series.
4. **Problems**: what keeps cross-seed from searching or seeding, each with its
   cause and evidence. Say "none" when there is none.

Any change, such as a search launched now or a match deleted, waits for the
Admin to say yes.
