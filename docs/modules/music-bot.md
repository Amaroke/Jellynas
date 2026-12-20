# Music bot

Optional. Requires [Music](music.md) and a Discord server you manage.

## What it does

A Discord bot that plays music in a voice channel. It plays the albums and the
playlists of Aurral, and links from YouTube, Spotify and Deezer.

## How it works

- Every track is looked up in Aurral first. Only when your Library lacks it does
  the bot play it from YouTube, with yt-dlp.
- A Spotify or Deezer link only gives names. The audio still comes from Aurral or
  YouTube, so no link needs an account or an API key.
- `/play` alone starts the Shuffle: the whole Library in random order, every track
  once before any comes back. What people add goes in the Queue, which plays first.
- Only the members who have the `MusicDJ` role can use it.
- It leaves a voice channel after one minute alone, or five minutes without
  playing.

Some things are in the code and not in `.env`: the name of the role, and the
nickname `BigG du RJ`, which the bot takes back each time it leaves a channel. Both
are at the top of [`rules.rs`](../../services/music-bot/src/rules.rs). The help text
of the panel is in French, in [`help.rs`](../../services/music-bot/src/help.rs).

## Set it up

### 1. Create the Discord application

1. On the [developer portal](https://discord.com/developers/applications), click
   "New Application" and name it.
2. In Bot, click "Reset Token" and copy it to `DISCORD_TOKEN`.
3. In OAuth2 > URL Generator, tick the scopes `bot` and `applications.commands`,
   then these permissions: View Channels, Send Messages, Embed Links, Attach Files,
   Read Message History, Change Nickname, Connect, Speak, Set Voice Channel Status.
4. Open the generated URL and add the bot to your server.
5. In Discord, User Settings > Advanced, turn on Developer Mode. Right click your
   server, "Copy Server ID", and paste it into `DISCORD_GUILD_ID`.
6. In Server Settings > Roles, create `MusicDJ` and give it to whoever may play
   music.

### 2. Give it a user in Aurral

In Aurral, create a user with the admin role, for the bot alone, and copy its login
to `MUSIC_BOT_AURRAL_USERNAME` and `MUSIC_BOT_AURRAL_PASSWORD`. A normal user would
only see its own playlists.

### 3. Pick a channel for the panel

The panel is one message at the bottom of a channel, with the commands, the track
playing and four buttons: Pause, Skip, Stop and Shuffle.

Create a webhook in that channel and split its URL,
`https://discord.com/api/webhooks/<id>/<token>`, into `DISCORD_MUSIC_WEBHOOK_ID` and
`DISCORD_MUSIC_WEBHOOK_TOKEN`. The bot only reads from it which channel to use, and
deletes what that webhook posted, so do not share it with anything else.

Without a webhook, the panel shows only while music plays, in the channel of the
last command.

### 4. Start it

```bash
docker restart doco-cd
```

## The commands

| Command              | Does                                                       |
| -------------------- | ---------------------------------------------------------- |
| `/play`              | Starts the Shuffle                                         |
| `/play <search>`     | Shows what matches in Aurral, and adds what you pick       |
| `/play <link>`       | Adds a track, an album, a playlist or an artist            |
| `/artist <search>`   | Adds the tracks of an artist, in random order              |
| `/album <search>`    | Adds an album, in order                                    |
| `/playlist <search>` | Adds a playlist of Aurral, in order                        |
| `/pause`             | Pauses or resumes                                          |
| `/skip`              | Goes to the next track                                     |
| `/stop`              | Empties the Queue, ends the Shuffle and leaves the channel |
| `/queue`             | Shows what plays and what comes next                       |
| `/volume <0-100>`    | Sets the volume, 50 at start                               |

## Check that it works

Join a voice channel and type `/play`. The bot joins, plays, and its panel shows the
track.

## Troubleshooting

**The container restarts in a loop.** One of its variables is empty. Its logs
name it.

**It answers that you need the role.** Give yourself `MusicDJ`.

**Nothing from YouTube plays any more.** YouTube changed something. Update yt-dlp: its
version is in the [`Dockerfile`](../../Dockerfile), and Renovate opens the pull
request.

**A long Spotify playlist is cut.** The bot reads the public page of Spotify, which
does not always list everything.

How it is written: [Inside the bots](../internals/bots.md#music-bot).
