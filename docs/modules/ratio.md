# Private tracker ratio

Optional. Skip this page if you use no private tracker.

It requires [qBittorrent and Prowlarr](../install/7-downloads.md), and
[Radarr and Sonarr](../install/8-movies-and-shows.md).

## What it does

A private tracker expects you to upload at least a part of what you download.
This module protects that ratio on any number of trackers, without giving up the
movies and shows they hold:

- it stops downloading from a tracker whose ratio falls too low,
- it keeps seeding what the Library no longer needs,
- it seeds the same files on your other trackers, without downloading them again,
- it shares the upload between the people who send Requests, if you want it to.

Three services do the work. `ratio` is homemade and decides. `cross-seed` finds
the files your other trackers also hold. The Dashboard shows the result and
posts it to Discord.

Words with a capital, such as Farm or Credit, are defined in
[CONTEXT.md](../../CONTEXT.md).

## How it works

### The Ratio floor

`ratio` reads your account on each tracker every minute. Under a ratio of 2, it
pauses the indexers of that tracker in Prowlarr, so Radarr and Sonarr stop
downloading from it. Seeding goes on. Once the ratio is back over 2, it opens
them again.

I chose 2 as a safety margin: it stays well above what trackers ask for, so one
large download never puts the account in danger. `RATIO_FLOOR` changes it, for
every tracker at once.

An account that cannot be read counts as under the floor. When in doubt,
`ratio` spends nothing.

Over the floor, the tracker with the best ratio is asked first. `ratio` sets the
"Indexer Priority" of each tracker in Prowlarr, where a lower number wins:

| Account ratio   | Priority |
| --------------- | -------- |
| 2               | 13       |
| 3               | 8        |
| 5               | 5        |
| under the floor | 50       |

