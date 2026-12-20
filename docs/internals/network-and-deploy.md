# Inside the network and the deploy

How the services are separated, and how a change goes from a pull request to the
NAS. To install it, read [Domain](../install/3-domain.md) and
[Deploy](../install/4-deploy.md).

The tests of [`tests/repo`](../../tests/repo/src) check most of this page. They
read the compose files, so they fail when a change breaks a rule below.

## The whole picture

Five views show the apps and the links between them. The socket proxies and the Twitch
services are left out. Click to open it full size.

[![Five views: reaching the apps and signing in, from a Request to the Library, watching over the NAS, the Farm, and deploying, backing up and posting](../architecture.png)](../architecture.png)

[`draw.js`](../../tools/architecture/draw.js) draws it. After a change to the services,
edit its nodes and links, then run it. It needs Edge, Chrome or Chromium, and reads the
path from `BROWSER` if it does not find one:

```bash
npm ci
npm run architecture
```

## The network zones

Five apps face the internet: Jellyfin, Seerr, Aurral, Kavita and Authelia. If one
of them has a flaw, the rest of the NAS should stay out of reach. So each one sits
in its own Docker network, with the few services it needs:

| Zone            | Members                                              |
| --------------- | ---------------------------------------------------- |
| `jellyfin-zone` | caddy, jellyfin, lldap                               |
| `seerr-zone`    | caddy, seerr, radarr, sonarr                         |
| `aurral-zone`   | caddy, aurral, aurral-guard, gluetun                 |
| `kavita-zone`   | caddy, kavita                                        |
| `identity-zone` | caddy, authelia, lldap, policy, ratio                |
| `internal-zone` | Everything else, plus caddy, radarr, sonarr, gluetun |

A service that needs a public app from another zone calls it at its public name.
Caddy has those five names as aliases inside Docker, so the call never leaves the
NAS. This is why a compose file uses the public name of Jellyfin and never
`jellyfin:8096`.

lldap is the exception. Jellyfin and Authelia speak LDAP to it, which Caddy does
not carry, so lldap sits in both zones.

`qbittorrent` and `slskd` have no network of their own. They use the one of
`gluetun`, so nothing they do can leave outside the VPN. `beszel-agent` uses the
network of the host, to measure it.

Only Caddy publishes a port to the outside. `socket-proxy` publishes one on
`127.0.0.1`, for `beszel-agent`.

## The Docker socket

The socket gives full control of the machine. Two services hold it directly:
`doco-cd`, to deploy, and `backup`, to stop and start the others. The on-demand
`verify` of [check](../operate/verify.md) mounts it too, and exits once done.

Every other service reads Docker through a proxy. None of them can create or
delete a container, or run a command in one:

| Proxy                      | Who reads it               | What it allows besides the list of containers                      |
| -------------------------- | -------------------------- | ------------------------------------------------------------------ |
| `socket-proxy`             | `autokuma`, `beszel-agent` | Nothing                                                            |
| `dashboard-socket-proxy`   | `dashboard`                | The logs and the events, and to start, stop or restart a container |
| `uptime-kuma-socket-proxy` | `uptime-kuma`              | The details of one container                                       |
| `dozzle-socket-proxy`      | `dozzle`                   | The details, the logs and the events                               |
| `check-socket-proxy`       | `check`                    | The logs                                                           |

The details of a container hold its environment, so its secrets. That is why only
two proxies give them. All five run the same
[`haproxy.cfg`](../../services/socket-proxy/haproxy.cfg), a copy of the one in the
image with two rules added: no details unless `ALLOW_INSPECT` is set, and never an
attach. When the image is updated, copy its file again, put both rules back and
change the version in the tests.

## From a merge to the NAS

1. CI tests the pull request, and builds every image.
2. After the merge, the Publish job builds them again from
   [`docker-bake.hcl`](../../docker-bake.hcl) and pushes them to
   `ghcr.io/amaroke/jellynas-<name>:main`.
3. doco-cd sees the new commit, or a new image under the same tag, and recreates
   the services it touches.

The images are reproducible: file dates are fixed, so a program that did not
change keeps the same image, and its service is not restarted.

[`.doco-cd.yml`](../../.doco-cd.yml) holds three choices:

| Setting                  | Why                                                                                      |
| ------------------------ | ---------------------------------------------------------------------------------------- |
| `force_image_pull: true` | The tag of the homemade images is always `main`, so only a pull shows a new one          |
| `remove_orphans: true`   | A service removed from the repo leaves the NAS                                           |
| `reconciliation: false`  | doco-cd would restart each unhealthy service, and a frozen disk makes them all unhealthy |

No service of the stack may have a `build:` key. doco-cd would compile it on the
NAS, and again at each commit.

## Starting and surviving

- Radarr and Sonarr wait for Prowlarr and qBittorrent to be healthy, and Prowlarr
  for FlareSolverr. They test each other when they start, and would mark each
  other as failed. The wait is `required: false`, so a service you shut down does
  not block the others.
- A service with a Shutdown switch carries two labels: `dashboard.switchable`, and
  `cd.doco.deployment.autostart: "false"`, so a deploy does not start it again
  after you stopped it. The Dashboard starts the ones a deploy just created.
- qBittorrent, Seerr, Radarr, Sonarr and Prowlarr have a memory limit, because
  they leak. Jellyfin has none, so a transcode is never killed.
- Gluetun and Aurral stay healthy through a freeze of two minutes. A restart of
  Gluetun would cut qBittorrent and slskd off with it.

## Where to change what

| To change              | Edit                                                                                                                                    |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Who sits in a zone     | The `networks` of the service, and the table at the top of [`network_zones.rs`](../../tests/repo/src/network_zones.rs)                  |
| A name or an address   | [`Caddyfile`](../../services/caddy/Caddyfile), and the aliases in its [compose file](../../services/caddy/compose.yaml) if it is public |
| When doco-cd polls     | `POLL_CONFIG` in its [compose file](../../services/doco-cd/compose.yaml)                                                                |
| Which images are built | [`docker-bake.hcl`](../../docker-bake.hcl) and the [`Dockerfile`](../../Dockerfile)                                                     |
| The list of services   | [`compose.yaml`](../../compose.yaml)                                                                                                    |
