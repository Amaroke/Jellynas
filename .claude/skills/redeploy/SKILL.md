---
name: redeploy
description: Rebuild the NAS, from its backup or from nothing, following docs/agents/redeploy.md. Use when the NAS is lost, reinstalled, or must be deployed again, or when asked to restore appdata or a service from the backup.
---

# Redeploy

The facts are in [redeploy.md](../../../docs/agents/redeploy.md). Reach the NAS as in
[nas-access.md](../../../docs/agents/nas-access.md), with `sudo bash -s` in place of
`sudo sh -s`.

## 1. Find where the NAS stands

Read only:

```sh
ssh jellynas sudo bash -s <<'NAS'
ls -d /mnt/tank/* 2>&1
test -f /mnt/tank/jellynas/.env && echo env-present
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT)=' /mnt/tank/jellynas/.env 2>/dev/null)
ls -t "$BACKUP_ROOT"/appdata-*.tar.gz 2>/dev/null | head -3
docker ps -a --format '{{.Names}} {{.Status}}' | sort
NAS
```

Done when you can say which path applies: one service to restore, the whole
`appdata` to restore, or a NAS from nothing, and which stages of redeploy.md are
already done.

## 2. Agree the plan

Show the Admin the stages left, and what only they can give: `.env`, the keys of
OVH, the VPN, the Discord ids, the passwords of the Friends. Ask with buttons before
anything that deletes or overwrites: an extract over `appdata`, a `chown -R`, a new
secret in place of an old one.

## 3. Run the stages

One stage at a time, in the order of redeploy.md, each ended by its check. The clicks
inside a web page are the Admin's: give them the exact values of the page, wait,
then check from the NAS.

After any change of `.env`, `docker restart doco-cd`, and wait for the deploy in its
logs inside one heredoc.

## 4. Check

Run the checks at the end of redeploy.md. `check.sh verify` cuts the VPN for a
moment: ask before. Report what is green, what is off on purpose, and what is left.
