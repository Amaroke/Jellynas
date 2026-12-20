# 7. Downloads

Requires [Deploy](4-deploy.md).

## What it does

This page sets up the part that downloads: a VPN, a torrent client that cannot
work without it, and the list of sites to search.

| Service        | Role                                                                      |
| -------------- | ------------------------------------------------------------------------- |
| `gluetun`      | The VPN                                                                   |
| `qbittorrent`  | Downloads and seeds                                                       |
| `prowlarr`     | Keeps the indexers, the sites to search, and hands them to the other apps |
| `flaresolverr` | Opens for Prowlarr the sites behind Cloudflare                            |

## How it works

**No VPN, no download.** qBittorrent has no network of its own. It uses the one of
Gluetun, whose firewall only lets traffic out through the VPN. If the VPN falls,
qBittorrent is cut off and your home address never shows.

**Everything seeds.** No torrent is stopped when it is done. Radarr and Sonarr
import with a hardlink, so a movie takes its space once, whether it seeds or not.
[`ratio`](../modules/ratio.md) clears the finished public torrents and files the
private ones.

**An anime only comes from Nyaa.** Nyaa is a public tracker, so it costs no ratio,
and the French anime groups post there. `policy` applies this rule every 5 minutes
with tags, in Radarr and Sonarr:

| Tag         | On what                                                                                  | Effect                                            |
| ----------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------- |
| `private`   | Every indexer whose name does not start with "Nyaa", and everything that is not an anime | These indexers are only searched for these titles |
| `nyaa-only` | Every anime                                                                              | Any release from another indexer is refused       |

So an anime finds nothing if you have no indexer named "Nyaa". And another public
tracker counts as `private` here: it works for movies and shows, not for anime.

## Before you start

