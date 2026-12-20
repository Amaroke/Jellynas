# Backup

Requires [Deploy](../install/4-deploy.md).

## What it does

Every night at 3:30, `backup` puts the settings of every service in one archive. It keeps
30 days of them.

## How it works

- It archives `APPDATA_ROOT` whole: databases, settings, Accounts, history. The compose
  files are already in git.
- It stops the services whose database could change during the copy, and starts them again
  once it is done. Your Friends lose Jellyfin for a few minutes.
- doco-cd stops too, and does not look at git during that hour. Otherwise it would start
  the services again in the middle of the archive.
- What a service can build again stays out: caches, posters, logs.

## What it does not protect

- **Your films, your music and your books are not in it.** Neither is `.env`. Keep a copy
  of `.env` somewhere else, such as a password manager. Without it, nothing starts.
- **Nothing leaves the NAS.** If `BACKUP_ROOT` is on the same disks as the rest and they
  die, the archives die too. Copy them to another machine, with restic, Borg or the
  replication of TrueNAS. This repo does not do it.
- The archives hold your passwords and your API keys. Do not put them in a public place.

## Set it up

`BACKUP_ROOT` was set with the [settings](../install/2-settings.md). Two things are left.

### Let the Dashboard see the archives

The Dashboard reads the folder to tell you when the last archive was made. From the
Clone:

```bash
. <(grep -E '^(BACKUP_ROOT|PGID)=' .env)
sudo chgrp -R "$PGID" "$BACKUP_ROOT"
sudo chmod 2750 "$BACKUP_ROOT"
```

### Add snapshots

On TrueNAS, add a nightly snapshot of `data` and one of `appdata` in Data Protection >
Periodic Snapshot Tasks, at 3:00, recursive, kept for two weeks. A snapshot takes almost no space, and brings back a file
deleted by mistake, films included.

## Check that it works

Run one now. It stops the services for a few minutes:

```bash
. <(grep '^BACKUP_ROOT=' .env)
docker exec backup backup
ls -lh "$BACKUP_ROOT"
```

## Restore a service

Here with Radarr. doco-cd stops first, so that it does not start Radarr in the middle:

```bash
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT)=' .env)
ls "$BACKUP_ROOT"
archive="$BACKUP_ROOT"/<the archive you chose>
sudo docker stop doco-cd radarr
sudo mv "$APPDATA_ROOT"/radarr "$APPDATA_ROOT"/radarr.old
sudo tar -xzf "$archive" -C "$APPDATA_ROOT" --strip-components=2 /backup/appdata/radarr
sudo docker start radarr doco-cd
```

Once the service works, delete `radarr.old`.

Restore the services that talk to each other from the same archive: Radarr, Sonarr and
Prowlarr together, or lldap and Authelia.

### Restore everything

On a new NAS, follow [Host](../install/1-host.md) and [Settings](../install/2-settings.md)
with your old `.env`. Before you start doco-cd, extract the whole archive:

```bash
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT)=' .env)
archive="$BACKUP_ROOT"/<the archive you chose>
sudo tar -xzf "$archive" -C "$APPDATA_ROOT" --strip-components=2 /backup/appdata
```

Then go on with [Deploy](../install/4-deploy.md). I have not tested this one.

## Test a restore

An archive you never opened is only a hope. This starts a copy of Radarr from the last
one, without any network, and counts its movies. The running Radarr is not touched:

```bash
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT|PUID|PGID)=' .env)
archive=$(ls -t "$BACKUP_ROOT"/appdata-*.tar.gz | head -1)
scratch="$APPDATA_ROOT"/../restore-test
sudo mkdir -p "$scratch"
sudo tar -xzf "$archive" -C "$scratch" --strip-components=2 /backup/appdata/radarr
sudo docker run -d --name restore-radarr --network none \
  -e PUID="$PUID" -e PGID="$PGID" -v "$scratch"/radarr:/config \
  "$(sudo docker inspect radarr --format '{{.Config.Image}}')"
until sudo docker exec restore-radarr curl -sf http://localhost:7878/ping; do sleep 5; done
count() {
  key=$(sudo sed -n 's:.*<ApiKey>\(.*\)</ApiKey>.*:\1:p' "$2"/config.xml)
  sudo docker exec "$1" curl -s -H "X-Api-Key: $key" http://localhost:7878/api/v3/movie | jq length
}
echo "restored $(count restore-radarr "$scratch"/radarr), running $(count radarr "$APPDATA_ROOT"/radarr)"
sudo docker rm -f restore-radarr
sudo rm -rf "$scratch"
```

Both numbers should be the same, or almost, if you added a movie since.

## Troubleshooting

**Discord says the backup failed.** The message gives the reason. Most of the time,
`BACKUP_ROOT` is full or does not exist:

```bash
docker logs backup --tail 30
```

**Some services stayed off after a backup.** It was cut in the middle, by a reboot for
example. List them, then start each one:

```bash
docker ps -a --filter status=exited --format '{{.Names}}'
docker start <service>
```

**My archives grow.** A service started to keep something heavy in `appdata`. Find it with
`du`:

```bash
. <(grep '^APPDATA_ROOT=' .env)
sudo du -h -d 1 "$APPDATA_ROOT" | sort -h | tail
```

## For whoever adds a service

A service with a database carries this label:

```yaml
labels:
  docker-volume-backup.stop-during-backup: "true"
```

One that may run during the copy goes in the list at the top of
[`backup.rs`](../../tests/repo/src/backup.rs) instead. The tests fail when a service with
an `appdata` folder does neither. What to leave out of the archive is
`BACKUP_EXCLUDE_REGEXP`, in the [compose file](../../services/backup/compose.yaml).
