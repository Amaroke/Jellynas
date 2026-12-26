# Jellynas

A personal media server built on Jellyfin, shared with friends over the
internet.

## Language

### People

**Admin**:
The owner of the NAS, the only person with access to the Automation stack.
_Avoid_: root, manager

**Friend**:
A person outside the household who has their own Account and reaches the NAS
from the internet.
_Avoid_: user, guest, relative

**Account**:
The single identity of a Friend or the Admin, kept in lldap, valid for watching,
for making Requests and in Aurral.
_Avoid_: profile

**Disabled Account**:
An Account policy moved from `jellynas_users` to `jellynas_disabled` after a
month without activity in any app. It signs in nowhere until the Admin puts it
back, and the Admin deletes it by hand after three months, or at once when it
was never used or the Admin flagged it. Its positive Credit goes to the Admin until it comes back.
_Avoid_: suspended, banned, locked

**Request**:
A movie or show asked for by a Friend or the Admin, waiting to be added to the
Library.
_Avoid_: demand, ticket

### Library

**Library**:
The movies, shows, anime, music, books and manga served by Jellyfin.
_Avoid_: media collection, catalog

**Private library**:
The part of the Library that only the Admin sees, in the Admin's own folder of
the Media tree, split into videos and books, where the Admin can send a Request
instead of the shared Library. Friends have none.
_Avoid_: personal library, prive

**Saga**:
A franchise of movies and shows drawn as a road with its release order and its
story order, where each movie and each season of a show is one step. It takes the
place of the collections of Jellyfin.
_Avoid_: collection, franchise, boxset

**Media tree**:
The folders of the data root that hold the Library.
_Avoid_: media folder, library folder

**Torrents tree**:
The folders of the data root where every torrent downloads and seeds, never read
by Jellyfin.
_Avoid_: downloads folder

**Automation stack**:
The services that find, download, rename, subtitle and normalise media to file
them into the Library.
_Avoid_: arr, arr stack

**Playback**:
A Friend watching one movie or episode in Jellyfin, from its start to its stop.
Pausing and resuming stays the same Playback, while starting the item again,
even on another device, makes a new one. Music and books never make a Playback.
_Avoid_: stream, session, lecture

**Hide**:
A Friend or the Admin taking a whole movie or a whole show out of their own
sight everywhere in Jellyfin, for good until they undo it. Other Accounts still
see it, the Admin is not told, an Arrival does not bring it back, and it differs
from marking it played.
_Avoid_: drop, ignore, remove, mark played

**Trash proposal**:
A Friend asking to delete, from the Library, Radarr or Sonarr and Seerr, a
movie or a show, by adding it to the playlist "Corbeille" that every Account
shares. The Admin alone approves or declines it, on the Dashboard or with the
buttons of its message on Discord. An approved one
leaves within a minute, and its torrents go to the Farm.
_Avoid_: deletion request, removal

### Upkeep

**Leftover**:
Something the NAS keeps but no longer needs: an unused part of Docker, a
temporary file, a recycled file whose content the Library still holds, or a
backup in excess. Only the Admin decides to delete one.
_Avoid_: junk, garbage, trash, waste

### Discord

**Admin bot**:
The Discord bot whose buttons only the Admin may press, to drive the Grab messages and
answer the Trash proposals.
_Avoid_: grabs bot, the bot

**Music bot**:
The Discord bot of the NAS that plays the music of the Library, and from YouTube
the tracks the Library lacks, in a voice channel of the Discord server of the
Admin.
_Avoid_: the bot, jukebox

**DJ**:
A member of the Discord server of the Admin who holds the MusicDJ role and may
command the Music bot. A DJ needs no Account.
_Avoid_: listener, MusicDJ

**Queue**:
The tracks the Music bot will play next, in order.
_Avoid_: playlist, list

**Shuffle**:
The endless random play of the whole music of the Library, which plays every
track once before any repeats.
_Avoid_: random, radio

**Patch note**:
A message in French, for the Friends, that sums up what changed on the NAS for
them since the previous one, and records the last merged pull request it
covers.
_Avoid_: changelog, release notes

**Upgrade**:
A better release of a season or movie under the cutoff the Library already holds.
policy takes one season at a time, and only as a whole pack in 1080p. When some episodes
are already good it takes one pack, once, although Sonarr refuses it by itself. A pack
never imported can be taken again, three times at most, and an extended edition or a
compilation is never taken, since its episodes are cut otherwise. Radarr and Sonarr
still grab what appears on the RSS of the Trackers. An Upgrade starts at once with its
Grab message. Without `AUTO_LAUNCH`, one from a private tracker waits stopped until the
Admin approves it on Discord.
_Avoid_: replacement, better version

**Grab message**:
The message the Admin bot keeps on Discord for one torrent grabbed by Radarr or Sonarr,
edited at each change of its stage and never deleted, with the buttons the Admin drives
it with.
_Avoid_: notification, grab alert

**Arrival**:
A movie, or episodes of a show, that a Friend can play in the Library for the
first time, announced once to the Friends on Discord. A replaced or re-encoded
file is no Arrival, and the Private library has none.
_Avoid_: new release, new episode, notification

**Offer**:
A game with Twitch drops that the list of Twitch Drops Miner lacks, posted once
on Discord and mined first until the Admin keeps or masks it. Masking is the
choice never to be offered that game again.
_Avoid_: proposal, suggestion, hide

