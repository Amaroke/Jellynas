# Alternatives

Every tool here is open source and maintained. They are the ones this repo sets up, not
the only good ones. This page names others, and says what you lose or gain.

If you swap one, look at what depends on it in the last column. The homemade services are
the ones that resist: they speak to a precise app, so they stop with it.

## The host and the outside

| Here              | Others                                                                                                      | What changes                                                                                                                                   |
| ----------------- | ----------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| TrueNAS           | Debian, Ubuntu, Unraid, OpenMediaVault                                                                      | You lose the snapshots and `ups`, which shuts TrueNAS down. The rest is the same                                                               |
| OVH               | Any registrar that [caddy-dns](https://github.com/caddy-dns) supports, such as Cloudflare, Gandi or Porkbun | Swap the module in the [`Dockerfile`](../services/caddy/Dockerfile) of Caddy, and its blocks in the [`Caddyfile`](../services/caddy/Caddyfile) |
| A domain          | A free name from DuckDNS, deSEC or dynv6, with its caddy-dns module                                         | Same change as above                                                                                                                           |
| Your VPN provider | [Any provider of Gluetun](https://github.com/qdm12/gluetun-wiki), such as ProtonVPN or Mullvad              | Without a forwarded port, fewer people can reach you, and the ratio grows slower                                                               |
| A VPN             | A seedbox                                                                                                   | The downloads happen elsewhere. This repo does not cover it                                                                                    |
| Discord           | ntfy, Gotify, Telegram, Matrix                                                                              | Seerr, Uptime Kuma, Beszel and the backup know them. The homemade messages only know Discord                                                   |

## The apps

| Here               | Others                                                               | What changes                                                                                |
| ------------------ | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Jellyfin           | Emby, Plex                                                           | Neither is fully open source. `sagas`, the bin and the Private libraries only know Jellyfin |
| Seerr              | Ombi                                                                 | The Dashboard and the Credit read Seerr                                                     |
| qBittorrent        | Transmission, Deluge                                                 | `cross-seed` and `ratio` are set up for qBittorrent                                         |
| Prowlarr           | Jackett                                                              | It does not give its indexers to Radarr and Sonarr by itself, and `ratio` pauses Prowlarr   |
| Sonarr             | Medusa, SickChill                                                    | `policy`, Seerr and Recyclarr speak to Sonarr                                               |
| Recyclarr          | Profilarr, or the [TRaSH Guides](https://trash-guides.info/) by hand | The profiles are the same kind                                                              |
| Aurral             | Lidarr to download, Navidrome to play                                | Two tools, without the discovery and the playlists of each person                           |
| slskd              | Nicotine+                                                            | No API, which Aurral needs                                                                  |
| Kavita             | Komga                                                                | Fewer reading apps                                                                          |
| LazyLibrarian      | None I know of                                                       | Readarr is retired                                                                          |
| Twitch Drops Miner | The Twitch page, left open                                           | You have to leave it open                                                                   |

## Behind the scenes

| Here                  | Others                                  | What changes                                                   |
| --------------------- | --------------------------------------- | -------------------------------------------------------------- |
| Caddy                 | Traefik, nginx                          | All the names and the zones are written for Caddy              |
| lldap and Authelia    | Authentik, Keycloak                     | One tool instead of two, but heavier. `policy` speaks to lldap |
| doco-cd               | A pull and `docker compose up`, by hand | Simple, if you do not want the NAS to follow a repo            |
| Beszel                | Netdata, Prometheus with Grafana        | More detail, more to set up                                    |
| Uptime Kuma, AutoKuma | Gatus                                   | Its checks live in one file                                    |
| Dozzle                | Portainer                               | It can also change the containers, which I keep for git        |
| The backup service    | restic, Borg, TrueNAS replication       | They can also send a copy outside the NAS                      |
| Renovate              | Dependabot                              | It could not compare the tags of most linuxserver images       |
