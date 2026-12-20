# 3. Set up the domain

Requires [Settings](2-settings.md).

## What it does

This page gives your services a name, a certificate and one door to the internet.

Friends reach five names from anywhere. You reach every tool from your local
network only. Caddy serves both, on a single port.

## How it works

| Names                                               | Who reaches them                            |
| --------------------------------------------------- | ------------------------------------------- |
| `jellyfin`, `seerr`, `aurral`, `kavita`, `auth`     | Everyone, at `<name>.<DOMAIN>`              |
| The same except `auth`, and every tool of the Admin | The local network, at `<name>.lan.<DOMAIN>` |

**One port.** Caddy is the only service that answers outside the NAS, on
`CADDY_HTTPS_PORT`. It closes the connection for a name it does not know, and for
a `lan` name asked from outside `LAN_SUBNET`.

**Two certificates.** Caddy gets one for `*.<DOMAIN>` and one for
`*.lan.<DOMAIN>`, by writing a proof in your DNS zone through the API of OVH. No
port opens for that. Certificates are listed in public logs, and a wildcard keeps
the names of your tools out of them.

**The public address.** Every 5 minutes, Caddy checks the public IP of your home
and updates the five public names. They follow it when it changes, over IPv4
only.

**Inside the NAS**, services call each other through Caddy too when they sit in
different [network zones](../internals/network-and-deploy.md).

**The log.** Each request to a public name is written to
`${APPDATA_ROOT}/caddy/logs/public.log`, without its query string nor its
headers, so no password or token lands there. Requests to `lan` names are not
logged.

## Before you start

- This opens five apps to the internet. They each ask for an Account, but keep
  your router from forwarding anything else.
- The keys of OVH can change the DNS of your domain. The rights below limit them
  to the records of that one domain.
- With another DNS provider, you need your own copy of the repo: the OVH plugin is
  built into the Caddy image, in
  [`services/caddy/Dockerfile`](../../services/caddy/Dockerfile), and named in the
  [`Caddyfile`](../../services/caddy/Caddyfile).

## Set it up

### 1. Point the lan names at the NAS

