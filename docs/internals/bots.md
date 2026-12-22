# Inside the bots

How the five homemade services that talk to Discord or GitHub work, for whoever
changes them. To install them, read [Music bot](../modules/music-bot.md),
[Discord](../modules/discord.md), [Twitch drops](../modules/twitch.md) and
[Upgrades](../modules/upgrades.md).

| Service                                               | Speaks to Discord as          | State on disk                                |
| ----------------------------------------------------- | ----------------------------- | -------------------------------------------- |
| [`music-bot`](../../services/music-bot)               | A bot, connected all the time | None                                         |
| [`discord-posts`](../../services/discord-posts)       | One webhook per channel       | `state.json`, `issues.json`, `arrivals.json` |
| [`twitch-drops-bot`](../../services/twitch-drops-bot) | A bot, for its buttons        | `state.json`                                 |
| [`grabs-bot`](../../services/grabs-bot)               | A bot, for its buttons        | `state.json`                                 |
| [`pr-radar`](../../services/pr-radar)                 | Nothing, it reads GitHub      | `state.json`                                 |

A webhook can only post. Buttons and commands need a bot, with its own token. That is
the whole reason for the difference.

## Music bot

A track is chosen, found, opened, then played:

1. [`commands.rs`](../../services/music-bot/src/commands.rs) reads the command, and
   [`links.rs`](../../services/music-bot/src/links.rs) turns a link into a list of
   artists and titles.
2. [`player.rs`](../../services/music-bot/src/player.rs) holds the Queue and the
   Shuffle. The Shuffle is a deck: it deals every track once, then mixes again.
3. [`matching.rs`](../../services/music-bot/src/matching.rs) looks for the track in
   Aurral. If nothing is close enough,
   [`youtube.rs`](../../services/music-bot/src/youtube.rs) asks yt-dlp.
4. [`ahead.rs`](../../services/music-bot/src/ahead.rs) does all this for the next track
   while the current one plays, since YouTube takes several seconds to open. What it
   prepared is good for 4 hours.

Five tracks in a row that fail stop the player, so a YouTube that is down does not spin
through the whole Library.

[`rules.rs`](../../services/music-bot/src/rules.rs) holds the decisions without any
Discord in them: who may command, when to leave, what the status says. The tests start
there.

The bot signs in to Aurral with a password, since its music API takes no key.
`/health` fails when the connection to Discord has been silent for 90 seconds.

## discord-posts

Four jobs in one program, each with its own state, so one that fails leaves the others
alone:

| Job                                                           | When                                   |
| ------------------------------------------------------------- | -------------------------------------- |
| [`publish.rs`](../../services/discord-posts/src/publish.rs)   | 0:30, or on demand                     |
| [`issues.rs`](../../services/discord-posts/src/issues.rs)     | Every hour, and the whole list at 0:00 |
| [`arrivals.rs`](../../services/discord-posts/src/arrivals.rs) | Every 10 minutes                       |
| [`notice.rs`](../../services/discord-posts/src/notice.rs)     | When `policy` asks                     |

### How a channel is put in order

A message is known by its file name without the number, so `03-tempus.md` renamed to
`05-tempus.md` keeps its message. For each channel, the service compares the files with
the messages it posted:

1. Same order, changed text: it edits.
2. A new file at the end: it posts.
3. Anything else: it finds the first message out of place, deletes from there, and posts
   again in order.

A file with a problem blocks its whole channel, because skipping it would break the
order.

### What counts as an Arrival

An item is known by its Jellyfin id, and by what it is: the ids of the movie, or the
show, season and number of the episode. Jellyfin gives a new id to a file that was
replaced, so the first one alone would announce each upgrade.

### HTTP API

On port 8000, for the Docker network only. It has no password.

| Call                                | Does                                                   |
| ----------------------------------- | ------------------------------------------------------ |
| `GET /api/posts`                    | What the next run would do, channel by channel         |
| `POST /api/publish?channel=&force=` | Publishes now, one channel or all                      |
| `POST /api/notice`                  | One message in the news channel, for the Idle Accounts |
| `GET /actions`, `GET /actions.json` | The page with the button, at `actions.lan`             |
| `POST /actions/discord`             | Runs it                                                |

A new channel is a new folder, a `DISCORD_<CHANNEL>_WEBHOOK_ID` and `_TOKEN` pair in its
[compose file](../../services/discord-posts/compose.yaml), and the same pair in
[`.env.example`](../../.env.example).

