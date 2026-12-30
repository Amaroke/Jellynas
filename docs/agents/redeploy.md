# Redeploy

What an agent needs to rebuild the NAS. The code says how each service runs. This page
holds only what the code cannot say: the host, the secrets, and the clicks inside the
web pages of the apps. Run every command on the NAS as in [nas-access.md](nas-access.md),
but with `sudo bash -s`: the blocks use process substitution and brace expansion, which
`sh` lacks.

Two paths:

- **Restore**: the archives of `BACKUP_ROOT` and the old `.env` exist. Every click below
  is already inside `appdata`. Do the host, put `.env` back, extract, deploy. Done.
- **From nothing**: no archive. Do every stage in order.

Ask the Admin for anything only they hold: `.env`, the keys of OVH, the VPN, the
Discord ids, the passwords of the Friends.

## The services

| Group      | Services                                                                                          |
| ---------- | ------------------------------------------------------------------------------------------------- |
| Door       | `caddy`                                                                                           |
| Accounts   | `lldap`, `authelia`                                                                               |
| Watch      | `jellyfin`, `seerr`, `sagas`                                                                      |
| Music      | `aurral`, `aurral-guard`, `slskd`, `music-bot`                                                    |
| Books      | `kavita`, `lazylibrarian`                                                                         |
| Download   | `gluetun`, `qbittorrent`, `prowlarr`, `flaresolverr`, `radarr`, `sonarr`, `recyclarr`             |
| Farm       | `ratio`, `cross-seed`, `admin-bot`                                                                |
| Discord    | `discord-posts`, `twitch-drops-miner`, `twitch-drops-bot`                                         |
| Watch over | `beszel`, `beszel-agent`, `beszel-systems`, `uptime-kuma`, `autokuma`, `dozzle`, `ups`            |
| Docker     | `socket-proxy`, `dashboard-socket-proxy`, `uptime-kuma-socket-proxy`, `dozzle-socket-proxy`       |
| Upkeep     | `policy`, `dashboard`, `backup`, `doco-cd`                                                        |
| By hand    | `check`, `repair`, `verify` and `check-socket-proxy`, run by `scripts/check.sh`, never by doco-cd |

## 1. Host

TrueNAS SCALE, x86-64, pool `tank`, Intel GPU for Jellyfin.

- Four datasets with the "Apps" preset, owned by `apps` (568): `data`, `appdata`,
  `backup`, `jellynas`. No child dataset under `data`: imports are hardlinks.
- Apps > Configure, pick the pool. That starts Docker.
- The Clone:

  ```sh
  git clone https://github.com/Amaroke/Jellynas.git /mnt/tank/jellynas
  git config --global --add safe.directory /mnt/tank/jellynas
  ```

- Swap, now and at each boot:

  ```sh
  sh /mnt/tank/jellynas/scripts/zram.sh
  midclt call initshutdownscript.create '{"type": "COMMAND", "command": "sh /mnt/tank/jellynas/scripts/zram.sh", "when": "POSTINIT", "enabled": true, "timeout": 30, "comment": "zram swap"}'
  ```

- Data Protection > Periodic Snapshot Tasks: `data` and `appdata`, 3:00, recursive,
  two weeks.
- System > Services: UPS service off. My API Keys: one key for `TRUENAS_API_KEY`.
- Fixed LAN IP. Router forwards `CADDY_HTTPS_PORT` TCP to it, same number both sides.

## 2. .env and folders

`.env` sits at the root of the Clone, mode 600. Restore: put the Admin's copy back. From
nothing: copy `.env.example`, whose comments say what each variable is. Empty means off
or default. A value with a space takes double quotes. Fill a block when its stage
comes, then `docker restart doco-cd` applies it.

```sh
cd /mnt/tank/jellynas
. <(grep -E '^(DATA_ROOT|APPDATA_ROOT|BACKUP_ROOT|PUID|PGID)=' .env)
mkdir -p "$BACKUP_ROOT" \
  "$DATA_ROOT"/torrents/{farm,cross-seed} \
  "$DATA_ROOT"/torrents/soulseek/{downloads,incomplete} \
  "$DATA_ROOT"/media/{movies,shows,anime,music,aurral,books,manga,private} \
  "$DATA_ROOT"/media/{movies,shows}/.recycle \
  "$APPDATA_ROOT"/{seerr,lldap,authelia,aurral,recyclarr,cross-seed} \
  "$APPDATA_ROOT"/{ratio,discord-posts,slskd,policy,dashboard} \
  "$APPDATA_ROOT"/{twitch-drops-bot,admin-bot}
touch "$APPDATA_ROOT"/authelia/db.sqlite3
chown -R "$PUID:$PGID" "$DATA_ROOT" "$APPDATA_ROOT"
chgrp -R "$PGID" "$BACKUP_ROOT"
chmod 2750 "$BACKUP_ROOT"
docker compose config --quiet
```

