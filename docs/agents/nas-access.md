# NAS access

How an agent reaches the Automation stack of the NAS to check it or fix it.
Everything goes through `scripts/check.sh` on the Clone, so the API keys stay in
the `.env` of the NAS and never reach the agent.

## Setup on the machine of the Admin

The skills call the NAS by the SSH alias `jellynas`. If `ssh jellynas true`
fails, the alias is missing from `~/.ssh/config`:

```text
Host jellynas
  HostName <LAN address of the NAS>
  User <admin user of the NAS>
```

The user needs passwordless `sudo` on the NAS. To run without a prompt each
time, `.claude/settings.json` allows `Bash(ssh jellynas *)`.

## Running any command

The login shell of the NAS is zsh, so a command passed as an argument to `ssh`
is parsed by the local shell and then by zsh, and Go templates such as
`{{json .State}}` or nested quotes break on the way.

Send the script on the standard input from a POSIX shell instead. Nothing is
parsed locally, `sh`
runs it as root on the NAS, and no quote needs escaping:

```sh
ssh jellynas sudo sh -s <<'NAS'
docker ps --format '{{.Names}}'
docker inspect dashboard --format '{{.State.Status}} {{json .State.Health}}'
docker logs -t --since 24h radarr 2>&1 | grep -i error | tail -20
sqlite3 -readonly "file:/mnt/tank/appdata/radarr/radarr.db?immutable=1" .tables
NAS
```

Keep the delimiter quoted so that `$` is left for the NAS, and name it `NAS`
rather than `EOF` so that it never clashes with a heredoc nested inside. One
heredoc can hold a whole investigation: a loop over containers, a `jq` filter,
a wait with `until ...; do sleep 5; done`.

Facts that save a try:

- The alias is `jellynas`, never `nas`. Docker always needs `sudo`.
- Containers are named after their service, without prefix: `dashboard`, not
  `jellynas-dashboard`. List them with `docker ps --format '{{.Names}}'` before
  guessing.
- The NAS has `jq`, `python3`, `sqlite3`, `curl` and `git`. Filter and parse
  there rather than relying on the tools of the local machine.
- Many images have no shell, so `docker exec <name> sh` fails. Read their logs,
  `docker inspect` and the files under `/mnt/tank/appdata/<app>` instead.
- Look a schema up before querying a database, with `.tables` and
  `.schema <table>` in `sqlite3`.
- To wait for a deploy, poll the logs of `doco-cd` inside one heredoc rather
  than with one call per try.

## Running a check

Pull the Clone, then run the check of one app. It prints one JSON report:

```sh
ssh jellynas 'sudo sh -c "cd /mnt/tank/jellynas \
  && git -c safe.directory=/mnt/tank/jellynas pull --ff-only -q \
  && sh scripts/check.sh radarr"'
```

The app is `radarr`, `sonarr`, `lazylibrarian` or `aurral`, `farm` checks the
Farm, and `nas` checks the whole NAS. The script refuses
to run when the Clone is not on `main` or has local changes. Report that to the
Admin as it is, since the Clone is theirs to clean.

The script pulls the image of `services/check` that the CI builds and runs it
in the internal zone with the keys of `.env`. The tool reads the state, mounts
and last 24 hours of logs of the app, Prowlarr, Gluetun, qBittorrent and ratio
through a socket proxy that only reads.
For `radarr` and `sonarr` it also reads the audio tracks Jellyfin read in each
file with a VFQ track, so the report flags a file whose only French audio is
VFQ: a release named VFF can hold a VFQ track, and Radarr and Sonarr only see
the name.
For `aurral` it reads the jobs of its database and the logs of slskd and
Gluetun instead, and reads the Library read-only. `check.sh repair-aurral`
rewrites the broken files of the Library, with no network.

For `nas`, `scripts/nas.sh` feeds it the state of every container, the ZFS
pools and snapshots, the backups and the Leftovers it finds on the Host, and
the tool reads the Media tree read-only. `check.sh clean-nas` deletes the
groups of Leftovers it is given.

For `farm`, `scripts/nas.sh` feeds it the Tracker of each torrent, from the
state of ratio, and the Prowlarr definition of each Tracker, which holds its
Seeding goal.

