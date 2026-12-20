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

Set `app` to the container, named after its service:

```sh
ssh jellynas sudo sh -s <<'NAS'
app=radarr
A=/mnt/tank/appdata
echo "== not healthy"
docker ps -a --format '{{.Names}} {{.Status}}' | grep -E ' (Exited|Restarting|Created|Dead|Paused)|\((unhealthy|health: starting)\)|\(Paused\)'
echo "== shutdowns"
jq -c . "$A/dashboard/shutdown.json"
echo "== state"
docker inspect "$app" --format '{{.State.Status}} exit={{.State.ExitCode}} oom={{.State.OOMKilled}} restarts={{.RestartCount}} started={{.State.StartedAt}} finished={{.State.FinishedAt}} error={{.State.Error}} image={{.Config.Image}}'
docker inspect "$app" --format '{{if .State.Health}}{{.State.Health.Status}} streak={{.State.Health.FailingStreak}}{{range .State.Health.Log}}
{{.ExitCode}} {{.Output}}{{end}}{{end}}' | cut -c1-300 | grep -v '^$' | head -6
mask() { sed -E 's/((key|token|secret|pass|password|passkey|cookie|session)[a-z_]*["'\'']?[=:] *["'\'']?)[^"'\''& ,}]+/\1***/gI' | cut -c1-400; }
echo "== errors"
docker logs -t --since 24h "$app" 2>&1 | grep -iE 'error|fatal|panic|exception|refused|timed? ?out|denied|no space' | grep -vE 'inner exception| ---> |Z +at ' | mask | tail -30
echo "== last lines"
docker logs -t --tail 200 "$app" 2>&1 | grep -vE 'inner exception| ---> |Z +at |Z *$' | mask | tail -25
echo "== deploys"
docker logs -t --since 24h doco-cd 2>&1 | grep -E '"level":"(warn|error)"' | mask | tail -5
echo "== host"
df -h --output=target,pcent "$A" /mnt/tank | tail -n +2
zpool status -x
free -h | sed -n 2p
uptime
dmesg -T | grep -iE 'out of memory|oom-kill|I/O error' | tail -5
NAS
```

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