`db.sqlite3` must be a file before `policy` starts, or Docker makes a folder of it.

**Restore** goes here, before doco-cd starts:

```sh
. <(grep -E '^(APPDATA_ROOT|BACKUP_ROOT)=' .env)
archive=$(ls -t "$BACKUP_ROOT"/appdata-*.tar.gz | head -1)
tar -xzf "$archive" -C "$APPDATA_ROOT" --strip-components=2 /backup/appdata
```

One service alone: stop `doco-cd` and the service, move its folder aside, extract
`/backup/appdata/<service>`, start both. Restore together what talks together: Radarr,
Sonarr and Prowlarr, or lldap and Authelia.

## 3. Domain

DNS at OVH. Caddy writes the public names and the certificate proofs itself.

- One manual record: `A` for `*.lan` to the LAN IP of the NAS.
- Keys from `eu.api.ovh.com/createToken`, unlimited, limited to `<DOMAIN>`: GET and POST
  `/domain/zone/<DOMAIN>/record`, GET PUT DELETE `/domain/zone/<DOMAIN>/record/*`, GET
  `/domain/zone/<DOMAIN>/soa`, POST `/domain/zone/<DOMAIN>/refresh`.
- `DOMAIN`, `LAN_SUBNET`, `CADDY_HTTPS_PORT` (not 443 on TrueNAS),
  `OVH_APPLICATION_KEY`, `OVH_APPLICATION_SECRET`, `OVH_CONSUMER_KEY`.

Public names: `jellyfin`, `seerr`, `aurral`, `kavita`, `auth`. Every other app is
`<name>.lan.<DOMAIN>`, refused outside `LAN_SUBNET`. Always with the port.

## 4. Deploy

```sh
docker compose -f services/doco-cd/compose.yaml up -d
```

doco-cd then follows `main` every minute, except 3:00 to 4:00. Never `docker compose up`
from the Clone. Recreate doco-cd by hand when its own image changes. Restore ends here:
wait for the deploy, then run the checks at the bottom.

From nothing, many services loop until the stages below give them their keys.

## 5. Accounts

Never change `LLDAP_KEY_SEED` or `AUTHELIA_STORAGE_ENCRYPTION_KEY` once set.

Each secret of the Accounts block of `.env` takes `openssl rand -hex 32`, except
`LLDAP_RATIO_PASSWORD`, which turns the Credit on: leave it empty, and skip the `ratio`
user of lldap, unless the Admin wants it. Then the keys
of Authelia, in `bash` from the Clone:

```sh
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

In lldap, as `admin` with `LLDAP_ADMIN_PASSWORD`. Emails end in `jellynas.invalid`:

| Create                  | Password                  | Groups                              |
| ----------------------- | ------------------------- | ----------------------------------- |
| group `jellynas_users`  |                           |                                     |
| group `jellynas_admins` |                           |                                     |
| user `authelia`         | `LLDAP_AUTHELIA_PASSWORD` | `lldap_strict_readonly`             |
| user `policy`           | `LLDAP_POLICY_PASSWORD`   | `lldap_admin`                       |
| user `ratio`            | `LLDAP_RATIO_PASSWORD`    | `lldap_strict_readonly`             |
| user `jellyfin`         | new, kept for Jellyfin    | `lldap_password_manager`            |
| the Admin               | theirs                    | `jellynas_users`, `jellynas_admins` |
| each Friend, and `test` | theirs                    | `jellynas_users`                    |

`policy` creates `jellynas_disabled`. The second factor code of Authelia lands in
`${APPDATA_ROOT}/authelia/notification.txt`.

## 6. Jellyfin

`policy` sets every server and Account setting, and stops at the first missing plugin.

- First user: the Admin, same username as in lldap.
- Libraries: Movies `/data/media/movies`, Shows `/data/media/shows`, Shows
  `/data/media/anime`. No artwork or metadata savers into the folders.
- Plugins: LDAP Authentication, Session Cleaner, Intro Skipper
  (`https://intro-skipper.org/manifest.json`), JavaScript Injector (repository on
  `n00bcodr/Jellyfin-JavaScript-Injector`), Chapter Segments Provider, Fanart,
  SmartLists, TheTVDB, Transcode Killer, Webhook. Restart.
