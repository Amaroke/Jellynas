---
name: checkup
description: Check Radarr, Sonarr, LazyLibrarian, Aurral, cross-seed, the NAS or the Farm with the checkup tool, show the report and run the action the Admin picks. Use when asked to check one of them, or all.
---

# Checkup

`tools/checkup` reads one app on the NAS over SSH, prints its state as tables
and its Problems, then numbers the Actions that fit that state and waits for a
pick on the standard input. You drive it in two runs: one to read, one to act.
If SSH fails, the access is set out in
[nas-access.md](../../../docs/agents/nas-access.md).

The apps are `radarr`, `sonarr`, `lazylibrarian`, `aurral`, `cross-seed`, `nas`
and `farm`. `all` runs each in turn and is the one to use when the Admin names
none.

## 1. Read

From the repo root, with an empty standard input so each menu quits once it is
printed:

```sh
cargo run -q -p checkup -- <app> < /dev/null
```

Done when the output ends on the Actions list of each app read, or on
`Nothing to do.`.

## 2. Report

Give the Admin, per app:

- the Problems, each with what it means and its fix, the `[high]` ones and the
  `unknown` facts first,
- the rows of the tables that bear on a problem or an action,
- the Actions, numbered and worded as the tool prints them.

Then ask which action to run, or none. Done when the Admin has picked one
action or none. Each action is one run of step 3, so several picks are several
runs.

## 3. Act

Run the same app again with the answers the tool asks for, one per line:

```sh
printf '<number>\n' | cargo run -q -p checkup -- <app>
```

- `Id of the series:` follows a search of one Sonarr series: add a line with
  the id the Admin gave.
- A `[y/N]` question follows a deletion or a Switch. The number alone answers
  it with nothing, so the tool cancels: run it that way first. If the question
  names what the Admin picked, run again with a line `y` after the number, the
  Admin's pick is the agreement.

The tool reads the NAS again before it acts, so its Actions list can shift
between runs. Check that the number still carries the label the Admin picked.
If it does not, tell the Admin which action ran instead, show the new list and
ask again.

Done when you have told the Admin what the tool printed after the pick: what
it sent, deleted or flipped, a `Failed:` line with its cause, or the
`Grabbed` releases of a search it followed.
