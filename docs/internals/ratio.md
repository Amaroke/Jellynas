# Inside ratio

How [`services/ratio`](../../services/ratio) works, for whoever changes it. To
install it, read [Private tracker ratio](../modules/ratio.md).

`ratio` is one Rust program with one loop. It reads qBittorrent, the trackers and
Prowlarr, decides, writes, then waits a minute. A second thread serves a small
HTTP API to the Dashboard and policy. It has no database: its state is one JSON
file.

## One run

`run_once` in [`main.rs`](../../services/ratio/src/main.rs) does everything, in
this order:

1. **Prepares qBittorrent.** Creates the missing categories, turns off the share
   limits and the queue, sets the call to cross-seed.
2. **Reads each account** that has an `API_KEY`, and compares it with the floor.
3. **Counts the torrents** in the Ledger, and once a day logs one line per
   Origin.
4. **Counts the accounts entered by hand**: the totals entered, plus what
   qBittorrent moved since.
5. **Runs a Credit pass** when 8 hours have gone by.
6. **Pauses or opens** the indexers in Prowlarr, then retries the ones a timeout
   left disabled.
7. **Sets the priorities** in Prowlarr.
8. **Files the Library**, once an hour: moves torrents into the Farm, or back.
9. **Removes the finished public torrents**, if the Switch is on.
10. **Tags every torrent** with its Origin, and removes every other tag.
11. **Weighs the Farm**, once an hour or when its torrents change.
12. **Records the day** of each tracker, and builds the board.

A run that loses qBittorrent stops there and logs "Cannot run the Farm". The
other failures only skip their own step. The state is saved after each run,
failed or not.

The next run starts a minute after the end of the last one, or at once after a
change in the Dashboard.

## How it decides

### Which tracker a torrent belongs to

The first tracker whose `ANNOUNCE` is in the announce URL. The Ledger remembers
the answer, so a torrent keeps its tracker when qBittorrent stops naming one.

A torrent is public when it has an announce URL, no private flag, and none of
your trackers. A private torrent of a tracker missing from `.env` is therefore
never removed. A torrent of Nyaa is public even with the private flag, which some
release groups set on their public torrents.

### Whether the Library still holds a file

By counting hardlinks. Radarr and Sonarr import with a hardlink, so an imported
file has one link in the torrents tree and one in the Media tree. `ratio` only
sees the torrents tree, read-only. When a file has more links than `ratio` can
find there, the Library holds the rest.

The weight of the Farm uses the same idea: a file linked from outside the Farm
weighs nothing, and a file shared by two of its torrents weighs once.

This needs the torrents and the Library on the same filesystem. If no file of a
torrent can be read, `ratio` leaves that torrent where it is.

### The priority of a tracker

25 divided by its ratio, rounded, between 2 and 50. It changes only once the
exact value is at least 0.75 away from the current one, so a ratio on a rounding
edge does not flip it. A tracker under its floor gets 50, and so does one that
counts no download yet.

### How a tracker is paused

`ratio` creates a sync profile named Paused in Prowlarr, with RSS, automatic and
interactive search off, and moves the indexers onto it. It remembers the profile
each one had. If it lost it, it takes the first other profile, so an indexer
never stays paused by accident.

### Which API a tracker speaks

`ratio` tries three paths and keeps the first one that gives a profile:
`/api/user/profile`, `/api/me`, then `/api/user` for UNIT3D. These calls go
through the proxy of Gluetun, so a tracker only sees the address of the VPN.

### Who pays for a download

Radarr or Sonarr says which movie or show a torrent holds. Seerr says who
requested it first. If one of them cannot be read, nothing is charged and the
downloads wait for the next pass. In the same way, an unread tracker or lldap
leaves the upload for later. The highest upload ever read is kept, so a total
that drops and comes back is not shared twice.

## Files

Both are in `${APPDATA_ROOT}/ratio`.

| File            | Holds                                                         | If it is broken          |
| --------------- | ------------------------------------------------------------- | ------------------------ |
| `state.json`    | the Ledger, 30 days per tracker, the Credits, the hand totals | `ratio` refuses to start |
| `controls.json` | what you set in the Dashboard                                 | the defaults take over   |

A control `ratio` no longer knows is dropped from `controls.json` at start.

## HTTP API

On port 8000, for the Docker network only. It has no password.

| Call                   | Body                          | Does                                                 |
| ---------------------- | ----------------------------- | ---------------------------------------------------- |
| `GET /board`           |                               | Everything the Dashboard shows                       |
| `POST /controls`       | `{"name": ..., "value": ...}` | Changes a setting, then starts a run                 |
| `POST /credit/disable` | `{"account": ...}`            | Hands the positive Credit of an Account to the Admin |
| `POST /credit/enable`  | `{"account": ...}`            | Gives it back                                        |

| Control         | Value                                        |
| --------------- | -------------------------------------------- |
| `clean_public`  | `true` or `false`                            |
| `force_upgrade` | `true` or `false`                            |
| `totals:<NAME>` | `{"uploaded_gb": ..., "downloaded_gb": ...}` |
| `weight:<id>`   | 0 or more                                    |

policy calls the two `/credit` ones for
[idle Accounts](../install/5-accounts.md#the-idle-accounts). Calling one twice changes
nothing more. A debt is reset to zero, and does not come back.

## cross-seed

[`config.js`](../../services/cross-seed/config.js) reads everything from `.env`.
The settings that may surprise you:

- `matchMode: "flexible"` accepts a torrent whose files are named differently,
- `skipRecheck: true` seeds a full match at once, without reading the files
  again,
- `linkType: "hardlink"` takes no disk, but needs one filesystem,
- `excludeOlder` and `excludeRecentSearch` search a torrent again for 15 days, at
  most once every 3 days.

It searches as soon as a torrent finishes, reads the RSS of the trackers every 10
minutes, and searches again once a day.

## Discord

The Dashboard posts both messages, since it already reads the board.

- [`farm_post.rs`](../../services/dashboard/src/farm_post.rs) draws the trackers
  as an SVG, turns it into a PNG without any browser, and keeps one message per
  day. It edits it every hour, and at once when a setting changes or a tracker
  crosses its floor.
- [`credit_post.rs`](../../services/dashboard/src/credit_post.rs) edits its
  message after each pass, and posts a new one once the last is 48 hours old.

## Where to change what

| To change                                   | Look in                                                                                                         |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| the week, the hour or the day before a move | constants of [`farm.rs`](../../services/ratio/src/farm.rs)                                                      |
| the priority formula                        | [`priority.rs`](../../services/ratio/src/priority.rs)                                                           |
| the 8 hours and the half the Admin keeps    | [`credit.rs`](../../services/ratio/src/credit.rs)                                                               |
| the profile of a new kind of tracker        | `account_of` in [`clients.rs`](../../services/ratio/src/clients.rs)                                             |
| a new Switch or setting                     | [`state.rs`](../../services/ratio/src/state.rs), then [`sections.js`](../../services/dashboard/web/sections.js) |
| the variables of a tracker                  | [`trackers.rs`](../../services/ratio/src/trackers.rs)                                                           |
| the retry after a timeout                   | [`unblock.rs`](../../services/ratio/src/unblock.rs)                                                             |

The tests sit in the same files, with fake clients in place of every service:

```bash
cargo test -p ratio
```

The tests of the hardlinks only run on Linux and macOS.
