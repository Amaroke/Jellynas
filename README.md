# Jellynas

A media server for my Friends and me, built on Jellyfin: they ask for a movie, it
downloads, and they watch it. It runs at home, on one NAS, from this repo.

![The Dashboard: one row per service with its state, processor, memory and network, and on the right what plays, the Requests and the downloads](docs/images/dashboard.png)

The pictures of these pages use made-up data.

## Why

This is the server I use every day. The existing apps do most of the work, and the
repo sets them up so they work together. I wrote what was missing in Rust: the
Dashboard, the watch orders, the upkeep of the settings, the ratio on private trackers
and the Discord bots.

It is public for my own use, and for those who are curious to see how it is done. It
fits me first: OVH, French quality profiles and French messages to my Friends.
[Alternatives](docs/alternatives.md) helps you change the tools you would not pick.

## What you get

- **Movies and shows** in [Jellyfin](docs/install/6-jellyfin.md), and a
  [page to request them](docs/install/9-requests.md).
- **[Music](docs/modules/music.md)** and **[books and manga](docs/modules/books.md)**,
  on the same Account.
- **Downloads behind a VPN**, which stop if it [drops](docs/install/7-downloads.md).
- **One [Dashboard](docs/operate/dashboard.md)** to see everything, and turn off what
  you do not use.
- **A [backup](docs/operate/backup.md) every night**, and
  [alerts](docs/operate/monitoring.md) on Discord.
- **Updates without you**: the NAS applies what is merged here.

## How it fits together

```mermaid
flowchart LR
    friends([Friends]) --> caddy[Caddy<br>HTTPS]
    caddy --> jellyfin[Jellyfin<br>watch]
    caddy --> seerr[Seerr<br>request]
    seerr --> arrs[Radarr and Sonarr<br>find and sort]
    prowlarr[Prowlarr<br>indexers] --> arrs
    arrs --> qbittorrent
    subgraph vpn [VPN]
        qbittorrent[qBittorrent<br>download]
    end
    qbittorrent --> disk[(The disk)]
    arrs -- rename --> disk
    disk --> jellyfin
    github([GitHub<br>this repo]) --> dococd[doco-cd<br>deploy]
```

The detailed version, with every app, is in
[Inside the network and the deploy](docs/internals/network-and-deploy.md#the-whole-picture).

## Before you start

You need an x86-64 Linux machine with Docker, a domain, and a VPN to download. The
[first page](docs/install/1-host.md) has the full list.

Follow the law of your country, and the rules of the sites you use.

**If your NAS follows the `main` branch of this repo, it gets every change I merge,
within minutes.** That means:

- You get the updates and the fixes, but also my choices, and my mistakes.
- My settings come back. What [policy](docs/internals/policy.md) keeps, such as the
  quality profiles or the rules of Jellyfin, is mine.
- Some Discord channels post my own words. Leave the `PATCH`, `NEWS` and `ISSUES`
  webhooks empty, and read
  [what is mine](docs/modules/discord.md#what-is-mine-and-what-you-can-use) for the
  others.
- You do not need everything. The [Shutdown](docs/operate/dashboard.md#shutdown) button
  of the Dashboard turns a service off, and it stays off.

To choose for yourself when things change, follow your own copy of the repo instead.
[Deploy](docs/install/4-deploy.md#before-you-start) says where to write its address.

## Install

Follow these pages in order. Each ends with a check.

1. [Prepare the host](docs/install/1-host.md)
2. [Fill in the settings](docs/install/2-settings.md)
3. [Set up the domain](docs/install/3-domain.md)
4. [Deploy](docs/install/4-deploy.md)
5. [Create the Accounts](docs/install/5-accounts.md)
6. [Jellyfin](docs/install/6-jellyfin.md)
7. [Downloads](docs/install/7-downloads.md)
8. [Movies and shows](docs/install/8-movies-and-shows.md)
9. [Requests](docs/install/9-requests.md)

## Modules

Pick the ones you want, in any order.

| Module                                         | What it adds                                       |
| ---------------------------------------------- | -------------------------------------------------- |
| [Music](docs/modules/music.md)                 | Discover, download and play music                  |
| [Books and manga](docs/modules/books.md)       | Fetch them, and read them in the browser or an app |
| [Sagas](docs/modules/sagas.md)                 | The watch order of a franchise, in Jellyfin        |
| [Discord](docs/modules/discord.md)             | Messages to your Friends, and the new arrivals     |
| [Music bot](docs/modules/music-bot.md)         | Plays your music in a Discord voice channel        |
| [Private tracker ratio](docs/modules/ratio.md) | Keeps your torrents seeding and your ratio up      |
| [Twitch drops](docs/modules/twitch.md)         | Collects the drops of your games                   |
| [Upgrades](docs/modules/upgrades.md)           | Better files, one at a time, approved on Discord   |
| [UPS](docs/modules/ups.md)                     | Shuts the NAS down cleanly when the power fails    |

## Run it

| Page                                               | When                                  |
| -------------------------------------------------- | ------------------------------------- |
| [Dashboard](docs/operate/dashboard.md)             | Every day                             |
| [Monitoring](docs/operate/monitoring.md)           | To be told when something breaks      |
| [Backup](docs/operate/backup.md)                   | To restore, and to test that you can  |
| [Verify](docs/operate/verify.md)                   | After a big change, or when you doubt |
| [Scheduled tasks](docs/operate/scheduled-tasks.md) | To know what runs at night            |

## How it works inside

For the curious, and for whoever changes the code:
[network and deploy](docs/internals/network-and-deploy.md),
[policy](docs/internals/policy.md),
[Dashboard](docs/internals/dashboard.md),
[ratio](docs/internals/ratio.md),
[Sagas](docs/internals/sagas.md) and
[the bots](docs/internals/bots.md).

[`CONTEXT.md`](CONTEXT.md) defines the words with a capital, such as Friend or Request.
[Contributing](docs/contributing.md) explains how a change gets in.

## License

[MIT](LICENSE). The apps it runs have their own.