- LDAP: server `lldap`, port `3890`, no TLS, bind
  `uid=jellyfin,ou=people,dc=jellynas`, base `ou=people,dc=jellynas`, filter
  `(memberof=cn=jellynas_users,ou=groups,dc=jellynas)`, admin filter
  `(memberof=cn=jellynas_admins,ou=groups,dc=jellynas)`, attributes `uid, mail`, uid and
  username `uid`, password `userPassword`, user creation on, all libraries off, password
  change on. Then the Admin's provider becomes LDAP-Authentication.
- API key to `JELLYFIN_API_KEY`. Restart doco-cd, then Jellyfin once more.

## 7. Downloads

- VPN: `VPN_SERVICE_PROVIDER`, `VPN_TYPE`, `WIREGUARD_PRIVATE_KEY`,
  `WIREGUARD_PRESHARED_KEY`, `WIREGUARD_ADDRESSES` (IPv4 only), `VPN_FORWARDED_PORT`,
  `GLUETUN_API_KEY` (hex only).
- qBittorrent trusts Caddy, then prints its first password in its logs:

  ```sh
  . <(grep '^APPDATA_ROOT=' .env)
  docker stop qbittorrent
  sed -i '/^\[WebUI\]/a ReverseProxySupportEnabled=true\nTrustedReverseProxiesList=172.16.0.0/12' "$APPDATA_ROOT"/qbittorrent/qBittorrent/qBittorrent.conf
  docker start qbittorrent
  ```

- qBittorrent options: new login to `QBITTORRENT_USER` and `QBITTORRENT_PASSWORD`, API
  key to `QBITTORRENT_API_KEY`, save path `/data/torrents`, no incomplete folder,
  Automatic mode, `.!qB` on, incoming port `VPN_FORWARDED_PORT` without UPnP, no
  queueing, no seeding limits, interface `tun0`. Categories `movies`, `shows` and
  `books` under `/data/torrents/<name>`.
- Prowlarr: forms login, API key to `PROWLARR_API_KEY`. Proxies: FlareSolverr tag
  `flaresolverr` at `http://flaresolverr:8191/`, Http tag `vpn` at `gluetun:8888`. Each
  indexer gets `vpn`, plus `flaresolverr` behind Cloudflare, and no seed ratio nor seed
  time. Nyaa keeps "Nyaa" at the start of its name, priority 1, without `vpn`. Anime
  only come from Nyaa, unless `NYAA_ONLY` is `false` in
  `services/policy/compose.yaml`. The tag `upgrade`, set by hand in Radarr or Sonarr,
  opens every indexer to one anime until it is removed.

## 8. Radarr, Sonarr, Recyclarr, Seerr

- Radarr and Sonarr: forms login, qBittorrent at `gluetun:8080` with category `movies`
  or `shows`, API keys to `RADARR_API_KEY` and `SONARR_API_KEY`.
- Prowlarr > Apps: both, Full Sync, `http://prowlarr:9696`, `http://radarr:7878`,
  `http://sonarr:8989`.
- `RECYCLARR_API_KEY` from `openssl rand -hex 32`, restart doco-cd, then
  `docker exec recyclarr recyclarr sync`. Delete every profile but `MULTi 1080p` and
  `Anime 1080p`.
- Seerr: Jellyfin at `jellyfin.<DOMAIN>`, port `CADDY_HTTPS_PORT`, SSL on. Sign in as
  the Admin, every library on. Application URL and Jellyfin external URL are the public
  ones. API key to `SEERR_API_KEY`. Jellyfin sign-in on, local sign-in off, default
  permission "Request" only. Radarr `radarr:7878` and Sonarr `sonarr:8989` as default
  servers, `MULTi 1080p`, roots `/data/media/movies` and `/data/media/shows`, anime type
  with `Anime 1080p` and `/data/media/anime`, season folders on. The Discord webhook of
  the Friends lives in Seerr, not in `.env`.

