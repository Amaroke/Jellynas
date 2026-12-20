# Twitch drops

Optional. Requires [Deploy](../install/4-deploy.md).

## What it does

Some games give rewards, called drops, to whoever watches them on Twitch long enough.
Twitch Drops Miner earns them for you, without downloading any video.

`twitch-drops-bot`, homemade, adds Discord to it: it tells you when a new game has
drops, and you keep or hide the game with a button.

## How it works

- The miner only works on the games of its list, in order.
- Every minute, the bot compares the campaigns of Twitch with that list. A new game
  goes to the top at once, so that an event of a few hours is not lost while you
  sleep, and Discord gets a message.
- "Garder" moves the game to the end of the list. "Masquer" removes it, and it is never
  offered again.
- The list of the miner has the last word. Add a masked game there, and the mask is
  gone.
- The bot also hides the masked games from the page of the miner. The miner has no such
  option, so Caddy takes one script of that page from the bot. If the bot is off, the
  page is the normal one.

Everyone in the channel sees the messages. Only you can press the buttons. The texts
are in French.

## Before you start

- **Twitch may close an account that automates its views.** Use this at your own risk.
- Do not watch Twitch with the same account while it runs. The two views disturb the
  progress of the drops.
- The miner holds the session of your Twitch account in
  `${APPDATA_ROOT}/twitch-drops-miner`.
- Twitch sees the address of your home, since the miner does not use the VPN. Keep `TZ`
  in `.env` on the timezone of that home.

## Set it up

### 1. The miner

1. Open `https://twitch-drops-miner.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`.
2. **Set the dashboard password first**, under "Dashboard password". Nothing protects
   the page before that.
3. Sign in to Twitch in the browser of the page, then click "Finish sign in". If Twitch
   refuses it, take "Use desktop helper".
4. On the [drops page of Twitch](https://www.twitch.tv/drops/campaigns), link the
   account of each game. The miner skips a campaign whose account is not linked.
5. In Settings > Games, add your games and keep the option that mines only that list.

This is enough. The rest is for the bot.

### 2. The bot

1. On the [Discord developer portal](https://discord.com/developers/applications),
   create an application. It cannot be the one of the [music bot](music-bot.md).
2. In Bot, turn "Public Bot" off, click "Reset Token" and copy it to
   `TWITCH_DROPS_BOT_TOKEN`. If Discord refuses, set "Install Link" to "None" in
   Installation first.
3. In OAuth2 > URL Generator, tick the scope `bot`, then View Channels, Send Messages,
   Embed Links and Read Message History. Open the URL and add the bot to your server.
4. With the Developer Mode of Discord on, copy the id of the channel to
   `TWITCH_DROPS_BOT_CHANNEL_ID`, and your own to `TWITCH_DROPS_BOT_ADMIN_ID`.
5. Copy the password of the miner to `TWITCH_DROPS_MINER_PASSWORD`.
6. Restart doco-cd:

   ```bash
   docker restart doco-cd
   ```

At its first start, the bot offers every game that has a campaign and is not in your
list. That can be a hundred messages. It mines none of them until you press a button.

## Check that it works

1. The page of the miner says what it watches, and the time left before the next drop.
2. Your channel shows the first games. Press "Masquer" on one: the message goes, and the
   game leaves the page of the miner.

## Troubleshooting

**The bot restarts in a loop.** A variable is empty, or an id is not a number. Its logs
name it.

**"check TWITCH_DROPS_MINER_PASSWORD" in the logs.** You changed the password of the
miner. Put the new one in `.env`.

**It mines games I never chose.** The option that mines only the list is off.

**I hid a game by mistake.** Add it in Settings > Games. "Show masked games" brings it
back on the page.

How it is written: [Inside the bots](../internals/bots.md#twitch-drops-bot).
