---
name: checkup
description: Check every app of the NAS at once with the checkup tool, the cutoff and the paused downloads included, let the Admin pick everything on one screen, and run it. Use when asked for a checkup, to check the NAS apps, or for the state of the cutoff or the Upgrades.
---

# Checkup

`tools/checkup` reads each app on the NAS over SSH (Radarr, Sonarr,
LazyLibrarian, Aurral, cross-seed, Seerr, the NAS, the Farm, the paused
downloads) and prints its tables, its Problems, and one list of Actions at the
end. If SSH fails, see [nas-access.md](../../../docs/agents/nas-access.md).

## 1. Read

From the repo root, in the background, with an empty standard input so no
action runs:

```sh
cargo run -q -p checkup -- all < /dev/null
```

It takes a few minutes and tells on the standard error which app is read. An
app that fails or takes over five minutes shows an `[error]` and leaves the
others alone.

## 2. Report

Keep it short, in this order:

1. every Problem, `[high]` first, whatever its app, with its meaning and fix in
   one line. A fix the tool cannot run says where to click,
2. the cutoff, one line for Radarr and one for Sonarr, from their
   `Below the cutoff` line,
3. the paused downloads, one line per movie or series with its size,
4. the Unmonitored tables of Radarr and Sonarr, when they are not empty,
5. the apps without a Problem, all on one line: `sound: ...`.

Leave out the Problem of a secret in the logs: the Admin does not want it.

## 3. Ask once

Ask everything in one call of AskUserQuestion, at most four questions, each
with `multiSelect: true`, at most three Actions and a last `Skip` option.
Nothing is asked after it.

- One question for the paused downloads, when there are some: resume them all,
  the two biggest movies or series, and `Skip`. The Admin names others with
  the free answer. A movie or series resumed by itself goes to the top of the
  queue.
- The other questions hold the Actions the Problems call for, one question per
  app, marked `(Recommended)` and placed first. Then come the others while
  there is room. Name in the report those left out.

Each option is one Action as the tool words it, with what it fixes as its
description. An Action that deletes says so. A picked `Skip` runs nothing for
that question.

## 4. Run

Run every picked Action in one command, in the background, by the id the tool
prints between brackets:

```sh
cargo run -q -p checkup -- run sonarr:series-141 downloads:all
```

The click is the confirmation: the tool asks nothing more. It works from the
last checkup, for an hour. After that, start again from step 1. When searches
were sent, it waits a minute and lists what was grabbed.

Give the Admin one line per action: done, or the error.
