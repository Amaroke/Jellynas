---
name: diagnose-app
description: Diagnose one app of the NAS that is down, unhealthy, restarting or misbehaving, name the cause with its evidence, and offer the fix by clicking. Use when an app of the NAS is broken, unreachable or slow.
---

# Diagnose an app

Steps 1 to 3 only read. Every command runs as in
[nas-access.md](../../../docs/agents/nas-access.md), whose
[Reading further](../../../docs/agents/nas-access.md#reading-further) says
which secrets stay on the NAS.

## 1. Collect

From the repo root, with the container named after its service:

```sh
cargo run -q -p checkup -- diagnose <container> < /dev/null
```

It prints the containers that are not healthy, the shutdowns, the state and
healthchecks of the container, its errors of the last 24 hours, its last lines,
the failed deploys of doco-cd and the state of the host, secrets masked.

Read what was merged for it lately from the local repo:

```sh
git fetch -q origin main
git log origin/main --since='3 days' --format='%h %cI %s' -- compose.yaml services/<app>
```

An app in `shutdowns` was turned off by the Admin: say so and stop there.

`docker events` keeps too little to date a restart, since the healthchecks
fill it: compare `started` with the dates of the commits and of the logs.

## 2. Follow the chain

An app often fails because of what it depends on. Read `depends_on`,
`network_mode` and the volumes in `services/<app>/compose.yaml`, then collect
again for each dependency that is not healthy or that the errors name. For
example, qBittorrent and slskd run in the network of Gluetun, so a fault of
Gluetun takes both down.

For `radarr`, `sonarr`, `lazylibrarian`, `aurral`, `farm` or `nas`, also read
its Problems:

```sh
cargo run -q -p checkup -- <app> < /dev/null
```

Done when one cause explains the first error in time, and not only the last
symptom. An app sound by now may still have failed a deploy: compare how long it
took to start with the `healthcheck` of its `compose.yaml`. With several
candidates left, run the read that tells them apart.

## 3. Report

In four lines at most:

- **State**: what is broken and since when,
- **Cause**: the cause, marked `certain` or `probable`,
- **Evidence**: the log line, date or value that shows it,
- **Impact**: the other services it takes down.

An app that is sound gets one line saying so, with what was read.

## 4. Fix

Offer the fixes with AskUserQuestion, the one that removes the cause first and
marked `(Recommended)`, each with what it interrupts. Run only what the Admin
picks:

- **Restart**: `docker restart <container>`. A container that runs in the
  network of another one restarts after it.
- **Change in the repo**: a setting, a version to roll back or a bug goes
  through a branch and a pull request, never by hand on the Host, since
  doco-cd deploys `main`.
- **By hand**: say where to click when only the Admin can do it.

Then collect again. Done when the container is healthy and the error of step 3
has not come back in the logs since the fix. Otherwise return to step 2 with
what the fix ruled out.