`check.sh verify` checks the promises of the whole stack and prints one `PASS`
or `FAIL` line per promise: the VPN kill switch, the network zones, the logins,
the read-only mounts, the rights of each container. It cuts the VPN for a few seconds, so run it only when the Admin asks.

`tools/checkup` starts no container to read Radarr and Sonarr, which would take
about 20 seconds per call: on the NAS, it hands their key from `.env` to `curl` in the
`cross-seed` container, so the key never leaves the NAS either.

## Calling an API

`check.sh api` sends one request with the key of the app and prints the reply,
with any key masked:

```sh
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api prowlarr GET /api/v1/indexer"
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api lazylibrarian GET 'cmd=readCFG&name=DOWNLOAD_DIR&group=General'"
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api radarr PUT /api/v3/indexer/1 '{\"id\":1}'"
```

The body crosses two shells, the local one and the one of the NAS: keep it in
single quotes inside the double quotes, with every double quote of the JSON
escaped, and send the command as written rather than through a shell function
that splits its arguments again. The reply mixes lines such as `HTTP 201` and
`check Pulling` with the JSON, so drop them before parsing it:

```sh
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api radarr POST /api/v3/command \
  '{\"name\":\"MoviesSearch\",\"movieIds\":[1,2]}'" \
  | grep -vE '^(HTTP [0-9]+| check )'
```

A long body, like a whole indexer, does not fit in the arguments of `sudo` on
the NAS. Pass `-` instead and send the body on the standard input, which needs
no escaping:

```sh
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api prowlarr PUT /api/v1/indexer/1 -" < indexer.json
```

The apps are `radarr`, `sonarr`, `prowlarr`, `lazylibrarian`, `aurral`,
`discord-posts` and `ratio`. Radarr and Sonarr answer under `/api/v3`, Prowlarr under
`/api/v1`. The tool already prefixes Aurral with `/api`, so its paths start
after it, such as `/library/downloads/active`. For LazyLibrarian the path is the query after
the key, starting with `cmd=`. `discord-posts` needs no key and answers under
`/api`, as the `publish-discord` skill shows. `ratio` needs no key either: `GET
/board` reads the Farm, and `POST /controls` flips a Switch, with its `name` and
its `value` in JSON.

A `GET` reads, with two exceptions that query the indexers and spend calls of
the private trackers: `/api/v3/release` in Radarr and Sonarr, and
`/api/v1/search` in
Prowlarr. Send them as searches, a few at a time. Anything but a `GET` changes
the NAS: send it only after the Admin said yes to that exact change, unless the
skill you follow lists that call as one it sends on its own.

## Reading further

For a fact the report lacks, read it in place, read only, and print only the
fields you need. Secrets stay on the NAS:

- Name each key, column or row you print. A whole file, `SELECT *` or a whole
  table can carry a secret along with the rest.
- Leave out every key, column or row whose name holds `key`, `token`,
  `secret`, `pass`, `hash`, `salt`, `cookie`, `session` or `private`. List key
  and column names first to pick them out.
- Open neither the `asp/` folders of Radarr, Sonarr and Prowlarr, the
  `users.yml`, `session_secret` and `admin/` of Dozzle, nor any table of users
  or tokens.

Besides the settings below:

- `sudo docker logs -t --since 24h <container>` for logs.
- `services/<app>/compose.yaml` for how each service is meant to be set up.

### Reading a setting

