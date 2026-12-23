# Jellynas

My Friends ask for a movie, it downloads, they watch it. One NAS at home, about forty
containers, zero clicks after a merge.

![The Dashboard: one row per service with its state, processor, memory and network, and on the right what plays, the Requests and the downloads](docs/images/dashboard.png)

The pictures use made-up data.

## What runs on it

| For the Friends     | Apps                                                       |
| ------------------- | ---------------------------------------------------------- |
| Watch               | Jellyfin, with Hide, a bin, a Private library and Sagas    |
| Request             | Seerr, approved from the Dashboard                         |
| Listen              | Aurral and slskd, plus a music bot in Discord voice        |
| Read                | Kavita and LazyLibrarian                                   |
| One Account for all | lldap and Authelia                                         |
| Hear the news       | discord-posts: links, tutos, Patch notes, the new Arrivals |

| Behind the scenes | Apps                                                                  |
| ----------------- | --------------------------------------------------------------------- |
| Find and sort     | Radarr, Sonarr, Prowlarr, FlareSolverr, Recyclarr                     |
| Download          | qBittorrent, locked inside Gluetun with a kill switch                 |
| Private trackers  | ratio and cross-seed keep every torrent seeding and every ratio up    |
| One door          | Caddy, wildcard certificates through OVH, `.lan` names for the Admin  |
| Watch over        | Beszel, Uptime Kuma and AutoKuma, Dozzle, alerts on Discord           |
| Keep it alive     | a nightly backup, a UPS that shuts down cleanly, doco-cd that deploys |
| Keep it tidy      | policy, which puts every setting of every app back each night         |

![Five views of the NAS: reaching the apps and signing in, from a Request to the Library, watching over, the Farm, and deploying, backing up and posting](docs/architecture.png)

## Homemade

Eleven services in Rust fill the gaps between the apps: `dashboard`, `policy`, `ratio`,
`sagas`, `discord-posts`, `music-bot`, `grabs-bot`, `twitch-drops-bot`, `aurral-guard`,
`ups` and `check`.

| The Sagas                                                            | One Saga                                                                      |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| ![Each Saga with its share watched and owned](docs/images/sagas.png) | ![A Saga in release order, with the next film to watch](docs/images/saga.png) |

![Jellyfin, with films to resume and the ones added last](docs/images/jellyfin.png)

The films are by the [Blender Studio](https://studio.blender.org/films/), under a
Creative Commons license.

## How it ships

```mermaid
flowchart LR
    pr([Pull request]) --> ci[CI<br>tests, lint, images]
    ci --> main[main]
    main --> dococd[doco-cd<br>on the NAS]
    dococd --> stack[The stack]
    renovate([Renovate]) --> pr
```

Nobody types `docker compose up`. A merge on `main` is a deploy, Renovate keeps every
version fresh, and the tests of `tests/repo` refuse a container in the wrong network,
a service without a monitor or a backup rule, or a time that drifts from the code.

## When it breaks

Claude Code runs it with me. Its skills reach the NAS over SSH, never see a secret, and
offer each fix as a button:

- `checkup` looks at every app at once,
- `diagnose-app` finds why one app is down.

What they know lives in [`docs/agents`](docs/agents), with a runbook to rebuild the
whole NAS from its backup or from nothing, and the words with a capital in
[`CONTEXT.md`](CONTEXT.md).

## License

[MIT](LICENSE). The apps it runs have their own.