Give the NAS a fixed local IP. Then, in the [OVH Control
Panel](https://www.ovh.com/manager/), open Web Cloud > Domain names >
`<DOMAIN>` > DNS zone and add an `A` entry, with `*.lan` as the subdomain and the
local IP of the NAS as the target.

Leave the other entries alone. Caddy creates the five public names itself.

### 2. Create the API keys

1. Open [eu.api.ovh.com/createToken](https://eu.api.ovh.com/createToken/) with the
   account that holds the domain.
2. Choose any name, and "Unlimited" as the validity.
3. Add these rights, with your domain in place of `<DOMAIN>`:

   | Method | Path                             |
   | ------ | -------------------------------- |
   | GET    | `/domain/zone/<DOMAIN>/record`   |
   | POST   | `/domain/zone/<DOMAIN>/record`   |
   | GET    | `/domain/zone/<DOMAIN>/record/*` |
   | PUT    | `/domain/zone/<DOMAIN>/record/*` |
   | DELETE | `/domain/zone/<DOMAIN>/record/*` |
   | GET    | `/domain/zone/<DOMAIN>/soa`      |
   | POST   | `/domain/zone/<DOMAIN>/refresh`  |

4. Create the keys. They show only once.

### 3. Fill in .env

| Variable                                                            | What to put                                               |
| ------------------------------------------------------------------- | --------------------------------------------------------- |
| `DOMAIN`                                                            | Your domain, without any prefix                           |
| `LAN_SUBNET`                                                        | Your local network, such as `192.168.1.0/24`              |
| `CADDY_HTTPS_PORT`                                                  | The port Caddy answers on. 443 when empty                 |
| `OVH_APPLICATION_KEY`, `OVH_APPLICATION_SECRET`, `OVH_CONSUMER_KEY` | The three keys                                            |
| `OVH_ENDPOINT`                                                      | Leave it empty, unless your OVH account is outside Europe |

On TrueNAS, leave 443 to the TrueNAS interface and take another port. A random
one with five digits also draws fewer scans. It then shows in every address, and
the Jellyfin apps accept it.

### 4. Open the port on the router

Forward one TCP port to the local IP of the NAS: `CADDY_HTTPS_PORT`, with the
same number outside and inside.

## Addresses

They answer once the NAS is [deployed](4-deploy.md). Always type the port.

| Service                       | Address                                        |
| ----------------------------- | ---------------------------------------------- |
| [Jellyfin](6-jellyfin.md)     | `https://jellyfin.<DOMAIN>:<CADDY_HTTPS_PORT>` |
| [Seerr](9-requests.md)        | `https://seerr.<DOMAIN>:<CADDY_HTTPS_PORT>`    |
| [Aurral](../modules/music.md) | `https://aurral.<DOMAIN>:<CADDY_HTTPS_PORT>`   |
| [Kavita](../modules/books.md) | `https://kavita.<DOMAIN>:<CADDY_HTTPS_PORT>`   |
| [Authelia](5-accounts.md)     | `https://auth.<DOMAIN>:<CADDY_HTTPS_PORT>`     |

From the local network only:

| Service                                    | Address                                                      |
| ------------------------------------------ | ------------------------------------------------------------ |
| [Dashboard](../operate/dashboard.md)       | `https://dashboard.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`          |
| [Jellyfin](6-jellyfin.md)                  | `https://jellyfin.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`           |
| [Seerr](9-requests.md)                     | `https://seerr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              |
| [Aurral](../modules/music.md)              | `https://aurral.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| [Kavita](../modules/books.md)              | `https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| [lldap](5-accounts.md)                     | `https://lldap.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              |
| [qBittorrent](7-downloads.md)              | `https://qbittorrent.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`        |
| [Prowlarr](7-downloads.md)                 | `https://prowlarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`           |
| [Radarr](8-movies-and-shows.md)            | `https://radarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| [Sonarr](8-movies-and-shows.md)            | `https://sonarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| [slskd](../modules/music.md)               | `https://slskd.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`              |
| [LazyLibrarian](../modules/books.md)       | `https://lazylibrarian.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`      |
| [Twitch Drops Miner](../modules/twitch.md) | `https://twitch-drops-miner.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` |
| [Beszel](../operate/monitoring.md)         | `https://beszel.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| [Uptime Kuma](../operate/monitoring.md)    | `https://uptime-kuma.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`        |
| [Dozzle](../operate/monitoring.md)         | `https://dozzle.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`             |
| TrueNAS                                    | `https://truenas.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`            |

[`discord-posts`](../modules/discord.md) also answers at
`https://actions.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/actions`, and
[`pr-radar`](../modules/discord.md) at
`https://prs.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/pulls`. cross-seed has no page and no
address.

## Check that it works

After the [deploy](4-deploy.md), wait a few minutes, then:

1. `certificate obtained successfully` shows once for each of the two wildcards:

   ```bash
   docker logs caddy 2>&1 | grep "certificate obtained"
   ```

2. From the local network, the address of the Dashboard opens without a warning.
3. From a phone on mobile data, the public address of Jellyfin opens, and the
   address of the Dashboard does not.

## Troubleshooting

**The page that opens is TrueNAS.** The port is missing from the address, so the
browser asked for 443.

**The lan names do not resolve.** Some routers refuse a public name that points
to a local address. Allow your domain in the DNS rebinding protection of the
router, or use another DNS server on your devices.

**The connection closes at once.** The name is unknown to Caddy, or your device is
outside `LAN_SUBNET`. A phone on a VPN or on mobile data is outside.

**No certificate comes.** The logs of Caddy give the answer of OVH. A wrong key or
a missing right is the usual cause.

**A public name works outside but not from home.** Your router does not send your
own public IP back to you. Use the `lan` name at home, when there is one.

Next: [Deploy](4-deploy.md).