Run these inside the heredoc of [Running any command](#running-any-command).
Each line lists names first, then reads one value:

```sh
A=/mnt/tank/appdata
sqlite3 -readonly "file:$A/radarr/radarr.db?immutable=1" ".tables"
sqlite3 -readonly "file:$A/radarr/radarr.db?immutable=1" ".schema Config"
sqlite3 -readonly "file:$A/radarr/radarr.db?immutable=1" \
  "select Value from Config where Key='recyclebin'"
python3 -c 'import sys,xml.etree.ElementTree as E; print([c.tag for c in E.parse(sys.argv[1]).getroot()])' \
  $A/jellyfin/network.xml
xmllint --xpath 'string(//Port)' $A/sonarr/config.xml
jq -c 'keys' $A/seerr/settings.json
jq -c '[.radarr[] | {name, hostname, port}]' $A/seerr/settings.json
cut -d= -f1 $A/qbittorrent/qBittorrent/qBittorrent.conf
grep -F 'Session\DefaultSavePath=' $A/qbittorrent/qBittorrent/qBittorrent.conf
python3 -c 'import configparser,sys; c=configparser.RawConfigParser(); c.read(sys.argv[1]); print(c.get("GENERAL","ebook_dir"))' \
  $A/lazylibrarian/config.ini
python3 -c 'import sys,yaml; print([s["name"] for s in yaml.safe_load(open(sys.argv[1]))["systems"]])' \
  $A/beszel/config.yml
python3 -c 'import sys,tomllib; print(list(tomllib.load(open(sys.argv[1],"rb"))))' \
  $A/discord-posts/friends.toml
```

The NAS has `sqlite3`, `xmllint`, `jq` and `python3` with `yaml` and `tomllib`.

### Where each service keeps its settings

Paths are under `/mnt/tank/appdata`. Aurral guard, FlareSolverr, UPS and
Socket Proxy keep nothing there: their `compose.yaml` holds all their settings.

| Service          | Settings                                                                                                                                          |
| ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| Aurral           | `aurral/aurral.db`, table `settings` of `key` and `value`. `check.sh api aurral` also reads them                                                  |
| Authelia         | `services/authelia/configuration.yml` in the repo. `authelia/db.sqlite3` holds sessions, second factors and bans only                             |
| Beszel           | `beszel/config.yml`, written from `services/beszel/compose.yaml`, then tables `systems` and `alerts` of `beszel/data.db`                          |
| Caddy            | `services/caddy/Caddyfile` in the repo. `caddy/data` and `caddy/config` hold certificates and state only, `caddy/logs` the access log             |
| cross-seed       | `services/cross-seed/config.js` in the repo, mounted over the empty `cross-seed/config.js`. `cross-seed/cross-seed.db` holds its state            |
| Dashboard        | `dashboard/speeds.json`, `farm-discord.json`, `credit-discord.json` and `shutdown.json`, its state                                                |
| discord-posts    | `discord-posts/friends.toml`, then `state.json`, `arrivals.json` and `issues.json` for what it posted                                             |
| Dozzle           | `services/dozzle/compose.yaml`. `dozzle/` holds its users and sessions only                                                                       |
| Gluetun          | `services/gluetun/compose.yaml` and the `.env`. `gluetun/servers.json` is the server list of each VPN provider                                    |
| Jellyfin         | `jellyfin/system.xml`, `network.xml`, `encoding.xml`, `branding.xml` and `database.xml`, then `jellyfin/data/data/jellyfin.db`                    |
| Kavita           | `kavita/appsettings.json`, then tables `ServerSetting` and `Library` of `kavita/kavita.db`. `ServerSetting.Key` is a number                       |
| LazyLibrarian    | `lazylibrarian/config.ini`, then `lazylibrarian/lazylibrarian.db`. `check.sh api lazylibrarian` with `cmd=readCFG` also reads them                |
| LLDAP            | `services/lldap/compose.yaml`. Tables `groups` and `memberships` of `lldap/users.db` for the groups. `lldap_config.toml` holds secrets only       |
| Policy           | `services/policy/compose.yaml`. `policy/idle.json` and `policy/upgrades.json` hold its state                                                      |
| Prowlarr         | `prowlarr/config.xml`, then `prowlarr/prowlarr.db`. `prowlarr/Definitions/` holds the indexer definitions                                         |
| qBittorrent      | `qbittorrent/qBittorrent/qBittorrent.conf` and `categories.json`                                                                                  |
| Radarr           | `radarr/config.xml`, then `radarr/radarr.db`                                                                                                      |
| Ratio            | `ratio/controls.json`, then `state.json` for its state                                                                                            |
| Seerr            | `seerr/settings.json`, then `seerr/db/db.sqlite3`                                                                                                 |
| slskd            | `services/slskd/compose.yaml`. `slskd/slskd.yml` is empty and `slskd/data/` holds searches and transfers                                          |
| Sonarr           | `sonarr/config.xml`, then `sonarr/sonarr.db`                                                                                                      |
| Admin bot        | `admin-bot/state.json`, its state                                                                                                                 |
| Twitch drops bot | `twitch-drops-bot/state.json`, its state                                                                                                          |
| Uptime Kuma      | Tables `monitor`, `notification` and `setting` of `uptime-kuma/kuma.db`. AutoKuma makes the monitors from the `kuma.` labels of the compose files |