- You need a VPN that [Gluetun
  supports](https://github.com/qdm12/gluetun-wiki/tree/main/setup/providers).
  Take one that forwards a port: others can then connect to you, and you upload
  far more.
- Downloading what you have no right to is illegal in most countries. What you
  search for is on you.

## Set it up

### 1. Connect the VPN

Until you do this, Gluetun runs with a tunnel that leads nowhere and stays
unhealthy. That is expected.

Generate a WireGuard configuration on the site of your provider, then fill in
`.env`:

| Variable                               | What to put                                                                                                        |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| `VPN_SERVICE_PROVIDER`                 | The name Gluetun gives your provider                                                                               |
| `VPN_TYPE`                             | `wireguard`                                                                                                        |
| `WIREGUARD_PRIVATE_KEY`                | `PrivateKey` of the file                                                                                           |
| `WIREGUARD_PRESHARED_KEY`              | `PresharedKey`, if the file has one                                                                                |
| `WIREGUARD_ADDRESSES`                  | `Address`, the IPv4 one only, such as `10.128.0.2/32`                                                              |
| `SERVER_COUNTRIES` or `SERVER_REGIONS` | Where to exit from. Optional                                                                                       |
| `VPN_FORWARDED_PORT`                   | The port your provider forwards to you. Optional                                                                   |
| `GLUETUN_API_KEY`                      | Letters and digits only, from `openssl rand -hex 24`. The Dashboard shows the country of the VPN with it. Optional |

With OpenVPN, set `VPN_TYPE` to `openvpn`, then `OPENVPN_USER` and
`OPENVPN_PASSWORD`.

Delete the file, since it holds your keys, then apply:

```bash
docker restart doco-cd
```

### 2. Open qBittorrent

qBittorrent refuses to answer behind Caddy until it trusts it. Stop it, write two
lines in its settings, and start it:

```bash
. <(grep '^APPDATA_ROOT=' .env)
docker stop qbittorrent
conf="$APPDATA_ROOT"/qbittorrent/qBittorrent/qBittorrent.conf
sed -i '/^\[WebUI\]/a ReverseProxySupportEnabled=true\nTrustedReverseProxiesList=172.16.0.0/12' "$conf"
docker start qbittorrent
```

`172.16.0.0/12` covers the networks of Docker on TrueNAS. Read the range of your
own host in `docker network inspect jellynas_internal-zone`.

Then open `https://qbittorrent.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` as `admin`, with
the password it printed at its first start:

```bash
docker logs qbittorrent
```

### 3. Set qBittorrent

In Tools > Options:

| Where                                           | What to set                                                                          |
| ----------------------------------------------- | ------------------------------------------------------------------------------------ |
| WebUI > Authentication                          | A new username and password. Leave both "Bypass" boxes unchecked                     |
| Downloads > Default Save Path                   | `/data/torrents`. Anything written elsewhere is lost when the container is recreated |
| Downloads > Keep incomplete torrents in         | Unchecked                                                                            |
| Downloads > Default Torrent Management Mode     | Automatic, so each category has its own folder                                       |
| Downloads > Append .!qB extension               | Checked, so no app imports a file that is not finished                               |
| Connection > Port used for incoming connections | `VPN_FORWARDED_PORT`, and uncheck UPnP                                               |
| BitTorrent > Torrent Queueing                   | Unchecked. A queued torrent does not announce itself, so it uploads nothing          |
| BitTorrent > Seeding Limits                     | All unchecked                                                                        |
| Advanced > Network interface                    | `tun0`, the VPN. A second lock on top of the firewall                                |

Copy the login to `QBITTORRENT_USER` and `QBITTORRENT_PASSWORD`. For the
Dashboard, generate an API key in WebUI > Authentication and copy it to
`QBITTORRENT_API_KEY`.

Then right-click "Categories" in the left panel and add two:

| Category | Save path               |
| -------- | ----------------------- |
| `movies` | `/data/torrents/movies` |
| `shows`  | `/data/torrents/shows`  |

Nothing limits the upload. If Jellyfin suffers from it, set a global upload limit
in Speed, at about 60% of what your line can send.

### 4. Open Prowlarr

1. Open `https://prowlarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. Choose "Forms (Login
   Page)", set "Authentication Required" to "Enabled", and create a login.
2. Copy the API key of Settings > General to `PROWLARR_API_KEY`.
3. In Settings > Indexers, add two proxies:

   | Type         | Tag            | Settings                         |
   | ------------ | -------------- | -------------------------------- |
   | FlareSolverr | `flaresolverr` | Host `http://flaresolverr:8191/` |
   | Http         | `vpn`          | Host `gluetun`, port `8888`      |

An indexer only uses a proxy when it carries its tag.

### 5. Add the indexers

In Indexers, click "Add Indexer", and for each site:

- add the `vpn` tag, so the site sees the address of the VPN and not yours,
- add the `flaresolverr` tag if it sits behind Cloudflare,
- leave "Seed Ratio" and "Seed Time" empty, under "Show Advanced". Otherwise
  Radarr and Sonarr remove the torrent once it reaches them.

For anime, add Nyaa. Keep "Nyaa" at the start of its name, set its "Indexer
Priority" to `1` so it wins when two releases are equal, and leave out the `vpn`
tag: Nyaa answers most requests from a VPN with an error. Its searches come from
your home address, and the downloads still go through the VPN.

For a private tracker, read [Private tracker ratio](../modules/ratio.md) first.

Apply `.env` once more:

```bash
docker restart doco-cd
```

## Check that it works

1. Gluetun is healthy, and this prints the address of the VPN, not yours:

   ```bash
   docker exec gluetun wget -qO- https://api.ipify.org
   ```

2. Add a legal torrent by hand, such as the image of a Linux distribution. It
   downloads to `$DATA_ROOT/torrents`.
3. The icon at the bottom of qBittorrent is green, not a yellow flame. Yellow means
   nobody can reach your port.
4. In Prowlarr, "Test All Indexers" passes.

## Troubleshooting

**Gluetun stays unhealthy.** The logs give the reason. Most often, the provider
name is not the one Gluetun knows, or the address holds an IPv6 part.

```bash
docker logs --tail 50 gluetun
```

**qBittorrent shows "Unauthorized".** Step 2 was not done, or the range does not
cover Caddy.

**qBittorrent is connected to nothing after Gluetun restarted.** It kept the old
network. Restart it:

```bash
docker restart qbittorrent
```

**FlareSolverr is shut down, and Prowlarr takes 30 seconds to start.** It waits for
it a little, then starts without it.

**An indexer fails for a moment.** Discord only hears of an issue that lasts two
hours, see [Monitoring](../operate/monitoring.md).

Next: [Movies and shows](8-movies-and-shows.md).