Priority 1 stays free for a public tracker, which costs no ratio. See
[Add the indexers](../install/7-downloads.md#5-add-the-indexers).

### The Farm

The Farm is the `farm` category of qBittorrent: the torrents kept only to seed.
Two things fill it, and neither downloads anything:

- **cross-seed** adds the torrents of your trackers whose files you already
  have, as hardlinks. qBittorrent tells it about each finished torrent.
- **The Library lets go.** You delete a movie, or Radarr replaces it with a
  better release. Its torrent then moves to the Farm and keeps seeding, once it
  has seeded for a day.

A torrent of your trackers never leaves the Farm by itself. Its budget, 100 GB
by default, is only a gauge: nothing is deleted when it is full. The gauge counts
the disk the Farm alone holds, so a file the Library also links weighs nothing.

Public torrents are different. They leave after a week of seeding, or sooner once
they uploaded their own size, but never in their first hour. "Clean Public
torrents" in the Dashboard turns that off.

### The Credit

Everyone's Requests download with your account. The Credit shows who uses what.
It blocks nothing, even below zero.

Every 8 hours, `ratio` takes what each tracker counted as new upload:

- under the Ratio floor, you keep all of it,
- over it, you keep half, and the other Accounts split the rest by their Weight,
  1 by default.

Then it charges what the Library downloaded from your trackers to the first
Account that requested each movie or show, later episodes and upgrades included.
These cost nothing: a full freeleech, your own Requests, and a download no
Request explains. A declined Request does not count.

The first pass shares all the upload your accounts already have. It charges no
past download.

## Before you start

- **Read the rules of each tracker.** Some forbid automated downloads or
  cross-seeding, or limit how many torrents you download at once.
- **Set no seeding goal in Prowlarr.** It would stop the torrent once reached,
  and Radarr or Sonarr would then remove it. Without one, a private torrent seeds
  forever, so it never becomes a Hit and run, which gets accounts banned.
- **Never use a tool that fakes upload.** Trackers detect them and ban the
  account.
- **`ratio` takes over a part of qBittorrent.** It turns off the torrent queue
  and the global share limits, sets the program run when a torrent finishes, and
  **deletes every tag it did not create**.

## Set it up

### 1. Add the tracker to Prowlarr

1. In Prowlarr, Indexers, click "Add Indexer", pick your tracker and fill in what
   it asks for.
2. Add the `vpn` tag, so its searches and torrent files go through the
   [VPN](../install/7-downloads.md#5-add-the-indexers). Without it, the tracker sees your
   home address.
3. Click "Show Advanced". Leave "Seed Ratio" and "Seed Time" empty. Set "Query
   Limit", per "Hour", to a quarter of what the tracker allows: Prowlarr, Radarr,
   Sonarr and `ratio` share the same allowance.
4. Click "Test", then "Save".
5. Edit it again and note its id, the number in its Torznab URL:
   `http://prowlarr:9696/<id>/api`.

Leave its "Indexer Priority" alone, since `ratio` sets it. In Settings > Apps,
Radarr and Sonarr must stay on "Full Sync", or the pauses never reach them.

### 2. Fill in .env

Each tracker takes one numbered block. Add as many as you want, gaps are fine:

```dotenv
TRACKER_1_NAME=alpha
TRACKER_1_DISPLAY_NAME=Alpha
TRACKER_1_ANNOUNCE=alpha
TRACKER_1_URL=https://tracker.example
TRACKER_1_API_KEY=
TRACKER_1_INDEXER_IDS=3,7
```

| Variable       | What to put                                                                                |
| -------------- | ------------------------------------------------------------------------------------------ |
| `NAME`         | A short name: letters, digits and dashes. Never change it, the history is kept under it    |
| `DISPLAY_NAME` | The name shown on the Dashboard and Discord. `NAME` when empty                             |
| `ANNOUNCE`     | A word of the announce URL, to recognise the torrents of this tracker. `NAME` when empty   |
| `URL`          | The address of the site. Required with an `API_KEY`                                        |
| `API_KEY`      | A key that may only read your profile. Leave it empty when the tracker has no such API     |
| `INDEXER_IDS`  | The ids noted in Prowlarr, comma separated. Leave public trackers out, they bring no ratio |

Then set the login of qBittorrent in `QBITTORRENT_USER` and
`QBITTORRENT_PASSWORD`, and a new key in `CROSS_SEED_API_KEY`:

```bash
openssl rand -hex 24
```

Apply `.env`:

```bash
docker restart doco-cd
```

`ratio`, `cross-seed` and the Dashboard receive the whole `.env`, every secret
included. Compose only passes the variables a file names, and it cannot name a
number of trackers it does not know.

### 3. Approve each download yourself

A download from a private tracker reaches qBittorrent stopped. It costs nothing
until you start it. Do this at once: until then, Radarr and Sonarr download from
the new tracker without asking.

1. In Radarr, Settings > Download Clients, add a second qBittorrent client with
   the same host, port, login and category as the first. Name it
   `qBittorrent <DISPLAY_NAME>` and set "Initial State" to "Stopped".
2. In Settings > Indexers, edit the indexer of the tracker, click "Show
   Advanced" and set its "Download Client" to that new client. For French
   releases, also set "Multi Languages" to "Original" and "French".
3. Set the "Download Client" of every public indexer to the first client.
   Without one, Radarr spreads its downloads over all the clients, and some of
   them wait stopped.
4. Do the same in Sonarr.

The qBittorrent row of the Dashboard counts the torrents that wait. Start one in
qBittorrent to approve it. To refuse it, remove it from Activity > Queue in
Radarr or Sonarr with "Blocklist Release", and the app searches for another one.

Books skip this step: LazyLibrarian downloads without approval, since a book
weighs little.

### 4. Enter the totals of a tracker without an API

Skip this if every tracker has an `API_KEY`.

Open the Farm section of the Dashboard and copy the uploaded and downloaded
totals of your profile into "Account totals", in GB, 1 TB being 1024 GB.
`ratio` adds what qBittorrent transfers from then on. Until you enter them, the
tracker stays paused. Enter them again when they drift from the site.

### 5. Turn on the Credit (optional)

Create the `ratio` user of [lldap](../install/5-accounts.md#3-create-the-groups-and-the-services), then set
`LLDAP_RATIO_PASSWORD` and `SEERR_API_KEY` in `.env`. Without both, the Credit
stays off. Weights are in the Farm section of the Dashboard, and a new one
applies from the next pass. A Weight of 0 leaves an Account out.

### 6. Post to Discord (optional)

Two messages exist, both in French. Leave a webhook empty and its message is
never posted.

| Message                                             | Variables                                                      |
| --------------------------------------------------- | -------------------------------------------------------------- |
| A picture of every tracker, for you, updated hourly | `DISCORD_FARM_WEBHOOK_ID` and `DISCORD_FARM_WEBHOOK_TOKEN`     |
| The Credit of each Account, updated at each pass    | `DISCORD_CREDIT_WEBHOOK_ID` and `DISCORD_CREDIT_WEBHOOK_TOKEN` |

For each one, create a webhook in the settings of its channel, Integrations >
Webhooks, and copy its URL, `https://discord.com/api/webhooks/<id>/<token>`.
Restart doco-cd after any change of `.env`.

![The message on Discord: for each tracker, its ratio, thirty days of upload and download, and the totals](../images/farm-discord.png)

## Check that it works

1. The logs of `ratio` name your trackers, without any "Cannot" after that:

   ```bash
   docker logs ratio
   ```

2. The logs of `cross-seed` say `Server is running on port 2468`:

   ```bash
   docker logs cross-seed
   ```

3. In Prowlarr, the priority of each tracker has changed from its default, 25.
4. In qBittorrent, the `farm` category exists. After a torrent finishes, View >
   Log shows the `curl` command that calls cross-seed.
5. From the Clone, this prints the ratio of each tracker, its floor and the
   torrents at risk of a Hit and run:

   ```bash
   sudo sh scripts/check.sh farm
   ```

## Troubleshooting

**A tracker stays paused.** Its ratio is under the floor, or unknown. The logs of
`ratio` say "Cannot read the profile" when the URL or the key is wrong.

**I want to keep a tracker off myself.** Turn its indexer off in Prowlarr. Do
not move it to the Paused profile: `ratio` takes it out once the ratio is over
the floor.

**`ratio` restarts in a loop.** Its last log line names the variable to fix: an
`API_KEY` without a `URL`, two trackers with the same `NAME`, or a `NAME` with
other characters than letters, digits and dashes. It also stops when it cannot
read its own state file, rather than start again from nothing.

**My tags disappeared from qBittorrent.** `ratio` keeps one tag per torrent, the
one that says where it comes from. Use categories for your own sorting.

**A tracker timed out, and nothing uses it any more.** Prowlarr, Radarr and
Sonarr each leave a failing indexer alone for a while. `ratio` tests it again as
soon as the tracker answers. Without an `API_KEY`, it cannot tell, so test the
indexer by hand.

**The Credit does not move.** The logs give the reason of each pass:

```bash
docker logs ratio 2>&1 | grep Credit
```

**I want to start over.** The history, the Credits and the count of a tracker
without an API all live in `${APPDATA_ROOT}/ratio/state.json`. Deleting it
erases them together, and the first pass shares all your upload again. Stop
`ratio` and keep a copy first.

To change how it works, read [the internals of ratio](../internals/ratio.md).
