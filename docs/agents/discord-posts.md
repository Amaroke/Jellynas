# discord-posts

How the `discord-posts` service keeps the Discord server of the Friends in sync with
the folder `discord-posts/`.

## Channels

| Channel       | What it posts                                          |
| ------------- | ------------------------------------------------------ |
| `LINKS`       | Addresses and apps                                     |
| `NEWS`        | The welcome text and its rules, and notices of policy  |
| `TUTOS`       | How to use each app                                    |
| `PATCH`       | The Patch notes                                        |
| `SUGGESTIONS` | An invitation to post ideas                            |
| `ISSUES`      | The open issues labelled `from:admin` or `from:friend` |
| `ARRIVALS`    | Each movie and episode that reaches the Library        |

Each channel takes `DISCORD_<CHANNEL>_WEBHOOK_ID` and `DISCORD_<CHANNEL>_WEBHOOK_TOKEN`
in `.env`. An empty pair skips the channel.

## The sync

- Each folder is a channel, each file a message. A new file is posted, a changed one
  edited, a deleted one removed.
- It runs every night at 0:30, never at deploy time.
- Discord cannot reorder messages, so a file placed before others makes the service
  delete and post again everything after it, which loses the reactions.
- It deletes at most 3 messages of a channel by itself. Beyond that it waits, and
  `force=true` on the publish call accepts more.
- The Arrivals are read from Jellyfin every 10 minutes. A movie gets its own message,
  the episodes of a show share one per day. A better version is not announced again,
  nor the Private library. The first run records the Library and announces nothing.

## The files

- The number in front of the name sets the order: `01-links.md`.
- The first `#` heading is the title. The rest is the text, 4096 characters at most.
- `${DOMAIN}` and `${CADDY_HTTPS_PORT}` are replaced on the NAS.
- A line that starts with 📺 and a link becomes a message of its own, so Discord shows
  the video.
- A line `🖼️ <file>` shows an image of the same folder, loaded from GitHub (`IMAGES` in
  `services/discord-posts/src/publish.rs`).
- A Patch note is named after its date, and says which pull request it goes up to.
- `cargo test -p discord-posts` checks them.

## Who is who

`${APPDATA_ROOT}/discord-posts/friends.toml` on the NAS maps names to Discord ids, so
a request or an idle Account tags its Friend. The name matches regardless of case.

```toml
[admin]
<name> = "111111111111111111"

[friends]
<name> = "222222222222222222"
```

## By hand

```sh
sudo sh scripts/check.sh api discord-posts GET /api/posts
sudo sh scripts/check.sh api discord-posts POST '/api/publish?channel=links'
```

The first names what would change and why a channel is stuck. The page
`https://actions.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/actions` has the same button.