## 9. Modules

| Module        | By hand                                                                                                                                                                                                                                                 |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Music         | Soulseek and slskd logins, `SLSKD_API_KEY`, `AURRAL_API_KEY`, `SLSKD_LISTEN_PORT` also in `VPN_FORWARDED_PORT`. In Aurral: first admin, slskd at `http://gluetun:5030`, Prowlarr and qBittorrent off. Restart `policy`                                  |
| Music bot     | A Discord application with scopes `bot` and `applications.commands`, token to `DISCORD_TOKEN`, `DISCORD_GUILD_ID`, a `MusicDJ` role, an admin user of Aurral for the bot, the panel webhook                                                             |
| Books         | Kavita: local user `admin`, auth key to `KAVITA_API_KEY`, `KAVITA_OIDC_CLIENT_SECRET` pasted in OpenID Connect, restart Kavita after `policy`. LazyLibrarian: login, full API key to `LAZYLIBRARIAN_API_KEY`, qBittorrent login, added in Prowlarr Apps |
| Books sources | Hardcover token written in `lazylibrarian.db`: `UPDATE users SET hc_token='<token>' WHERE perms=65535`, LazyLibrarian stopped. ComicVine key in Config > Processing > Comics                                                                            |
| Ratio         | One `TRACKER_N_` block per tracker. In Prowlarr each tracker gets `vpn`, no seed goal, a query limit at a quarter of the allowance. In Radarr and Sonarr a second qBittorrent client per tracker, "Initial State" Stopped, set on its indexer           |
| Credit        | `LLDAP_RATIO_PASSWORD` and `SEERR_API_KEY`                                                                                                                                                                                                              |
| Twitch drops  | Miner: dashboard password first, Twitch sign-in, games linked. Bot: its own Discord application, `TWITCH_DROPS_BOT_TOKEN`, `TWITCH_DROPS_BOT_CHANNEL_ID`, `TWITCH_DROPS_BOT_ADMIN_ID`, `TWITCH_DROPS_MINER_PASSWORD`                                    |
| Upgrades      | `ADMIN_BOT_CHANNEL_ID`. Token and admin id fall back on those of the Twitch drops bot. Let the bot into the channel of the Seerr webhook, for the deletions asked                                                                                       |
| UPS           | `TRUENAS_API_KEY`, `UPS_VENDOR_ID` from `lsusb`, `UPS_SHUTDOWN_CHARGE`                                                                                                                                                                                  |
| Discord       | One `DISCORD_<CHANNEL>_WEBHOOK_ID` and `_TOKEN` pair per channel, and `friends.toml`, see [discord-posts.md](discord-posts.md)                                                                                                                          |

## 10. Watch over

- `DISCORD_ALERTS_WEBHOOK_ID` and `DISCORD_ALERTS_WEBHOOK_TOKEN`, on a server of the
  Admin alone.
- Beszel: `BESZEL_EMAIL` and `BESZEL_PASSWORD` before its first start, then
  `BESZEL_AGENT_KEY` in double quotes from
  `cat "$APPDATA_ROOT"/beszel/id_ed25519 | ssh-keygen -y -f /dev/stdin`.
- Uptime Kuma: SQLite, an admin without two-factor, its login to
  `UPTIME_KUMA_USERNAME` and `UPTIME_KUMA_PASSWORD`. AutoKuma writes the monitors. A
  status page `NAS` with slug `nas` holding every monitor feeds the Dashboard.
- Dozzle: write `${APPDATA_ROOT}/dozzle/users.yml` with
  `docker compose run --rm --no-deps -T dozzle generate <user>`, the password on stdin.

## Checks

```sh
docker ps --format 'table {{.Names}}\t{{.Status}}'
docker logs caddy 2>&1 | grep "certificate obtained"
docker exec gluetun wget -qO- https://api.ipify.org
docker logs policy 2>&1 | grep -iE "error|cannot" | tail
```

Then, with the Admin's approval since it cuts the VPN for a moment:

```sh
sh scripts/check.sh verify
```

Every line says `PASS`, except the services the Admin turned off on the Dashboard. The
Dashboard at `https://dashboard.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` shows every row green.
What runs when is in [scheduled-tasks.md](scheduled-tasks.md).
