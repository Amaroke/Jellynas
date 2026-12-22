# Dashboard

Requires [Deploy](../install/4-deploy.md). Every other service is optional: a row
without its service only says what is missing.

## What it does

One page shows every service of the NAS: its state, its live figures, and a button to
turn it off. Next to it are what plays, the Requests to approve, the downloads, and
what ran last night.

Open it at `https://dashboard.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`.

![The top of the Dashboard, with made-up data](../images/dashboard.png)

## Before you start

**The Dashboard has no login.** Anyone on your local network can read it, approve a
Request, change the settings of `ratio` or shut a service down. It cannot be reached
from the internet.

## Shutdown

You do not need every service of this repo. The power button of a row turns its service
off, and it stays off through deploys and reboots, until you turn it back on. This is
how you drop a module you do not use.

A service without a power button cannot be turned off here. Those are the ones the rest
needs to work, plus `ups`, `sagas` and `aurral-guard`. If you have no UPS, `ups`
restarts in a loop without its key, and breaks nothing else.

If you turn off a service by hand, with `docker stop`, the Dashboard does not know about
it. Use the button.

## Set it up

The Dashboard has no variable of its own. It reads the keys you already set for each
service. These are the ones people forget:

| Row         | What it needs                               | Where it comes from                                                            |
| ----------- | ------------------------------------------- | ------------------------------------------------------------------------------ |
| Jellyfin    | `JELLYFIN_API_KEY`                          | [Jellyfin](../install/6-jellyfin.md)                                           |
| Requests    | `SEERR_API_KEY`                             | [Requests](../install/9-requests.md)                                           |
| qBittorrent | `QBITTORRENT_API_KEY`                       | [Downloads](../install/7-downloads.md)                                         |
| Gluetun     | `GLUETUN_API_KEY`                           | [Downloads](../install/7-downloads.md). It opens one route, which gives the IP |
| The strip   | `BESZEL_EMAIL`, `BESZEL_PASSWORD`           | [Monitoring](monitoring.md#2-beszel)                                           |
| The uptimes | A status page named `nas`                   | [Monitoring](monitoring.md#4-the-status-page)                                  |
| Last night  | `TRUENAS_API_KEY`, for snapshots and scrubs | [UPS](../modules/ups.md)                                                       |

### Put it on your phone

On Android, "Add to Home screen". On an iPhone, Share, then "Add to Home Screen". In
Chrome or Edge, the install button of the address bar. It then opens like an app, as
long as you are at home.

## What it shows

- **The strip** on top: the processor, the memory, the disk, the temperature and the
  network of the machine.
- **The table**: one row per service, the ones you open most at the top of each
  section. The colours of the CPU, the memory and the uptime go from green to red. A
  helper, such as a socket proxy, folds under the app it serves: the `+1` next to the
  app shows it, and turns red when a helper is down.
- **On the right**: Jellyfin, the Requests, the deletions people asked for, the
  downloads, and each indexer and download client. You can turn those off, or retry the
  ones that fail.
- **Last night**: every [scheduled task](scheduled-tasks.md) of the night, and whether
  it ran.
- **The Farm**, if you use [`ratio`](../modules/ratio.md): the totals you copy by hand
  and the Weight of each Account. Its switches sit on the right of Downloads.

Last night shows one of these words:

| Word    | Meaning                                                                     |
| ------- | --------------------------------------------------------------------------- |
| Failed  | It ran and gave an error, shown next to it                                  |
| Missed  | Half an hour after its time, nothing ran                                    |
| Later   | Its time has not come                                                       |
| Not due | A scrub that TrueNAS skipped, with the day of the last one                  |
| Unknown | The answer is lost, often because the container was created after that time |

## Check that it works

1. Every row you use is green.
2. Turn off something harmless, such as Dozzle, then on again.

## Troubleshooting

**A row says a key is not set, but it is in `.env`.** Run `docker restart doco-cd`, which
gives the new `.env` to the services.

**A button does nothing.** The Dashboard only accepts a click that comes through Caddy.
Use its address, not the port of the container.

**The Backup row says Missed while the archives are there.** The Dashboard cannot read
the folder. See [Backup](backup.md#let-the-dashboard-see-the-archives).

**"paused" on an indexer I did not touch.** [`ratio`](../modules/ratio.md) paused it,
because the ratio of that tracker is under your floor.

How it is written: [Inside the Dashboard](../internals/dashboard.md).
