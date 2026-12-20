# Verify

Requires [Deploy](../install/4-deploy.md). The commands run from the Clone, on the NAS.

## What it does

`scripts/check.sh` answers two questions: is the NAS as safe as this documentation says,
and why does this app not work?

| Command                         | Answers                                                                 | Changes something?                |
| ------------------------------- | ----------------------------------------------------------------------- | --------------------------------- |
| `check.sh verify`               | Does the NAS keep its promises: VPN, network, logins, read-only folders | Yes, it cuts the VPN for a moment |
| `check.sh radarr`               | What is wrong with Radarr. Also `sonarr`, `lazylibrarian`, `aurral`     | No                                |
| `check.sh nas`                  | Disks, snapshots, backups, and what can be deleted                      | No                                |
| `check.sh farm`                 | The trackers, and the torrents at risk                                  | No                                |
| `check.sh clean-nas <group>`    | Deletes what `nas` listed                                               | Yes                               |
| `check.sh api <app> GET <path>` | Calls the API of an app with its key, without showing it                | Not with `GET`                    |

Nothing here runs by itself. doco-cd never starts it.

## Verify the NAS

Do it once at the end of the install, and after a change to the network or the VPN:

```bash
sudo sh scripts/check.sh verify
```

It prints `PASS` or `FAIL` for each promise. Among them:

- qBittorrent and slskd go out with the address of the VPN, and have no internet at all
  when the VPN is down,
- nothing but Caddy can be reached from outside, and the `.lan` names refuse anyone
  outside your network,
- every page for the Admin asks for a login,
- each service only sees the folders it needs, and only reads those it must not change,
- no container can gain rights, and none writes to the Docker socket.

**It cuts the VPN**, then restarts Gluetun, qBittorrent and slskd. The downloads pause for
a minute.

At the end, it gives the public addresses. Open each one on a phone, with the wifi off.
It is the only test it cannot do, since it runs at home.

A service you turned off with [Shutdown](dashboard.md#shutdown) shows as `FAIL`, because
it does not run. That one is expected.

## Find what is wrong with an app

```bash
sudo sh scripts/check.sh radarr
```

The answer is one JSON report: the health, the queue, what is missing, the failed
downloads, the indexers, and the warnings of the last 24 hours. It also looks at what the
app depends on, such as Prowlarr and Gluetun. Each finding is ranked high, medium or low.

It refuses to run if the Clone is not on `main` without changes. Set `CHECK_ANY_BRANCH=1`
to skip that.

## Free some space

```bash
sudo sh scripts/check.sh nas
```

The report lists the Leftovers, in four groups:

| Group       | What it holds                                                                                                                       |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `docker`    | Images, volumes and build cache that nothing uses                                                                                   |
| `temporary` | What is older than a day in `/tmp`, **the files directly in the home folder of your user**, and the copies made before a big change |
| `recycled`  | What Radarr and Sonarr put in their recycle folder                                                                                  |
| `backups`   | Archives more than twice the usual size, and the old backups Kavita makes of itself                                                 |

Read the list, then delete the groups you want:

```bash
sudo sh scripts/check.sh clean-nas docker recycled
```

It only deletes what `nas` listed less than an hour ago. The `docker` group does not follow
the list: it removes every image that no container uses, the ones of other projects
included.

## From your computer

`checkup` runs the same checks over SSH, shows them as tables, and offers the fixes. Each
fix waits for you to pick it.

It needs Rust, a copy of this repo, and an SSH alias named `jellynas`, for a user that has
`sudo` without a password:

```text
Host jellynas
  HostName <address of the NAS>
  User <your user>
```

```bash
cargo run -q -p checkup -- radarr
cargo run -q -p checkup -- all
```

| App                | What it can do for you                                       |
| ------------------ | ------------------------------------------------------------ |
| `radarr`, `sonarr` | Search what is missing                                       |
| `lazylibrarian`    | Search the books you want                                    |
| `aurral`           | Repair the broken files, search the failed tracks            |
| `cross-seed`       | Start its search, forget its dead ends                       |
| `seerr`            | Say why a show is only partly available, and search the rest |
| `nas`              | Clean up the Leftovers                                       |
| `farm`             | Change a setting of [`ratio`](../modules/ratio.md)           |

With Claude Code, the [`checkup`](../../.claude/skills/checkup/SKILL.md) skill does it and
lets you click.

## Troubleshooting

**"The Clone must be on main without local changes".** You edited a file on the NAS. Look
at it, then put it back:

```bash
git status
```

**`verify` fails on "every variable the enabled services require".** It names the missing
ones. Those of a service you turned off can stay empty.

**The kill switch "cannot be checked".** Gluetun is not running.

## For whoever changes it

[`services/check`](../../services/check) is the tool. It runs once in a container and
exits. Its [compose file](../../services/check/compose.yaml) has three services, so each
command only gets the rights it needs:

| Service  | Network         | Rights                                                           |
| -------- | --------------- | ---------------------------------------------------------------- |
| `check`  | `internal-zone` | Reads the databases and the Media tree, and Docker by a proxy    |
| `repair` | None            | Writes to the music and the Soulseek downloads                   |
| `verify` | The host        | Root, with the Docker socket, to cut the VPN and read the mounts |

The facts that only the host knows, such as the ZFS pools, come from
[`nas.sh`](../../scripts/nas.sh). [`tools/checkup`](../../tools/checkup) is the part that
runs on your computer. A new promise goes in
[`verify/mod.rs`](../../services/check/src/verify/mod.rs).