### Ratio

**Tracker**:
One of the private trackers of the Admin, as many as `.env` lists, that the Farm
works for. `.env` alone holds its name, and it has its own Account ratio.
_Avoid_: site, indexer

**Hit and run**:
A torrent of a private tracker removed before its Seeding goal, which gets the
account on that tracker banned.
_Avoid_: early removal

**Seeding goal**:
The ratio or seeding time a torrent reaches before it may stop seeding, set per
private tracker.
_Avoid_: seed limit, share limit

**Farm**:
The torrents of a Tracker the NAS keeps only for the Account ratio they earn
there: the cross-seeds, and each Tracker torrent of the Library once the Library
no
longer holds its files as hardlinks. It never lets a torrent go.
_Avoid_: ratio, ratio folder, ratio torrents, cross-seed torrents, Zen reserve

**Switch**:
An on or off setting of the Farm that the Admin flips in the Dashboard, one per
cleaning.
_Avoid_: toggle, flag, button

**Public torrent**:
A torrent of a public tracker. It seeds a week whatever its ratio, and leaves
sooner once it reaches ratio 1.
_Avoid_: Nyaa torrent

**Seed count**:
How many torrents of a Tracker the NAS seeds at once, whatever their size.
_Avoid_: seeds, torrent count

**Account ratio**:
The ratio a Tracker shows for the account of the Admin, every torrent ever
included, the upload credit bought in its shop counted as upload. When a Tracker
gives no way to read it, the Admin enters the totals of the account by hand, and
the NAS adds its own transfers since.
_Avoid_: real ratio, tracker ratio

**Ratio floor**:
The Account ratio, `RATIO_FLOOR` of `.env`, 2 by default, the same for every
Tracker, under which a Tracker goes last in Prowlarr. It never stops a download.
_Avoid_: margin, buffer

**Indexer priority**:
The priority Prowlarr gives the indexers of a Tracker, which ratio sets from
its Account ratio: 25 divided by the ratio, between 2 and 50. Nyaa stays first
at 1, and a Tracker under its Ratio floor goes last at 50. It stays as it was while
the Account ratio cannot be read.
_Avoid_: score, rank

**Origin**:
What added a torrent to qBittorrent, radarr, sonarr or lazylibrarian for the
Library, farm for the Farm, cross-seed, or manual for a torrent added by hand
in the manual category. A Library torrent also names the
tracker it came from, the name of a Tracker, nyaa or other, read from its whole
tracker list. It
follows the category of the torrent, so a Library torrent moved to the Farm
counts for the Farm.
_Avoid_: source, kind, pool

**Ledger**:
What every torrent qBittorrent holds downloaded and uploaded. A removed
torrent leaves it.
_Avoid_: history, stats

**Deficit**:
How much more the Tracker torrents of the Ledger downloaded than they uploaded.
Its opposite is the **Surplus**.
_Avoid_: debt, balance

**Credit**:
How much of the upload earned on every Tracker an Account other than the Admin
holds, less what its Requests downloaded there. It may go below
zero and blocks nothing. The Admin holds only the Credit handed by Disabled
Accounts.
_Avoid_: balance, quota, upload credit

**Admin share**:
The part of the upload the Admin keeps before the rest is split into Credit: all
of it while the Account ratio of the Tracker is under its Ratio floor, half of it
at or above.
_Avoid_: tax, cut

**Weight**:
How much an Account counts in the split of the Credit, 1 unless the Admin sets
another one. 0 leaves the Account out.
_Avoid_: coefficient, priority

### Hosting

**NAS**:
All the services and data hosted for this project, whatever machine runs them.
_Avoid_: server, box, stack

**Host**:
The machine, or virtual machine, whose Docker runs the NAS. A Host is never
called the NAS, even when it runs TrueNAS.
_Avoid_: server, NAS box, machine

**Clone**:
The copy of the repo on the Host that holds `.env` and starts doco-cd, but never
deploys the NAS.
_Avoid_: checkout, working copy

**Public name**:
A name under the domain of the Admin that Friends reach from the internet.
_Avoid_: public URL, external address

**Lan name**:
A name under `lan.` of the domain of the Admin that only the local network
reaches.
_Avoid_: local URL, internal address

**Network zone**:
A Docker network that groups the services one exposed service may reach:
Jellyfin with Caddy and lldap, Seerr with Caddy, Radarr and Sonarr, Aurral with
Caddy and Lidarr, Authelia with Caddy, lldap, policy and ratio, each Docker
socket proxy with its readers only, every other service in the internal zone. A
zone only opens towards the exposed services, through their Public names.
_Avoid_: VLAN, segment, subnet

**Dashboard**:
The LAN page where the Admin watches and drives every service.
_Avoid_: homepage, panel

**Shutdown**:
A service the Admin turned off from the Dashboard, kept off through deploys and
reboots until turned back on.
_Avoid_: disabled, stopped, switch

**Declared settings**:
The settings of the services that the Admin chose and wrote in the repo, each in
the file of the tool that applies it. A setting that is not declared is left as
the service has it.
_Avoid_: config as code, desired state

**Drift**:
A Declared setting that the NAS no longer has, found by `check` and removed by
`apply`.
_Avoid_: diff, mismatch, deviation
