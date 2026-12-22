# Inside the Dashboard

How [`services/dashboard`](../../services/dashboard) works, for whoever changes it. To
use it, read [Dashboard](../operate/dashboard.md).

It is one Rust program that polls everything, keeps the result in memory, and pushes it
to the open pages. The page is plain HTML, CSS and JavaScript, without any build step.

## Where a row comes from

The Dashboard has no list of services. It reads the labels of the running containers:

```yaml
labels:
  dashboard.name: Radarr
  dashboard.section: Downloads
  dashboard.description: What it does, in a few words
  dashboard.icon: radarr.svg
  dashboard.href: https://radarr.lan.${DOMAIN}:${CADDY_HTTPS_PORT:-443}
  dashboard.widget: radarr
  dashboard.switchable: "true"
  cd.doco.deployment.autostart: "false"
```

| Label        | Says                                                                                   |
| ------------ | -------------------------------------------------------------------------------------- |
| `section`    | Where the row goes. The list is in [`cards.rs`](../../services/dashboard/src/cards.rs) |
| `icon`       | A file of [selfh.st/icons](https://selfh.st/icons/), downloaded once, then kept        |
| `icon-dark`  | Another one for the dark theme                                                         |
| `widget`     | Which figures to show, when the Dashboard knows how to read them                       |
| `monitor`    | Without a widget, an address that only has to answer                                   |
| `switchable` | Shows the restart and power buttons                                                    |
| `order`      | Its place in the section, 1 first. Without it, the row comes last, by name             |
| `parent`     | The service it folds under, in the same section, such as a socket proxy under its app  |

A label never holds a key. The labels can be read by everything that lists the
containers.

## One pass

- **Docker events.** A thread listens to them, and refreshes the list of the services
  at each one. So a container that stops shows at once.
- **The figures.** Every 20 seconds while a page is open, every 5 minutes otherwise. The
  processor and the memory, every 5 seconds or every minute.
- **`ratio`**, every 2 minutes. **Last night**, every 5 minutes.

A service that does not answer keeps its last figures, with the error beside them.

The keys stay on the server. The browser only gets what
[`parse.rs`](../../services/dashboard/src/widgets/parse.rs) made of the answers.

## How Shutdown works

Three pieces have to agree:

1. [`shutdown.rs`](../../services/dashboard/src/shutdown.rs) keeps the list of the
   services you turned off, in `${APPDATA_ROOT}/dashboard/shutdown.json`.
2. `cd.doco.deployment.autostart: "false"` tells doco-cd not to start the service after
   a deploy.
3. But that label also applies to a service you did not turn off. So the Dashboard
   starts each container a deploy created and did not start, unless it is on the list.

If a service on the list starts anyway, after a reboot for example, the Dashboard stops
it again.

The [tests](../../tests/repo/src/dashboard.rs) hold the list of the services that must
never get a switch.

## What a click goes through

Each button sends a `POST` with the header `X-Dashboard`. The Dashboard refuses it
without that header, or if it does not come from Caddy. The header stops another website,
open in the same browser, from pressing the buttons. Caddy only lets the local network
in.

Docker is reached through a [proxy](network-and-deploy.md#the-docker-socket), which
allows to start, stop and restart a container, and nothing else.

| Call                                                       | Does                                             |
| ---------------------------------------------------------- | ------------------------------------------------ |
| `GET /events`                                              | The stream that feeds the page                   |
| `POST /services/<service>/<on, off, restart>`              | Shutdown                                         |
| `POST /seerr/requests/<id>/<approve, decline>`             | Answers a Request                                |
| `POST /jellyfin/trash/<target>/<approve, decline>`         | Answers a deletion someone asked for             |
| `POST /connections/<service>/<kind>/<id>/<on, off, retry>` | An indexer or a download client                  |
| `POST /farm/controls`                                      | A setting of `ratio`                             |
| `GET /recyclarr`                                           | Fails when the last sync failed, for Uptime Kuma |
| `GET /healthz`                                             | Whether the Dashboard can read Docker            |

## Last night

[`night.rs`](../../services/dashboard/src/night.rs) holds the list of the nightly tasks
and how to check each one: an API when the app has one, the logs of the container
otherwise. A task counts if it started between 10 minutes before its time and 3 hours
after.

A task added to the [scheduled tasks](../operate/scheduled-tasks.md) needs its line
there too.

## The messages on Discord

Three threads post from here, since the Dashboard already holds the data: the board of
the Farm, the Credits, and what Recyclarr changed. The first two are described in
[Inside ratio](ratio.md#discord).

## Files

In `${APPDATA_ROOT}/dashboard`:

| File                                                                | Holds                                       |
| ------------------------------------------------------------------- | ------------------------------------------- |
| `shutdown.json`                                                     | The services you turned off                 |
| `speeds.json`                                                       | The speeds of qBittorrent, a day and a week |
| `farm-discord.json`, `credit-discord.json`, `recyclarr-discord.txt` | The messages already posted                 |
| `icons/`                                                            | The icons already downloaded                |

If `shutdown.json` cannot be read, the Dashboard refuses to start. Otherwise it would
start everything you turned off.

## Where to change what

| To change                | Look in                                                                                                       |
| ------------------------ | ------------------------------------------------------------------------------------------------------------- |
| The look                 | [`theme.css`](../../services/dashboard/web/theme.css) for the colours, then `index.html` and `sections.css`   |
| The figures of a service | [`widgets/fetch.rs`](../../services/dashboard/src/widgets/fetch.rs) reads them, `widgets/parse.rs` sorts them |
| The Farm and Last night  | [`sections.js`](../../services/dashboard/web/sections.js)                                                     |
| How often it reads       | The constants of [`app.rs`](../../services/dashboard/src/app.rs)                                              |

```bash
cargo test -p dashboard
```

A change of look comes with two screenshots in its pull request, on a computer and at
the width of a phone, as [front-end.md](../agents/front-end.md) says.
