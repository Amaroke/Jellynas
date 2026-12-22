---
name: checkup
description: Check every app of the NAS at once with the checkup tool, let the Admin pick the actions by clicking, and run them. Use when asked for a checkup or to check the NAS apps.
---

# Checkup

`tools/checkup` reads each app on the NAS over SSH (Radarr, Sonarr,
LazyLibrarian, Aurral, cross-seed, Seerr, the NAS, the Farm) and prints its
tables, Problems and numbered Actions. If SSH fails, see
[nas-access.md](../../../docs/agents/nas-access.md).

## 1. Read

From the repo root, with an empty standard input so no action runs:

```sh
cargo run -q -p checkup -- all < /dev/null
```

## 2. Report

One short block per app:

- its Problems, `[high]` first, each with its meaning and fix in one line,
- the Unmonitored tables of Radarr and Sonarr,
- `sound` when it has no Problem.

Leave out the Problem of a secret in the logs: the Admin does not want it.
Fixes the tool cannot run go in one line each, saying where to click.

## 3. Ask

Ask with AskUserQuestion, one question per app that offers Actions, at most
four per call, `multiSelect: true`. Each option is one Action as the tool
words it, with the problems it fixes as its description. The ones the
problems call for come first, marked `(Recommended)`.

Every question of this skill ends with a `Skip` option, so the Admin can
pass it with a click. A question holds four options at most, so it shows
three Actions besides `Skip`: when an app offers more, leave out the last
ones the problems do not call for. A picked `Skip` runs nothing for that
question.

## 4. Run

For each app, run the picked actions in one call. A done action leaves the
menu and the ones below it move up, so send the numbers from the highest
down, each followed by `y` for a confirmation it may ask:

```sh
printf '3\ny\n1\ny\n' | cargo run -q -p checkup -- <app>
```

Sonarr's `Search one incomplete series` asks for the series Id and leaves the
menu once used: run it once per series, as `2\n<id>\ny\n`. A search waits
about a minute, so run them in the background.

Give the Admin one line per action: done, cancelled, or the error.

## 5. Paused downloads

Last, list the downloads paused in qBittorrent, the `to approve` of the
queues, grouped by movie or series with their size:

```sh
ssh jellynas sudo sh -s <<'NAS'
docker exec cross-seed sh -c 'curl -s -b "" -o /dev/null --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" http://gluetun:8080/api/v2/auth/login --next -s -b "" "http://gluetun:8080/api/v2/torrents/info?filter=stopped"' |
  jq -r '.[] | select(.state=="stoppedDL" or .state=="pausedDL") | "\(.hash) \(.size/1e9|floor)GB \(.category) \(.name)"'
NAS
```

Ask with AskUserQuestion, `multiSelect: true`, one option per movie or series:

1. which to resume,
2. among those, which go first.

Resume the picked ones, and move the ones that go first to the top of the
queue, with the hashes joined by `|`:

```sh
ssh jellynas sudo sh -s <<'NAS'
docker exec cross-seed sh -c 'curl -s -b "" -o /dev/null --data-urlencode "username=$QBITTORRENT_USER" --data-urlencode "password=$QBITTORRENT_PASSWORD" http://gluetun:8080/api/v2/auth/login --next -s -b "" -d "hashes=<resumed>" http://gluetun:8080/api/v2/torrents/start --next -s -b "" -d "hashes=<first>" http://gluetun:8080/api/v2/torrents/topPrio'
NAS
```
