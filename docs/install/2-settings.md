# 2. Fill in the settings

Requires [Host](1-host.md).

## What it does

This page creates the `.env` file, which holds every setting and secret of your
NAS, and the folders the services expect.

## How it works

`.env` sits at the root of the Clone. Git ignores it, so it never leaves the NAS.
Each service reads its own part of it when it is created.

The data root holds one tree:

```text
<DATA_ROOT>
├── torrents
│   ├── movies
│   ├── shows
│   ├── books
│   ├── farm
│   ├── cross-seed
│   └── soulseek
└── media
    ├── movies
    ├── shows
    ├── anime
    ├── music
    ├── aurral
    ├── books
    ├── manga
    └── private
```

`torrents` is the torrents tree: what the download apps write. Each folder is a
category of qBittorrent, except `cross-seed`, for the links of cross-seed, and
`soulseek`, for slskd. qBittorrent creates the folders of its categories itself.

`media` is the media tree: the Library. Jellyfin and Kavita only read it, so they
cannot delete a file. `private` holds the [Private library](6-jellyfin.md) of the
Admin.

## Set it up

### 1. Create .env

```bash
cp .env.example .env
chmod 600 .env
```

Open it and fill in the Base block now. The other blocks name their service, and
each page of this guide says which ones to fill in and when.

| Variable       | What to put                                                                                          |
| -------------- | ---------------------------------------------------------------------------------------------------- |
| `TZ`           | Your time zone, such as `Europe/Paris`. The [nightly tasks](../operate/scheduled-tasks.md) follow it |
| `PUID`, `PGID` | The user the services run as. 568 on TrueNAS, or the result of `id` on another host                  |
| `DATA_ROOT`    | The path of `data`, such as `/mnt/tank/data`                                                         |
| `APPDATA_ROOT` | The path of `appdata`                                                                                |
| `BACKUP_ROOT`  | The path of `backup`, on another disk if you can                                                     |

Three rules:

- Wrap a value that holds a space in double quotes.
- Never commit `.env`, and treat it as a password: some services receive the whole
  file.
- A variable left empty turns its feature off, or takes the default that the
  comment above it gives. An empty Discord webhook means that message is never
  sent.

### 2. Create the folders

```bash
. <(grep -E '^(DATA_ROOT|APPDATA_ROOT|BACKUP_ROOT|PUID|PGID)=' .env)
mkdir -p "$BACKUP_ROOT" \
  "$DATA_ROOT"/torrents/{farm,cross-seed} \
  "$DATA_ROOT"/torrents/soulseek/{downloads,incomplete} \
  "$DATA_ROOT"/media/{movies,shows,anime,music,aurral,books,manga,private} \
  "$DATA_ROOT"/media/{movies,shows}/.recycle \
  "$APPDATA_ROOT"/{seerr,lldap,authelia,aurral,recyclarr,cross-seed} \
  "$APPDATA_ROOT"/{ratio,discord-posts,pr-radar,slskd,policy,dashboard} \
  "$APPDATA_ROOT"/{twitch-drops-bot,grabs-bot}
touch "$APPDATA_ROOT"/authelia/db.sqlite3
chown -R "$PUID:$PGID" "$DATA_ROOT" "$APPDATA_ROOT"
```

The `touch` creates the empty database of Authelia. `policy` reads that file, and
Docker would create a folder in its place if `policy` started first.

The services behind these `appdata` folders run as `PUID` from their first
second. If the folder is missing, Docker creates it as root and the service
cannot write to it. The other services fix their own folder.

## Check that it works

```bash
ls -ln "$DATA_ROOT" "$APPDATA_ROOT"
```

Every folder belongs to `PUID` and `PGID`.

Then ask Compose to read everything, without starting anything:

```bash
docker compose config --quiet
```

No output means the file is valid. A warning names a variable that is missing
from `.env`.

## Troubleshooting

**A service says "Permission denied" on its folder.** Docker created the folder
before you did. Run the `chown` above again, then restart the service.

**A new service needs a folder after an update.** Create it the same way, with
`mkdir -p` then `chown`, and restart the service.

**A value is cut at the first space.** It needs double quotes.

Next: [Domain](3-domain.md).
