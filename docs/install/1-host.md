# 1. Prepare the host

## What it does

This page gets a machine ready: a place on disk for the data, Docker, a copy of
this repo and some swap.

I run it on [TrueNAS
SCALE](https://www.truenas.com/download-truenas-community-edition/). The data
sits on ZFS, with snapshots, and Docker runs on the NAS itself. Any other Linux
with Docker works too. Each step below says what changes there.

## What you need

| What                           | Needed                                                               |
| ------------------------------ | -------------------------------------------------------------------- |
| An x86-64 Linux host           | Yes. The images of this repo are built for that architecture only    |
| Docker with the Compose plugin | Yes. TrueNAS brings its own                                          |
| A domain with its DNS at OVH   | Yes. See [Domain](3-domain.md) to use another DNS provider           |
| An Intel GPU                   | For Jellyfin. See [Jellyfin](6-jellyfin.md) to run without one       |
| A VPN that Gluetun supports    | To download. Without it, the download apps have no connection at all |
| A Discord server               | No. The apps send their messages there, and stay silent without it   |
| A UPS with a USB port          | No. See [UPS](../modules/ups.md)                                     |

[Alternatives](../alternatives.md) names other tools and providers.

## How it works

Four folders hold everything:

| Folder     | What it holds                                 |
| ---------- | --------------------------------------------- |
| `data`     | The downloads and the media, in one tree      |
| `appdata`  | The database and the settings of each service |
| `backup`   | The nightly archives of `appdata`             |
| `jellynas` | The Clone, the copy of this repo on the NAS   |

`data` must be one filesystem. Radarr and Sonarr import a download with a
hardlink, a second name for the same file. The file can then seed and sit in the
Library without taking its size twice. A hardlink cannot cross two filesystems,
and a ZFS child dataset is another filesystem.

The Clone holds the `.env` file with your settings, and the scripts you run by
hand. The NAS is not deployed from it: [Deploy](4-deploy.md) explains how.

## Set it up

### 1. Create the folders

On TrueNAS, with a pool named `tank`:

1. In Datasets, add four datasets to the pool with the "Apps" preset: `data`,
   `appdata`, `backup` and `jellynas`. The preset gives them to the `apps` user,
   whose id is 568.
2. Add no child dataset under `data`.
3. In Apps, click "Configure", choose the pool and save. TrueNAS starts Docker.

On another host, create the same four folders, with `data` on a single
filesystem, and install Docker with the Compose plugin.

### 2. Clone the repo

On TrueNAS, open System > Shell or connect over SSH:

```bash
sudo -i
git clone https://github.com/Amaroke/Jellynas.git /mnt/tank/jellynas
git config --global --add safe.directory /mnt/tank/jellynas
cd /mnt/tank/jellynas
```

The second `git` command is needed because the dataset belongs to `apps`, and Git
refuses to work in a folder of another user.

Every command of these pages runs as root, from this folder. On another host,
clone the repo where you like.

### 3. Add swap

TrueNAS has no swap. Once the memory is full, the kernel drops the code of the
services and reads it back from the disks, again and again, and everything
freezes. [`scripts/zram.sh`](../../scripts/zram.sh) adds 4 GB of compressed swap
that lives in memory.

Run it now, and at every boot:

```bash
sh scripts/zram.sh
midclt call initshutdownscript.create '{"type": "COMMAND", "command": "sh /mnt/tank/jellynas/scripts/zram.sh", "when": "POSTINIT", "enabled": true, "timeout": 30, "comment": "zram swap"}'
```

`midclt` only exists on TrueNAS. On another host, run the script at boot with the
tool of your system, or skip this step if the host already has swap.

## Check that it works

Docker answers, and the swap is there:

```bash
docker compose version
cat /proc/swaps
```

The second command lists `/dev/zram0`, with a size of 4194300 and a priority
of 100.

## Troubleshooting

**Git says "dubious ownership".** The `safe.directory` line above was not run, or
not by the same user. Run it as root.

**The swap is gone after a reboot.** In System > Advanced Settings, check that
"zram swap" is listed under Init/Shutdown Scripts and enabled.

Next: [Settings](2-settings.md).
