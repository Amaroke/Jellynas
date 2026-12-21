# Discord

Optional. Requires [Deploy](../install/4-deploy.md) and a Discord server you manage.

## What it does

`discord-posts` keeps a Discord server up to date for your Friends: the links, the
guides, what changed, what arrived in the Library, and what became of their requests.

This page also covers `pr-radar`, which shows your pull requests of GitHub on the
Dashboard.

## What is mine, and what you can use

This module is the most personal one. Read this before you fill in a webhook:

| Channel       | What it posts                                                | Useful to you as it is?                             |
| ------------- | ------------------------------------------------------------ | --------------------------------------------------- |
| `LINKS`       | Addresses and apps                                           | If you run the same four apps. The address is yours |
| `NEWS`        | My welcome text, with my rules. Also the notices of `policy` | Only if my rules suit you                           |
| `TUTOS`       | How to use each app, with my videos                          | If you run the same apps                            |
| `PATCH`       | What I changed, for my Friends                               | No                                                  |
| `SUGGESTIONS` | An invitation to post ideas                                  | If you read them                                    |
| `ISSUES`      | The open issues of this repo, each day without a ping        | No, they are requests of my Friends                 |
| `ARRIVALS`    | Each movie and episode that arrives in your Library          | Yes                                                 |

Every text is in French, and written by me in
[`discord-posts`](../../discord-posts). **If you follow this repo without a copy of
your own, a webhook you fill in posts my words on your server, and each change I
make.** Leave a pair empty and its channel is skipped.

## How it works

- Each folder of `discord-posts/` is a channel, and each file a message. A new file is
  posted, a changed one is edited, a deleted one is removed.
- It runs every night at 0:30. Nothing goes out at the moment of a deploy.
- Messages on Discord cannot be reordered. So a file placed before others makes the
  service delete and post again everything after it, which loses the reactions.
- It never deletes more than 3 messages of a channel in one night by itself. Beyond
  that, it changes nothing and waits for you.
- The Arrivals are read from Jellyfin every 10 minutes. A movie gets its own message,
  and the episodes of a show share one per day. A better version of a film you own is
  not announced again. Neither is the Private library.

## Set it up

### 1. Create the webhooks

For each channel you want:

1. In Discord, open the settings of the channel, Integrations > Webhooks, and create
   one.
2. Copy its URL, `https://discord.com/api/webhooks/<id>/<token>`.
3. Split it in `.env`, for example for the Arrivals:

   ```dotenv
   DISCORD_ARRIVALS_WEBHOOK_ID=<id>
   DISCORD_ARRIVALS_WEBHOOK_TOKEN=<token>
   ```

Treat the token as a password: with it, anyone can post in the channel.

Then restart doco-cd:

```bash
docker restart doco-cd
```

On its first run, the service records your whole Library and announces nothing. Only
what arrives after that is posted.

### 2. Tell it who is who

`discord-posts` can tag a Friend, when their request is done or when their Account is
about to be deleted. Create `${APPDATA_ROOT}/discord-posts/friends.toml` on the NAS:

```toml
[admin]
<name> = "111111111111111111"

[friends]
<name> = "222222222222222222"
```

The number is the Discord id. Turn on Developer Mode in Discord, then right click the
person, "Copy User ID". This file stays on the NAS. Without it, names show as plain
text.

### 3. Publish now

Open `https://actions.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/actions` and click "Messages
Discord" to publish without waiting for the night. From the Clone, you can also see
what would change first:

```bash
sudo sh scripts/check.sh api discord-posts GET /api/posts
sudo sh scripts/check.sh api discord-posts POST '/api/publish?channel=links'
```

Add `force=true` to accept more than 3 deletions.

## Write your own messages

With your own copy of the repo, change the files of `discord-posts/`:

- The number in front of the name sets the order: `01-links.md`.
- The first `#` heading becomes the title. The rest is the text, 4096 characters at
  most.
- `${DOMAIN}` and `${CADDY_HTTPS_PORT}` are replaced by yours.
- A line that starts with 📺 and a link becomes a message of its own, so that Discord
  shows the video.
- A line `🖼️ <file>` shows an image of the same folder. Discord loads it from GitHub,
  from this repo, so change `IMAGES` in
  [`publish.rs`](../../services/discord-posts/src/publish.rs) too.
- A Patch note is named after its date, and says which pull request it goes up to.

Check them before you merge:

```bash
cargo test -p discord-posts
```

For the issues, change `GITHUB` in
[`issues.rs`](../../services/discord-posts/src/issues.rs) to your repo.

Three skills of Claude Code help me with this:
[`write-discord`](../../.claude/skills/write-discord/SKILL.md) drafts a message,
[`publish-discord`](../../.claude/skills/publish-discord/SKILL.md) publishes it, and
[`feedback-to-issues`](../../.claude/skills/feedback-to-issues/SKILL.md) turns what
the Friends wrote into issues.

## PR radar

`pr-radar` follows the pull requests of all your GitHub repos, and the ones you opened
elsewhere. It reads GitHub every 3 minutes, and shows them in the Dashboard and at
`https://prs.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/pulls`.

1. In GitHub, Settings > Developer settings > Fine-grained tokens, create a token for
   "All repositories", read-only, with the permissions Pull requests, Commit statuses
   and Actions.
2. Copy it to `PR_RADAR_GITHUB_TOKEN`, and restart doco-cd.

Without a token, it cannot start. Shut it down in the
[Dashboard](../operate/dashboard.md) if you do not want it.

## The other webhooks

They belong to other pages:

| Variables                               | What arrives there                         | Page                                   |
| --------------------------------------- | ------------------------------------------ | -------------------------------------- |
| `DISCORD_ALERTS_WEBHOOK_ID`, `_TOKEN`   | Everything that breaks                     | [Monitoring](../operate/monitoring.md) |
| `DISCORD_PLAYBACK_WEBHOOK_ID`, `_TOKEN` | Who watches what                           | [Jellyfin](../install/6-jellyfin.md)   |
| `DISCORD_FARM_WEBHOOK_ID`, `_TOKEN`     | The board of the trackers, without a ping  | [Private tracker ratio](ratio.md)      |
| `DISCORD_CREDIT_WEBHOOK_ID`, `_TOKEN`   | The Credit of each Account, without a ping | [Private tracker ratio](ratio.md)      |
| `DISCORD_MUSIC_WEBHOOK_ID`, `_TOKEN`    | The panel of the music bot                 | [Music bot](music-bot.md)              |

## Check that it works

```bash
docker logs discord-posts --tail 20
```

Each channel says what was posted, edited or skipped.

## Troubleshooting

**A channel does not move.** One of its files is broken, or more than 3 messages would
be deleted. `GET /api/posts`, above, names the problem.

**A message I deleted on Discord came back.** The folder decides. Delete the file.

**A Friend is not tagged.** Their name in `friends.toml` must be the one the issue says,
without regard to the case.

**The Arrivals stay silent.** `JELLYFIN_API_KEY` is empty, or the movie is still waiting
for Jellyfin to identify it, an hour at most.

How it is written: [Inside the bots](../internals/bots.md#discord-posts).
