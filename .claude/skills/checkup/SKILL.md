---
name: checkup
description: Check every app of the NAS at once with the checkup tool and tell the Admin what to do. Use when asked for a checkup or to check the NAS apps.
---

# Checkup

`tools/checkup` reads each app on the NAS over SSH (Radarr, Sonarr,
LazyLibrarian, Aurral, cross-seed, Seerr, the NAS and the Farm), prints its
state as tables, its Problems, and the Actions that fit that state.

Radarr and Sonarr list what is unmonitored: movies, series, and seasons of
monitored series. Seerr lists each season of a partially available series with
the verdict Sonarr gives it, and offers the resync: a Jellyfin rescan in Seerr
for the seasons complete in Sonarr, a search of the seasons missing episodes,
and to monitor and search the requested seasons Sonarr leaves unmonitored. If SSH fails, the
access is set out in [nas-access.md](../../../docs/agents/nas-access.md).

## 1. Read

From the repo root, with an empty standard input so each menu quits once it is
printed and nothing runs:

```sh
cargo run -q -p checkup -- all < /dev/null
```

Done when every app has printed its Actions list, `Nothing to do.`, or the
error that stopped it.

## 2. Report

Give the Admin, app by app:

- each Problem, with what it means and its fix, the `[high]` ones and the
  `unknown` facts first,
- the rows of the tables that bear on a problem,
- the Unmonitored tables of Radarr and Sonarr in full,
- the Actions the tool offers, worded as it prints them, and which ones the
  problems call for.

End on the steps to take, in order, the most urgent first. For each step, say
whether the Admin runs it with `cargo run -q -p checkup -- <app>` and the
number of its action, or by hand, and how.

Done when every app read has a line in the report, even one that says it is
sound.
