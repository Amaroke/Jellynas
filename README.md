# Jellynas

A personal media server built on Jellyfin, shared with Friends over the
internet.

Every tool here is maintained open source software, and they are the ones I
use. None of them is an obligation: the repo is a base that runs as is and that
you can adapt. Some picks, such as OVH and the French quality profiles, are set
up that way because I am French. Each section names equivalent tools and says in
a few words why a pick was made, so you can tell when another fits you better.

The entire repository is what I currently use. I configured it so that no secret
is ever exposed. It is public both for my own use and for those who are curious
to explore the solutions I built.

Follow the sections in order. Each one starts with the sections it requires. The
guide is written so that an AI agent can follow it as well as a person.

1. [Architecture](#architecture)
2. [Prerequisites](#prerequisites)
3. [TrueNAS](#truenas)
4. [Settings](#settings)
5. [Domain](#domain)
6. [Deploy](#deploy)
7. [Jellyfin](#jellyfin)
8. [Seerr](#seerr)
9. [qBittorrent](#qbittorrent)
10. [Prowlarr](#prowlarr)
11. [Radarr](#radarr)
12. [Sonarr](#sonarr)
13. [Recyclarr](#recyclarr)
14. [slskd](#slskd)
15. [Requests](#requests)
16. [Music bot](#music-bot)
17. [Discord messages](#discord-messages)
18. [PR radar](#pr-radar)
19. [Private tracker ratio](#private-tracker-ratio)
20. [Twitch Drops Miner](#twitch-drops-miner)
21. [Observation](#observation)
22. [Beszel](#beszel)
23. [Uptime Kuma](#uptime-kuma)
24. [Dozzle](#dozzle)
25. [Dashboard](#dashboard)
26. [Backup](#backup)
27. [UPS](#ups)
28. [Verify the NAS](#verify-the-nas)
29. [Check the Automation stack](#check-the-automation-stack)
30. [On hold](#on-hold)
31. [Contributing](#contributing)

## Prerequisites

- **Required**: a Linux host with Docker Compose. This README runs on [TrueNAS
  SCALE](https://www.truenas.com/download-truenas-community-edition/), on a
  machine or a virtual machine, with a pool. Its Docker runs the NAS directly,
  the data sits on ZFS with snapshots and replication to move the pool to
  another machine, and the services stay in git rather than in the Custom Apps
  of TrueNAS. Debian, Ubuntu, Unraid or OpenMediaVault work too.
- **Optional**: a VPN with port forwarding, here AirVPN. ProtonVPN, Mullvad or
  any provider Gluetun supports work too. Without a VPN, a seedbox such as
  Ultra.cc, Seedhost or Whatbox can download in place of the NAS, or the NAS
  downloads with the home IP, at your own risk.
- **Optional**: a domain, here at OVH. Cloudflare, Gandi, Porkbun or any
  registrar with an API that [caddy-dns](https://github.com/caddy-dns) supports
  work too. Without a domain, a free dynamic DNS subdomain from DuckDNS, deSEC
  or dynv6 does the same job, or the NAS stays on the local network only.
- **Optional**: a Discord server, where the NAS posts through webhooks: the
  alerts of Beszel, Uptime Kuma and the backup, the Requests of Seerr, the news
  and links for the Friends, the Patch notes, the Farm board and the pull
  requests of the repo.
  The Music bot plays in its voice channels. ntfy, Gotify, Telegram or Matrix
  can carry the alerts and the Requests instead, since Seerr, Uptime Kuma,
  Beszel and the backup speak them too. The news and links, the Farm board, the
  PR radar and the Music bot, which the repo writes itself, only exist on
  Discord. Without any of them, the NAS runs the same, silently.

## TrueNAS

Requires [Prerequisites](#prerequisites).

### Datasets

Open the TrueNAS web UI. The commands of this README name the pool `tank`.

1. In Datasets, add four datasets to the pool with the "Apps" preset, so the
   `apps` user, owns them: `data`, `appdata`, `backup` and `jellynas`.
   Never add a child dataset under `data`: `torrents` and `media` are plain
   folders, so that the hardlinks of cross-seed stay on one file system.
2. In Apps, click "Configure", pick the pool, and save. TrueNAS starts its
   Docker.

On another host, create the same four folders on one disk, owned by the user
the services run as, and install Docker with the Compose plugin.

Once [Domain](#domain) is done, TrueNAS also answers at
`https://truenas.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`.

### Clone

The Clone is the copy of this repo on the NAS, in the `jellynas` dataset. It
holds the `.env` of the NAS, which never goes to git, and it is where the
commands of this README run. doco-cd does not deploy from the Clone: it pulls
`main` from GitHub, as [Deploy](#deploy) sets out. So the Clone only needs a
`git pull` before running a script of the repo.

In System > Shell, or over SSH, clone the repo into its dataset. Git refuses a
clone that root does not own until it is marked as safe:

```sh
sudo -i
git clone https://github.com/Amaroke/Jellynas.git /mnt/tank/jellynas
git config --global --add safe.directory /mnt/tank/jellynas
```

Every command of this README then runs as root, from the Clone:

```sh
sudo -i
cd /mnt/tank/jellynas
```

On another host, clone the repo anywhere and run the commands from there, with
the paths of the host.

### Swap

TrueNAS has no swap. When the RAM runs out, the kernel evicts the code and the
databases of the services and reads them back from the disks, and every service
freezes. `scripts/zram.sh` gives the NAS 4 GB of swap compressed in RAM with
zstd, then raises the swappiness to 100 so that the kernel uses it.

Run it at every boot from the Clone, as a Post Init command:

```sh
midclt call initshutdownscript.create '{"type": "COMMAND", "command": "sh /mnt/tank/jellynas/scripts/zram.sh", "when": "POSTINIT", "enabled": true, "timeout": 30, "comment": "zram swap"}'
sh /mnt/tank/jellynas/scripts/zram.sh
```

On another host, run the same script at boot, or skip it if the host has swap.

## Settings

Requires [TrueNAS](#truenas).

```sh
cp .env.example .env
```

Open `.env` and fill in every value of the modules you keep. Each variable is
explained in `.env.example`. Wrap a value in double quotes if it contains a
space. `.env` is ignored by git and must never be committed.

Both roots live outside the repo, at the paths set in `DATA_ROOT` and
`APPDATA_ROOT`, and so do the archives of the appdata, at `BACKUP_ROOT`. The
data root holds a single tree, so that one folder holds every download and the
whole Library. Radarr and Sonarr download into the qBittorrent
categories `movies` and `shows`, ratio into `farm`, and LazyLibrarian into
`books`. qBittorrent
creates the folder of a category the first time a torrent lands in it.
cross-seed hardlinks its matches into `cross-seed`, and slskd downloads into
`soulseek`:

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

Create both roots, the folder of the archives, the recycle bins of Radarr and
Sonarr, and the appdata folders of the services that run as `PUID` from their
first start:

```bash
. <(grep -E '^(DATA_ROOT|APPDATA_ROOT|BACKUP_ROOT|PUID|PGID)=' .env)
mkdir -p "$BACKUP_ROOT" \
  "$DATA_ROOT"/torrents/{farm,cross-seed} \
  "$DATA_ROOT"/torrents/soulseek/{downloads,incomplete} \
  "$DATA_ROOT"/media/{movies,shows,anime,music,aurral,books,manga,private} \
  "$DATA_ROOT"/media/{movies,shows}/.recycle \
  "$APPDATA_ROOT"/{seerr,lldap,authelia,aurral,recyclarr,cross-seed} \
  "$APPDATA_ROOT"/{ratio,discord-posts,pr-radar,slskd} \
  "$APPDATA_ROOT"/twitch-drops-bot \
  "$APPDATA_ROOT"/dashboard
chown -R "$PUID:$PGID" "$DATA_ROOT" "$APPDATA_ROOT"
```

## Domain

Requires [Settings](#settings).

Caddy is the only service the NAS publishes, on `CADDY_HTTPS_PORT`. Friends
reach `jellyfin.<DOMAIN>`, `seerr.<DOMAIN>`, `aurral.<DOMAIN>`,
`kavita.<DOMAIN>` and `auth.<DOMAIN>` from the internet. The Admin reaches every
tool at `<tool>.lan.<DOMAIN>`, from the local network only: Caddy refuses a lan
name to any address outside `LAN_SUBNET`, and refuses any name it does not know.
Through the API of the DNS provider, Caddy obtains a wildcard certificate for
`*.<DOMAIN>` and one for `*.lan.<DOMAIN>`, so no port opens for the certificates
and the certificate logs never list the tools, and it keeps `jellyfin`, `seerr`,
`auth`, `aurral` and `kavita` on the public IP of the home. Wildcards keep the
tools out of the certificate logs, a single port keeps what the NAS publishes
small, and public certificates avoid installing a local root certificate on
every device.

Caddy also listens on `CADDY_HTTPS_PORT` inside its container and sends HSTS on
every name, so a browser never tries plain HTTP. Inside the NAS, Caddy answers
the public names itself, so a service reaches Jellyfin, Seerr, Aurral, Kavita
or Authelia at the same address a Friend uses.

### Network zones

Jellyfin, Seerr, Aurral, Kavita and Authelia face the internet, so a flaw in one
of them must not land next to the rest of the NAS. The services sit in six
Docker networks, apart from the Docker socket proxies:

| Zone            | Services                                                 |
| --------------- | -------------------------------------------------------- |
| `jellyfin-zone` | Caddy, Jellyfin, lldap                                   |
| `seerr-zone`    | Caddy, Seerr, Radarr, Sonarr                             |
| `aurral-zone`   | Caddy, Aurral, Aurral guard, Gluetun                     |
| `kavita-zone`   | Caddy, Kavita                                            |
| `identity-zone` | Caddy, Authelia, lldap, policy, ratio                    |
| `internal-zone` | every other service, plus Caddy, Radarr, Sonarr, Gluetun |

Each Docker socket proxy sits apart, in a zone with its readers only, so no
other service reaches it. [Observation](#observation) lists them.

qBittorrent and slskd share the network of Gluetun, in the internal zone, and
the Beszel agent the network of the Host. A service that needs Jellyfin, Seerr,
Aurral, Kavita or Authelia from another zone, such as the Dashboard, Uptime
Kuma, the Music bot, policy, or Aurral and Kavita signing in with Authelia,
reaches it through Caddy at its public name, so the zones only open towards the
public services, never from them. lldap speaks LDAP, which Caddy cannot carry,
so it sits in the zones of Jellyfin and of Authelia, the only two services that
read the Accounts over LDAP, and has no public name. policy and ratio read the
Accounts through the API of lldap, from the zone of Authelia. The zones hand out IPv6
addresses too, and Jellyfin tries them first, so lldap listens on `::`. `cargo
test` checks the members of each zone.

Traefik or nginx can replace Caddy. The steps below use OVH. With another DNS
provider, swap the `caddy-dns/ovh` module in `services/caddy/Dockerfile` for its
own, and its settings in the `acme_dns` and `dynamic_dns` blocks of
`services/caddy/Caddyfile` and in `.env`.

### DNS zone

In the [OVH Control Panel](https://www.ovh.com/manager/), open Web Cloud >
Domain names > `<DOMAIN>` > DNS zone, click "Add an entry", pick `A`, enter
`*.lan` as the subdomain and the fixed local IP of the NAS as the target. Leave
every other entry as it is, such as the ones of the OVH email. Caddy creates the
`jellyfin`, `seerr`, `auth`, `aurral` and `kavita` entries itself at its first
start.

### API keys

1. Open [eu.api.ovh.com/createToken](https://eu.api.ovh.com/createToken/) and
   sign in with the OVH account that holds the domain.
2. Enter `Jellynas Caddy` as the name and description, and pick "Unlimited" as
   the validity.
3. Add these rights, with `<DOMAIN>` written out, so the keys can only change
   the records of the zone:

   | Method | Path                             |
   | ------ | -------------------------------- |
   | GET    | `/domain/zone/<DOMAIN>/record`   |
   | POST   | `/domain/zone/<DOMAIN>/record`   |
   | GET    | `/domain/zone/<DOMAIN>/record/*` |
   | PUT    | `/domain/zone/<DOMAIN>/record/*` |
   | DELETE | `/domain/zone/<DOMAIN>/record/*` |
   | GET    | `/domain/zone/<DOMAIN>/soa`      |
   | POST   | `/domain/zone/<DOMAIN>/refresh`  |

4. Create the keys, then copy the application key, the application secret and
   the consumer key into `OVH_APPLICATION_KEY`, `OVH_APPLICATION_SECRET` and
   `OVH_CONSUMER_KEY` in `.env`.
5. In `.env`, set `DOMAIN` to the domain and `LAN_SUBNET` to the local network,
   for example `192.168.1.0/24` when the router is `192.168.1.254`.

### Router port forward

Pick the HTTPS port and set it in `CADDY_HTTPS_PORT`, or leave it empty for 443.
A high port that no service uses by default, such as a random five-digit number,
draws fewer automated scans. Friends then add it to the address, for example
`https://jellyfin.<DOMAIN>:<port>`, which the Jellyfin apps accept.

On your router, forward that single TCP port to the local IP of the NAS, and
nothing else. Set both the external and the internal port of the rule to
`CADDY_HTTPS_PORT`, never the internal port to 443: Caddy listens on
`CADDY_HTTPS_PORT` on the NAS.

### Addresses

Once [Deploy](#deploy) is done, each tool answers at its own address. Type and
bookmark it with its port: without one, the browser opens port 443 or 80 of the
NAS, where the TrueNAS UI answers whatever the name.

| Service            | Address                                                      | Reached from  |
| ------------------ | ------------------------------------------------------------ | ------------- |
| Jellyfin           | `https://jellyfin.<DOMAIN>:<CADDY_HTTPS_PORT>`               | Anywhere      |
| Seerr              | `https://seerr.<DOMAIN>:<CADDY_HTTPS_PORT>`                  | Anywhere      |
| Aurral             | `https://aurral.<DOMAIN>:<CADDY_HTTPS_PORT>`                 | Anywhere      |
| Kavita             | `https://kavita.<DOMAIN>:<CADDY_HTTPS_PORT>`                 | Anywhere      |
| Authelia           | `https://auth.<DOMAIN>:<CADDY_HTTPS_PORT>`                   | Anywhere      |
| TrueNAS            | `https://truenas.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`            | Local network |
| Jellyfin           | `https://jellyfin.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`           | Local network |
| Seerr              | `https://seerr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              | Local network |
| Aurral             | `https://aurral.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| Kavita             | `https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| lldap              | `https://lldap.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              | Local network |
| qBittorrent        | `https://qbittorrent.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`        | Local network |
| Prowlarr           | `https://prowlarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`           | Local network |
| Radarr             | `https://radarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| Sonarr             | `https://sonarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| slskd              | `https://slskd.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              | Local network |
| Actions            | `https://actions.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/actions`    | Local network |
| PR radar           | `https://prs.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/pulls`          | Local network |
| Twitch Drops Miner | `https://twitch-drops-miner.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` | Local network |
| Beszel             | `https://beszel.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| Uptime Kuma        | `https://uptime-kuma.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`        | Local network |
| Dozzle             | `https://dozzle.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             | Local network |
| Dashboard          | `https://dashboard.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`          | Local network |

cross-seed has an API only, which the other containers reach at
`http://cross-seed:2468`. The first certificates take a few minutes, follow them
with:

```sh
docker compose logs -f caddy
```

The line `certificate obtained successfully` shows up once for `*.<DOMAIN>` and
once for `*.lan.<DOMAIN>`.

Caddy writes every request to a public name in
`${APPDATA_ROOT}/caddy/logs/public.log`, one JSON line each with the time, the
client IP, the name, the method, the path and the status. It leaves out the
query string and every header, so no token, password or cookie lands in it. The
log rolls over at 10 MiB and keeps the last 10 files, and the backup leaves it
out. The lan names write no access log. Read the last requests with:

```sh
tail -f "$APPDATA_ROOT/caddy/logs/public.log"
```

## Deploy

Requires [Settings](#settings) and [Domain](#domain).

The NAS follows the `main` branch of GitHub, a change merged into `main` reaches
the NAS within a minute, and nothing else changes it. The Clone holds `.env`,
outside git, and starts doco-cd, but the NAS never runs from it. Edit the repo
in another folder and go through a pull request. Pull the Clone before running a
script of the repo:

```sh
git pull --ff-only
```

Never start the NAS with `docker compose up` from the Clone: it would recreate
the services from the Clone, and doco-cd would recreate them again at its next
poll. `docker compose logs`, `exec`, `stop`, `start` and `restart` are safe.

The settings made in the web UIs of the services live in the appdata root, not
in git, so the deploy never touches them. Back up the appdata root to keep them.

### doco-cd

[doco-cd](https://doco.cd) is a container, outside the NAS project, that polls
`main` every minute, but in the hour of the [Backup](#backup), as
[Scheduled tasks](#scheduled-tasks) lists, and deploys `compose.yaml` with `.env`, as set in `.doco-cd.yml`. Komodo or
Portainer can do the same with a web UI and a database. doco-cd pulls, so nothing opens on the router, and no
workflow of a public pull request can run on the NAS. Start doco-cd once from
the Clone, its first poll starts the whole NAS:

```sh
docker compose -f services/doco-cd/compose.yaml up -d
```

Each deploy runs from a copy of the merged revision, kept in the data volume of
doco-cd. It recreates the services whose compose definition or image changed,
and those that mount a file of the repo that changed, such as
`services/cross-seed/config.js`, and removes the services commented out in
`compose.yaml`. A failed deploy is retried at the next poll, a minute later.

The NAS builds no image. The Publish job of the CI builds Caddy and the Rust
services of the root `Dockerfile` from `docker-bake.hcl` once a pull request
is merged, and pushes them to `ghcr.io/amaroke/jellynas-<service>:main`. With
`force_image_pull` in `.doco-cd.yml`, doco-cd compares at every poll the image
each service runs with the one of the registry, and recreates the services
whose image changed. A merge that touches a Rust service thus reaches the NAS a
few minutes later, once the CI has built it. The images are built
reproducibly: a binary that did not change keeps the digest of its image, so
its service is not restarted. A service with a `build:` key would be compiled
on the NAS and recreated at every commit, since doco-cd counts any file of its
build context as a change, and `cargo test -p repo-tests` refuses one.

doco-cd reaches Docker through its socket, which gives it full control of the
machine, like any tool that runs Compose. Its logs name each deploy, and the
reason of each failed one:

```sh
docker logs doco-cd
```

A change of `.env` is no new revision. To apply it, or to deploy without
waiting, restart doco-cd, it polls within a minute:

```sh
docker restart doco-cd
```

doco-cd never redeploys itself, since it runs outside the NAS project. When
a change of `services/doco-cd/compose.yaml` merges, such as an update by
Renovate, pull the Clone and recreate it:

```sh
git pull --ff-only
docker compose -f services/doco-cd/compose.yaml up -d
```

### Renovate

[Renovate](https://github.com/apps/renovate) opens a pull request for every
major version of what the repo pins, and one pull request that groups every
minor and patch update, where Dependabot could not compare most linuxserver
tags. Install the app on this repo only, then merge the onboarding
pull request it opens if it still opens one. `renovate.json` holds its config,
and the Dependency Dashboard issue lists every pending update.

#### What Renovate updates

- The image of every service in the compose files and the `FROM` of the
  Dockerfiles
- The Caddy plugins, after `--with` in `services/caddy/Dockerfile`
- The apk packages and yt-dlp in the root `Dockerfile`, through their `_VERSION`
  arguments
- The Rust crates of the Cargo workspace, locked once in `Cargo.lock`
- The Rust version of `rust-toolchain.toml`, in the same pull request as the
  `rust` image of the root `Dockerfile`
- The GitHub Actions and the hooks of `.pre-commit-config.yaml`
- Prettier, pinned in `package.json` and locked in `package-lock.json`
- The tools pinned in `.github/workflows/ci.yml`: prek, gitleaks and Renovate
  itself

Renovate does not follow `ubuntu-latest`, the tools that runner ships, the
plugins installed by hand inside an app, or TrueNAS.

#### What merges by itself

A minor or patch update merges by itself once CI passes and the release is 1
day old, and doco-cd deploys it at its next poll. A major update waits 3 days
and a merge by hand: read its release notes, then merge its pull request or
close it to hold it back. The
`main` ruleset merges only a branch up to date with `main`, so Renovate rebases
its branches each time `main` moves, and its pull requests merge one after the
other without help. doco-cd is the one update that merges without being deployed, as
[doco-cd](#doco-cd) sets out.

An update whose source gives no release date stays pending on its
`renovate/stability-days` check, so it needs a merge by hand. That is the case
of the apk packages and of some Docker images. Merge a package update
quickly: Alpine drops old versions, so a pin left behind fails the
next build of the image.

#### When to change the Renovate config

- **The Alpine release of a `FROM` changes.** Renovate keeps the `alpine3.22`
  suffix of the tag. Change the tag, `alpine_3_22` in each `# renovate:` comment
  and the versions of the packages together.
- **A Dockerfile installs a new apk package.** Pin it with an `ARG` whose
  name ends in `_VERSION`, right under a `# renovate:` comment like the others,
  or hadolint fails and Renovate does not see it.
- **`ci.yml` pins a new tool.** Add it to the matching regex of
  `customManagers`, otherwise it stays at its version forever.
- **A new image has tags that are not plain versions**, as the LinuxServer ones.
  Add a `versioning` rule to `packageRules`.
- **A service must only update by hand.** Add a rule to `packageRules` that
  matches its image with `"automerge": false`.

## Jellyfin

Requires [Deploy](#deploy).

Jellyfin streams the Library. Emby or Plex can
replace it, but neither is fully open source.

### First-run wizard

1. Open `https://jellyfin.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on the
   local network.
2. Pick the display language and create the Admin Account with a strong password
   stored in your password manager.
3. Skip the library step, [Libraries](#libraries) does it.
4. Pick the metadata language and country, here French and France.
5. Leave "Allow remote connections to this server" checked, Friends will reach
   Jellyfin from the internet through [Domain](#domain).

### Libraries

The media tree is mounted read-only under `/data/media`, so Jellyfin can never
delete or change a file. In Dashboard > Libraries, add one library per row. Name
them as you like, Friends see these names, and the NAS names them in French:

| Library | Content type | Folders              |
| ------- | ------------ | -------------------- |
| Movies  | Movies       | `/data/media/movies` |
| Shows   | Shows        | `/data/media/shows`  |
| Anime   | Shows        | `/data/media/anime`  |

Jellyfin holds no music and no books: [Aurral](#aurral) serves the music, to its
own web player and to Subsonic apps, and [Kavita](#kavita) the books and the
manga.

For each library, set the preferred metadata language and country, here French
and France, so titles and summaries come in that language. Leave "Save artwork
into media folders" and every "Metadata savers" option unchecked: Jellyfin
cannot write into the Library and keeps its metadata in its appdata folder
instead.

The [Sagas](#sagas) take the place of the collections of Jellyfin. policy turns
off "Automatically add to collection" in every library, deletes every
collection Jellyfin made, keeps the Collections library out of every Account
and hides the Collections view.

policy also hides the Playlists library from the home page and the menu of
every Account. The playlists still work, so the bin "Corbeille" keeps working
but nobody sees it.

### Private libraries

The Admin gets a Private library, which only the Admin sees. Friends get none.
policy recognises the Admin as an Account of the group `jellynas_users` that
also belongs to `jellynas_admins` in lldap, and prepares the Private library at
each pass, before the first sign-in of the Admin:

- the folder `/data/media/private/<username>`, readable by the apps only, split
  into `videos` for movies and shows and `books` for books,
- a Jellyfin library of the content type "Mixed" on `<username>/videos`, named
  after the display name of the Admin in lldap and renamed when that name
  changes, so movies and shows sit together in one library,
- a root folder on `<username>/videos` in Radarr and in Sonarr, which Seerr
  offers when the Admin approves a Request, as [Requests](#requests) sets out,
- a Kavita library on `<username>/books`, as [Kavita](#kavita) sets out.

The owner of a Private library is the folder right under `/data/media/private`
in its path, so a library added by hand on one of its subfolders belongs to that
Account too. policy grants every Account the public libraries and its own
Private libraries, and takes away any other Private library, so a Friend sees
only the public libraries. A Private library renamed in the Dashboard gets the
display name back at the next pass. policy never deletes a folder, a library or
a root folder, even when an Account leaves lldap or `jellynas_admins`.

### Metadata of the libraries

Sonarr names every show after TheTVDB, so policy turns on the TheTVDB plugin as
a metadata and image source in every library but Collections. Shows, seasons and
episodes read TheTVDB first, then TheMovieDb and The Open Movie Database. Movies
keep TheMovieDb first, with TheTVDB after The Open Movie Database. When policy
changes the sources of a library, it refreshes the metadata of that whole
library, replacing it, and keeps the images already there. The plugin is
installed by hand from the Catalog of the Dashboard.

### Intro Skipper

The Intro Skipper plugin finds the intros, credits, recaps, previews and
commercials of every episode and movie, specials included, and hands them to
Jellyfin as media segments. policy keeps every one of those scans on, and when
it turns one back on it starts the task "Detect and Analyze Media Segments" at
once. The plugin is installed by hand from its own repository,
`https://intro-skipper.org/manifest.json`, in Dashboard > Plugins > Repositories.

The task runs every night for the new files, at the time listed in
[Scheduled tasks](#scheduled-tasks). policy keeps the
automatic analysis of each new file off, so a wave of imports does not load the
NAS while Friends watch, and a new episode gets its segments after the next
night. The task analyses one season at a time, with two threads for each ffmpeg.

What a client does with a segment is a setting of each device, kept in the
browser or the app, not on the server, so policy cannot set it. The web client
asks to skip the intros and credits by default. Each Friend chooses the rest in
Settings > Playback > Media segments.

### Scheduled tasks of Jellyfin

Jellyfin counts a task that runs every 6, 12 or 24 hours from its own start, and
the [backup](#backup) restarts it every night. The 24 hour ones would never run
and the others would run in the daytime, so policy gives each daily and weekly
task of Jellyfin and its plugins a fixed time in the night, listed in
[Scheduled tasks](#scheduled-tasks).

New files do not wait for the scan: Jellyfin watches the folders of its libraries.

The Session Cleaner plugin, installed by hand from the Catalog of the Dashboard,
signs out the devices idle for 30 days.

### Playbacks on Discord

Each time a Friend starts a movie or an episode, the Webhook plugin posts a
message, which notifies the channel, in French in the Watching channel of
the Discord server dedicated to the NAS: the Account, the title, with the show
and SxxExx for an episode, the client and the device, the poster, and whether
Jellyfin plays the file as it is, remuxes it or transcodes it. One message per
Playback, at its start: pausing posts nothing, while starting the item again,
even on another device, posts again. The Admin, music and books never post.

policy keeps the whole configuration of the plugin at every pass: one Discord
destination on the Watching webhook, the PlaybackStart notification only, movies
and episodes only, the Jellyfin users of the Friends only, and the template. The
server URL of the plugin is the public name of Jellyfin, so Discord fetches the
poster from it. A Friend who signs in to Jellyfin for the first time posts from
the next pass of policy on. The username and the avatar of the plugin stay
empty, so the webhook keeps the name and the avatar it has on Discord. When the
plugin is missing, policy skips it and says so in its logs.

1. In Discord, in the server of the NAS, create a text channel for the
   Playbacks, then in Server Settings > Integrations > Webhooks create a webhook
   named Watching on it and copy its URL,
   `https://discord.com/api/webhooks/<id>/<token>`.
2. In `.env`, set `DISCORD_PLAYBACK_WEBHOOK_ID` and
   `DISCORD_PLAYBACK_WEBHOOK_TOKEN` to both parts of the URL, then restart
   doco-cd to apply `.env`.
3. In Jellyfin, Dashboard > Plugins > Catalog, install Webhook and restart
   Jellyfin.
4. Restart policy to set the plugin at once.

### Friend Accounts

Each Friend gets their own Account, so their watch history and progress are
theirs. The Accounts live in lldap, as [Accounts](#accounts) sets out, and
Jellyfin creates its user at the first sign-in of a Friend, with access to the
public libraries only and without the right to manage the server. At the next
pass of policy, listed in [Scheduled tasks](#scheduled-tasks), it gets the rules below. Restart policy
to give them at once.

Quick Connect stays on: a Friend signs in on a TV by typing the code it shows
into Jellyfin on their phone, without typing their password on the TV.

### Transcoding

Jellyfin transcodes and builds the trickplay images on the Intel GPU of the NAS,
through Quick Sync. Its container gets `/dev/dri/renderD128`, and its image gives
the Jellyfin user access to it at startup. policy keeps the settings. A client
that plays the file as it is needs no transcoding at all.

On a NAS without an Intel GPU, remove `devices` from
`services/jellyfin/compose.yaml`, or the container does not start, and change
`HardwareAccelerationType` in `services/policy/src/jellyfin.rs` to `none` to
transcode on the CPU.

### Rules of the server and the Accounts

[policy](#policy) applies the same rules to the server and to every Account of
Jellyfin, the Admin included, through the API key of `JELLYFIN_API_KEY`. A new
Account gets them at the next pass. Change a rule in the `server`, `policy` or
`configuration` function of `services/policy/src/jellyfin.rs`, never in the
Dashboard. The server:

| Rule                              | Value                                  |
| --------------------------------- | -------------------------------------- |
| Server name                       | Jellynas                               |
| Language of the interface         | French                                 |
| Language and country of metadata  | French, France                         |
| Quick Connect                     | On                                     |
| Upload of the logs of the clients | On, to debug a Friend's player         |
| Metrics                           | Off                                    |
| Kept logs                         | 3 days                                 |
| Kept activity                     | 30 days                                |
| Bitrate limit of remote clients   | None                                   |
| Hardware acceleration             | Quick Sync, on the Intel GPU           |
| Throttle transcodes               | On, the CPU stops once it is ahead     |
| Delete segments                   | On, so transcodes do not fill the disk |
| Tone mapping                      | Off                                    |
| Known proxies                     | `caddy`                                |
| Remote access                     | On                                     |
| UPnP                              | Off                                    |
| Custom CSS                        | ElegantFin, see [Theme](#theme)        |

Jellyfin reads its networking settings when it starts: after a change of them,
restart it as in [Jellyfin behind Caddy](#jellyfin-behind-caddy). The Accounts:

| Rule                                  | Value                                      |
| ------------------------------------- | ------------------------------------------ |
| Live TV                               | Off                                        |
| Public sharing                        | Off                                        |
| Media conversion                      | Off                                        |
| Media downloading                     | On, for videos, books, manga               |
| Remote control of other users         | Off                                        |
| Active sessions                       | 3 at a time                                |
| Failed sign-ins before lockout        | 3                                          |
| SyncPlay                              | Create and join groups                     |
| Libraries                             | Public, plus the Admin's own               |
| Deletion of media                     | Off, except for the Admin                  |
| Disabled while disabled in lldap      | On, except for the Admin                   |
| Next episode plays by itself          | On                                         |
| Account `test` disabled at every pass | On                                         |
| Blocked tags, every minute            | Its own, see [Hidden items](#hidden-items) |

An Account locked out after 3 failed sign-ins stays so until the Admin enables
it again, in Dashboard > Users, by unticking "Disable this user". An idle
Account is disabled in lldap, and so in Jellyfin too, as
[Idle Accounts](#idle-accounts) sets out. The Account
`test`, a member of `jellynas_users` kept for trying things as a Friend, is
disabled at every pass, so it stays usable only until the next night. The
preferences of each Friend, such as the languages of the audio and of the
subtitles, stay theirs to set.

### Theme

The web client wears [ElegantFin](https://github.com/lscambo13/ElegantFin), a
sober dark theme. [policy](#policy) keeps its Custom CSS, pinned to a release in
`THEME` of `services/policy/src/jellyfin.rs`, and shows again the buttons the
theme hides on each card, such as the one that marks an item as played, and
hides the original title of an item. On the page of a season with a logo, only
the logo names it: the name of the season is hidden. On the page of a show, the
column of "À suivre" shrinks to its card, so the seasons take the rest of the
row. That card takes its width from the window rather than from its column, so
the column can fit it.

The header of the web client shows four links after the libraries: "Sagas"
opens the [Sagas](#sagas), "Livres" opens Kavita, "Musiques" opens Aurral and
"Faire une requête" opens Seerr. They
are the `menuLinks` of `services/jellyfin/web-config.json`, mounted over the
web config of the image, so Jellyfin draws them like the libraries and moves
them under "Plus" when the header runs out of room. Each link but Sagas points at
`/go/<app>` on Jellyfin, which Caddy redirects to the app on the same side,
public or local, so the file holds no domain. The Custom CSS of the theme puts
them after the libraries, since Jellyfin draws them first. The Sagas open one
title in Seerr the same way, through `/go/seerr/movie/<TMDB id>` and
`/go/seerr/tv/<TMDB id>`.

The JavaScript Injector plugin holds five scripts of policy.
`BACK_TO_SHOW`, in `services/policy/src/jellyfin.rs`: on the page of a season or
an episode, it puts a button with an arrow left of "Lire" that leads back to the
show. On a phone held upright, where "Lire" fills its own row, the arrow opens
the row of round buttons below it instead. `HIDE`, in the same file, draws the
buttons of [Hidden items](#hidden-items). `TRASH`, in the same file, draws the
bin of [Trash proposals](#trash-proposals). `HISTORY`, in the same file, draws the
[Watch history](#watch-history). `SAGAS`, in the same file, adds the
[Sagas](#sagas) to the tabs of the home page. policy removes any
script added to it by hand.

### Hidden items

A Friend, or the Admin, can Hide a movie or a show they no longer watch. It
leaves everything they see in Jellyfin, "Reprendre", "À suivre", the libraries
and the search included, until they bring it back. Other Accounts still see
it, and a new episode does not bring it back. A season or a single episode
cannot be hidden.

How a Friend does it, in the browser or the Jellyfin app on Android:

1. On the page of the movie or the show, press the eye crossed out, right of
   the other buttons: it leaves at once, with no confirmation. On a poster, the same eye shows next to the
   check mark when the pointer is over it, and the poster leaves at once.
2. To bring it back: user icon > Paramètres > Masqués, then "Réafficher".

Either way, the change reaches every device within a minute. Jellyfin for
Android TV and Swiftfin have no such button: hide from the phone or the
browser, and the TV follows.

How it works: the `HIDE` script writes the hidden items in a display
preference of the Account, `jellynas-hidden`, which an Account may write for
itself only. Every minute, policy reads it for each Account and keeps the tag
`hidden-<id of the Account>` on exactly those movies and shows, and keeps that
tag in the blocked tags of the Account, which Jellyfin then hides everywhere for
it alone. A metadata refresh keeps the tag, and policy puts it back otherwise.
The script also strips these tags from the page of an item, so no Account sees
what another one hid. policy logs only how many changes it made, never who hid
what.

### Watch history

A Friend, or the Admin, sees the movies and episodes they watched, newest
first, with the day of each: user icon > Paramètres > Historique, in the
browser or the Jellyfin app on Android. A line opens the page of the item. The
list holds the last 200 items marked as played, so an item stopped halfway
shows in "Reprendre" instead, and one marked as played by hand shows too, on
the day it was marked. Jellyfin for Android TV and Swiftfin have no such entry.

How it works: the `HISTORY` script asks Jellyfin for the played items of the
Account signed in, sorted by the date Jellyfin keeps for each Account, so each
one sees only their own. It needs no plugin besides the JavaScript Injector
that policy already keeps, and nothing is stored apart from what Jellyfin
records.

### Sagas

A Saga is a franchise drawn as a road of posters, with its watch orders. Each
Friend opens it from the Sagas tab of the home page, next to Accueil and
Favoris, or from the Sagas link of the header and side menu, in the browser only: Jellyfin for
Android TV and Swiftfin have no such tab.

- Two orders: the release order, by default, and the story order. The choice
  stays on the device.
- The Filmographies, the films of one director or actor, sit in their own
  section under the Sagas. They follow the release order only.
- Each step names its branch, for example MCU, Marvel Television, X-Men,
  Sony or the other Marvel films, with the colour of that branch.
- A movie is a step, and so is each season of a show.
- A parallel branch, another version outside the main line such as the Dune of
  David Lynch, the HBO series of Harry Potter or the X-Men of Fox, gets its own
  road under the main one. On a wide screen, the parallel branches run as
  lanes beside the main road instead, each step at its place in the order,
  and a dotted line joins a step to the one it crosses into, such as the
  Spider-Man of Raimi and of Webb to No Way Home. The next step to watch comes
  from the main line.
- Each Friend sees what they watched, read from their own Jellyfin session, how
  many steps they watched, and the next step to watch. Two shares sum it up:
  what they watched of the titles on Jellyfin, and of the whole Saga. A season counts as
  watched once all its episodes are, and shows its episodes watched until then.
- A title missing from the Library, or not out yet, stays greyed out. A
  countdown names the next title of the Saga to come out.
- Each step shows the main characters it brings in, with their actor, in
  colour once the step is watched.
- A click on a step opens its page in Jellyfin, or in Seerr when the Library
  lacks it, to request it.

How it works: the `sagas` service serves the page at `/sagas/` on the name of
Jellyfin, so it reuses the Jellyfin session of the Friend, and answers only a
signed-in Account. Every 10 minutes it matches the TMDB ids of the Sagas with
the movies and seasons of the Library, through `JELLYFIN_API_KEY`. Once a day it
reads the French titles, posters, dates and cast of every title from Seerr,
through `SEERR_API_KEY`, and tries again 10 minutes later while a title
fails, as when Seerr restarts in a deploy. Without that key, a missing title
shows only its name. The page asks Jellyfin itself what the Friend watched.

Each Saga is one file of `services/sagas/sagas/`: its branches, the first one
the main line and the others marked `parallel` when they stand apart, then its steps,
each with its TMDB id, its type, its release date, its season for a show, its
branch, the keys of the steps it crosses into in `joins`, its group and the characters it brings in, then the keys of its steps in
the story order. A film that Sonarr files as specials of its show, as many anime
films are, names them in `special`, with the TMDB id of the show and the numbers
of the episodes: its step then opens the special, and counts as watched once all
of them are. The release order follows the dates. To add a Saga, add its
file and name it in `FILES` of `services/sagas/src/saga.rs`. The Sagas
cover Marvel, Harry Potter, Middle-earth, Star Wars, Westeros, Breaking Bad,
Hannibal Lecter, Mad Max, Planet of the Apes, Dune, Pirates of the Caribbean,
Shrek, Kingsman, Poirot, Hunger Games, Blade Runner, The Boys, Sword Art Online,
Psycho-Pass, That Time I Got Reincarnated as a Slime, KonoSuba and DanMachi. `cargo test`
checks that every step is in the story order once. The Marvel story order puts
the titles from outside the MCU at the year their story takes place in.

A file with `"filmography": true` is a Filmography: it has no `story`. They
hold the films Hayao Miyazaki directed, shorts left out, and the main films of
Mads Mikkelsen, Leonardo DiCaprio and Joaquin Phoenix, where each step names the
character the actor plays.

Dates, titles, posters and cast follow Seerr by themselves. A new movie or a new
season needs its step in the file: the `update-sagas` skill finds them and adds
them.

### Trash proposals

A Friend can ask to delete a movie or a show of the Library. Nothing leaves
until the Admin approves it on the Dashboard.

How a Friend asks:

1. In the browser or the Jellyfin app on Android, press the bin on the page of
   the movie or the show, right of the other buttons. With no confirmation, it
   adds the title to the playlist "Corbeille", one playlist that every Account
   shares, and turns into a bin with an arrow. In any client, Android TV and
   Swiftfin included, adding the title to "Corbeille" by hand does the same,
   without the name of the Friend. An episode or a season asks for its whole
   show.
2. To take it back, press the bin again, or remove it from "Corbeille".

How the Admin decides: each title of "Corbeille" shows in the Requests panel of
the Dashboard, under the pending Requests, with the Friends who asked. Approve
deletes it within a minute: the movie leaves Radarr or the show Sonarr with
its Library files, then its Requests and its media leave Seerr, so it can be
requested again, and it leaves "Corbeille". Jellyfin drops it as soon as the
files are gone. The torrents stay in qBittorrent: once the Library holds none
of their files, ratio moves them into the Farm, as
[ratio](#ratio) sets out, past the Farm budget if need be. Decline takes it out
of "Corbeille". Music, books and manga cannot be asked for.

The Discord channel of the Requests, the one Seerr posts to, gets one message
when a Friend asks and one when the Admin approves.

How it works: the `TRASH` script of the JavaScript Injector adds the title to
"Corbeille" and signs it with the name of the Account in its display
preference `jellynas-trash`. "Corbeille" belongs to the first Admin, and
policy makes it with every other Account allowed to edit it: Jellyfin lets an
API key share a playlist only when making it, so when an Account is new, policy
makes "Corbeille" again with the same titles and deletes the old one. It also
moves the titles of the playlists "Corbeille" each Account had before into the
shared one, and deletes them and "Propositions". Every minute, policy reads
"Corbeille", tells Discord once per title, and deletes each title the Dashboard
marked as approved in the display preference `jellynas-trash` of the first
Admin. It reads the webhook of the channel from the Discord notifications of
Seerr. It needs `JELLYFIN_API_KEY` and `SEERR_API_KEY`, plus
`RADARR_API_KEY` and `SONARR_API_KEY` to delete.

### Jellyfin behind Caddy

policy keeps `caddy` in "Known proxies", so Jellyfin sees the real
address of each Friend instead of the address of Caddy. Jellyfin looks up the
address of Caddy when it starts, so restart it whenever Caddy is recreated:

```sh
docker compose restart jellyfin
```

## Accounts

Requires [Jellyfin](#jellyfin).

Each Friend and the Admin has a single Account, kept in
[lldap](https://github.com/lldap/lldap), a small LDAP directory with a web UI.
Jellyfin checks every password against lldap through its LDAP plugin, which
works in every app, TV and phone included, and Seerr signs in through Jellyfin.
[Authelia](https://www.authelia.com) reads the same Accounts and signs the
Friends in to Aurral and Kavita with OpenID Connect, on `auth.<DOMAIN>`.
Authentik or Keycloak can replace both, with more services to run. Neither Seerr
nor the Jellyfin apps speak OpenID Connect, which is why Jellyfin reads lldap
directly.

Only the Admin creates an Account, in lldap, from the local network. Each
Friend changes their own password in Jellyfin, in Profile > Password, which
needs the current one, and the new password then works in Aurral and Kavita
too. The lldap
web UI stays on the local network, and Authelia has no email to send, so its
password change and reset stay off. A Friend who forgets their password asks the
Admin, who sets a new one in lldap. After 5
wrong passwords in 10 minutes, Authelia refuses the Account for an hour. To lift
the ban sooner, for example once the password is right:

```sh
docker exec authelia authelia storage bans user revoke <username>
```

Authelia lets in only the members of `jellynas_users`, with two factors for the
members of `jellynas_admins`, both on the apps behind it and when it signs in to
Aurral and Kavita. Any other Account of lldap, a disabled one or `admin`
included, signs in nowhere through it.

### Idle Accounts

policy follows the last activity of each Account of `jellynas_users` and
`jellynas_disabled`, at its nightly pass. The last activity is the latest of:

| App      | Read from                                                        |
| -------- | ---------------------------------------------------------------- |
| Jellyfin | the last activity of the user, through its API                   |
| Kavita   | the last activity of the user, through its API                   |
| Seerr    | the latest Request of the user, through its API                  |
| Aurral   | the latest use of a session and the latest play, in its database |
| Authelia | the latest successful sign-in, in its database                   |

Authelia alone is not enough: Aurral and Kavita keep their own session for weeks
after it. An Account that never did anything counts from the day lldap created
it. The Admin and `test` are left out.

| After the last activity | policy                                                                  |
| ----------------------- | ----------------------------------------------------------------------- |
| 1 month                 | Disables the Account and tags the Friend in the news channel of Discord |
| 3 months less 2 weeks   | Tags the Friend with the day of the deletion                            |
| 3 months                | Tags the Admin and the Friend, so the Admin deletes the Account by hand |

An Account that never did anything since lldap created it is disabled at 1
month too, and its message tags the Admin to delete it at once, with no later
step.

To remove an Account at once, whatever its activity, the Admin flags it in
`${APPDATA_ROOT}/policy/idle.json`, with `"flagged": true` in its entry, or a
new entry `"<account>": {"flagged": true}`, and restarts policy. At its next
pass, policy disables the Account, hands its Credit, and posts a message that
tells the Friend the Account goes and tags the Admin to delete it.

To disable an Account, policy moves it from `jellynas_users` to
`jellynas_disabled`, which it creates if missing, gives it a long random
password that nobody keeps, and sets its user of Aurral to `disabled`. Jellyfin
then refuses it through its LDAP filter, and policy disables its Jellyfin user
too, which ends its sessions. Authelia refuses it too.

On disabling, policy asks [ratio](#credit) to take the Credit of the Account: a
positive Credit goes to the Admin, a negative one is reset to zero, and the
message tells the Friend how much went back to the Admin. An Account the Admin
disabled by hand hands its Credit too. Until ratio answers, policy waits to tag
the Friend and tries again at the next pass.

policy deletes nothing. At 3 months, the Admin deletes the Account from lldap,
Jellyfin, Seerr with its Requests, Aurral, Kavita, ratio and `friends.toml`.

To enable an Account again, the Admin puts it back in `jellynas_users`, takes it
out of `jellynas_disabled` and gives it a new password in lldap. At the next
pass, policy sets its user of Aurral to `active` again, enables its Jellyfin
user, gives it back from the Admin the positive Credit it had when disabled, and
counts its idle time from that day. A debt that was reset stays at zero.

The messages go through [discord-posts](#discord-messages), which tags each
Friend of `friends.toml` and names the others. policy keeps what it did, and
when, in `${APPDATA_ROOT}/policy/idle.json`, so it tags each Friend once per
step, and tags again at the next pass a Friend it could not tag. An Account the
Admin disabled by hand is noted without a message. A pass that cannot read one
of the apps above, or misses the API key of one of them, disables nobody and
tries again at the next pass. Its logs name each step:

```sh
docker logs policy | grep "Idle Accounts"
```

### Keys of Authelia

Fill the Accounts block of `.env`, then create the signing key of Authelia and
the digests of the secrets of Aurral and Kavita in the appdata of Authelia.
Authelia restarts in a loop until every file is there:

```bash
. <(grep -E '^(APPDATA_ROOT|[A-Z]+_OIDC_CLIENT_SECRET|PUID|PGID)=' .env)
image="$(docker inspect -f '{{.Config.Image}}' authelia)"
docker run --rm -u "$PUID:$PGID" -v "$APPDATA_ROOT/authelia:/keys" "$image" \
  authelia crypto pair rsa generate --directory /keys
for client in aurral kavita; do
  upper="$(echo "$client" | tr '[:lower:]' '[:upper:]')"
  variable="${upper}_OIDC_CLIENT_SECRET"
  docker run --rm "$image" \
    authelia crypto hash generate pbkdf2 --variant sha512 \
    --password "${!variable}" |
    sed -n 's/^Digest: //p' > "$APPDATA_ROOT/authelia/$client.digest"
  chown "$PUID:$PGID" "$APPDATA_ROOT/authelia/$client.digest"
done
docker restart authelia
```

After a change of `AURRAL_OIDC_CLIENT_SECRET` or `KAVITA_OIDC_CLIENT_SECRET`,
run these lines again without the key line, and paste the new secret of Kavita
into Kavita too, as [First start of Kavita](#first-start-of-kavita) sets out.

### lldap

Open `https://lldap.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and sign in with `admin`
and `LLDAP_ADMIN_PASSWORD`. Then:

1. In Groups, create `jellynas_users` and `jellynas_admins`. policy creates
   `jellynas_disabled` for the [Idle Accounts](#idle-accounts).
2. In Users, create `authelia` with `LLDAP_AUTHELIA_PASSWORD`, and add it to
   `lldap_strict_readonly`.
3. Create `policy` with `LLDAP_POLICY_PASSWORD`, and add it to `lldap_admin`,
   so that policy reads the Accounts, prepares the
   [Private library](#private-libraries) of the Admin and disables the
   [Idle Accounts](#idle-accounts). That group changes any Account, so a flaw in
   policy could too: policy only moves an Account into `jellynas_disabled` and
   gives it a random password.
4. Create `ratio` with `LLDAP_RATIO_PASSWORD`, and add it to
   `lldap_strict_readonly`, so that ratio shares the [Credit](#credit) between
   the Accounts.
5. Create `jellyfin` with a long random password, and add it to
   `lldap_password_manager`, so that Jellyfin can write the new password of a
   Friend. That group changes the password of any Account outside
   `lldap_admin`, the Admin included, so a flaw in Jellyfin could too. Keep the
   password for the next step, nothing else uses it.
6. Create one user per Friend and one for the Admin, with the same username as
   their Jellyfin user if they already have one, and add each to
   `jellynas_users`, without which Jellyfin refuses the Account. Add the Admin
   to `jellynas_admins` too. lldap keeps the username in lowercase and the
   display name as typed. It asks for an email: nothing sends mail, so a
   placeholder such as `<username>@jellynas.invalid` works for a Friend who
   gives none. `.invalid` is a reserved domain that never receives mail.
7. Give each Friend a long random password, and send it to them over a private
   channel. They change it in Jellyfin at their first sign-in.

### Jellyfin with lldap

1. In Jellyfin, Dashboard > Plugins > Catalog, install "LDAP Authentication" and
   restart Jellyfin.
2. In Dashboard > Plugins > LDAP Authentication, set:

   | Setting                        | Value                                                 |
   | ------------------------------ | ----------------------------------------------------- |
   | LDAP Server                    | `lldap`                                               |
   | LDAP Port                      | `3890`                                                |
   | Secure LDAP, StartTLS          | unchecked, lldap stays in the zone of Jellyfin        |
   | LDAP Bind User                 | `uid=jellyfin,ou=people,dc=jellynas`                  |
   | LDAP Bind User Password        | the password of `jellyfin`                            |
   | LDAP Base DN for searches      | `ou=people,dc=jellynas`                               |
   | LDAP Search Filter             | `(memberof=cn=jellynas_users,ou=groups,dc=jellynas)`  |
   | LDAP Search Attributes         | `uid, mail`                                           |
   | LDAP Uid Attribute             | `uid`                                                 |
   | LDAP Username Attribute        | `uid`                                                 |
   | LDAP Admin Base DN             | `ou=people,dc=jellynas`                               |
   | LDAP Admin Filter              | `(memberof=cn=jellynas_admins,ou=groups,dc=jellynas)` |
   | Enable User Creation           | checked                                               |
   | Enable access to all libraries | unchecked, policy keeps the list                      |
   | Allow Password Change          | checked                                               |
   | LDAP Password Attribute        | `userPassword`                                        |

3. Click "Save and Test LDAP Server Settings", then "Save and Test LDAP Filter
   Settings".
4. For each Jellyfin user that existed before lldap, open it in Dashboard >
   Users and set "Authentication Provider" to "LDAP-Authentication". Their watch
   history stays, and they sign in with their password of lldap from now on.
   The Admin user goes through lldap too, with no local account left in
   Jellyfin: while lldap is down, nobody signs in to Jellyfin, and a session
   already open keeps working.

## Seerr

Requires [Accounts](#accounts).

Friends make Requests in Seerr, on its own public name, and log in with their
Jellyfin Account. Seerr has no access to the Library files. Ombi can replace it.

### Setup wizard

1. Open `https://seerr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on the
   local network.
2. Choose Jellyfin as the media server.
3. Enter `jellyfin.<DOMAIN>` as the hostname, `CADDY_HTTPS_PORT` as the port,
   turn SSL on and leave the URL base empty. Seerr sits in another network zone
   than Jellyfin and reaches it through Caddy, as [Network
   zones](#network-zones) sets out.
4. Enter an email address and the username and password of the Jellyfin Admin
   Account. This Account becomes the Seerr Admin.
5. Sync the libraries and enable every one of them: Movies, Shows, Anime and
   the Private library of the Admin. Seerr reads them with the API key of
   Jellyfin, which sees every library, so a Request filed into the Private
   library turns "Available" once its files land.
6. Skip the Radarr and Sonarr step, [Requests](#requests) adds them.

### Settings of Seerr

1. In Settings > General, set "Application URL" to
   `https://seerr.<DOMAIN>:<CADDY_HTTPS_PORT>`, without the port if it is 443,
   and set the display language, the discover region and the streaming region,
   here French and France.
2. Settings > Network is kept by [policy](#policy) once `SEERR_API_KEY` is in
   `.env`: "Enable Proxy Support" stays checked so Seerr sees the real address
   of each Friend, and "Enable CSRF Protection" stays unchecked. Seerr checks
   CSRF on every POST, the ones that carry its API key included, so with it on
   the Dashboard could no longer approve or decline a Request. Seerr reads both
   at its start, so a change from policy applies once Seerr restarts, at the
   latest during the nightly backup, which stops it.
3. In Settings > Jellyfin, set "External URL" to
   `https://jellyfin.<DOMAIN>:<CADDY_HTTPS_PORT>` so links to a movie open the
   public Jellyfin.
4. In Settings > Users, check "Enable Jellyfin Sign-In" and "Enable New Jellyfin
   Sign-In", uncheck "Enable Local Sign-In", and leave the default permissions
   on "Request" alone, without any "Auto-Approve": the Admin approves each
   Request. Leave the quotas unlimited and the "Forgot password" URL empty, a
   Friend changes their password in Jellyfin, as [Accounts](#accounts) sets out.

A Friend then opens the Seerr address, picks "Sign in with Jellyfin" and enters
their Account, with no second login to create. Seerr creates their user at that
first sign-in.

### Notifications of Seerr

Seerr posts to a channel of the Discord server of the Friends each Request that
waits for approval, then when it is approved, declined, available or failed,
and each issue a Friend reports.

1. In Discord, create a text channel for the Requests, then in its settings,
   Integrations > Webhooks, create a webhook, name it and give it an avatar, and
   copy its URL.
2. In Seerr, Settings > Notifications > Discord, check "Enable Agent", paste the
   URL into "Webhook URL", leave the bot username and avatar empty so the ones
   of the webhook show, and check "Enable Mentions".
3. Check every notification type except "Request Automatically Submitted",
   save, and click "Test".

A Friend who adds their Discord user id in their Seerr profile, Settings >
Notifications, is mentioned in the messages about their own Requests.

## qBittorrent

Requires [Deploy](#deploy).

qBittorrent downloads torrents into the torrents tree, the only folder it sees,
mounted under `/data/torrents`. Transmission or Deluge can replace it, though
cross-seed and ratio speak to qBittorrent. It shares the network of Gluetun,
whose firewall only lets traffic out through the VPN. When the VPN is down or
not configured yet, qBittorrent has no connectivity at all, so your real IP
never leaks.

When Gluetun restarts, qBittorrent keeps the network of the old Gluetun and can
no longer reach anything. Its healthcheck resolves a name through the DNS of
Gluetun, so it fails then, and doco-cd restarts qBittorrent onto the new
network, as for [slskd](#slskd).

### VPN

Until you choose a provider, leave every VPN value of `.env` empty. Gluetun then
starts with a tunnel that leads nowhere and shows as unhealthy, which is
expected.

Once you have a provider:

1. Find your provider on the [Gluetun providers
   page](https://github.com/qdm12/gluetun-wiki/tree/main/setup/providers) and
   note the values it asks for.
2. In `.env`, set `VPN_SERVICE_PROVIDER` to the provider name and `VPN_TYPE` to
   `wireguard` or `openvpn`.
3. For WireGuard, download a WireGuard config file from the provider and copy
   its `PrivateKey` into `WIREGUARD_PRIVATE_KEY` and its `Address` into
   `WIREGUARD_ADDRESSES`. For OpenVPN, set `OPENVPN_USER` and `OPENVPN_PASSWORD`
   to the manual setup credentials of the provider.
4. Optionally set `SERVER_COUNTRIES` to the countries you want to exit from.
5. Recreate Gluetun and qBittorrent:

   ```sh
   docker restart doco-cd
   ```

The line `Public IP address is` in `docker compose logs gluetun` shows the VPN
address, never your home address. Gluetun then turns healthy.

Gluetun also serves an HTTP proxy at `gluetun:8888`, on the Compose network
only. ratio and the indexers of Prowlarr send their requests to the trackers
through it, except the searches on Nyaa, see
[VPN of the indexers](#vpn-of-the-indexers).

### Example: AirVPN

1. Sign in on the [AirVPN Client Area](https://airvpn.org/client/) and open the
   [Config Generator](https://airvpn.org/generator/).
2. Pick Linux as the system, WireGuard as the protocol, and the country you want
   to exit from, then generate and download the config file.
3. In `.env`, set `VPN_SERVICE_PROVIDER` to `airvpn`, `VPN_TYPE` to `wireguard`,
   and either `SERVER_COUNTRIES` to a country such as `Netherlands` or
   `SERVER_REGIONS` to `Europe` to let Gluetun pick among every European server.
   The keys work with any server.
4. From the config file, copy `PrivateKey` into `WIREGUARD_PRIVATE_KEY`,
   `PresharedKey` into `WIREGUARD_PRESHARED_KEY`, and only the IPv4 part of
   `Address` into `WIREGUARD_ADDRESSES`, for example `10.128.0.2/32`. Then
   delete the file, it holds your keys.
5. On the [ports page](https://airvpn.org/ports/), reserve a port, leave its
   local port empty, and set `VPN_FORWARDED_PORT` to it. [slskd](#slskd)
   reserves a second one later.
6. Recreate Gluetun and qBittorrent with `docker restart doco-cd`.

In qBittorrent, Tools > Options > Connection, set "Port used for incoming
connections" to the first port of `VPN_FORWARDED_PORT` and uncheck "Use UPnP /
NAT-PMP port forwarding from my router". Back on the ports page, the test button
of the port then shows it as open while a torrent runs.

### Login

1. Read the temporary password qBittorrent printed at its first start:

   ```sh
   docker compose logs qbittorrent
   ```

2. qBittorrent refuses its web UI behind Caddy until it trusts it as a reverse
   proxy, so turn on its reverse proxy support for the Docker networks,
   `172.16.0.0/12` on TrueNAS, while it is stopped. qBittorrent 5 keeps these
   settings in the `[WebUI]` section of its config file, which its first start
   creates:

   ```sh
   . <(grep '^APPDATA_ROOT=' .env)
   docker compose stop qbittorrent
   conf="$APPDATA_ROOT"/qbittorrent/qBittorrent/qBittorrent.conf
   proxy='ReverseProxySupportEnabled=true'
   trusted='TrustedReverseProxiesList=172.16.0.0/12'
   sed -i "/^\[WebUI\]/a $proxy\n$trusted" "$conf"
   docker compose start qbittorrent
   ```

   Caddy sends qBittorrent its own address as the host and the lan name in
   `X-Forwarded-Host`, which qBittorrent then checks against the origin of each
   request, so its CSRF protection stays on.

3. Open `https://qbittorrent.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on
   the local network and sign in with `admin` and that password.
4. In Tools > Options > WebUI > Authentication, set a new username and a strong
   password stored in your password manager. Leave both "Bypass authentication"
   options unchecked.

### Save paths

In Tools > Options > Downloads, set "Default Save Path" to `/data/torrents`,
uncheck "Keep incomplete torrents in", and save. Any other path would land
inside the container and be lost.

### Downloads and seeding

Each finished torrent keeps seeding from the torrents tree, to give back to
other peers. A torrent of a private tracker never stops and nothing removes it.
ratio removes
a public torrent after a week, or sooner once it uploaded its own size.
Radarr and Sonarr import by hardlink, so a movie or an episode takes its space
once while its torrent seeds, forever for a private tracker. In Tools >
Options, set:

- Downloads > Default Torrent Management Mode: Automatic, so each category picks
  its own save path
- Downloads > Append .!qB extension to incomplete files: Checked, so no tool
  imports a file that is still downloading
- BitTorrent > Privacy: DHT and PeX checked, Local Peer Discovery unchecked
  since the container has no local peers
- Connection > Connections Limits: every box unchecked, so neither the
  connections nor the upload slots have a limit, in all or per torrent, and no
  swarm waits for a free slot
- BitTorrent > Torrent Queueing: Unchecked. A queued torrent never announces, so
  it uploads nothing. ratio unchecks it
  itself. Radarr
  and Sonarr limit their own downloads, and the Farm grabs nothing
- BitTorrent > Seeding Limits: All unchecked. ratio unchecks them itself, since
  it removes the public torrents and keeps the Farm seeding
- Advanced > Network interface: `tun0`, so qBittorrent only ever uses the VPN,
  on top of the Gluetun kill switch
- Advanced > Upload slots behavior: Upload rate based, so qBittorrent opens
  slots while upload bandwidth is left
- Advanced > Upload choking algorithm: Fastest upload, so the peers that take
  the most are served first
- Advanced > Outgoing connections per second: `100`, so a fresh torrent reaches
  its leechers within seconds
- Advanced > Send buffer watermark, low watermark, factor: `5120` KiB, `1024`
  KiB, `150` %, so upload stays steady at high speed
- Advanced > Socket backlog size: `100`
- Advanced > Max active checking torrents: `1`, so the disks check one torrent
  at a time
- Speed: every limit at `0`, the alternative limits too, the scheduler off, and
  "Apply rate limit to µTP protocol" and "Apply rate limit to peers on LAN"
  unchecked

qBittorrent then runs with no limit at all. Seeding can take the whole upload of
the internet line, which can slow Jellyfin for the Friends. If it does, set a
global upload limit in Speed, about 60% of the upload speed of the line.

## Prowlarr

Requires [qBittorrent](#qbittorrent).

Prowlarr holds the indexers once and pushes them to Radarr, Sonarr and the
other tools. FlareSolverr opens indexers protected by Cloudflare for it.
Neither sees any media file. Jackett can replace Prowlarr, without the push.

### Login of Prowlarr

1. Open `https://prowlarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on the
   local network.
2. Prowlarr asks for an authentication method at the first visit. Pick "Forms
   (Login Page)", set "Authentication Required" to "Enabled", never "Disabled
   for Local Addresses", and enter a username and a strong password, distinct
   from the other tools, stored in your password manager.

Copy the API key from Settings > General > Security into `PROWLARR_API_KEY` in
`.env`. In Settings > General, untick "Send Anonymous Usage Data", and in
Settings > General > Logging, set the "Log Level" to "Info".

### FlareSolverr

In Settings > Indexers, click "+" and pick FlareSolverr. Enter `flaresolverr` as
the tag and `http://flaresolverr:8191/` as the host, then save. Without the
tag, no indexer uses it. FlareSolverr has no web UI and is reachable by the
other containers only.

Prowlarr starts once FlareSolverr is healthy, and Radarr and Sonarr once
Prowlarr and qBittorrent are, so a deploy that restarts them all does not leave
them a failure they tested too early. A shut down service is not waited for.

### VPN of the indexers

In Settings > Indexers, click "+" and pick Http. Enter `vpn` as the tag,
`gluetun` as the host and `8888` as the port, then save. Gluetun serves that
proxy, and its requests leave through the VPN only.

### Indexers

In Indexers, click "Add Indexer", pick a tracker and fill in what it asks for,
an account for a private one. For an indexer behind Cloudflare, add the
`flaresolverr` tag so its requests go through FlareSolverr. Add the `vpn` tag to
every tracker but Nyaa, so its searches and torrent files go through the VPN.
Click "Test", then "Save".

Nyaa stays without the `vpn` tag. It answers most requests from the VPN servers
with a 504, so Prowlarr counted it as down and paused it for hours. Its searches
leave from the home address, and the torrents still download through the VPN in
qBittorrent.

### Seeding of the indexers

Leave "Seed Ratio" and "Seed Time" empty on every indexer, in Indexers, edit it,
"Show Advanced". With the global seeding limits of qBittorrent off, no torrent
ever stops, so Radarr and Sonarr never remove one: a torrent of a private
tracker seeds forever, and ratio removes a public one after a week, or once it uploaded
its own size.

## Radarr

Requires [Prowlarr](#prowlarr).

Radarr fulfils movie Requests: it searches the indexers, sends the torrent to
qBittorrent, then hardlinks the finished movie into the Library. No other
maintained open source tool covers movies as well. It sees the whole data root
under `/data`, since a hardlink only works within one mount, and files movies
only under `/data/media/movies`.

### Login of Radarr

Open `https://radarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and set the authentication
the same way as Prowlarr, with its own username and password. Copy the API key
from Settings > General > Security into `RADARR_API_KEY` in `.env`, so
[policy](#policy) keeps the settings below.

### Download client

1. In qBittorrent, right-click "Categories" in the left panel, pick "Add
   category", and enter `movies` as the category and `/data/torrents/movies` as
   the save path. ratio creates it by itself once it runs.
2. In Radarr, Settings > Download Clients, click "+" and pick qBittorrent.
3. Enter `gluetun` as the host, since qBittorrent shares its network, `8080` as
   the port, and the qBittorrent login, then click "Test" and "Save". policy
   sets the rest.

### Settings kept by policy

policy keeps these settings of Radarr, and puts back any of them changed by
hand:

- Settings > General: authentication by "Forms", always required, no anonymous
  usage data, log level "Info".
- Root folder `/data/media/movies`, added again if it is missing.
- "Rename Movies" on, with both the movie file and folder named
  `{Movie Title} ({Release Year}) [tmdbid-{TmdbId}]`, so Jellyfin always
  matches the right movie, even a remake with the same title. Each night policy
  also renames any file whose name no longer matches the movie, like after a
  fix of its title on TMDb.
- "Use Hardlinks instead of Copy" on. Each import is a hardlink, so the torrent
  keeps seeding from the torrents tree and the movie takes its space once.
- Recycling bin `/data/media/movies/.recycle`, emptied after 30 days. A deleted
  movie stays there for 30 days and can be moved back. Jellyfin and Radarr skip
  hidden folders, so it never shows up as a movie.
- "Unmonitor Deleted Movies" on, so a movie deleted from the disk is not
  downloaded again.
- Each qBittorrent client on `gluetun` port `8080`, with the category `movies`,
  and "Remove Completed" and "Remove Failed" on. No indexer sets a seeding goal,
  so qBittorrent never stops a torrent and Radarr never removes one: a torrent
  of a private tracker seeds forever, and ratio removes a public one. policy
  leaves "Enable"
  alone, so the downloads can be paused.
- One Discord connection on the alerts channel, see
  [Alerts of Radarr, Sonarr and Prowlarr](#alerts-of-radarr-sonarr-and-prowlarr).

### Indexers from Prowlarr

1. In Prowlarr, not Radarr, open Settings > Apps, click "+" and pick Radarr.
2. Leave "Sync Level" on "Full Sync".
3. Set "Prowlarr Server" to `http://prowlarr:9696` and "Radarr Server" to
   `http://radarr:7878`.
4. Paste the Radarr API key, click "Test", then "Save".

Every indexer then shows up in Radarr, Settings > Indexers, and follows any
change made in Prowlarr.

### Pause the downloads

Turn the downloads off before any large change, such as importing a library, so
Radarr sends nothing to qBittorrent meanwhile: in Settings > Download Clients,
edit qBittorrent, untick "Enable", then "Save". Radarr still searches and keeps
the Requests of Seerr, but grabs nothing, and shows a health warning until the
client is back. Tick "Enable" again to resume. What was missed in between does
not start on its own: Wanted > Missing > "Search All" fetches it.

### Import an existing library

1. Pause the downloads, as above.
2. Copy the movies under `$DATA_ROOT/media/movies`, one folder per movie, such
   as `Fight Club (1999)/Fight Club.mkv`. Radarr skips a file left loose at the
   root of the folder. Give them to the Apps user:

   ```sh
   sudo chown -R 568:568 "$DATA_ROOT/media/movies"
   ```

3. In Movies > Library Import, pick `/data/media/movies`. Radarr lists every
   folder it does not manage yet, each with the movie it guessed.
4. Check each guess. For a wrong one, click it and search by title and year, or
   by `tmdb:550` with the id of the movie on TMDB.
5. Pick the quality profile, leave "Start search for missing movie" unticked,
   then click "Import". With the downloads paused, that search would find
   releases but grab none of them, and would not run again on its own.
6. Rename what was imported: Radarr names only its own downloads by itself. In
   Movies, click "Select Movies", "Select All", then "Organize": a preview lists
   every file before and after, click "Organize" to apply. For the folders, in
   the same selection click "Edit", pick the same root folder, and answer "Yes"
   to move the files: each folder takes the "Movie Folder Format".
7. Resume the downloads.
8. Pick what to fetch. Radarr only searches a movie that is monitored: in
   Movies, click the bookmark of a movie to unmonitor it, and Radarr ignores it
   for good, even when a better release shows up. Then Wanted > Missing >
   "Search All" fetches the movies without a file. `MULTi 1080p` allows no
   upgrade, so a movie that has a file stays as it is.

Jellyfin sees the renamed files as new items: a movie already watched loses its
watched state. Seerr shows each movie as available after its next scan of
Jellyfin.

If an import goes wrong:

- A folder is missing from the list: it is not under `/data/media/movies`, is
  already managed by Radarr, or belongs to another user. Fix the owner with the
  `chown` above.
- A movie was matched to the wrong title: delete it from Radarr with "Delete
  Movie Folder" unticked, then import its folder again with the right match.
- A file shows as missing after the import: open the movie, then "Manage
  Files", and check its quality and language. A sample or a bonus is never
  imported as the movie.
- "Organize" changes nothing: "Rename Movies" is unticked in Settings > Media
  Management.

## Sonarr

Requires [Prowlarr](#prowlarr).

Sonarr fulfils show Requests and fetches new episodes on its own: it searches
the indexers, sends the torrent to qBittorrent, then hardlinks each finished
episode into the Library. It sees the whole data root under `/data`, like
Radarr, and files episodes only under `/data/media/shows` and
`/data/media/anime`. Medusa or SickChill can replace it.

### Login of Sonarr

Open `https://sonarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and set the authentication
the same way as Prowlarr, with its own username and password. Copy the API key
from Settings > General > Security into `SONARR_API_KEY` in `.env`, so
[policy](#policy) keeps the settings below.

### Download client of Sonarr

1. In qBittorrent, add a category `shows` with `/data/torrents/shows` as the
   save path.
2. In Sonarr, Settings > Download Clients, click "+" and pick qBittorrent.
3. Enter `gluetun` as the host, `8080` as the port, and the qBittorrent login,
   then click "Test" and "Save". policy sets the rest.

### Settings of Sonarr kept by policy

policy keeps the same settings as in Radarr, with these values:

- Root folders `/data/media/shows` and `/data/media/anime`.
- "Rename Episodes" on, with the folder of a show named
  `{Series TitleYear} [tvdbid-{TvdbId}]`. Each night policy also renames any
  episode whose name no longer matches TheTVDB, so an episode imported before
  its title was known loses its `TBA`.
- "Episode Title Required" set to "Never", so an episode that aired before
  TheTVDB has its title is imported at once instead of waiting.
- Recycling bin `/data/media/shows/.recycle`, for both shows and anime.
- "Unmonitor Deleted Episodes" on, so an episode deleted from the disk is not
  downloaded again.
- The category `shows` for each qBittorrent client.

### Indexers of Sonarr from Prowlarr

In Prowlarr, Settings > Apps, click "+" and pick Sonarr. Set "Prowlarr Server"
to `http://prowlarr:9696` and "Sonarr Server" to `http://sonarr:8989`, paste the
Sonarr API key, click "Test", then "Save". Every indexer with TV categories then
shows up in Sonarr, Settings > Indexers. An indexer without TV categories, such
as Internet Archive, is never synced to Sonarr.

### Import an existing library into Sonarr

The steps are the same as in Radarr, with these differences:

- Pause the downloads of Sonarr the same way, in its Settings > Download
  Clients.
- Copy one folder per show under `$DATA_ROOT/media/shows`, or
  `$DATA_ROOT/media/anime` for an anime, with the episodes in it or in one
  folder per season. Sonarr reads the season and the episode from names such as
  `S01E02`.
- Use Series > Library Import, pick the root folder, search a wrong guess by
  `tvdb:` and the id of the show on TheTVDB, set "Series Type" to "Anime" for an
  anime, choose what to monitor, and leave "Start search for missing episodes"
  unticked.
- Once the downloads resume, ignore what you do not want before searching: in a
  show, click the bookmark of a season or of an episode to unmonitor it. Then
  Wanted > Missing > "Search All" fetches every monitored episode without a
  file.
- Rename with "Select Series", "Select All", then "Organize", and the folders
  with "Edit" and the same root folder.
- An episode that stays unmatched is often an anime in absolute numbering with
  the type "Standard": switch its "Series Type" to "Anime" in "Edit", then
  "Refresh & Scan".

## Recyclarr

Requires [Radarr](#radarr) and [Sonarr](#sonarr).

Recyclarr creates the quality profiles of Radarr and Sonarr, so that most
downloads already come in a compact format that most devices play directly. It
sees no media file and only talks to the Radarr and Sonarr APIs, with the
`RADARR_API_KEY` and `SONARR_API_KEY` already in `.env`. Profilarr can replace
it, or the profiles of the [TRaSH Guides](https://trash-guides.info/) copied by
hand. Its config is `services/recyclarr/recyclarr.yml`, with a few custom
formats of our own in `services/recyclarr/custom-formats`.

Recyclarr runs as a small server that syncs on its own schedule and does not
start without `RECYCLARR_API_KEY` in `.env`. Generate it once:

```sh
openssl rand -hex 32
```

Its own CLI, run with `docker exec`, sends that key to the server.

Each tool gets two profiles, built from the French profiles of the [TRaSH
Guides](https://trash-guides.info/Radarr/radarr-setup-quality-profiles-french-en/).
Recyclarr alone writes them, and each nightly sync brings the fixes of the
TRaSH Guides to their custom formats. Change a rule in the config, never in
Radarr or Sonarr, since each sync overwrites the profiles.

The profiles favour small files first. Both refuse 2160p, AV1 and the remuxes,
and the quality definitions cap every quality at 60 MB a minute, about 7 GB for
a two-hour movie, with no minimum. H265 comes first, and H264 only when no H265
release fits. Quality always ranks before score: 1080p, then 720p.

- **MULTi 1080p**, for movies and shows: French and original audio both
  required, VFF or VFI preferred, a release whose only French is VFQ or VQ
  refused. It allows no upgrade: Radarr and Sonarr only fetch what has no file,
  and never replace a movie or show they already have with a better release.
- **Anime 1080p**, for anime: the original audio with French subtitles
  required, as a VOSTFR or as a `MULTi` that names its French subtitles. A
  `MULTi` with French subtitles wins over a VOSTFR at grab time, and a
  `MULTi` without French subtitles in its name is refused.

The scores of `Anime 1080p` keep those rules apart:

| Custom format                     | Score  |
| --------------------------------- | ------ |
| VOSTFR, French subtitles          | 10000  |
| `MULTi + VOSTFR`                  | +1000  |
| x265                              | 5000   |
| FR Anime Tier 01 to 03            | ~1600  |
| FreeLeech                         | 500    |
| AV1, no French audio or subtitles | -10000 |
| No original audio                 | -10000 |

A release needs 10000, so without French subtitles it is refused, whatever its
group or codec. The original audio rests on the score alone: in Radarr,
[policy](#policy) keeps the language of `Anime 1080p` on Any, since Radarr reads
a `MULTi-FRENCH` release as French only and the Original language would refuse
it. The upgrade cutoff is 1080p at 10000, the minimum: any 1080p release with
French subtitles reaches it, in H264 or H265. Below that cutoff, Radarr and
Sonarr replace the file when a better release turns up by RSS, so an anime
taken in 720p or without French subtitles moves to 1080p VOSTFR once one
exists. x265 only ranks the releases at grab time. Every 5 minutes,
[policy](#policy) also searches one anime episode below that cutoff in Sonarr,
drawn at random among the files not searched yet, so the old anime get better
one file at a time rather than in a burst the trackers refuse. It skips a series
tagged `private`, whose search would reach the private trackers, and keeps its
files in `todo` without counting them as upgraded. An anime movie is
only upgraded by RSS. Once every file was searched, it draws again among the files
searched the fewest times. It keeps the round in
`${APPDATA_ROOT}/policy/upgrades.json`, under `Sonarr`: `todo` for the files
left to search, `failed` for the files searched that stay below the cutoff, with
the time and the number of searches, and `upgraded` for the files that reached
it since:

```sh
jq '.Sonarr.todo | length' "$APPDATA_ROOT/policy/upgrades.json"
jq '.Sonarr.upgraded' "$APPDATA_ROOT/policy/upgrades.json"
```

Both profiles also give small bonuses that only rank releases that already
pass: 500 for FreeLeech, 40 for VFF and VFI, 20 for a Bluray source and 5 for
the main streaming services.

`MULTi 1080p` needs a score of 0, the floor of the TRaSH Guides. Every release
the guides score as unwanted gets -10000: among them the LQ and FR LQ groups,
the LQ release titles, the upscales, BR-DISK, 3D, the extras, the line or mic
dubs, the FastSUB of Sonarr, AV1, a French audio that is only VFQ or VQ, or no
French audio at all. A single one of them refuses the release, whatever bonus
it also has. x265, two tiers, FreeLeech and `Language: Original + French`
together add more than 6000, so a floor of -5000 would let such a release
through. Since `MULTi 1080p` never upgrades, a bad release it took would stay for
good, so it refuses them up front. In Radarr, CAM, telesync, telecine and
workprint are qualities, not custom formats, and no profile allows them, so they
are refused before any score. Sonarr has no such quality and reads a CAM or a
TS episode as HDTV, which `MULTi 1080p` does not allow either.

### Sync

Recyclarr syncs every day at midnight in the time zone of `TZ`, not at its
start. Sync right away after the first start, or after changing anything under
`services/recyclarr/`:

```sh
docker exec recyclarr recyclarr sync
```

Each tool ends with `finished with status Succeeded`. Add `--preview` to see
what a sync would change without changing it. The server logs each sync in the
logs of the container, as JSON, and keeps every sync with its results in its
API under `/api/v1/sync/jobs`.

### Watch the sync

Each nightly sync shows up in three places:

- **Last night** on the [Dashboard](#dashboard) has a line "Sync of Recyclarr"
  at 0:00, failed when the sync did not succeed.
- **Uptime Kuma** has a monitor "Recyclarr sync" on `/recyclarr` of the
  Dashboard, which answers 503 when the last nightly sync failed or Recyclarr
  does not answer, so the alert reaches the Discord of the Admin.
- The **Discord of the alerts** gets a message from the Dashboard each time a
  nightly sync changes something in Radarr or Sonarr, one line per custom
  format, profile or size changed. A sync that changes nothing posts nothing.
  The Dashboard reads Recyclarr every 15 minutes, with `RECYCLARR_API_KEY`
  and the `DISCORD_ALERTS_WEBHOOK_ID` and `DISCORD_ALERTS_WEBHOOK_TOKEN`
  of `.env`.

`check.sh nas` also has a row "recyclarr sync", a problem when the last
nightly sync failed or none succeeded for 26 hours.

### Assign the profiles

Recyclarr creates the profiles but never assigns them.

1. In Settings > Profiles of Radarr and of Sonarr, delete the profiles that came
   with the tool, so a new movie or show can only get a Recyclarr one.
2. If a library was imported before, in Sonarr, Series, click "Select Series",
   select every show, pick `MULTi 1080p` under "Quality Profile" at the bottom,
   and save. Then select every anime, those with the "Anime" series type, and
   pick `Anime 1080p`. In Radarr, Movies, do the same with `MULTi 1080p` for
   every movie.

Radarr cannot tell an anime movie apart, so at each pass [policy](#policy)
gives `Anime 1080p` to every movie whose original language is Japanese and
whose genres hold Animation. A Request for such a movie gets it by the next
pass, at 4:45.

### Check a release

Interactive Search, in a movie or an episode, shows the score of each release
and why any is refused. To score a release name without searching, use the parse
endpoint of Radarr. The name must match a movie already in Radarr, here Your
Name, otherwise no profile applies and the score stays at 0:

```bash
. <(grep -E '^(RADARR_API_KEY|DOMAIN|CADDY_HTTPS_PORT)=' .env)
curl -s -G -H "X-Api-Key: $RADARR_API_KEY" \
  --data-urlencode "title=Your.Name.2016.MULTi.VOSTFR.1080p.WEB.x265-GROUP" \
  "https://radarr.lan.${DOMAIN}:${CADDY_HTTPS_PORT:-443}/api/v3/parse"
```

The answer holds `customFormats` and `customFormatScore`. A score below 0
means refused for `MULTi 1080p`, below 10000 for `Anime 1080p`. The quality
under `parsedMovieInfo` must also be one the profile allows: a CAM answers
`"name": "CAM"` with a score of 0, and is refused for that quality alone. A
`-YIFY` release answers `LQ` and `FR LQ`, with a score far below 0. Sonarr
answers the same on its own name with the name of an episode of a show it has,
under `parsedEpisodeInfo`, where a CAM reads as HDTV.

## slskd

Requires [qBittorrent](#qbittorrent).

slskd is a Soulseek client. Soulseek is a network of music lovers who share
their own folders, where rare albums missing from every tracker often turn up.
slskd shares the network of Gluetun, like qBittorrent: when the VPN is down, it
has no connectivity at all. It downloads into the `soulseek` folder of the
torrents tree, under `/data/torrents/soulseek`, where [Aurral](#aurral) picks
up each album, and shares the Library of Aurral, mounted read-only under
`/data/media/aurral`, so nobody can change it through slskd. Nicotine+ can
replace it, without the API that Aurral needs.

When Gluetun restarts, slskd keeps the network of the old Gluetun and can no
longer reach Soulseek. Its healthcheck resolves the Soulseek server through the
DNS of Gluetun, so it fails then, and doco-cd restarts slskd onto the new
network.

### Soulseek account

Soulseek has no sign-up page: slskd creates the account at its first connection,
if the username is free. In `.env`, set `SOULSEEK_USERNAME` to a username that
does not identify you and `SOULSEEK_PASSWORD` to a strong password stored in
your password manager. Other Soulseek users see the username and the IP of the
VPN, never the home IP.

### Login of slskd

In `.env`, set `SLSKD_USERNAME` and `SLSKD_PASSWORD` to the login of its web UI,
distinct from the other tools, and `SLSKD_API_KEY` to a new key, which Aurral
and the Dashboard use:

```bash
openssl rand -hex 24
```

Restart doco-cd to apply `.env`:

```sh
docker restart doco-cd
```

Open `https://slskd.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and sign in. The status at
the top turns to connected once slskd reaches Soulseek.

### Forwarded port

Other Soulseek users connect to slskd on its listening port. Without a forwarded
port, slskd still downloads, but fewer users can reach it and some transfers
fail.

1. Reserve a second port at the VPN provider, on the [ports
   page](https://airvpn.org/ports/) with AirVPN, and leave its local port empty.
2. In `.env`, add it to `VPN_FORWARDED_PORT` after the qBittorrent one, for
   example `VPN_FORWARDED_PORT=41234,52345`, and set `SLSKD_LISTEN_PORT` to it,
   here `52345`. Gluetun opens every port of `VPN_FORWARDED_PORT` in its
   firewall.
3. Restart doco-cd to apply `.env`.

`scripts/check.sh verify` checks that `SLSKD_LISTEN_PORT` is one of the ports of
`VPN_FORWARDED_PORT` after the qBittorrent one, and fails slskd until it is.

### Sharing

Many Soulseek users refuse to send files to a user who shares nothing. slskd
shares the whole Library of Aurral, which it scans at each start. Once Aurral
added new albums, open Shares in slskd and click "Rescan" so that other users
see them.

## Aurral

Requires [slskd](#slskd) and [Accounts](#accounts).

[Aurral](https://github.com/lklynet/aurral) is the music of the NAS. Each Friend
signs in with their Account, discovers artists from what they listen to,
follows an artist or adds an album, gets playlists of their own, and listens in
the browser or in a Subsonic app. Aurral downloads every album from Soulseek
through slskd, FLAC first, into its Library, under `/data/media/aurral`, which
it alone manages, and checks each file before it keeps it. Jellyfin holds no
music. Aurral sits in a zone of its own with Caddy and Gluetun, which carries
slskd, and reaches Authelia through Caddy. Lidarr follows artists too, without
the discovery and the playlists, and Navidrome plays music without downloading
any.

### First start

1. Open `https://aurral.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from the local network
   and create the local admin account, a recovery login stored in your password
   manager.
2. Friends sign in with Authelia, through OpenID Connect. Aurral creates their
   user at the first sign-in, and gives the admin role to the members of
   `jellynas_admins`. Aurral has no switch to turn off its own passwords: its
   sign-in page leads with Authelia and hides the password form behind "Sign in
   with a local account instead".
3. In Settings > Users, keep "Add artist", "Add album" and "Playlists" on and
   every delete off in the default permissions, so a Friend adds what they
   want without waiting for the Admin, makes playlists, and removes nothing.

### Soulseek

1. In Settings > Downloads > slskd, turn on "Enable slskd", enter
   `http://gluetun:5030` as the server URL, since slskd shares the network of
   Gluetun, paste `SLSKD_API_KEY`, then click "Test connection". slskd
   downloads into `/data/torrents/soulseek/downloads`, which Aurral sees at the
   same path.
2. In Settings > Downloads > Download clients, keep yt-dlp on with the
   priority 1000 under Advanced, so Aurral tries it last, for a track Soulseek
   does not have. Leave Prowlarr and qBittorrent off, so Aurral never downloads
   from a private tracker, where ratio could not hold it.
3. In Settings > Downloads > Quality, pick "Lossless": FLAC first, MP3 or AAC
   only when no FLAC turns up. Under Advanced, turn on "Automatic upgrades", so
   Aurral replaces a lossy album, or a track from YouTube, with FLAC once
   Soulseek has it.

### Settings of Aurral kept by policy

[policy](#policy) puts these back every night:

| Setting                | Value                                  |
| ---------------------- | -------------------------------------- |
| slskd                  | on, `http://gluetun:5030`, priority 10 |
| yt-dlp                 | on, priority 1000                      |
| Quality                | cutoff FLAC, automatic upgrades on     |
| Permissions of Friends | add artist, add album, playlists       |
| Following an artist    | new releases only                      |
| Every playlist         | scrobble tracks, show availability     |
| Name of a playlist     | `<Username> - <name>`, from its owner  |
| Imported playlist      | no auto-sync, keep removed tracks      |
| Members of a playlist  | every Friend                           |

The permissions of Friends are also the default ones, every delete stays off,
and an admin keeps every right.

### Shared playlists

Every Friend sees and plays the playlists of the others, and edits only their
own. Aurral shows a playlist to its owner, to the admins and to its
collaborators only, so policy makes every Friend a collaborator of every
playlist. A new playlist reaches the others at the next pass of policy, and an
imported one that syncs at the pass after, since Aurral takes no collaborator on
a playlist that syncs. The flows stay private.

A collaborator of Aurral can also change the tracks, and Aurral has no read-only
sharing. So Caddy sends every request that changes the tracks of a playlist to
`aurral-guard`, a small Rust service in `services/aurral-guard`, which lets it
through only for the owner. It asks Aurral itself who owns the playlist, with
the session of the Friend, and keeps no key. An admin can change the playlists
of the others in the browser, not in an app. While `aurral-guard` is down, the
music plays but nobody changes the tracks of a playlist.

Sharing costs the owner three things in Aurral:

- An imported playlist no longer syncs, even by hand.
- A Subsonic app that saves a playlist by replacing it, to reorder it for
  example, is refused. The browser still does it.
- When a user is deleted from Aurral, their playlists pass to another Friend.
  Delete them first to keep that from happening.

### Follow an artist

On the page of an artist, select "Monitor". Aurral checks the artists it
follows once a day and downloads their new releases. In Settings > Monitoring >
Default rules, keep the back catalogue on "None" and only "New releases" on, so
following an artist never downloads a whole discography: a Friend adds the
albums they want one by one.

### Apps

Aurral serves the Subsonic API at `https://aurral.<DOMAIN>:<CADDY_HTTPS_PORT>`,
so any Subsonic app plays the Library, the playlists and the flows of each
Friend:

| Platform | App                                           |
| -------- | --------------------------------------------- |
| Android  | [Tempus](https://github.com/eddyizm/tempus)   |
| iPhone   | [Amperfy](https://github.com/BLeeEZ/amperfy)  |
| Computer | [Feishin](https://github.com/jeffvli/feishin) |

All three are free and open source.

A Subsonic app cannot go through Authelia, so it signs in with a password of
Aurral, which a user created by Authelia does not have. Each Friend sets their
own in Settings > Profile > "Set password", distinct from their Account, then
signs in the app with the address and their username. In the browser, a
Friend signs in with Authelia, and can sign in another browser with a code from
Settings > Profile > "Pair a device".

### Listening history

Each Friend connects ListenBrainz in Settings > Listening > ListenBrainz, with
the user token of their ListenBrainz settings. Aurral then sends what they play
in the browser and in the apps, and recommends from it. ListenBrainz can carry
it on to Last.fm, which Aurral no longer reaches itself.

## Kavita

Requires [Accounts](#accounts).

[Kavita](https://www.kavitareader.com) reads the books and the manga of the
Library, in the browser and in reading apps. Each Friend signs in with their
Account through Authelia, keeps their own progress, and sees the public
libraries. The Admin also sees their own Private library. Kavita mounts the books, the manga and
the private folders read only, so it never changes a file, and sits in a zone of
its own with Caddy. Komga reads the same files with fewer reading apps, and
Jellyfin reads books poorly.

### First start of Kavita

1. Open `https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from the local network
   and create the local account `admin`, a recovery login stored in your
   password manager. It is no lldap Account, so policy never takes a library
   from it, and policy reads Kavita with it.
2. Signed in as `admin`, open Settings > Account > Auth Keys, create a key
   named `policy` without an expiry date, and copy it into `KAVITA_API_KEY` in
   `.env`.
3. In Settings > OpenID Connect, paste `KAVITA_OIDC_CLIENT_SECRET` as the
   secret and save. policy fills every other field at its next pass. Kavita
   reads its sign-in at start only, so restart it once both are set:

   ```sh
   docker restart policy
   docker restart kavita
   ```

Authelia gives the `kavita` client a refresh token of 8 days, against 90
minutes for the other clients. Kavita keeps a Friend signed in for 7 days and
retries a dead refresh token on every request without ever giving up, which
trips the rate limiter of Authelia. A refresh token that outlives the cookie of
Kavita never dies while Kavita still holds it.

### Settings of Kavita kept by policy

| Setting                  | Value                                         |
| ------------------------ | --------------------------------------------- |
| OpenID Connect authority | `https://auth.<DOMAIN>:<port>`                |
| Client ID                | `kavita`                                      |
| Provision Accounts       | On                                            |
| Require verified email   | Off, the Accounts have no real email          |
| Sync user settings       | Off                                           |
| Auto login               | On                                            |
| Disable password login   | On, except for the admins                     |
| Provider name            | Authelia                                      |
| Default roles            | Login, Download, Bookmark                     |
| Default libraries        | The public libraries                          |
| Default age rating       | None, unknown ratings included                |
| OPDS                     | On                                            |
| Cover image size         | Extra large                                   |
| Backups of itself kept   | 3                                             |
| Times of its tasks       | Listed in [Scheduled tasks](#scheduled-tasks) |

Kavita sends every visitor straight to Authelia, and refuses a password from
anyone but an admin. To sign in as `admin`, open
`https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/login?skipAutoLogin=true`.

Kavita creates the user of a Friend at their first sign-in, named after their
Account. policy keeps these libraries, and adds the missing ones at each pass:

| Library       | Type  | Folder                     | Files              |
| ------------- | ----- | -------------------------- | ------------------ |
| Livres        | Book  | `/data/media/books`        | EPUB, PDF          |
| Mangas        | Manga | `/data/media/manga`        | Archive            |
| Name of Admin | Book  | `private/<username>/books` | Archive, EPUB, PDF |

The last one exists for the Admin only. policy grants every Account the public
libraries and its own Private library, and takes away any other, like in
Jellyfin. It also lifts any age rating on an
Account, since most books carry no rating and Kavita would hide them. A library
added by hand on a private folder belongs to the Account of that folder. A user
that is no lldap Account, such as `admin`, keeps its libraries.

Kavita groups a series by folder, one folder per series, and never a file at the
root of a library. It reads the series and the volume of an EPUB from
`calibre:series` and `calibre:series_index` in its OPF, and those of an archive
from its `ComicInfo.xml`.

### Reading apps

A Friend finds their OPDS address in Settings > Account > OPDS in Kavita, and
adds it to an OPDS app such as KOReader, Panels or Moon+ Reader. KOReader also
syncs its progress with Kavita, at the address Kavita shows in the same page.
Mihon reads Kavita through the
[Kavita extension](https://github.com/Kareadita/tach-extension).

## LazyLibrarian

Requires [Prowlarr](#prowlarr) and [Kavita](#kavita).

LazyLibrarian follows authors, books and manga: a wanted book or volume arrives
in the Library on its own, from the indexers through qBittorrent, and Kavita
reads it. It sees the books and manga folders, under `/data/media/books`
and `/data/media/manga`, and the torrents tree, under `/data/torrents`. Readarr
is retired, and no other maintained open source tool finds and files books this
way. The Private library is mounted read-only under `/data/media/private`,
so a private book can be linked to its file without moving it. A wanted book
still lands in the public folders, and a private one is filed by hand.

A library scan only lists a book that the book source of LazyLibrarian,
Hardcover, also knows. A found author brings all their books, so the books of
that author can match. Nothing scans the Private library: its folders are
named after series, so a scan of them adds one author per series folder. The
manga scan covers `/data/media/manga` only, and matches a volume through the
ComicVine website as long as no ComicVine key is set.

### Login of LazyLibrarian

Open `https://lazylibrarian.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. In Config >
Interface:

1. Under WebServer Options, set "User" and "Pass" to a username and a strong
   password, distinct from the other tools.
2. Under API, check "Enable API" and generate the "API Full Access key", which
   Prowlarr and policy use.
3. Click "Save changes" and restart LazyLibrarian from its menu.

In `.env`, set `LAZYLIBRARIAN_API_KEY` to the API Full Access key, then restart
doco-cd to apply `.env`:

```sh
docker restart doco-cd
```

`scripts/check.sh verify` checks that the web UI then asks for the login.

### Download client of LazyLibrarian

1. In qBittorrent, add a category `books` with `/data/torrents/books` as the
   save path.
2. In LazyLibrarian, Config > Downloaders, under Torrents, enter the qBittorrent
   login, click "Test qBitTorrent", then "Save changes". policy sets the rest.

### Settings of LazyLibrarian kept by policy

[policy](#policy) puts these back every night:

| Setting                        | Value                           |
| ------------------------------ | ------------------------------- |
| Authentication type            | Basic (Browser Popup)           |
| Enable user accounts           | off                             |
| Telemetry                      | off                             |
| eBook Library Folder           | `/data/media/books`             |
| Processing directory           | `/data/torrents/books`          |
| Keep original files            | on                              |
| eBook folder                   | `{$SerName\|$Title}`            |
| eBook filename                 | `$Title{ ($SerName, #$PadNum)}` |
| Comics tab                     | on                              |
| Comic folder relative          | off                             |
| Comic folder                   | `/data/media/manga/$Title`      |
| qBitTorrent                    | on, host `gluetun`, port `8080` |
| qBitTorrent Label/Category     | `books`                         |
| Download directory             | `/data/torrents/books`          |
| Keep seeding after processing  | on                              |
| Do not delete if still seeding | on                              |
| Add books of new authors       | on                              |
| Hardcover                      | on                              |
| Book source                    | HardCover                       |
| ComicVine web search           | on                              |

Each import is a copy, so the torrent keeps seeding from the torrents tree.
ratio turns the share limits of qBittorrent off, so qBittorrent never stops a
torrent and LazyLibrarian, which waits for a torrent to stop, never removes one:
a book of a private tracker seeds forever, and ratio removes a public one. LazyLibrarian sees the download directory at the same path as
qBittorrent. A change of the authentication type applies once LazyLibrarian
restarts.

A book of a series lands as `<Series>/<Title> (<Series>, #NN).epub`, the layout
of the Library. A book without a series lands as `<Title>/<Title>.epub`: the
braces drop the series part when it is empty, and the folder falls back to the
title, so each book still has a folder of its own. Next to the book,
LazyLibrarian writes `<name>.opf` and its cover as `<name>.jpg`, which it has no
setting to turn off. Kavita reads neither, it only opens the file types of each
library.

A manga volume lands as `/data/media/manga/<Title>/<Title> <Issue>.cbz`, and
[Shelver](#shelver) then files it.

### Hardcover

LazyLibrarian finds books and series on [Hardcover](https://hardcover.app),
which knows far more light novels and manga than OpenLibrary. Create a free
account there and copy the token from Settings > API. LazyLibrarian keeps it
in the admin user of its database, which has no setting in the API, so set it
once with LazyLibrarian stopped:

```sh
docker stop lazylibrarian
sudo sqlite3 /mnt/tank/appdata/lazylibrarian/lazylibrarian.db \
  "UPDATE users SET hc_token='<token>' WHERE perms=65535"
docker start lazylibrarian
```

### Indexers of LazyLibrarian

In Prowlarr, Settings > Apps, click "+" and pick LazyLibrarian. Set "Prowlarr
Server" to `http://prowlarr:9696` and "LazyLibrarian Server" to
`http://lazylibrarian:5299`, paste the API Full Access key, set "Sync Level" to
"Full Sync", click "Test", then "Save". Every indexer with book or comic
categories then shows up in LazyLibrarian, Config > Providers.

### ComicVine

LazyLibrarian identifies manga on [ComicVine](https://comicvine.gamespot.com).
Create a free account there, copy the API key from
[comicvine.gamespot.com/api](https://comicvine.gamespot.com/api/), and paste it
in LazyLibrarian, Config > Processing > Comics, "ComicVine API key".

### Want a book

In Authors, search a book or an author, add it and mark the book as Wanted.
LazyLibrarian searches the indexers, sends the book to qBittorrent, then copies
it into the books folder, where the Livres library of Kavita picks it up.

### Want a manga

In Comics, search a manga, add it and mark the volumes to get as Wanted.
LazyLibrarian searches the comic categories of the indexers and files each
volume into the manga folder, where the Mangas library of Kavita picks it up.

### Shelver

[policy](#policy) files the new books and manga at its start, then every 15
minutes, after each import of LazyLibrarian. It skips the `.recycle` folders.

- In an epub without a series of its own, it writes the series, the index and
  a sort title like `Dune 01`, read from the `.opf` beside it, so Kavita groups
  and orders the books. The `.opf` stays where it is.
- A volume without `ComicInfo.xml`, named `<Title> <Issue>.cbz`, becomes
  `Tome <Issue> (<Title>, #NN).cbz` with a `ComicInfo.xml` holding its series,
  number, French language and manga flag, the layout of the Library.

A file already done, a name without a number, or a volume that would land on
another one is left alone, so a run changes nothing twice. The logs of policy
list each file it changed.

## Policy

Requires [Jellyfin](#jellyfin), [Radarr](#radarr), [Sonarr](#sonarr) and
[Aurral](#aurral).

policy keeps the settings of the apps the way this README sets them. At its
start, then every night at the time listed in
[Scheduled tasks](#scheduled-tasks), it reads them through
the API of each app, and puts back only what differs, so a setting changed by
hand in a Dashboard comes back the next night. A pass that cannot reach an
app, as when the whole stack starts at once, tries again 30 seconds later
until it goes through. Restart it to apply a rule at once:

```sh
docker restart policy
```

It keeps the settings listed in
[Rules of the server and the Accounts](#rules-of-the-server-and-the-accounts),
[Settings kept by policy](#settings-kept-by-policy),
[Settings of Sonarr kept by policy](#settings-of-sonarr-kept-by-policy),
[Alerts of Radarr, Sonarr and Prowlarr](#alerts-of-radarr-sonarr-and-prowlarr),
[Settings of Aurral kept by policy](#settings-of-aurral-kept-by-policy),
[Settings of Kavita kept by policy](#settings-of-kavita-kept-by-policy),
[Settings of LazyLibrarian kept by policy](#settings-of-lazylibrarian-kept-by-policy),
the network settings of [Seerr](#settings-of-seerr), the [Alerts](#alerts)
of Beszel, and the times of the nightly tasks of Jellyfin, Seerr and Kavita
listed in [Scheduled tasks](#scheduled-tasks). It starts the daily tasks of
Radarr, Sonarr and Prowlarr itself, at the time listed there. It also disables the [Idle Accounts](#idle-accounts). For that it
reads the databases of Aurral and Authelia read-only, and keeps its own state in
`${APPDATA_ROOT}/policy`, which needs to exist before its first start:

```sh
install -d -o "$PUID" -g "$PGID" "$APPDATA_ROOT/policy"
```

Radarr and Sonarr only search an item when it is added or shows up in the RSS.
So after its nightly pass, once a day, policy starts "Search All" of Wanted >
Missing in both, for the monitored items only. The pass at its start and a
pass that tries again the same day search nothing. Every 5 minutes, from its
start, it also searches one anime episode below the upgrade cutoff in Sonarr. A
release of a private tracker still lands stopped in qBittorrent, see
[Approve the private grabs](#approve-the-private-grabs).

It keeps an app once its API key is in `.env`: `JELLYFIN_API_KEY`,
`KAVITA_API_KEY`, `RADARR_API_KEY`, `SONARR_API_KEY`, `AURRAL_API_KEY`,
`SEERR_API_KEY` or `LAZYLIBRARIAN_API_KEY`. It keeps Prowlarr, with `PROWLARR_API_KEY`, only for
its [Alerts of Radarr, Sonarr and Prowlarr](#alerts-of-radarr-sonarr-and-prowlarr).
It keeps the alerts of Beszel with `BESZEL_EMAIL` and `BESZEL_PASSWORD`.
It reaches Radarr, Sonarr, Prowlarr, LazyLibrarian and Beszel in the internal zone, and
Jellyfin, Kavita, Aurral and Seerr through Caddy. Aurral takes
`AURRAL_API_KEY` as its own API key in place of the one it generates. Its logs
name each setting it puts back:

```sh
docker logs policy
```

It is a small Rust program in `services/policy`, one module per app, which
the CI builds into a small image that runs in a few MB of memory. To change a
rule, edit the module of the app and open a pull request: the CI checks its
format, its lints and its tests.

## Requests

Requires [Seerr](#seerr).

In Seerr, Settings > Services, click "Add Radarr Server":

1. Check "Default Server" and enter `Radarr` as the name.
2. Enter `radarr` as the hostname, `7878` as the port, leave SSL off, and paste
   the Radarr API key.
3. Click "Test", then pick `MULTi 1080p` as the quality profile,
   `/data/media/movies` as the root folder, and "Released" as the minimum
   availability.
4. Leave "Enable Automatic Search" checked and save.

Then click "Add Sonarr Server":

1. Check "Default Server" and enter `Sonarr` as the name.
2. Enter `sonarr` as the hostname, `8989` as the port, leave SSL off, and paste
   the Sonarr API key.
3. Click "Test". The quality profiles only load once the test succeeds. Pick
   `MULTi 1080p` and `/data/media/shows` as the root folder.
4. Set "Anime Series Type" to "Anime", pick `Anime 1080p` as the anime quality
   profile and `/data/media/anime` as the anime root folder.
5. Check "Season Folders" to match Sonarr, leave "Enable Automatic Search"
   checked, and save.

An approved Request is then searched by Radarr or Sonarr, downloaded by
qBittorrent into the torrents tree, and copied into the movies, shows or anime
folder, where Jellyfin picks it up. New episodes of a monitored show follow on
their own.

A Request goes to the movies, shows or anime folder by default. To send it to
the [Private library](#private-libraries) of the Admin instead, open it in
Seerr, click "Edit Request", pick `/data/media/private/<username>/videos` as the
root folder, and approve it. Radarr and Sonarr then file it there, and only the
Admin sees it in Jellyfin. Seerr still shows it "Available" to every Friend,
who can neither request it again nor watch it. Keep every "Auto-Approve"
permission off in Seerr, or a Request skips this choice and lands in the public
library.

=== TO BE REWORKED: everything below ===

## Architecture

Five views show every service and every link between them. Click the picture
to open it full size.

`tools/architecture/draw.js` draws the picture. After a change to the
services, edit its nodes, zones and links, then draw it again:

```sh
npm ci
npm run architecture
```

It lays the views out with ELK and takes the screenshot with a Chromium browser,
Edge or Chrome. Set `BROWSER` to its path if the script does not find it.

[![Architecture of the NAS in five views: reaching the apps and signing in, from a Request to the Library, watching over the NAS, the Farm, and deploying, backing up and posting](docs/architecture.png)](docs/architecture.png)

## Root files

- `README.md` is this guide, from the first install to the daily care of the
  NAS.
- `compose.yaml` is the stack of the NAS. It names the project, includes the
  `compose.yaml` of each service and declares the networks.
- `.doco-cd.yml` tells doco-cd what to deploy: `compose.yaml` with the `.env` of
  the NAS, removing the containers of a service that left the stack.
- `.env.example` lists and explains every setting. Copy it to `.env` to fill it.
- `.env` holds the settings and the secrets of the NAS. It lives only in the
  Clone and never in git.
- `renovate.json` is the config of Renovate, as [Renovate](#renovate) sets out.
- `.pre-commit-config.yaml` lists every formatter and linter of the repo with
  its version: gitleaks, Prettier, markdownlint, yamllint, a JSON check,
  shellcheck, taplo, rustfmt, hadolint, actionlint and zizmor.
  [prek](https://github.com/j178/prek) runs them before each commit on the
  changed files, the Lint job of the CI runs them on every file, and so does
  `prek run --all-files`.
- `.gitleaks.toml` lets through the one line of `Cargo.lock` that gitleaks takes
  for a secret, the name of a crate.
- `package.json` pins Prettier. Run `npm ci` once so prek and the editor use
  that version.
- `.prettierrc.json` is the config of Prettier, the one formatter of the
  Markdown, YAML, JSON, HTML, CSS and JavaScript of the repo.
- `.yamllint.yaml` and `.markdownlint-cli2.jsonc` turn off the rules of
  yamllint and markdownlint that Prettier owns, such as the line length and the
  space before a comment, so whatever Prettier writes passes both linters.
- `.editorconfig` sets the line endings, the final newline and the indent of
  every file, for any editor.
- `.vscode` formats on save every language the CI checks, with the same tools:
  Prettier, rustfmt and taplo. It recommends the extensions of the repo
  and holds tasks to test, lint, run clippy, verify the NAS, deploy now and
  follow the logs of a service. The NAS tasks read two environment variables of
  the computer: `JELLYNAS_SSH`, the SSH login of the NAS such as
  `truenas_admin@<ip>`, and `JELLYNAS_CLONE`, the path of the Clone such as
  `/mnt/tank/jellynas`.
- `.gitignore` keeps `.env`, `node_modules`, `target` and `trackers.md` out of
  git.
- `.gitattributes` stores every text file with LF line endings, so a script
  edited on Windows still runs on the NAS.
- `CONTEXT.md` defines the words of the project, such as Friend, Library or
  Farm.
- `CLAUDE.md` holds the instructions for coding agents working in the repo.
  `.claude/settings.json` lets Claude Code run the checks, and runs prek on
  every file it edits, so its changes are formatted as by hand.
- `.git-blame-ignore-revs` lists the commits that only reformat the repo, so
  `git blame` and GitHub skip them. Run
  `git config blame.ignoreRevsFile .git-blame-ignore-revs` once for a local
  `git blame` to skip them too.
- `LICENSE` is the MIT license of the project.

## CI

`.github/workflows/ci.yml` runs on every pull request to `main`, on every push
to `main`, and by hand. Its jobs run in parallel and every tool version is
pinned, so Renovate keeps them up to date:

| Job      | Checks                                                          |
| -------- | --------------------------------------------------------------- |
| Secrets  | gitleaks scans the whole git history for a committed secret     |
| Lint     | prek runs every hook of `.pre-commit-config.yaml` on every file |
| Compose  | both compose files parse with `.env.example`                    |
| Images   | every `build` image builds, Caddy validates its config          |
| Rust     | clippy and the workspace tests pass, `tests/repo` included      |
| Renovate | `renovate.json` is a valid Renovate config                      |

## Music bot

Requires [Aurral](#aurral).

The music bot plays the music of the Library in a voice channel of the Discord
server of the Admin. Only a DJ commands it, a member who holds the `MusicDJ`
role. It searches and streams Aurral through its Subsonic API, and takes from
YouTube, over the connection of the home, the tracks of a link that Aurral
lacks. It connects out only, so it has no public name and no lan name.
`scripts/check.sh verify` checks that it mounts no media. It reports no play to
Aurral.

### Discord application

1. On [the Discord developer
   portal](https://discord.com/developers/applications), click "New Application"
   and name it.
2. In Bot, upload the profile picture under Icon, click "Reset Token" and copy
   the token into `DISCORD_TOKEN`.
3. In OAuth2 > URL Generator, tick the scopes `bot` and `applications.commands`,
   then the permissions View Channels, Send Messages, Embed Links, Attach Files,
   Read Message History, Change Nickname, Connect, Speak and Set Voice Channel
   Status. Open the generated URL and add the bot to your server.
4. In Discord, User Settings > Advanced, turn on Developer Mode. Right click the
   server, click "Copy Server ID" and paste it into `DISCORD_GUILD_ID`.
5. In Server Settings > Roles, create the `MusicDJ` role and give it to each DJ.

### Aurral account

In Aurral, create an account with the admin role for the music bot alone, and
copy its login into `MUSIC_BOT_AURRAL_USERNAME` and `MUSIC_BOT_AURRAL_PASSWORD`.
An admin sees the playlists and flows of every Friend, a normal account only its
own. Aurral refuses API keys on Subsonic.

### Panel

The music bot keeps one message at the very bottom of a channel. It lists the
commands that add music in French, then shows the cover, the track, what comes
next and the Pause, Skip, Stop and Shuffle buttons, or that nothing is playing.
Each press of Shuffle mixes the Queue again, such as the album, playlist or
artist it holds. It needs two tracks in the Queue, and leaves the Shuffle of
`/play` alone. Create a webhook in that channel, and copy its id and token into
`DISCORD_MUSIC_WEBHOOK_ID` and `DISCORD_MUSIC_WEBHOOK_TOKEN`. The webhook only
tells the bot which channel to use: the bot posts the message itself, since a
webhook cannot have buttons. While they are empty, the message shows only while
music plays, without the commands, in the channel of the last command that added
music. The text is in `services/music-bot/src/help.rs`. Keep this webhook for
the music bot alone, since it deletes the messages the webhook posted.

Restart doco-cd to apply `.env`:

```sh
docker restart doco-cd
```

### Commands

A DJ joins a voice channel, then:

- `/play` starts the Shuffle, the endless random play of the whole music of the
  Library, every track once before any repeats
- `/play <search>` shows the tracks, artists, albums and playlists of Aurral that
  match, and adds the one the DJ picks to the Queue, which plays before the
  Shuffle
- `/play <link>` adds what the link points to
- `/artist <search>` adds the tracks of an artist, in random order
- `/album <search>` adds an album, in order
- `/playlist <search>` adds a playlist or a flow of Aurral, in order
- `/pause` pauses or resumes
- `/skip` skips the track playing
- `/stop` empties the Queue, ends the Shuffle and leaves the voice channel
- `/queue` shows the track playing and the Queue
- `/volume <0-100>` sets the volume

The results show while the DJ types. A menu of results closes after two minutes.
Only the DJ who sends a command sees its reply. The track shows in the
[panel](#panel) and as the status of the music bot and of its voice channel.
When it starts and each time it leaves a voice channel, it takes back the
nickname `BigG du RJ`. Every command but `/queue` needs the DJ in the voice
channel of the music bot, and a `/play` from another voice channel waits until
it stops there. It leaves a voice channel after one minute alone or five minutes
without playing. While a track plays, the bot gets the next one ready, since
YouTube takes several seconds to open its audio.

### Links

`/play` accepts YouTube, Spotify, Deezer and Aurral links to a track, an album,
a playlist or an artist. `/artist`, `/album` and `/playlist` accept the links of
their own kind, and name the right command for the others. A link to an artist
adds up to 50 popular tracks, about 10 from Spotify, and an Aurral one adds
every track of the artist in the Library. Each track plays from Aurral when the
Library has it, and otherwise from YouTube, through yt-dlp. No link needs an API
key: Spotify links are read from the public embed page of Spotify, which may cut
a long playlist. When YouTube stops playing, update yt-dlp first: merge its
Renovate pull request.

## Discord messages

The links, news, tutos, patch notes and suggestions channels of the Discord
server of the Friends hold messages written in `discord-posts/`, one Markdown
file per message, so they live in git like the rest of the NAS. Each folder is
a channel, `discord-posts/<channel>/`, and each file of it one message of that
channel:

- `links/01-links.md` gives the public addresses, the apps to install, and how
  to ask for a book or a manga. Change it when a public address or an app
  changes.
- `news/01-welcome.md` welcomes a new Friend: how to get an Account, what
  happens with a lost password, the rules, and what each service is for. Change
  it when a service for the Friends or a rule changes.
- `tutos/01-jellyfin.md`, `tutos/02-seerr.md`, `tutos/03-aurral.md` and
  `tutos/04-kavita.md`: one message per service, what it is for, its address,
  its video tutorial, then how to use it. Change them when a service moves a
  button or a setting, or its video changes.
- `tutos/05-trash-hide-history.md`: how to mark an item as played, hide it, ask
  for its deletion and read the watch history in Jellyfin.
- `patch/<date>.md` are the [Patch notes](#patch-notes).
- `suggestions/01-suggestions.md` asks the Friends to post their problems and
  ideas in that channel, where the Admin reads them with the
  `feedback-to-issues` skill, and tells them they are tagged in the issues
  channel once their request is noted and done.

The messages are in French, for the Friends. `${DOMAIN}` and
`${CADDY_HTTPS_PORT}` in a file are filled in from `.env`. Each file becomes an
embed, its first level one heading the title and the rest the description.
Discord takes 4096 characters per description, which `cargo test -p
discord-posts` checks for every file of the repo.

A file wraps at 80 columns like any Markdown file of the repo, and the service
joins the wrapped lines back, since Discord keeps every line break. A new list
item, heading or `-#` line stays on its own line in Discord. `-#` is the small
grey text of Discord. A line starting with 📺 leaves the embed and becomes a
second message right under it, alone and without the angle brackets around its
link, since Discord previews a video only from a bare link in a message without
an embed. That message is known as the name of its file followed by `#video`,
and dropping the line deletes it.

A line `🖼️ <file>`, such as `🖼️ trash.png`, shows that image at the bottom of
the embed. The image sits next to the message in its channel folder, and
Discord loads it from the public repo on GitHub, so it shows once its pull
request is merged. Up to four such lines show their images one under the
other, the first in the embed of the text and each other in an embed of its
own.

### Order and sync

The number in front of a file name sets its place in its channel, and the name
after the number is the message: renumbering `03-tempus.md` to `05-tempus.md`
keeps its message. The `discord-posts` service keeps each channel in sync with
its folder on `main`, as doco-cd deployed it:

- a new file is posted, a changed file is edited in place,
- a file removed from the repo deletes its message,
- Discord shows the messages of a channel in the order they were posted, so a
  file placed before messages already posted, or a message deleted on Discord,
  deletes and posts again every message after it, in order.

Deleting a message loses its reactions and the links to it. The service deletes
at most 3 messages of a channel in one run by itself. Beyond, it leaves the
channel as it is and says so in `docker compose logs discord-posts`, until a run
with `force` that the `publish-discord` skill offers. A channel with a broken
file, such as a placeholder missing from `.env` or a name without its number, is
left alone until the file is fixed, so its order never breaks. It keeps the id
of each message in `${APPDATA_ROOT}/discord-posts/state.json`.

The service runs every night, at the time listed in
[Scheduled tasks](#scheduled-tasks). A message
then follows the repo by itself, and its footer gives the date of its last
publication. A failure on one channel leaves the others alone and waits for the
next night.

A channel takes its webhook from `DISCORD_<CHANNEL>_WEBHOOK_ID` and
`DISCORD_<CHANNEL>_WEBHOOK_TOKEN` in `.env`, so a new channel is a new folder
and its pair of variables.

1. In Discord, in the settings of each channel, Integrations > Webhooks, click
   "New Webhook", name it `Jellynas`, and copy its URL,
   `https://discord.com/api/webhooks/<id>/<token>`.
2. In `.env`, set `DISCORD_LINKS_WEBHOOK_ID` and `DISCORD_LINKS_WEBHOOK_TOKEN`
   to both parts of the URL, then the same pair for `NEWS`, `TUTOS`,
   `PATCH` and `SUGGESTIONS`.
3. Restart the `discord-posts` service so it reads the new `.env`, then publish
   as [Publishing on demand](#publishing-on-demand) shows.

### Patch notes

A Patch note is a file of `discord-posts/patch/` named after its date, such as
`2026-11-27.md`, so the date sets its order. It is a header that records the
last merged pull request it covers, which the next note starts after, then the
list of what changed:

```markdown
---
covers: #507
---

- 📚 Les livres en français arrivent dans LazyLibrarian.
- 🔑 La connexion à Kavita tient plus longtemps.
```

Each note becomes an embed titled by its date, "Patch note du 27 novembre
2026", and dated to that day on Discord, whatever the day it is posted. The
header stays off Discord, a note never gives its own `#` heading, and each note
covers later pull requests than the one before it. `cargo test -p
discord-posts` fails on a note that breaks these rules. Without the webhook of
the patch channel, the service skips the notes silently.

The `write-discord` skill drafts the next Patch note from the pull requests
merged since the last one, or changes any other message, and opens a pull
request for the Admin to review. Once it is merged and deployed, it offers to
publish with the `publish-discord` skill.

### Issues on Discord

The issues channel of the Discord server of the Friends shows the open issues
of the repo that carry `from:admin` or `from:friend`, in one message with an
Admin section and a Friends section, so a Friend sees what is planned and what
they asked for. Every day at midnight, `discord-posts` reads them from the
public API of GitHub, without a token, posts the list as a message, which
notifies the channel, then deletes the message of the day before. The list goes out
once a day: at the first start of the service, then at midnight, and if that
fails, at the next hourly run. A message of the day before that Discord refuses
to delete is tried again every hour. Every hour, it also posts a short message
that tags the Friend when their issue appears, when it is closed as done, and
when it is closed as not planned or `wontfix`.

The name of a Friend comes from the `Asked by <name>.` line of the issue, as
`docs/agents/issue-tracker.md` sets out. The service tags them with the Discord
id that `${APPDATA_ROOT}/discord-posts/friends.toml` gives for that name, and
shows the name as plain text, without a tag, when the table lacks it:

```toml
[admin]
<admin name> = "111111111111111111"

[friends]
<friend name> = "222222222222222222"
```

The table stays on the NAS, out of the repo, and the service reads it on every
run. The `feedback-to-issues` skill adds a new Friend to it. The service keeps
the id of the message and the issues it has seen in
`${APPDATA_ROOT}/discord-posts/issues.json`, so a restart tags nobody twice.
The channel takes its webhook from `DISCORD_ISSUES_WEBHOOK_ID` and
`DISCORD_ISSUES_WEBHOOK_TOKEN` in `.env`. Without them, the issues stay off
Discord.

### Arrivals on Discord

The Nouveautés channel of the Discord server of the Friends announces each
Arrival: a movie, or episodes of a show or anime, specials included, that a
Friend can play in the Library for the first time. Every ten minutes,
`discord-posts` reads the movies and episodes of Jellyfin with
`JELLYFIN_API_KEY`, through the Public name of Jellyfin, and leaves out the
Private library of the Admin, music and books.

Each movie gets its own message. The episodes of a show share one message per
day, Paris time: those that arrive later the same day edit it, and the next day
starts a new one. A message shows the poster, the title, the episodes, such as
`S02E01 à S02E24`, or a lone episode with its title, and links to the item on
Jellyfin. A movie waits for Jellyfin to match it, and an episode for the name
of its show, an hour at most, so that the title and poster are right.

The service keeps every item it has seen in
`${APPDATA_ROOT}/discord-posts/arrivals.json`, by its Jellyfin id and by what
it is: the ids of the movie at TMDB, IMDb or TVDB and its folder, or the show,
season and number of the episode. An upgrade, a replaced file or a re-encode by Tdarr is therefore
never announced again, and neither a full rescan nor a redeploy floods the
channel. On its first run, without that file, the service records the whole
Library and announces nothing. The Seerr notification of an available Request
stays as it is.

The channel takes its webhook, named `Nouveautés`, from
`DISCORD_ARRIVALS_WEBHOOK_ID` and `DISCORD_ARRIVALS_WEBHOOK_TOKEN` in `.env`.
Without them, nothing is posted, but the service still records what it sees.

### Publishing on demand

To publish without waiting for the night, ask Claude with the
`publish-discord` skill, which shows what will change and publishes once the
Admin agrees, or click "Messages Discord" in the quick actions of the
Dashboard. Both go through the API of the service, which answers in the
internal zone only, and `scripts/check.sh` reaches it from the Clone:

```sh
sudo sh scripts/check.sh api discord-posts GET /api/posts
sudo sh scripts/check.sh api discord-posts POST /api/publish
sudo sh scripts/check.sh api discord-posts POST '/api/publish?channel=tutos'
sudo sh scripts/check.sh api discord-posts POST '/api/publish?force=true'
```

`GET /api/posts` gives, per channel, each file with the id of its Discord
message once posted, its `action` on the next run (`post`, `edit` or
`repost`), the last pull request a Patch note `covers`, the messages it would
`delete`, whether it `needs_force`, and the `problems` that block the channel.
`POST /api/publish` syncs every channel, or only `channel`, past the limit of
deletions with `force=true`, and answers with the outcome of each message:
`posted`, `edited`, `reposted`, `deleted`, `skipped` for a channel without its
webhook, or `failed` with the reason.

`POST /api/notice` posts one message in French in the news channel, for the
[Idle Accounts](#idle-accounts) of policy. Its body names the `kind`,
`disabled`, `unused` or `removed` with the `credit_gb` handed to the Admin,
`warning` with the `date` of the deletion, or `delete`, and the `account`
and `name` of the Friend, whom it tags from `friends.toml`. An `unused`, a
`removed` or a `delete` tags the Admin too.

## PR radar

The `pr-radar` service follows the pull requests of every GitHub repo of the
Admin, whoever opened them, Renovate and Dependabot included, and the pull
requests the Admin opened elsewhere. Every 3 minutes,
`services/pr-radar` reads them through the GraphQL API of GitHub. The state
lives in `${APPDATA_ROOT}/pr-radar/state.json`.

The Pull requests section of the Dashboard, and
`https://prs.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/pulls`, show the open pull requests, ready ones first,
then those waiting on their CI or on an update, then those to fix, then the
drafts. Each one gives its repo, author, CI, merge state, review, labels, size
and age, and links to its files, its checks and its merge box on GitHub.
`http://pr-radar:8000/status` gives the same counts as JSON. Uptime Kuma watches
`/health`, which fails after three polls in a row that could not reach GitHub.

In GitHub, Settings > Developer settings > Fine-grained tokens, create a
token for All repositories, read-only, with the permissions Pull requests,
Commit statuses and Actions, and set it as `PR_RADAR_GITHUB_TOKEN` in `.env`.

On the computer of the Admin, [gh-dash](https://github.com/dlvhdr/gh-dash) shows
the same pull requests in the terminal, with `is:open user:<login>` as the
filter of a section.

## Private tracker ratio

Requires [qBittorrent](#qbittorrent), [Prowlarr](#prowlarr), [Radarr](#radarr)
and [Sonarr](#sonarr).

The Admin keeps a good ratio on any number of private trackers, with torrents
kept only to seed, without touching the Library. Their names live only in
`.env`, never in this repo. The Account ratio of each tracker comes first: the
NAS spends download on a tracker only over its Ratio floor, and the Farm only
keeps what costs nothing there, cross-seeds and the torrents of the trackers
the Library let go:

- ratio, `services/ratio`, runs the Farm and reads each account through the API
  of its tracker. It never downloads anything for the Farm.
- The Dashboard draws the board of the Farm with its switches, one section per
  tracker, and posts it to Discord, see [Farm board](#farm-board).
- cross-seed finds the torrents of qBittorrent on the trackers and seeds them
  there too, from hardlinks in `/data/torrents/cross-seed`, without downloading
  them again. qBittorrent tells it about every finished torrent.

Radarr and Sonarr only import their own category, so a torrent of the Farm never
reaches the Library. None of these tools sees the media tree. ratio and
cross-seed see only the torrents tree, ratio read-only.

### Risks

- A private tracker bans an account for a hit and run. Set the seeding goals of
  each tracker in Prowlarr before grabbing anything. ratio never removes a
  torrent of the Farm.
- Ratio faking tools, which report uploads that never happened, get accounts
  banned and are detected by every private tracker. Never use one.
- Read the rules page of each tracker before enabling cross-seed on it. Some
  forbid automated grabbing, or cross-seeding from a public tracker, or limit
  how many torrents you may download at once.

### Trackers in .env

Each tracker takes one numbered block of `.env`, `TRACKER_1_*`, `TRACKER_2_*` and
so on, as many as you want, gaps allowed. A block without a `NAME` is skipped,
and ratio runs the Farm without any tracker when there is none.

- `NAME`: a short name, letters, digits and dashes, that ratio keeps the history
  of the tracker under. Keep it once chosen, or that history starts again.
- `DISPLAY_NAME`: the name the Dashboard and Discord show, `NAME` when empty.
- `ANNOUNCE`: a word of the announce URL that tells the torrents of the tracker
  apart, `NAME` when empty.
- `URL`: the address of the API of the site. ratio reads the profile at
  `<URL>/api/user/profile`, `<URL>/api/me` or `<URL>/api/user`, the last one for
  a tracker that runs UNIT3D, whichever the tracker accepts first. Optional
  without an `API_KEY`.
- `API_KEY`: an API key of the account that may only read its profile. Leave it
  empty when the tracker has no API that gives the account, and enter its totals
  in the Dashboard instead.
- `INDEXER_IDS`: the ids of its indexers in Prowlarr, comma separated. Prowlarr
  shows the id of an indexer in its Torznab URL,
  `http://prowlarr:9696/<id>/api`, in Indexers when you edit it.

ratio refuses to start when a block has an `API_KEY` but no `URL`, or when two
blocks share a `NAME`. Restart doco-cd after a change.

Compose only passes the variables a file names, so ratio, the Dashboard and
cross-seed receive the whole `.env` instead, every secret of the NAS included.

To add a tracker:

1. In Prowlarr, Indexers, click "Add Indexer", pick the tracker, fill in what it
   asks for, set its seeding goals and its "Query Limit", see
   [Approve the private grabs](#approve-the-private-grabs), click "Test", then
   "Save". Edit it again to read its id in its Torznab URL.
2. In `.env`, copy a `TRACKER_N_*` block with a free number, fill it in with that
   id in `INDEXER_IDS`, then run `docker restart doco-cd`.
3. In Radarr and Sonarr, add the download client of the tracker and set it on its
   indexer, as [Approve the private grabs](#approve-the-private-grabs) sets out.
   Do it at once: until then, a grab there does not wait for you.
4. Without an `API_KEY`, open the section of the tracker in the Dashboard, copy
   the uploaded and downloaded totals of your profile into "Account totals" and
   click "Save".

### qBittorrent login for ratio

In `.env`, set `QBITTORRENT_USER` and `QBITTORRENT_PASSWORD` to the qBittorrent
login. cross-seed and ratio use it. ratio creates the `movies`, `shows`,
`music`, `books` and `farm` categories in qBittorrent by itself, and turns off
its global share limits and its torrent queueing, so every torrent of the Farm
seeds.

### Public tracker

A download on a public tracker costs nothing on a private one, so Radarr and
Sonarr prefer it. Nyaa, a public anime tracker, is the one used here, since
French anime groups post there and on the private trackers alike.

1. In Prowlarr, Indexers, click "Add Indexer", pick Nyaa.si, set "Indexer
   Priority" to `1`, the highest, leave the tags empty, click "Test", then
   "Save".
2. Leave the "Indexer Priority" of each indexer of a private tracker alone:
   [ratio](#ratio) sets it from the Account ratio of the tracker. At equal
   quality and score, Radarr and Sonarr then take Nyaa.

The profiles of [Recyclarr](#recyclarr) also give 500 points to a freeleech
release, and Nyaa flags all of its releases freeleech. A release on a private
tracker only wins when it is of a better quality or scores over 500 points more,
or when it is freeleech too.

Prowlarr syncs Nyaa to Radarr and Sonarr like any indexer. It returns almost
only anime, so it costs nothing to search it for the other works.

An anime only ever comes from Nyaa, so it costs no ratio and is grabbed as soon
as Nyaa posts it. Every 5 minutes, policy tags `anime` every Sonarr series of
type Anime and every Radarr movie with the `Anime 1080p` profile, which it first
gives to every Japanese animated movie, and removes the tag from the rest. It
then tags `nyaa-only` every anime, with or without a file, and keeps one release
profile on that tag per indexer other than Nyaa, named `Nyaa only: no
<indexer>`, which refuses all of its releases. No delay profile holds a release
back: policy keeps the default one without delay and removes any other.

Nor do Radarr and Sonarr query the private trackers for an anime. They only
search an indexer that holds a tag for the items with the same tag, so policy
tags `private` every indexer other than Nyaa and every movie and series but the
anime. An interactive search of an anime only lists Nyaa. Seerr adds `private`
to each Request, so its first search uses every indexer, and policy keeps
`private` out of its anime tags in Sonarr, so a Requested anime series only
searches Nyaa. Radarr cannot tell an anime movie apart in Seerr: its first
search uses every indexer, and policy takes it back to Nyaa within 5 minutes. A
movie or series added by hand in Radarr or Sonarr gets the tag within 5
minutes: add it on the spot for its first search to use the private trackers.

### Approve the private grabs

Radarr and Sonarr search the private trackers on their own, by RSS and
automatic search, but a grab of a private tracker reaches qBittorrent stopped,
so it downloads nothing and costs no ratio until the Admin starts it.
LazyLibrarian grabs from them without approval, since a book weighs little.

Each tracker has its own download client, so the Dashboard shows one row and one
power button per tracker.

1. In Radarr, Settings > Download Clients, add one qBittorrent client per private
   tracker, with the same host, port, login and category as the first. Name it
   `qBittorrent <DISPLAY_NAME>`, after the `DISPLAY_NAME` of the tracker in
   [Trackers in .env](#trackers-in-env), and set "Initial State" to "Stopped".
   Click "Test", then "Save". policy keeps its Initial State.
2. In Settings > Indexers, edit each indexer of a private tracker, click "Show
   Advanced" and set "Download Client" to the client of that tracker. Set "Multi
   Languages" to "Original" and "French", so a `MULTi` release counts as French
   and original audio: the MULTi 1080p profile wants the original language and
   refuses a release read as French only. Prowlarr keeps both choices on each
   sync, unless the indexer is removed from Radarr and added again.
3. Set the "Download Client" of the Nyaa indexer to the first client,
   `qBittorrent`. Without one, Radarr spreads its grabs over every client, and
   some would wait stopped.
4. Do the same in Sonarr.

The qBittorrent widget of the Dashboard counts the torrents to approve, the
stopped ones that downloaded nothing, and leaves them out of the leeches.
Start a release in qBittorrent to approve it. To refuse one, remove it from
Activity > Queue in Radarr or Sonarr with "Blocklist Release", so it searches
another release.

A show or a movie left unmonitored is never searched on its own, and stays
reachable by an interactive search.

A private tracker limits the calls of each API key, Torznab and profile
together, and answers 429 beyond. Prowlarr only counts its limits by the hour
or the day, so give each private indexer a "Query Limit" per "Hour", under
"Show Advanced", a quarter of the rate the tracker allows, to leave room for
ratio and for bursts within an hour. Radarr and Sonarr ask Prowlarr for their
RSS every 15 to 60 minutes, so a tracker that caches its RSS for a few
minutes is not asked for nothing.

When a tracker times out, Prowlarr, Radarr and Sonarr each stop using it for a
while. ratio lifts that pause once the tracker answers again, see
[ratio](#ratio).

### cross-seed

cross-seed searches the private indexers of Prowlarr for torrents that hold the
same data as one already in qBittorrent, and adds them seeding from a hardlink,
without downloading anything. Its config is `services/cross-seed/config.js`,
which reads every value from `.env`, and searches the `INDEXER_IDS` of every
tracker of [Trackers in .env](#trackers-in-env).

1. In `.env`, set `CROSS_SEED_API_KEY` to a new key.

   ```bash
   openssl rand -hex 24
   ```

2. Recreate cross-seed with `docker restart doco-cd`. Its logs end with `Server
is running on port 2468` once it reaches qBittorrent and Prowlarr.

   ```sh
   docker compose logs cross-seed
   ```

ratio sets "Run external program on torrent finished" in qBittorrent, Tools >
Options > Downloads, to a `curl` that sends the hash of each finished torrent to
cross-seed, single episodes included. cross-seed then searches the trackers at
once, while its swarm is still hungry, and adds each match in the `farm`
category. Once a day, it also searches again every torrent of qBittorrent it
first saw less than 15 days ago, music and books included, each at most once
every 3 days. Every 10 minutes, it reads the RSS of the trackers and adds each
new release whose files qBittorrent already holds. Leave public indexers out of
`INDEXER_IDS`, a public torrent brings no ratio.

To check the hook, open View > Log in qBittorrent once a torrent finishes: it
shows the `curl` command it ran. cross-seed then names the torrent in its logs.

### ratio

ratio, `services/ratio`, is written in Rust and built from the root
`Dockerfile`. It runs every minute, and at once when a switch or a setting of
the Farm changes. It reads each tracker through its own API, ten calls a
minute at most and 30 per run, the rest waiting for the next run.
Every HTTPS call of ratio goes through the proxy of Gluetun, so a tracker only
sees the VPN address.
Every switch and setting below lives in the Farm sections of the Dashboard.

1. **Reads each account.** It reads the profile of each tracker once per run
   with its `API_KEY`: uploaded and downloaded totals with the upload credit
   bought in its shop, class and grade. A tracker without an `API_KEY` takes the
   totals entered in the Dashboard instead, plus what qBittorrent transferred on
   it since, removed torrents included. A new entry replaces the totals and
   starts that count again. A tracker with an `API_KEY` never uses them.
2. **Holds each Ratio floor.** Under its floor, `RATIO_FLOOR`, 2 by default and the same for every tracker, when its profile
   cannot be read or before its totals are first entered by hand, ratio spends no download on a tracker, whatever the
   switches say. It also moves
   each of its `INDEXER_IDS` onto a sync profile named Paused, which it creates with RSS, automatic and interactive search
   off. Prowlarr pushes it to Radarr and Sonarr, whose sync level must stay
   Full Sync, so they stop downloading from that tracker. Every torrent keeps
   seeding. Once the Account ratio is back over the floor, ratio puts the
   indexers back on their former profile. An indexer already on Paused when
   ratio holds it, as when the Admin paused it, stays there. Each tracker
   holds on its own.
3. **Sets the priority of each tracker.** The "Indexer Priority" of each of
   its `INDEXER_IDS` in Prowlarr is 25 divided by its Account ratio, rounded,
   between 2 and 50: 13 at ratio 2, 8 at 3, 5 at 5. Nyaa keeps 1, the
   highest. A tracker under its floor, or whose profile ratio never read, gets
   50 and goes last. Prowlarr pushes the priority to Radarr and Sonarr, so at
   equal quality and score they grab the release of Nyaa first, then of the
   tracker with the best ratio. A priority stays until 25 divided by the ratio
   moves 0.75 away from it, so a ratio on a rounding edge does not flip it.
   ratio writes to Prowlarr only when the priority or the `INDEXER_IDS`
   change, and does not reorder the downloads qBittorrent already runs.
4. **Counts.** It keeps the Ledger in `${APPDATA_ROOT}/ratio/state.json`, which
   counts every torrent under its Origin, with its tracker, the `NAME` of a
   tracker, nyaa or other, for the Library, and gives the Deficit or the
   Surplus of each account. A torrent belongs to a tracker when its announce
   URL holds its `ANNOUNCE`. A state file it cannot read stops ratio instead
   of being wiped. A state file written before the trackers were numbered goes
   to `TRACKER_1`.
5. **Lets the Library go into the Farm.** A torrent of a tracker in the Library
   stays in its category, out of the Farm budget, as long as the Library holds
   its files as hardlinks. Once an hour, ratio counts the links of each file
   under `/data/torrents`, mounted read-only: a file with more links than that
   has a copy in the Library. Once none of its files has one left, because the
   Admin deleted the movie or the episode in Radarr, Sonarr or the Library,
   Radarr or Sonarr upgraded it, or Tdarr rewrote it, and at least a day after
   it finished, ratio moves the torrent into the `farm` category, files in
   place. It then counts in the Farm budget, 100 GB by default, which the board
   measures the Farm against. The board weighs only the disk the Farm alone
   holds: a file still linked by the Library or by a torrent outside the Farm
   weighs nothing, and a file two torrents of the Farm share weighs once, so a
   cross-seed of a file already on the disk adds nothing. A torrent of the Farm whose files still sit in a
   Library folder with a copy in the Library goes back to its category. ratio
   grabs nothing for the Farm, cross-seed adds the private copy of what
   qBittorrent already holds, without downloading it.
6. **Never removes a torrent of the Farm** that seeds on a tracker.
7. **Cleans the public torrents.** While its switch is on, a public torrent of
   one of the five categories leaves after 7 days of seeding, or once it
   uploaded its own size, at least one hour after it finished so Radarr and
   Sonarr can import it, whether a private copy exists or not. Its files stay
   while a private copy seeds them.
8. **Files every torrent.** qBittorrent holds five categories: `movies`,
   `shows` and `books` for Radarr, Sonarr and LazyLibrarian, `music`,
   which nothing uses since Aurral downloads from Soulseek, and `farm` for the
   cross-seeds and the torrents the Library let go. ratio gives each torrent one
   tag naming where it comes from: `radarr`, `sonarr` or `lazylibrarian` for
   their categories, `cross-seed` for a torrent under `/data/torrents/cross-seed`,
   and `farm` for the rest of the Farm. It removes every other tag, and deletes
   it from qBittorrent.

Prowlarr answers 429 when it is queried too often, and ratio then leaves it
alone for as long as it asks, an hour when it does not say.

When a tracker times out, Prowlarr, Radarr and Sonarr each stop using its
indexers for a while, longer after each failure. Once its own read of that
tracker works again, ratio tests its `INDEXER_IDS` that Prowlarr still holds
back, then their copy in Radarr and Sonarr when their health reports it
unavailable, and reruns their health check. A successful test lifts the pause
at once. ratio uses `RADARR_API_KEY` and `SONARR_API_KEY` for that, and skips an
app whose key is empty. It leaves a tracker without an `API_KEY` alone, since it
cannot tell when it answers.

To use it, fill one block of [Trackers in .env](#trackers-in-env) per tracker,
then restart doco-cd. Its logs name the trackers at start, then each move and
removal:

```sh
docker compose logs ratio
```

Once a day, the logs also hold one line per Origin, with its
torrents, the GB downloaded and uploaded and their ratio, the same over the last
7 days, and the days seeded in the Farm:

```sh
docker compose logs ratio | grep Origin
```

ratio also keeps one entry per day and per tracker in its state file, the last
30 days: the Account ratio, the download left before the floor, the uploaded
total with its real upload and the real upload of the last 24 hours, the
downloaded total with the download of the last 24 hours and the Seed count. It serves everything the board shows at
`http://ratio:8000/board`, and takes a change of switch or setting at
`http://ratio:8000/controls`, on the Compose network only. The switches and
settings live in `${APPDATA_ROOT}/ratio/controls.json`, which drops any control
ratio no longer knows. The totals entered by hand are named `totals:<NAME>`
there. The Ratio floor is the same for every tracker, set by `RATIO_FLOOR`
in `.env`, and no control changes it. The Weight of an Account changes
through `weight:<username>`. The settings of `.env` only give
their first value.

To start the Deficit over, stop ratio, delete its state file and start it again.
Every other limit above is fixed in `services/ratio/src/farm.rs`.

### Farm board

The Farm section of the Dashboard draws the Farm from
`http://ratio:8000/board`: its switches and settings, one form of the account
totals for each tracker without an `API_KEY`, the Credits with their Weights,
its disk split by Origin and what each Origin earned. A switch or a setting
goes to ratio, which runs at once. The trackers themselves show on Discord
only.

The Dashboard also posts the trackers of the board, in French, to a channel of
the Discord server dedicated to the NAS, the one of the
[Discord alerts](#discord-alerts). One picture holds every tracker in two
columns, so four trackers make a square. Each one shows its Account ratio,
violet, or rose and marked "En pause" while ratio holds the tracker under its
Ratio floor, then
one bar per day over the last 30 days, the upload of the day upwards in blue and
its download downwards in orange, then the upload and the download, each with
its last 24 hours. The Dashboard draws the
picture itself, from SVG to PNG with IBM Plex Sans, without any browser, with
text large enough to read in the channel. The picture is framed in violet, or in
rose when the downloads of at least one tracker are paused under its Ratio
floor. Each day it
posts a new message, then edits that one every hour until the next day, and at
once when a switch or a setting changes or when the Account ratio of a tracker
crosses its Ratio floor. While ratio has not filled its board yet, after a restart, the
Dashboard publishes nothing and tries again every minute. The id of the message
of the day sits in `${APPDATA_ROOT}/dashboard/farm-discord.json`. Without a
webhook, the board stays off Discord.

1. In Discord, in the server of the NAS, create a text channel for the Farm.
2. In Server Settings > Integrations > Webhooks, click "New Webhook", pick that
   channel and copy its URL, `https://discord.com/api/webhooks/<id>/<token>`.
3. In `.env`, set `DISCORD_FARM_WEBHOOK_ID` and `DISCORD_FARM_WEBHOOK_TOKEN` to
   both parts of the URL, then restart doco-cd to apply `.env`.
4. The logs of the Dashboard name each post and edit:

   ```sh
   docker compose logs dashboard | grep "Farm board"
   ```

### Credit

The Requests of every Account download with the account of the Admin, so ratio
shares what that account uploads. It keeps a Credit for each member of
`jellynas_users` other than the Admin, over every tracker of
[Trackers in .env](#trackers-in-env). A Credit below zero blocks nothing.

Every 8 hours, at hours kept through restarts, a pass:

1. **Shares the upload** each tracker counts since the last pass, the upload
   credit bought in the shop of the tracker included. The Admin share depends on
   the Account ratio of that tracker, and the Accounts split the rest by their
   Weight:

   | Account ratio         | Admin share |
   | --------------------- | ----------- |
   | under its Ratio floor | 100 %       |
   | at or above it        | 50 %        |

   An upload below the highest one read shares nothing. An unreadable profile or
   lldap leaves the upload for the next pass.

2. **Charges the downloads** of the Library since the last pass to the first
   Account that requested the movie or show in Seerr, upgrades and new episodes
   included. Radarr and Sonarr tell which movie or show a torrent holds.
   Freeleech torrents, the Farm, the Requests of the Admin and the torrents no
   Request explains cost nothing. An unreadable Seerr, Radarr or Sonarr leaves
   the downloads for the next pass.

The first pass that reads a tracker shares its whole upload by the same rule. No past download is charged. An Account that
joins later starts at 0, and one that leaves keeps its Credit for its return.

A [Disabled Account](#idle-accounts) hands its Credit to the Admin: policy calls
`POST /credit/disable` of ratio, which moves a positive Credit to the Admin
and resets a negative one to zero, and `POST /credit/enable` when the Admin
puts the Account back, which gives the positive part back. The Credit of the
Admin opens the message on Discord once it holds anything.

The Farm section of the Dashboard shows each Credit and sets each Weight, from
the next pass on. The defaults sit in `services/ratio/src/credit.rs`, which also leaves the `test` Account out. The
Dashboard also posts the Credits, in French, to a channel of the Discord server
of the Friends. It edits the message after each pass, and posts a new one once
the last is 48 hours old.

1. Create the `ratio` user of [lldap](#lldap), and set `LLDAP_RATIO_PASSWORD` and
   `SEERR_API_KEY` in `.env`. Without them, the Credit stays off.
2. In Discord, in the settings of the channel, Integrations > Webhooks, create a
   webhook and copy its URL. Set `DISCORD_CREDIT_WEBHOOK_ID` and
   `DISCORD_CREDIT_WEBHOOK_TOKEN` in `.env` to both parts of it.
3. Restart doco-cd to apply `.env`. The logs say what each pass shared or
   charged, or why it did not:

   ```sh
   docker compose logs ratio | grep Credit
   ```

## Twitch Drops Miner

Requires [Deploy](#deploy).

[Twitch Drops Miner](https://github.com/rangermix/TwitchDropsMiner) earns the
timed drops of Twitch for the games the Admin picks. It follows the streams
without downloading their video, switches channel when one goes offline and
claims each drop. Twitch may act against an account that automates its views, so
use it at your own risk. The web client of Twitch, left open on a stream, can
replace it.

### First start of Twitch Drops Miner

The folder of its appdata holds the session of Twitch. Docker creates it at the
first start, and the service, which runs as root, keeps its files to itself.

1. Open `https://twitch-drops-miner.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. It shows
   the sign-in page of Twitch in a browser that runs in the container.
2. Under that browser, expand "Dashboard password" and set one. Nothing protects
   the page before that. `scripts/check.sh verify` checks that it then asks for
   the login.
3. Sign in to Twitch and click "Finish sign in". If Twitch refuses that browser,
   pick "Use desktop helper" and follow its steps.
4. Link the account of each game on the
   [drops page of Twitch](https://www.twitch.tv/drops/campaigns), since a
   campaign without a linked account is skipped.
5. In Settings > Games, add the games in order of priority, then click "Reload
   Campaigns".

Avoid watching Twitch with the same account while it runs, the two views disturb
the progress of the drops. `TZ` in `.env` must be the timezone of the home, or
Twitch can refuse the browser.

### Games on Discord

The `twitch-drops-bot` service offers each game with drops that is not in the
list of Twitch Drops Miner, in one message in French with its campaigns, their
dates and rewards, and whether its account is linked. A message comes as soon as
the campaign is known, even before it starts. The first start offers every game
already there, about a hundred, and mines none of them. From then on, the bot
puts each new game at the top of the list at once, so a short event is not missed
at night, and the miner watches it before the others until the Admin answers.
Anyone in the channel reads the messages, only
the Admin can press their buttons, and the message goes once one is pressed:

- "Garder" moves the game to the end of the list. Change its priority in Twitch
  Drops Miner. The button reads "Miner" for a game that is not in the list.
- "Masquer" takes the game off the list and never offers the game again, whatever its later campaigns.

A game without an answer keeps its message. When its campaigns are over and a new
one comes, the bot deletes the message and posts a new one. The list of Twitch
Drops Miner has the last word: adding a game there deletes its message, and
removing one there offers it again without mining it. To take a mask back, add the game there.

The page of Twitch Drops Miner also hides the masked games, in Inventory and in
Settings > Games, where "Show masked games" brings them back until the page is
reloaded. The miner has no option for that, so Caddy takes its `app.js` from the
bot, which adds `services/twitch-drops-bot/src/mask.js` at its end. When the bot
is off, or an update of the miner breaks the script, the page shows every game
and the mining goes on.

Keep the setting that mines only the games of the list on, or Twitch
Drops Miner also mines the games that were masked or left without an answer.

The choices live in `${APPDATA_ROOT}/twitch-drops-bot/state.json`. Uptime Kuma
watches `/health`, which fails 15 minutes after the last refresh that reached
both Twitch Drops Miner and Discord. `scripts/check.sh verify` checks that the
bot mounts no media.

1. On [the Discord developer
   portal](https://discord.com/developers/applications), click "New Application"
   and name it Jellynas. The music bot keeps its own application.
2. In Bot, turn "Public Bot" off, click "Reset Token" and copy the token into
   `TWITCH_DROPS_BOT_TOKEN`. If Discord refuses to turn it off, set "Install
   Link" to "None" in Installation first.
3. In OAuth2 > URL Generator, tick the scope `bot`, then the permissions View
   Channels, Send Messages, Embed Links and Read Message History. Open the
   generated URL and add the bot to your server.
4. In Discord, User Settings > Advanced, turn on Developer Mode. Right click the
   channel, click "Copy Channel ID" and paste it into
   `TWITCH_DROPS_BOT_CHANNEL_ID`. Right click your name, click "Copy User ID" and
   paste it into `TWITCH_DROPS_BOT_ADMIN_ID`.
5. Copy the dashboard password of Twitch Drops Miner into
   `TWITCH_DROPS_MINER_PASSWORD`.
6. Restart doco-cd to apply `.env`:

   ```sh
   docker restart doco-cd
   ```

## Observation

Requires [Deploy](#deploy).

Three tools tell the Admin that something goes wrong before a Friend does.
[Beszel](#beszel) watches the resources of the Host and of each container, and
alerts on the disk and the temperature. [Uptime Kuma](#uptime-kuma) checks that
each service answers, and alerts when one is down, with checks AutoKuma writes
from the labels of each service. [Dozzle](#dozzle) shows the logs of every
container. All three are reached from the local network only, behind their own
login.

None of them can start, stop or change a container: git stays the only way to
change the NAS. They reach Docker through [read-only
proxies](https://docs.linuxserver.io/images/docker-socket-proxy/) that refuse
every write. A read-only mount of the socket would not do: the Docker API stays
writable through it. The inspect of a container returns its whole environment,
secrets included, so every proxy runs `services/socket-proxy/haproxy.cfg`, the
template of the image with two more rules: one refuses an inspect unless
`ALLOW_INSPECT` is on, the other refuses an attach, which would read the output
of a container around the logs. A new image of the proxy fails `cargo
test` until its template is copied again. Each proxy sits in a zone of its
own with its readers:

- `socket-proxy`, in `autokuma-docker-zone`, for AutoKuma and the Beszel agent:
  the list and the stats of the containers, and the version and info of Docker.
- `uptime-kuma-socket-proxy`, in `uptime-kuma-docker-zone`, for Uptime Kuma: the
  same, plus the inspect.
- `dozzle-socket-proxy`, in `dozzle-docker-zone`, for Dozzle: the same as Uptime
  Kuma, plus the logs and the events.
- `dashboard-socket-proxy`, in `dashboard-docker-zone`, for the
  [Dashboard](#dashboard).
- `check-socket-proxy`, in `check-docker-zone`, for the [check
  tool](#check-the-automation-stack): the list of the containers, with their
  state, health and mounts, and their logs. It serves no inspect.

The Docker monitors of Uptime Kuma read the state of a container from its
inspect, and Dozzle its details, so each gets a proxy no other service reaches.
The Beszel agent runs in the network of the Host, so `socket-proxy` also listens
on `127.0.0.1:2375` of the Host, where it serves no inspect. Only the proxies,
backup and doco-cd mount the socket, which `cargo test` checks, along with the
`verify` profile of the check tool, which runs only on demand, and
`scripts/check.sh verify` checks that `socket-proxy` refuses a write and an
inspect.

### Discord alerts

Backup, Beszel, Uptime Kuma, Radarr, Sonarr and Prowlarr send their alerts to a
channel of a Discord server dedicated to the NAS, which pushes them to the phone
of the Admin. Nobody else is on the server, so nobody else reads the alerts,
and only the webhook can post them. [ntfy](https://ntfy.sh), self-hosted or
not, Gotify or Telegram can replace Discord, since backup, Beszel and Uptime
Kuma all speak to them through Shoutrrr URLs or their own notifiers.

1. In Discord, create a server for the NAS, with yourself alone on it.
2. In Server Settings > Integrations > Webhooks, click "New Webhook", pick the
   channel of the alerts and copy its URL,
   `https://discord.com/api/webhooks/<id>/<token>`.
3. In `.env`, set `DISCORD_ALERTS_WEBHOOK_ID` and `DISCORD_ALERTS_WEBHOOK_TOKEN`
   to both parts of the URL, then restart doco-cd to apply `.env`.
4. Send a test alert, which the channel shows within seconds:

   ```bash
   . <(grep -E '^DISCORD_ALERTS_WEBHOOK_(ID|TOKEN)=' .env)
   id="$DISCORD_ALERTS_WEBHOOK_ID"
   token="$DISCORD_ALERTS_WEBHOOK_TOKEN"
   curl -H 'Content-Type: application/json' \
     -d '{"content": "Test alert from the NAS"}' \
     "https://discord.com/api/webhooks/$id/$token"
   ```

### Alerts of Radarr, Sonarr and Prowlarr

Once `DISCORD_ALERTS_WEBHOOK_ID` and `DISCORD_ALERTS_WEBHOOK_TOKEN` are in
`.env`, [policy](#policy) keeps one Discord connection named `Discord alerts` in
Settings > Connect of Radarr and Sonarr, on the alerts webhook. Only "On Manual
Interaction Required" is on, sent when an import fails and waits in Activity >
Queue.

Grabs, imports, upgrades, health issues and every other event stay off. policy
puts back a connection removed or changed by hand, with its name and no tags,
and removes any other Discord connection of the app. It saves the connection
without its test, so a fix posts nothing: click "Test" in the connection to see
a message in the channel.

Health issues, such as an indexer or a download client that fails, do not go
through the connection, since a tracker that is down or hits its grab limit
for a few minutes would post a message each time, and a failing indexer flips
between failed and backed off every minute. policy reads the health of Radarr,
Sonarr and Prowlarr every minute instead, posts a warning or an error once it
has lasted 2 hours, under the name of the app, and posts it resolved once it has
been gone 10 minutes. An issue that clears up within 2 hours posts nothing.
Prowlarr gets no connection: policy needs `PROWLARR_API_KEY` in `.env` for
Prowlarr, and removes the `Discord alerts` connection of Prowlarr.

## Beszel

Requires [Observation](#observation).

Beszel shows the processor, the memory, the disks, the network and the
temperatures of the Host and of every container, over time. Its agent runs in
the network of the Host to see its interfaces, and opens no port: the hub
reaches it through a socket that both containers share. The agent reads Docker
through `socket-proxy`, on the loopback of the Host. Container details are off
in Beszel, since they show the environment of each container, secrets included.
Dozzle shows the logs instead. Netdata, or Prometheus with Grafana, can replace
it, with far more to set up.

### Login and key

1. In `.env`, set `BESZEL_EMAIL` and `BESZEL_PASSWORD`. Beszel creates this
   login at its first start only. If it already started without them, it
   restarts in a loop with `users: cannot be blank` in its logs: stop it, delete
   `data.db` and `auxiliary.db` from its appdata folder, and start it again.
2. Beszel creates its key at its first start. Print its public key. The pipe
   gets past the permissions of the dataset, which `ssh-keygen` finds too open
   on the file itself:

   ```bash
   . <(grep '^APPDATA_ROOT=' .env)
   cat "$APPDATA_ROOT"/beszel/id_ed25519 | ssh-keygen -y -f /dev/stdin
   ```

3. In `.env`, set `BESZEL_AGENT_KEY` to the line it prints, between double
   quotes since it holds a space, then restart doco-cd to apply `.env`.
4. Open `https://beszel.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and sign in. The system
   `NAS`, set in `services/beszel/compose.yaml`, turns up within a minute, with
   a `Data` disk for the data root.

### Alerts

Beszel sends four alerts to Discord, for every system:

| Alert         | Fires when                                | Threshold in `.env`                |
| ------------- | ----------------------------------------- | ---------------------------------- |
| `Disk`        | a disk fills over 85 %                    | `BESZEL_DISK_ALERT_PERCENT`        |
| `Temperature` | the hottest sensor goes over 80 °C        | `BESZEL_TEMPERATURE_ALERT_CELSIUS` |
| `Memory`      | the memory in use goes over 90 %          | `BESZEL_MEMORY_ALERT_PERCENT`      |
| `Status`      | the agent stops answering, and comes back | none                               |

Leave a threshold empty for its default. The NAS uses about 70 % of its memory
on average and up to 85 % for a few minutes, with no swap, so 90 % held for 10
minutes means it is about to run out.

[policy](#policy) keeps the alerts, and the Discord webhook, on every system of
Beszel, once `BESZEL_EMAIL`, `BESZEL_PASSWORD` and the webhook of
[Discord alerts](#discord-alerts) are in `.env`. It puts back an alert changed
or removed by hand at its next pass. After changing a threshold in `.env`,
restart doco-cd to apply it.

An alert fires once a value stays over its threshold for 10 minutes, and the
`Status` alert once the agent stays silent for 10 minutes. The disk alert watches the data
disk and the disk of Docker, and fires for the fuller of both. A virtual machine
shows no temperature sensor to the agent, so the temperature alert only works
with TrueNAS on its own machine.

## Uptime Kuma

Requires [Observation](#observation).

Uptime Kuma checks every minute that each service answers, and sends an
alert, which notifies the channel, when one stops and when it comes back. AutoKuma
writes its checks: each service carries its own in the `kuma.*` labels of its
`compose.yaml`, and AutoKuma creates and updates the monitors of Uptime Kuma to
match the running containers. It never deletes one, so a container that stops
stays down in Uptime Kuma and on its status page: delete the monitor of a
service commented out in `compose.yaml` by hand. AutoKuma also creates the
Discord notification and the Docker host `NAS`, which reads Docker through its
own socket proxy, from the labels of its own service. Gatus can replace both
with checks kept in a file.

### Account

1. Open `https://uptime-kuma.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. Pick SQLite as
   the database, then create the admin account with a strong password, distinct
   from the other tools. Leave two-factor authentication off: AutoKuma signs in
   with the password alone.
2. In `.env`, set `UPTIME_KUMA_USERNAME` and `UPTIME_KUMA_PASSWORD` to this
   account, then restart doco-cd to apply `.env`.
3. Within a minute, Uptime Kuma lists one monitor per service, a notification
   `discord` in Settings > Notifications and a Docker host `NAS` in Settings >
   Docker Hosts. If AutoKuma made none, read its logs:

   ```bash
   docker compose logs autokuma
   ```

A monitor, notification or Docker host made by hand before AutoKuma stays as it
was, beside the one AutoKuma makes: delete the old one in the web UI. A change
made in the web UI to a monitor of AutoKuma is undone at its next sync, so
change its labels instead.

### Checks

An HTTP monitor reaches its service by its name in the Docker network, with no
login. Jellyfin and Seerr sit in other network zones, so their monitors reach
them at their public names, through Caddy. A service without a route to check
gets a Docker Container monitor, which only tells whether its container runs.
The labels of a service read:

```yaml
labels:
  kuma.radarr.http.name: Radarr
  kuma.radarr.http.url: http://radarr:7878/ping
```

The defaults of every monitor, its interval of 60 seconds, the Discord
notification and the Docker host `NAS`, sit in `AUTOKUMA__DEFAULT_SETTINGS` in
`services/uptime-kuma/compose.yaml`. `cargo test` checks that every
service has a monitor.

The monitors of Jellyfin and Seerr also alert before the certificate expires.
Inside the NAS their public names lead straight to Caddy, so they check Caddy,
its certificate and the service, but neither the port forward of the router nor
the DNS record: only a check from outside the home, such as a free monitor of
UptimeRobot, covers those.

## Dozzle

Requires [Observation](#observation).

Dozzle shows the logs of every container on the Host, the NAS and doco-cd
included. Its container actions and its shell stay off. Portainer can replace
it, though it can also change containers.

### Login of Dozzle

Dozzle reads its login from `users.yml` in its appdata folder, and refuses to
start without it. Create it with a username and a strong password, distinct from
the other tools, then restart Dozzle:

```bash
. <(grep '^APPDATA_ROOT=' .env)
mkdir -p "$APPDATA_ROOT"/dozzle
read -rp 'Username: ' user
read -rsp 'Password: ' password
echo
printf '%s\n' "$password" |
  docker compose run --rm --no-deps -T dozzle generate "$user" \
  > "$APPDATA_ROOT"/dozzle/users.yml
unset password
docker compose restart dozzle
```

Open `https://dozzle.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and sign in.

## Dashboard

Requires [Private tracker ratio](#private-tracker-ratio), [Beszel](#beszel)
and [Uptime Kuma](#uptime-kuma).

The Dashboard, `services/dashboard`, is the start page of the Admin, on the
local network only, with no sign-in. A strip on top gives the time and the Host:
its CPU, memory, disk reads and writes per second, temperature, network, the
space used on its data disk and its uptime, in boxes of one width. Under it, one table lists every service, grouped in sections that tell how many
need a look. A row gives the state, the link, the live figures of the service,
its CPU and memory, from green to red as they grow, its uptime, from green to
red as it drops, and, for a service with the `dashboard.switchable` label, a
restart and a power button, through its own socket proxy. A service shut down
stays off through deploys and reboots: its `cd.doco.deployment.autostart` label
tells doco-cd to leave it as it is, and the Dashboard starts any switchable
service a deploy creates without starting. A row with a list, such as the
next days of Sonarr, unfolds. The rail on the
right shows what plays on Jellyfin and its latest additions, the Requests
waiting in Seerr with buttons to approve or decline them, the torrents of
qBittorrent, the artists, albums and tracks in the Library of Aurral and its
downloads with a switch to pause them, each indexer,
proxy and download client of Prowlarr, Radarr and Sonarr as on, off, failing or
paused by ratio with their health warnings, and buttons to turn an indexer or a
download client on or off and to retry a failing one. The curves of qBittorrent
and the lists of Prowlarr, Radarr and Sonarr are folded until a click on their
title. The dot of a section of the rail shows the worst state between its
service and its lines, the folded ones included: red when a line is failing,
orange when one is paused by ratio, grey when one is off or unknown, green
otherwise. A warning that only says
every download client or every indexer is off counts as no trouble, since a
switch turned them off. The Pull requests, the Farm, one section per tracker,
the Health and Last night follow the table, all folded by default but those of
the trackers and Last night.

Last night lists the nightly tasks of [Scheduled tasks](#scheduled-tasks), from
midnight on, with the time each ran and how long it took, or Failed with the error,
Missed when it did not run, Later before its time and Not due for a scrub
TrueNAS skipped. Until 1:00 it shows the night before. It reads the last run of
each task of Jellyfin, Radarr, Sonarr and Prowlarr in their API, the archives
of the [backup](#backup), the logs of Seerr, Kavita and policy, and the
snapshots and scrubs of TrueNAS through `http://ups:8000/night` of the
[UPS](#ups) service, every five minutes. A task logged by a container created
after its time reads Unknown, since its logs went with the old container.
On a phone, the strip shows two boxes a row, and each service puts its figures,
CPU, memory and traffic on lines under its name. The uptimes stay off the phone,
in the strip and in the rows.
The Dashboard serves its own font, IBM Plex Sans, under the SIL Open Font License. It installs as a web app: the install button of
the address bar in Chrome or Edge, "Add to Home screen" on Android, Share then
"Add to Home Screen" on an iPhone.

Each row comes from the `dashboard.*` labels of its service in its
`compose.yaml`, which hold no key. The Dashboard reads the keys from `.env` and
calls the APIs itself, so no key ever reaches the browser. `scripts/check.sh verify`
checks that it mounts neither the Media tree nor the torrents tree. The old name
`https://homepage.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` redirects to it.

### API keys of the Dashboard

Most keys are already in `.env` from the sections of their service. Add the
others, then restart doco-cd to apply `.env`:

- Jellyfin, `JELLYFIN_API_KEY`: Dashboard > Advanced > API Keys, click "+" and
  name it `Dashboard`
- Seerr, `SEERR_API_KEY`: Settings > General, "API Key"
- qBittorrent, `QBITTORRENT_API_KEY`: Tools > Options > WebUI > Authentication,
  generate the API key
- Gluetun, `GLUETUN_API_KEY`: generated, as below
- Prowlarr, `PROWLARR_API_KEY`: set in [Prowlarr](#prowlarr)
- Radarr, `RADARR_API_KEY`: set in [Radarr](#radarr)
- Sonarr, `SONARR_API_KEY`: set in [Sonarr](#sonarr)
- slskd, `SLSKD_API_KEY`: set in [slskd](#slskd)
- Aurral, `AURRAL_API_KEY`: already set for [policy](#policy)
- Bazarr and Tdarr, left empty while they are [On hold](#on-hold). Once back:
  `BAZARR_API_KEY` from Settings > General > Security in Bazarr, and
  `TDARR_API_KEY` as set in [Tdarr](#tdarr)
- Beszel, `BESZEL_EMAIL` and `BESZEL_PASSWORD`: set in [Beszel](#beszel)

```sh
docker restart doco-cd
```

### Gluetun

The control server of Gluetun refuses every request until it is given a key. Set
`GLUETUN_API_KEY` to a new key:

```bash
openssl rand -hex 24
```

At each start, Gluetun allows that key on one route only, `GET /v1/publicip/ip`,
which gives the public IP and the country of the VPN. The key cannot stop the
VPN nor read its settings.

### Dashboard and Uptime Kuma

The Uptime Kuma card counts the services up and down from a status page. In
Uptime Kuma, Status Pages, click "New Status Page", enter `NAS` as the name and
`nas` as the slug, add every monitor, and save. A monitor AutoKuma adds later,
for a new service, goes on the status page by hand too. The status page is
reachable on the lan name of Uptime Kuma without a login, so any device of the
local network can read it. The uptime of each card comes from the monitor of the
same name, and a service without a monitor shows none.

### Open

Open `https://dashboard.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. A card whose service
is down, or whose key is wrong, keeps its shape and says why in place of its
figures.

## Backup

Requires [Observation](#observation).

The settings made in the web UIs of the services live in the appdata root,
outside git. The backup service,
[docker-volume-backup](https://offen.github.io/docker-volume-backup/), archives
the whole appdata root every night, at the time listed in
[Scheduled tasks](#scheduled-tasks), into `BACKUP_ROOT`, a dataset of its
own, and deletes the archives older than 30 days. A failed backup sends an alert
to the [Discord alerts](#discord-alerts) channel. What a service rebuilds on its
own stays out of the archive, since keeping it would take gigabytes per archive:

- the caches of Jellyfin, LazyLibrarian and Tdarr, and the logs of Caddy and
  Tdarr,
- the images of Jellyfin in `data/metadata` and the `MediaCover` of Radarr and
  Sonarr, fetched again at the next library scan or refresh,
- the `resources` of Recyclarr, the copy of the guides it clones again at its
  next sync,
- the `backups` of Kavita, the archive Kavita writes of itself every week,
  about 2 GB each, which this backup already holds the content of. policy has
  Kavita keep the last three.

The `settings.old.json` of Seerr stays out too: Seerr writes it again at each
start, and it holds a second copy of the API keys that `settings.json` already
brings. The covers of Kavita stay in, since a cover the Admin chose by hand
cannot be rebuilt. TrueNAS also snapshots the appdata and data datasets every
night, as [Scheduled tasks](#scheduled-tasks) lists. No copy leaves the NAS for
now, so a lost pool takes the archives and the snapshots with it. restic or
Borg can add a copy elsewhere, and the replication of TrueNAS can replace the
service.

A service whose database could be copied mid-write is stopped during the backup,
and started again once the archive is written. It carries the label
`docker-volume-backup.stop-during-backup: "true"` in its `compose.yaml`. Uptime
Kuma carries it too, so the services stopped for the night send no alert. A
service slower to start than Uptime Kuma, such as Jellyfin, can still send one
as it comes back. doco-cd carries it as well: running, it would see the stopped
services, start them again mid-backup, and restart the services the load of the
backup turns unhealthy, such as Gluetun. The backup stops the services one by
one, which takes minutes, so doco-cd does not poll in that hour either: a poll
before its own turn to stop would start the first ones again, Uptime Kuma
included, which then alerts on every stopped service. The image of doco-cd sets
`TZ` to UTC, so its `compose.yaml` points `TZ` at the time of the Host. `cargo test`
checks that every service with an appdata folder either carries the label or is
listed in `tests/repo/src/backup.rs` as one that keeps running.

The backup service mounts the appdata root read-only, and the Docker socket,
without the proxy, to stop and start the services. `scripts/check.sh verify` checks
that it cannot write to the appdata and that `BACKUP_ROOT` is on another dataset
than the data and appdata roots.

The [Dashboard](#dashboard) lists `BACKUP_ROOT` read-only, so its Backup row
keeps the time of the last archive when the logs of the backup service start
over, and turns to Missed when no archive came for more than a day. Give the
Apps group the right to list the folder, and keep it on the new archives:

```bash
. <(grep -E '^(BACKUP_ROOT|PGID)=' .env)
sudo chgrp -R "$PGID" "$BACKUP_ROOT"
sudo chmod 2750 "$BACKUP_ROOT"
```

### First archive

Run a backup now, then check that its archive is there:

```bash
. <(grep '^BACKUP_ROOT=' .env)
docker exec backup backup
ls -lh "$BACKUP_ROOT"
```

### Restore a service

Each archive holds the appdata root under `/backup/appdata`, with the leading
slash, and keeps the owners of the files. Pick an archive, stop doco-cd so that
it does not start the service again, stop the service, set its folder aside,
extract it from the archive, and start both again. With Radarr:

```bash
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT)=' .env)
ls "$BACKUP_ROOT"
archive="$BACKUP_ROOT"/appdata-2026-12-09T03-30-00.tar.gz
sudo docker stop doco-cd radarr
sudo mv "$APPDATA_ROOT"/radarr "$APPDATA_ROOT"/radarr.old
sudo tar -xzf "$archive" -C "$APPDATA_ROOT" --strip-components=2 /backup/appdata/radarr
sudo docker start radarr doco-cd
```

Once the service works again, delete `radarr.old`. Restore the services that
talk to each other, such as Radarr and Prowlarr, from the same archive.

### Test a restore

To check that an archive brings a service back without touching the running
one, extract its folder into a scratch place and start a copy of the service
from it, without network. With Radarr, the copy answers its API and lists as
many movies as the running Radarr:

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

The archive of 2026-12-09 passed: the copy started in under a minute and listed
the 216 movies of the running Radarr.

## Scheduled tasks

Every task that runs on its own on the NAS, from the Host to the services, in
the time zone of the Host and of `TZ`, Europe/Paris. The tasks that repeat
through the day come first, from the most frequent, then the tasks at a fixed
time, from midnight. The checks of health of the containers, of Uptime Kuma and
of Beszel stay out, as do the jobs of GitHub, such as Renovate and CodeQL,
which never run on the NAS.

The nightly tasks follow each other from 1:00 to about 6:00, five minutes or
more apart, so that none overlaps another. The [backup](#backup) stops most
services from 3:30 until its archive is written, by 3:40, so what reads the
apps comes after it, and Jellyfin scans its libraries before Intro Skipper,
the media segments and Seerr read them. A service that counts its interval from
its own start runs again at the time of day of its last run, and Jellyfin,
which forgets its last run at each restart, never reaches a 24 hour interval:
policy gives their daily tasks a fixed time, and starts the daily tasks of
Radarr, Sonarr and Prowlarr itself, which then count their next run from
there. Trickplay comes last, since many new files can keep it busy for hours.

The column Set in says where to change a task: the Host, a TrueNAS task under
Data Protection, a file of the repo, policy, which puts its value back every
night, or the settings of the service in its web UI.

| Time                                       | Task                                                                                                                      | What it does                                                                                                                                                                                            | Set in                                       |
| ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- |
| Every 5 seconds                            | [UPS](#ups)                                                                                                               | Reads the UPS, alerts on Discord and shuts the Host down on a low battery                                                                                                                               | `services/ups`                               |
| Every minute, but 3:00 to 4:00             | Poll of [doco-cd](#doco-cd)                                                                                               | Deploys `main` when it changed                                                                                                                                                                          | `services/doco-cd/compose.yaml`              |
| Every minute                               | Run of [ratio](#ratio)                                                                                                    | Reads the trackers and keeps the Farm                                                                                                                                                                   | `services/ratio`                             |
| Every minute                               | [Hidden items](#hidden-items) and health of Radarr, Sonarr and Prowlarr                                                   | policy hides the blocked items in Jellyfin and posts the [Alerts of Radarr, Sonarr and Prowlarr](#alerts-of-radarr-sonarr-and-prowlarr)                                                                 | `services/policy`                            |
| Every minute                               | Sync of [Trash proposals](#trash-proposals)                                                                               | policy tells Discord of each new title of "Corbeille" and deletes the approved ones                                                                                                                     | `services/policy`                            |
| Every minute                               | Refresh Monitored Downloads of Radarr and Sonarr                                                                          | Imports what qBittorrent finished                                                                                                                                                                       | Settings of Radarr and Sonarr                |
| Every minute                               | Download sync of Seerr                                                                                                    | Reads the progress of the downloads from Radarr and Sonarr                                                                                                                                              | Settings of Seerr                            |
| Every minute                               | Webhook Item Added and Item Deleted of Jellyfin                                                                           | Sends what the Webhook plugin queued                                                                                                                                                                    | Jellyfin, its own                            |
| Every minute                               | Refresh of the [Twitch drops bot](#games-on-discord)                                                                      | Offers on Discord each new game with drops                                                                                                                                                              | `services/twitch-drops-bot/src/main.rs`      |
| Every 3 minutes                            | [PR radar](#pr-radar)                                                                                                     | Reads the pull requests of the repo                                                                                                                                                                     | `services/pr-radar`                          |
| Every 5 minutes                            | Import List Sync, Messaging Cleanup and Clear Expired Cache of Radarr, Sonarr and Prowlarr                                | Housekeeping of the queue and the cache                                                                                                                                                                 | Radarr, Sonarr and Prowlarr, their own       |
| Every 5 minutes                            | Recently added scan of Seerr                                                                                              | Marks as available what Jellyfin added                                                                                                                                                                  | Settings of Seerr                            |
| Every 5 minutes                            | Friend library sync of Aurral                                                                                             | Reads the libraries shared by friends                                                                                                                                                                   | Aurral, its own                              |
| Every 5 minutes                            | [Nyaa](#public-tracker) and `private` tags, and anime upgrade                                                             | policy tags the anime `nyaa-only` and the rest `private`, keeps `private` out of the anime tags of Seerr, and searches one anime episode of Sonarr below its cutoff                                     | `services/policy`                            |
| Every 10 minutes                           | RSS of [cross-seed](#cross-seed)                                                                                          | Adds each new torrent of the trackers that matches one of qBittorrent                                                                                                                                   | `services/cross-seed/config.js`              |
| Every 10 minutes                           | [Arrivals on Discord](#arrivals-on-discord)                                                                               | discord-posts announces the new items of the Library                                                                                                                                                    | `services/discord-posts`                     |
| Every 10 minutes                           | Scan of the downloads of LazyLibrarian                                                                                    | Imports the finished books                                                                                                                                                                              | Settings of LazyLibrarian                    |
| Every 10 minutes                           | `sysstat-collect.timer`                                                                                                   | Samples the load of the Host                                                                                                                                                                            | Host, systemd                                |
| Every 15 minutes                           | RSS Sync of Sonarr                                                                                                        | Reads the new releases of the indexers                                                                                                                                                                  | Settings of Sonarr                           |
| Every 15 minutes                           | Changes of [Recyclarr](#recyclarr)                                                                                        | The Dashboard posts on Discord what a nightly sync changed                                                                                                                                              | `services/dashboard`                         |
| Every 15 minutes                           | [Shelver](#shelver)                                                                                                       | policy files the new books and manga                                                                                                                                                                    | `services/policy`                            |
| Every 15 minutes                           | Review timeout, discovery, news and plugin schedules of Aurral                                                            | Upkeep of the pages of Aurral                                                                                                                                                                           | Aurral, its own                              |
| Every 20 minutes                           | RSS search of LazyLibrarian                                                                                               | Reads the new releases of the indexers                                                                                                                                                                  | Settings of LazyLibrarian                    |
| Every 30 minutes                           | RSS Sync of Radarr                                                                                                        | Reads the new releases of the indexers                                                                                                                                                                  | Settings of Radarr                           |
| Every 30 minutes                           | Import list sync and flow repair of Aurral                                                                                | Follows the lists and flows of Aurral                                                                                                                                                                   | Aurral, its own                              |
| Every hour, at :17                         | `cron.hourly`                                                                                                             | Runs the scripts of `/etc/cron.hourly`, none for now                                                                                                                                                    | Host, `/etc/crontab`                         |
| Every hour                                 | [Issues on Discord](#issues-on-discord)                                                                                   | discord-posts tells the Friends about their issues                                                                                                                                                      | `services/discord-posts`                     |
| Every hour                                 | [Farm board](#farm-board)                                                                                                 | The Dashboard edits the board of the day on Discord                                                                                                                                                     | `services/dashboard`                         |
| Every hour                                 | Missing tracks, quality upgrades, flows, sessions, history servers and qBittorrent cleanup of Aurral                      | Searches the missing tracks and upgrades, and tidies up                                                                                                                                                 | Aurral, its own                              |
| Every 2 hours                              | Wishlist of LazyLibrarian                                                                                                 | Reads the wishlists                                                                                                                                                                                     | Settings of LazyLibrarian                    |
| Every 3 hours                              | Update Scene Mapping of Sonarr                                                                                            | Reads the scene names of the shows                                                                                                                                                                      | Sonarr, its own                              |
| Every 6 hours                              | Check Health and update check of Radarr, Sonarr and Prowlarr                                                              | Checks the setup, and for a new version                                                                                                                                                                 | Radarr, Sonarr and Prowlarr, their own       |
| Every 6 hours                              | Application Indexer Sync of Prowlarr                                                                                      | Pushes the indexers to the apps of Prowlarr                                                                                                                                                             | Prowlarr, its own                            |
| Every 6 hours                              | Book and magazine search of LazyLibrarian                                                                                 | Searches the wanted books                                                                                                                                                                               | Settings of LazyLibrarian                    |
| Every 6 hours                              | Trending charts and yt-dlp update of Aurral                                                                               | Refreshes the charts and updates yt-dlp                                                                                                                                                                 | Aurral, its own                              |
| Every 8 hours                              | Pass of the [Credit](#credit)                                                                                             | ratio shares the upload and charges the downloads, the Dashboard edits the message on Discord                                                                                                           | `services/ratio`                             |
| Every 12 hours                             | Refresh Series of Sonarr                                                                                                  | Reads the new episodes of each show                                                                                                                                                                     | Sonarr, its own                              |
| Every 12 hours                             | slskd update check of Aurral                                                                                              | Checks for a new slskd                                                                                                                                                                                  | Aurral, its own                              |
| Every day, from the last run               | Search of [cross-seed](#cross-seed)                                                                                       | Searches again the recent torrents of qBittorrent                                                                                                                                                       | `services/cross-seed/config.js`              |
| Every day, from the last run               | Comic search, update check and totals of LazyLibrarian                                                                    | Searches the wanted comics                                                                                                                                                                              | Settings of LazyLibrarian                    |
| Every day, from the last run               | Inbox, update checks, shared playlists, release metadata, monitoring and top plays of Aurral                              | Refreshes the pages of Aurral                                                                                                                                                                           | Aurral, its own                              |
| Every day, 15 minutes after the boot       | `systemd-tmpfiles-clean.timer`                                                                                            | Deletes the old temporary files of the Host                                                                                                                                                             | Host, systemd                                |
| Every day, at a random time                | `man-db.timer`                                                                                                            | Rebuilds the index of the manual pages                                                                                                                                                                  | Host, systemd                                |
| Every 5 to 30 days                         | Authors, series, OpenLibrary dump, backup and cache of LazyLibrarian                                                      | Refreshes the authors and series, and backs up its database                                                                                                                                             | Settings of LazyLibrarian                    |
| Every week, from the last run              | Backup of Radarr, Sonarr and Prowlarr                                                                                     | Each writes a zip of its database into its appdata                                                                                                                                                      | Radarr, Sonarr and Prowlarr, their own       |
| 0:00                                       | `logrotate.timer` and `dpkg-db-backup.timer`                                                                              | Rotates the logs of the Host and backs up its package database                                                                                                                                          | Host, systemd                                |
| 0:00                                       | Sync of [Recyclarr](#recyclarr)                                                                                           | Writes the quality profiles, custom formats and sizes of Radarr and Sonarr                                                                                                                              | `services/recyclarr/compose.yaml`            |
| 0:00                                       | Cleanup of Kavita                                                                                                         | Cleans the cache and the old backups                                                                                                                                                                    | Kavita, its own                              |
| 0:00                                       | [Issues on Discord](#issues-on-discord)                                                                                   | discord-posts posts the open issues anew                                                                                                                                                                | `services/discord-posts`                     |
| Monday at 0:00                             | Backup of Kavita                                                                                                          | Writes a zip of its database into its appdata, the last three kept                                                                                                                                      | policy sets it weekly, Kavita picks the time |
| 0:07                                       | `sysstat-summary.timer`                                                                                                   | Sums up the load of the day                                                                                                                                                                             | Host, systemd                                |
| 0:30                                       | [Discord messages](#discord-messages)                                                                                     | discord-posts publishes the messages again                                                                                                                                                              | `services/discord-posts`                     |
| Monday, from 0:00 to 1:40                  | `fstrim.timer`                                                                                                            | Trims the filesystems the Host mounts                                                                                                                                                                   | Host, systemd                                |
| 1:00                                       | Daily tasks of Radarr, Sonarr and Prowlarr                                                                                | policy starts Refresh Movie, Refresh Collections, Housekeeping and Clean Up Recycle Bin of Radarr, the last two of Sonarr, and Clean Up History, Housekeeping and Indexer Definition Update of Prowlarr | `services/policy`                            |
| 1:10                                       | Download sync reset of Seerr                                                                                              | Starts the download sync over                                                                                                                                                                           | policy                                       |
| 1:30                                       | Profile images of LDAP, audio normalization, lyrics, subtitles, plugin updates and cleaning of the transcodes of Jellyfin | Fetches what the new items lack, updates the plugins and deletes the old transcodes                                                                                                                     | policy                                       |
| Monday at 1:30                             | Upcoming and missing episodes of Jellyfin                                                                                 | Reads the upcoming episodes from TheMovieDb                                                                                                                                                             | policy                                       |
| 1:40, on the 1st, 8th, 15th, 22nd and 29th | Blocklisted tags of Seerr                                                                                                 | Hides the items with a blocked tag                                                                                                                                                                      | policy                                       |
| Sunday at 1:45                             | Scrub of `tank`                                                                                                           | Reads every block of the pool, about half an hour, when the last scrub is 35 days old                                                                                                                   | TrueNAS, Scrub Tasks                         |
| Monday at 1:50                             | Refresh of the people of Jellyfin                                                                                         | Refreshes the actors and crews, about 25 minutes                                                                                                                                                        | policy                                       |
| 2:27                                       | `update.download`                                                                                                         | Downloads the next version of TrueNAS, without installing it                                                                                                                                            | TrueNAS, `/etc/cron.d/middlewared`           |
| 3:00                                       | Snapshots of `tank/appdata` and `tank/data`                                                                               | Recursive, kept two weeks                                                                                                                                                                               | TrueNAS, Periodic Snapshot Tasks             |
| Sunday at 3:10                             | `e2scrub_all.timer`                                                                                                       | Checks the ext4 volumes of LVM                                                                                                                                                                          | Host, systemd                                |
| 3:20                                       | SmartLists backup of Jellyfin                                                                                             | Backs up the smart lists                                                                                                                                                                                | policy                                       |
| 3:30                                       | [Backup](#backup)                                                                                                         | Archives the appdata, stopping most services                                                                                                                                                            | `services/backup/compose.yaml`               |
| 3:30                                       | `directoryservices.cache_refresh`                                                                                         | Refreshes the cache of the directory services of TrueNAS                                                                                                                                                | TrueNAS, `/etc/cron.d/middlewared`           |
| 3:45                                       | `config.backup`                                                                                                           | Backs up the configuration of TrueNAS                                                                                                                                                                   | TrueNAS, `/etc/cron.d/middlewared`           |
| 3:45                                       | Scrub of `boot-pool`                                                                                                      | Runs when the last scrub is 7 days old                                                                                                                                                                  | TrueNAS, `/etc/cron.d/middlewared`           |
| 3:50                                       | Scan of [Kavita](#kavita)                                                                                                 | Scans the libraries                                                                                                                                                                                     | policy                                       |
| 4:00                                       | CBL sync of Kavita                                                                                                        | Reads the reading lists                                                                                                                                                                                 | Kavita, its own                              |
| 4:05                                       | Scan of the libraries of Jellyfin                                                                                         | Reads the new and changed files                                                                                                                                                                         | policy                                       |
| 4:10                                       | Check for metadata updates of Jellyfin                                                                                    | Refreshes the metadata that changed                                                                                                                                                                     | policy                                       |
| 4:15                                       | Detect and Analyze Media Segments of [Intro Skipper](#intro-skipper)                                                      | Finds the intros and credits of the new files                                                                                                                                                           | policy                                       |
| 4:25                                       | Media segments of Jellyfin                                                                                                | Reads the segments Intro Skipper found                                                                                                                                                                  | policy                                       |
| 4:30                                       | Chapter images of Jellyfin                                                                                                | Extracts the images of the chapters                                                                                                                                                                     | policy                                       |
| 4:45                                       | Pass of [policy](#policy)                                                                                                 | Puts back the settings, keeps the [Idle Accounts](#idle-accounts), then searches the missing items of Radarr and Sonarr                                                                                 | `services/policy`                            |
| 4:55                                       | Radarr scan of Seerr                                                                                                      | Reads the movies of Radarr                                                                                                                                                                              | policy                                       |
| 5:00                                       | Sonarr scan of Seerr                                                                                                      | Reads the shows of Sonarr                                                                                                                                                                               | policy                                       |
| 5:05                                       | Jellyfin full scan of Seerr                                                                                               | Reads the whole Library of Jellyfin                                                                                                                                                                     | policy                                       |
| 5:10                                       | Availability sync of Seerr                                                                                                | Marks as gone what left the Library                                                                                                                                                                     | policy                                       |
| 5:15                                       | Image cache cleanup of Seerr                                                                                              | Deletes the old cached images                                                                                                                                                                           | policy                                       |
| 5:20                                       | Cleaning of the cache, logs and activity, and sign-out of the idle devices of Jellyfin                                    | Deletes the old files and entries, signs out the devices idle for 30 days                                                                                                                               | policy                                       |
| 5:25                                       | Optimization of the database of Jellyfin                                                                                  | Compacts the database                                                                                                                                                                                   | policy                                       |
| 5:30                                       | Trickplay images of Jellyfin                                                                                              | Draws the images of the seek bar of the new files, the longest task                                                                                                                                     | policy                                       |
| Sunday at 5:30                             | SmartLists cleanup of Jellyfin                                                                                            | Cleans up the smart lists                                                                                                                                                                               | policy                                       |
| 6:25                                       | `cron.daily`                                                                                                              | Runs `/etc/cron.daily/logrotate`, which does nothing under systemd                                                                                                                                      | Host, `/etc/crontab`                         |
| Sunday at 6:47                             | `cron.weekly`                                                                                                             | Runs the scripts of `/etc/cron.weekly`, none for now                                                                                                                                                    | Host, `/etc/crontab`                         |
| 6:52, on the 1st                           | `cron.monthly`                                                                                                            | Runs the scripts of `/etc/cron.monthly`, none for now                                                                                                                                                   | Host, `/etc/crontab`                         |

## UPS

Requires [Discord alerts](#discord-alerts) and [Dashboard](#dashboard).

The Host runs on a UGREEN US3000 plugged in over USB. The NUT of TrueNAS does
not know it: its generic driver reads the UPS as on battery while on mains, and
the UPS service of TrueNAS would then shut the Host down within a minute. Leave
that service off.

The `ups` service, `services/ups`, written in Rust, reads the UPS itself every
5 seconds, through the HID feature reports of its USB device: mains present, the
low battery flag, the charge and the runtime. It needs no driver and
no privilege, only the USB device nodes, opened through `device_cgroup_rules`.
It then:

- posts to the [Discord alerts](#discord-alerts) channel when the mains goes
  away, comes back, or the battery runs low,
- on battery, once the charge reaches `UPS_SHUTDOWN_CHARGE`, 50 % by default,
  or the UPS raises its low battery flag, signs in to the JSON-RPC API of
  TrueNAS with `TRUENAS_API_KEY` and shuts the Host down cleanly,
- serves `http://ups:8000/status` as JSON, which the UPS row of the Dashboard
  shows, and `/health`, which Uptime Kuma watches and which fails once the UPS
  has not been read for 30 seconds,
- serves `/night`, the last run of each snapshot task and of the scrub of each
  pool, read with the same key, for Last night on the [Dashboard](#dashboard).

1. In TrueNAS, top right user menu > My API Keys, add a key named
   `ups-shutdown` and set it as `TRUENAS_API_KEY` in `.env`.
2. If the UPS is another model, set `UPS_VENDOR_ID` to its vendor ID, as
   `lsusb` shows it on the Host. The reports read are those of the HID Power
   Device class, which most USB UPS share.
3. Restart doco-cd to apply `.env`, then check the UPS row of the Dashboard:
   Power reads Mains and Battery the charge.
4. Unplug the UPS from the wall for a minute: the Discord alerts channel gets
   the outage, the row reads Battery, and both come back when it is plugged in
   again.

## Verify the NAS

Requires [Domain](#domain) and [qBittorrent](#qbittorrent).

Run the verification from the Clone, on `main` without local changes:

```sh
sudo sh scripts/check.sh verify
```

It runs from the image of the check tool, in its `verify` profile, on the
network of the Host, with the Docker socket to restart containers and the Clone
mounted read-only. It checks
the NAS from the outside and prints one line per promise, for the services
`compose.yaml` includes. To prove the kill switch, it cuts the VPN for
a few seconds and then restarts Gluetun, qBittorrent and slskd. A failing line
names the service that broke it, and the command exits with an error if any
check fails.

The command ends with the public addresses to test yourself. Open each one on a
phone on 4G with wifi off: it must load over HTTPS without a certificate
warning.

## Check the Automation stack

Requires [Prowlarr](#prowlarr), [Radarr](#radarr) and [Sonarr](#sonarr).

`scripts/check.sh` reports the state of Radarr, Sonarr or LazyLibrarian as one
JSON report: health, queue, missing items, failed downloads, indexers, download
client, free space and the warnings of the last 24 hours, with the state of
Prowlarr, ratio, Gluetun and qBittorrent upstream. Each finding comes ranked
high, medium or low, and a key written in clear in the logs is one of them.
Run it from the Clone, on `main` without local changes:

```sh
sudo sh scripts/check.sh radarr
```

It pulls the image of `services/check` that the CI builds, a Rust tool that
runs once in the internal zone with the API keys of `.env`. The tool gathers its
own facts: the state, health, mounts and logs of the containers through
`check-socket-proxy`, which only reads, and the databases of Radarr, Sonarr,
Jellyfin and Aurral and the Clone from read-only mounts. It refuses to run
unless the Clone is on `main` without local changes, a check that
`CHECK_ANY_BRANCH=1` skips. `CHECK_ENV_FILE` points `check.sh` at another
`.env`.
`sudo sh scripts/check.sh api <app> <METHOD> <path>` sends one request to the
API of Radarr, Sonarr, Prowlarr, LazyLibrarian, Aurral or Seerr with its key, or of
`discord-posts` or `ratio`, which need none, and prints the reply with every key masked.
doco-cd never deploys the tool: its compose file stays out of `compose.yaml`.

The `checkup` CLI tool runs it over SSH, shows each library as tables, offers
searches of what is missing, traces each real problem to its cause and proposes
the fixes. A search or a fix runs once the Admin agrees. `docs/agents/nas-access.md`
sets out the SSH access it needs.

`sudo sh scripts/check.sh nas` reports the health of the whole NAS instead, and
its Leftovers with the space each one frees. Its facts come from the Host, ZFS
included, so `check.sh` hands `nas`, `farm` and `clean-nas` to
`scripts/nas.sh`, which reads them there and feeds them to the tool. `check.sh clean-nas` deletes the
groups of Leftovers it is given, among `docker`, `temporary`, `recycled` and
`backups`. The skill `check-nas` shows both, and deletes what the Admin ticks.

`sudo sh scripts/check.sh farm` reports the Farm: the Account ratio of each
Tracker against its Ratio floor, its Seed count, the room left in the disk budget
and the torrents at risk of a Hit and run. Such a torrent was downloaded from its
Tracker and is short of the Seeding goal in the Prowlarr definition of that
Tracker, the seeding time when there is one, else the ratio. A cross-seed
downloaded nothing, so it is never at risk. The skill `check-farm` shows the
report, and flips a Switch only once the Admin agrees.

`checkup cross-seed` reads the database and the logs of cross-seed over
the same SSH access, and shows its progress on each private tracker.

`tools/checkup` does the same by hand, without an agent, from the machine of
the Admin over the same SSH access. It prints the state of one app as tables,
then lists the actions that fit and runs only the one the Admin picks:

```sh
cargo run -q -p checkup -- radarr
cargo run -q -p checkup -- sonarr
cargo run -q -p checkup -- cross-seed
cargo run -q -p checkup -- lazylibrarian
cargo run -q -p checkup -- aurral
cargo run -q -p checkup -- seerr
cargo run -q -p checkup -- nas
cargo run -q -p checkup -- farm
cargo run -q -p checkup -- all
```

For Radarr and Sonarr it offers a search of the ten oldest missing items, of one
series, or a bulk search, one bulk at a time, and lists what is unmonitored:
movies, series, and seasons of monitored series. For Seerr it takes each season
of a partially available series and tells from Sonarr why it is short: complete
in Sonarr while Seerr is behind, episodes missing, requested but unmonitored,
still airing, not aired yet, or not requested. It offers a Jellyfin rescan in
Seerr, a search of the seasons missing episodes, and to monitor and search the
requested seasons. For cross-seed it offers its
search, the deletion of its dead ends, and a restart when qBittorrent keeps
refusing it. For LazyLibrarian it searches wanted books. For Aurral it repairs
broken files, cleans slskd leftovers, searches missing and failed tracks, and
upgrades lossy tracks. For NAS it shows health and offers to clean leftovers.
For Farm it shows tracker ratios, disk budget, hit-and-run torrents, and offers
to flip switches.

## On hold

These services stay in the repo with their setup, but the NAS runs none of them
until it has a use for them. Their lines are commented out in `compose.yaml`,
their keys sit empty at the end of `.env`, so policy and the Dashboard leave
them alone, and the [Architecture](#architecture) draws them dashed.

Their lan names stay in Caddy: `bazarr` and `tdarr`, under `.lan.<DOMAIN>`, so
each one is reachable again as soon as it runs.

To bring one back, uncomment its line in `compose.yaml`, fill its keys in
`.env`, and restart doco-cd:

```sh
docker restart doco-cd
```

Then follow its section below.

### Tdarr

Requires [Radarr](#radarr) and [Sonarr](#sonarr).

Tdarr normalises every video of the Library to MKV H265 within 1920x1080, one
compact format that most devices play directly, offline on a phone included. MP4
holds subtitles and several audio tracks poorly, and H264 makes much larger
files. Unmanic or FileFlows can replace it. It sees only the movies, shows and
anime folders, under the same paths as Radarr and Sonarr, and never the torrents
tree. It writes each new file beside the original, then swaps it in, so the
hardlink to a seeding torrent breaks and the torrent keeps its own data: the
video then takes its space twice while its torrent seeds. Its work files go to
`<APPDATA_ROOT>/tdarr/cache`.

The flow, `services/tdarr/flow.json`, picks the tracks of each file, embeds the
subtitle files of Bazarr, replaces the original as MKV and asks Radarr or Sonarr
to rescan its folder, following the rules of [Languages](#languages).

#### Login of Tdarr

1. In `.env`, set `TDARR_API_KEY` before the first start of Tdarr, to `tapi_`
   followed by random letters and digits:

   ```bash
   echo "tapi_$(openssl rand -hex 16)"
   ```

2. Start Tdarr with `docker restart doco-cd`. It creates the `admin` login with
   that key as its password, and its internal node connects with the same key.
3. Open `https://tdarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on the
   local network and sign in with `admin` and the key.
4. In Tools > Account, click "Change Password" and set a strong password,
   distinct from the other tools, stored in your password manager. The key keeps
   working for the node.

#### Flow

Tdarr keeps its flows in its own database, so the repo holds the flow as an
export.

1. In Flows, click "Import JSON Flow Template", paste the content of
   `services/tdarr/flow.json`, and create the flow.
2. After pulling a change to `services/tdarr/flow.json`, import it again and
   pick "Update Existing Flow".

#### Libraries of Tdarr

In Libraries, click "Library +" once per folder:

| Library | Source               |
| ------- | -------------------- |
| Movies  | `/data/media/movies` |
| Shows   | `/data/media/shows`  |
| Anime   | `/data/media/anime`  |

For each library:

1. In Source, enter the folder, check "Folder Watch", and leave "Hold Files
   After Scanning" checked so a file still being copied by Radarr or Sonarr
   waits before it is processed.
2. In Transcode Cache, enter `/temp`.
3. In Transcode, pick "Flows" and the `Jellynas normalise to MKV H265 1080p`
   flow.
4. Leave the output folder empty, so each file is replaced in place.

#### Node

On the home page, the internal node starts with one transcode and one health
check CPU worker. Raise the transcode workers if the machine has cores to spare,
each one encodes a file at a time.

### Bazarr

Requires [Recyclarr](#recyclarr) and [Tdarr](#tdarr).

Bazarr finds the subtitles for watching in the original audio. It learns about
each file from Radarr and Sonarr, then saves the subtitles next to it in the
Library, where Tdarr embeds them into the video and deletes the subtitle files.
It sees only the movies, shows and anime folders, under the same paths as Radarr
and Sonarr, so no path mapping is needed. Jellyfin can also fetch subtitles on
demand with its OpenSubtitles plugin, without embedding them.

#### Login of Bazarr

1. Open `https://bazarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from a browser on the
   local network.
2. In Settings > General > Security, set "Authentication" to "Form", enter a
   username and a strong password, distinct from the other tools, stored in your
   password manager, and save.

#### Languages

Every work in a foreign language, anime included, gets French and English
subtitles, and a French original work gets none. Subtitles only serve to watch
in the original audio. They are embedded in the video rather than left beside
it, and only Tdarr writes the file, so Bazarr and Tdarr never rewrite the same
video.

Sonarr and Radarr tag each French original work so that Bazarr leaves it out. In
Settings > Tags of Sonarr, click "+" under Auto Tagging, name the rule `French
original`, check "Remove Tags Automatically", enter `french-original` as the
tag, add the condition "Original Language is French", and save. Do the same in
Radarr. Each work gets its tag at its next refresh, or right away with "Update
All" in Series and in Movies.

Then in Bazarr, Settings > Languages:

1. Add French and English to "Languages Filter".
2. Under "Languages Profile", click "Add New Profile", name it `French and
English`, add French and English, and save the profile.
3. Check "Series" and "Movies" under "Tag-Based Automatic Language Profile
   Selection", and enter `french-original` under "Remove Profile Tags".
4. Under "Default Language Profiles For Newly Added Shows", check "Series" and
   "Movies" and pick `French and English` for both, then save.

A subtitle track already inside the file counts as found, so a `MULTi` release
with French subtitles needs no download.

#### Providers

In Settings > Providers, click "+" for each provider, fill in what it asks for,
and save:

| Provider          | Sign-up                                                                                         | Covers                                        |
| ----------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------- |
| OpenSubtitles.com | Free account on [opensubtitles.com](https://www.opensubtitles.com), with a daily download limit | Movies and shows, the widest French catalogue |
| Podnapisi         | None                                                                                            | Movies and shows                              |
| Gestdown          | None                                                                                            | Shows, from the Addic7ed catalogue            |

#### Sonarr and Radarr

1. In Settings > Sonarr, check "Enabled", enter `sonarr` as the address and
   `8989` as the port, paste the Sonarr API key, click "Test", then "Save".
2. In Settings > Radarr, check "Enabled", enter `radarr` as the address and
   `7878` as the port, paste the Radarr API key, click "Test", then "Save".

Bazarr then lists every show and movie, picks the profile of each from its tags
at every sync, and searches subtitles for each new file.

#### Anime on an older NAS

A NAS set up before anime got French and English subtitles still gives them
French and Japanese ones. To switch it:

1. In Settings > Tags of Sonarr and of Radarr, delete the `Anime` rule under
   Auto Tagging. Then in Series of Sonarr, click "Select Series", select every
   anime, click "Set Tags" at the bottom, pick `anime`, choose "Remove", and
   apply. Do the same in Movies of Radarr. Back in Settings > Tags, delete the
   `anime` tag, now unused.
2. In Bazarr, Settings > Languages, delete the `French and Japanese` profile,
   remove Japanese from "Languages Filter", and save. No work carries the
   `anime` tag any more, so no sync gives it back that profile.
3. In Series, click "Mass Edit", select every anime, pick `French and English`
   as the profile, and save. Do the same in Movies for every anime movie.
4. In Settings > Providers, delete Jimaku.cc. In the Metadata tab, delete AniDB,
   and save.
5. Import `services/tdarr/flow.json` again in Tdarr, as [Tdarr](#tdarr)
   describes.

#### Subtitles embedded by Tdarr

The Library holds no subtitle file: Tdarr embeds each one into its video, so a
Friend who downloads a video gets its subtitles. A subtitle that Bazarr finds
after Tdarr has processed the video stays out of it until the video goes
through Tdarr again. In Settings > Subtitles:

1. Under "Embedded Subtitles", leave "Use Embedded Subtitles" checked, so an
   embedded track counts as found and is never downloaded again.
2. Under "Upgrading Subtitles", uncheck "Upgrade Previously Downloaded
   Subtitles". An upgrade would add a second track of the same language to the
   video.
3. Under "Post-Processing", leave "Custom Post-Processing" unchecked.
4. Save.

## Contributing

Before committing to this repo, install [prek](https://github.com/j178/prek),
for example with `winget install j178.Prek` or `cargo install prek`, then
enable its hooks:

```sh
npm ci
prek install
```

Every commit then goes through the hooks of `.pre-commit-config.yaml`: gitleaks
refuses a secret, the formatters fix the changed files, and the linters refuse
an error. When a formatter changes a file, add it again and commit.