## twitch-drops-bot

[`offers.rs`](../../services/twitch-drops-bot/src/offers.rs) keeps one offer per game:
waiting, kept or masked. Every minute it reads the list and the campaigns from the API
of the miner, and follows the list first, so what you change there always wins.

A new game is on trial: it sits at the top of the list while its message waits. At the
first start, no game is put on trial, or a hundred of them would push yours down.

Caddy sends two files of the page of the miner to the bot. The first is the `app.js` of
the miner with [`mask.js`](../../services/twitch-drops-bot/src/mask.js) added at its
end. The second is the list of masked games. If the bot fails, Caddy takes the original
from the miner.

`/health` fails 15 minutes after the last refresh that reached both the miner and
Discord.

## grabs-bot

[`grabs.rs`](../../services/grabs-bot/src/grabs.rs) reads the queues of Radarr and
Sonarr every 30 seconds and keeps one Grab message per torrent, known by its hash. The
records of a season pack share one hash, so they share one message.

A stopped Upgrade whose score is below the `cutoffFormatScore` of the quality profile
of its movie or series is removed from the queue and blocklisted, with no message. The
score is the `customFormatScore` of its `grabbed` event in the history, read from the
title of the release. The queue scores the name of the torrent, which often lacks words
of that title, such as the VOSTFR Prowlarr adds to the releases of Nyaa.

Otherwise, the torrent first takes back that title in qBittorrent when its name differs:
Radarr and Sonarr score the name of the torrent again to import it, and keep it as the
`SceneName` of the file. Without it, an x265 release that lost its VOSTFR scores below
the H264 file it replaces, and stays waiting for an import that never comes. The files
of the torrent keep their names, so it keeps seeding.

Then a torrent it has never seen gets its message:

1. Running or finished in qBittorrent: it stays as it is. That covers the first start.
2. An Upgrade, every episode of it holding a file already, from an indexer whose name
   does not start with "Nyaa": it waits stopped for "Lancer" or "Refuser".
3. Anything else: the bot starts it.

Then the message follows qBittorrent: a torrent started or stopped there shows it. A
grab that fails on its own leaves the others alone, and comes back at the next refresh.

A torrent stopped in qBittorrent before the end of its download, and in neither queue,
gets a message too, with "Reprendre": a manual add, a book, a torrent of the Farm. Its
message follows qBittorrent, and closes once the download ends or the torrent leaves.
A finished torrent that is stopped gets none, since ratio decides when it seeds.

A torrent that left the queue is looked up in the history of its app, by its hash. An
import or a failure there closes the message. With nothing there for an hour, the
message says it is gone. No message is ever deleted: a closed one stays on Discord as
the history of the grab, with no buttons, and the `content` is sent empty so that the
embed alone holds the stage and its color. The `style` of `state.json` names the
look the messages have: when the code brings a newer one, the first refresh edits every
message it still tracks into it. A closed grab is forgotten after 30 days,
so a hash seen again in that time posts nothing.

Once a day, at the first refresh after 08:00 UTC, the bot posts a silent report: the
`totalRecords` of `wanted/cutoff` and `wanted/missing` in Radarr and Sonarr, the file
deletions of `history/since` whose reason is `Upgrade`, and its own grabs of the last
24 hours. The day of the last report is kept in `state.json`.

[`message.rs`](../../services/grabs-bot/src/message.rs) draws each stage and its
buttons. The Account ratio comes from the board of `ratio`: a Tracker counts when the
name of the indexer holds its name.

`/health` fails 5 minutes after the last refresh that reached Radarr, Sonarr and
qBittorrent.

## pr-radar

[`github.rs`](../../services/pr-radar/src/github.rs) asks the GraphQL API every 3
minutes for the pull requests of your repos, the ones you opened elsewhere, and those
closed in the last 48 hours. [`page.rs`](../../services/pr-radar/src/page.rs) sorts
them: ready, waiting, to fix, drafts.

On port 8000: `/pulls` is the page, in French, `/pulls.json` and `/status` are for the
Dashboard, and `/health` fails after three missed reads.

## Try a change

```bash
cargo test -p music-bot -p discord-posts -p twitch-drops-bot -p grabs-bot -p pr-radar
```

The tests use fake versions of Discord, Aurral, GitHub, the miner, Radarr, Sonarr and
qBittorrent. Nothing is
posted.
