# Upgrades

Radarr and Sonarr replace the files of the Library with better releases, little by
little, and you approve each one on Discord before it downloads.

What it does:

- `policy` searches one movie or episode below the cutoff of its profile every 5
  minutes, picked at random among those never searched. It stops while 5 Upgrades wait
  for you.
- Radarr and Sonarr pick the release themselves, as usual. qBittorrent adds every torrent
  stopped.
- `grabs-bot`, homemade, posts one Grab message per torrent in its own channel:
  - an Upgrade from a private tracker waits for "Lancer" or "Refuser", with the
    current file next to the release, and the Account ratio of the Tracker;
  - an Upgrade from Nyaa, and the first grab of a movie or episode, start at once;
  - every running torrent offers "Pause", every paused one "Reprendre";
  - at its very first start, it starts nothing: a torrent already stopped in the
    queues stays stopped and offers "Reprendre";
  - any other torrent stopped in qBittorrent before the end of its download gets a
    message with "Reprendre" too.
- The message is edited as the grab goes, and never deleted, so the channel keeps the
  history of every grab. It is one embed, its stage on top, colored by stage: purple
  while running, blue while it waits for you or is paused, green once imported or
  finished, red when failed or blocked, grey when refused or gone from the queue.
- Every morning, `grabs-bot` posts a silent report in the same channel: the movies
  and episodes below the cutoff, those missing, the Upgrades imported in the last 24
  hours, the new grabs of that day, and the Upgrades still waiting for you.

"Refuser" removes the release from the queue and blocklists it, so Radarr or Sonarr
takes the next one. Only your Discord account can press the buttons.

"Force upgrade", a small switch on the right of the Downloads section of the
Dashboard, starts every Upgrade at once while it is on, as if you pressed "Lancer": no
Upgrade waits for you, and those already waiting start within a minute. While `ratio` does not answer, `grabs-bot` asks you
again.

The anime stay on Nyaa, as before. Which release is better follows the scores of
[Recyclarr](../../services/recyclarr/recyclarr.yml), the French guide of TRaSH, up to
1080p: x265 only adds 100, so H264 and H265 are both fine, and AV1, VC-1, MPEG-2, XviD,
DivX and VP9 score -10000. A release must score at least 500 more than the file it
replaces.

When a file is done is not read from its name but from its streams. `policy` marks a
file `JNOK` once it is compliant, and the custom format Compliant gives it 100000, above
the cutoff of 50000 of every profile. No release carries that mark, so it never weighs
on a grab. A file is compliant when all of these hold:

- its video is 1080p, 1800 wide or 1000 high at least, in H264 or H265;
- it holds a French track that is no VFQ, which is enough for a movie or a show; a
  track is read from its title when it has no language or its title says VFF, VFi, VF2,
  VFQ, TrueFrench or Français;
- an anime holds its original audio, not a commentary, and French audio or full French
  subtitles;
- it weighs 10 to 60 MiB a minute.

A compliant file never upgrades again, even towards x265 or a better group. When every
file below the cutoff has been searched, `policy` starts another round, at random among
the files searched the fewest times, and never the same file twice in 24 hours.

A torrent often loses words of the title it was grabbed under, such as the VOSTFR that
Prowlarr adds to the releases of Nyaa, so the file scored lower than the release. `policy`
adds back to the name of each file what its streams really hold, as
[policy](../internals/policy.md) tells, so the same release is not downloaded again.

## Set it up

The grabs bot can share the Discord bot of the [Twitch drops bot](twitch.md): leave
`GRABS_BOT_TOKEN` and `GRABS_BOT_ADMIN_ID` empty and it takes `TWITCH_DROPS_BOT_TOKEN`
and `TWITCH_DROPS_BOT_ADMIN_ID`. Each one leaves the buttons of the other alone. Then
only steps 3, 5 and 6 below are needed, the bot of the Twitch drops added to the new
channel.

1. On the [Discord developer portal](https://discord.com/developers/applications),
   create an application, another one than the [music bot](music-bot.md).
2. In Bot, turn "Public Bot" off, click "Reset Token" and copy it to `GRABS_BOT_TOKEN`.
   If Discord refuses, set "Install Link" to "None" in Installation first.
3. Create a channel only you can see.
4. In OAuth2 > URL Generator, tick the scope `bot`, then View Channels, Send Messages,
   Embed Links and Read Message History. Open the URL and add the bot to your server,
   then give it access to the channel.
5. With the Developer Mode of Discord on, copy the id of the channel to
   `GRABS_BOT_CHANNEL_ID`, and your own to `GRABS_BOT_ADMIN_ID`.
6. Restart doco-cd:

   ```bash
   docker restart doco-cd
   ```

`policy` sets the qBittorrent client of Radarr and Sonarr to add the torrents stopped.
While `grabs-bot` is down, every torrent stays stopped: the Requests too.

## Check that it works

1. Ask for a movie in Seerr. Its message shows "Lancé" within a minute, and the torrent
   downloads.
2. Within the next hour, an Upgrade message shows "En attente de ta validation". Press
   "Lancer": the torrent starts.

## Troubleshooting

**Nothing downloads any more.** `grabs-bot` is down or cannot sign in to qBittorrent.
Its logs say why.

**No Upgrade is searched.** Five Upgrades already wait for you, or a torrent stopped
before it downloaded anything counts as one. The logs of `policy` say "upgrades wait for
the Admin".

**The ratio is missing from a message.** The name of the indexer does not hold the name
of any Tracker of ratio.

How it is written: [Inside the bots](../internals/bots.md#grabs-bot).
