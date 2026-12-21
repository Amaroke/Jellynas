# Scheduled tasks

Everything that runs by itself on the NAS, in the time zone of `TZ`.

The last column says where to change a task. `policy` means that it puts the value back
every night, so change it in its code. "Its own" means that the app decides, and nothing
in this repo touches it. The tests compare a few of these times with the code.

## How the night is planned

- From 1:00 to about 6:00, the heavy tasks follow each other. Most apps let you pick an
  hour, or run every 24 hours after their start, and they would all read the disks at
  the same moment.
- At 3:30, the [backup](backup.md) stops most services. What reads them comes after.
- Jellyfin scans its libraries first. Then Intro Skipper, the chapters and Seerr read
  what it found.
- The trickplay images come last. After many new films, they can take hours.

The [Dashboard](dashboard.md) shows each morning what ran and what failed.

## Through the day

| Time                           | Task                                                            | What it does                                                                                                | Set in                                                      |
| ------------------------------ | --------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Every 5 seconds                | [UPS](../modules/ups.md)                                        | Reads the battery                                                                                           | [`main.rs`](../../services/ups/src/main.rs)                 |
| Every 30 seconds               | [Grabs bot](../modules/upgrades.md)                             | Posts and edits the Grab messages, starts what needs no approval                                            | [`main.rs`](../../services/grabs-bot/src/main.rs)           |
| Every minute, but 3:00 to 4:00 | Poll of [doco-cd](../install/4-deploy.md)                       | Deploys `main` when it changed                                                                              | [Compose file](../../services/doco-cd/compose.yaml)         |
| Every minute                   | Run of [ratio](../modules/ratio.md)                             | Reads the trackers, keeps the Farm                                                                          | [`main.rs`](../../services/ratio/src/main.rs)               |
| Every minute                   | [Hidden items](../install/6-jellyfin.md) and health of the apps | Hides what each person hid, watches the warnings                                                            | [`main.rs`](../../services/policy/src/main.rs)              |
| Every minute                   | [Deletions](../install/6-jellyfin.md)                           | Tells Discord what was put in the bin, deletes what you approved                                            | [`agenda.rs`](../../services/policy/src/agenda.rs)          |
| Every minute                   | Radarr and Sonarr look at the downloads                         | Import what qBittorrent finished                                                                            | Their settings                                              |
| Every minute                   | Seerr looks at the downloads                                    | Shows their progress                                                                                        | Its settings                                                |
| Every minute                   | [Twitch drops bot](../modules/twitch.md)                        | Looks for new games with drops                                                                              | [`main.rs`](../../services/twitch-drops-bot/src/main.rs)    |
| Every 3 minutes                | [PR radar](../modules/discord.md)                               | Reads your pull requests                                                                                    | [`main.rs`](../../services/pr-radar/src/main.rs)            |
| Every 5 minutes                | Nyaa tags and [Upgrades](../modules/upgrades.md)                | Keeps anime on the Nyaa indexers, searches one movie or episode in a better version while fewer than 5 wait | [`agenda.rs`](../../services/policy/src/agenda.rs)          |
| Every 5 minutes                | Seerr reads what Jellyfin just added                            | Marks the Requests as available                                                                             | Its settings                                                |
| Every 10 minutes               | RSS of [cross-seed](../modules/ratio.md)                        | Adds the new torrents that match yours                                                                      | [`config.js`](../../services/cross-seed/config.js)          |
| Every 10 minutes               | [Arrivals](../modules/discord.md)                               | Announces what is new in the Library                                                                        | [`main.rs`](../../services/discord-posts/src/main.rs)       |
| Every 10 minutes               | Refresh of the [Sagas](../modules/sagas.md)                     | Reads what you own                                                                                          | [`main.rs`](../../services/sagas/src/main.rs)               |
| Every 10 minutes               | LazyLibrarian looks at the downloads                            | Imports the finished books                                                                                  | Its settings                                                |
| Every 15 minutes               | RSS of Sonarr                                                   | Reads the new releases                                                                                      | Its settings                                                |
| Every 15 minutes               | Changes of Recyclarr                                            | The Dashboard posts what the last sync changed                                                              | [`app.rs`](../../services/dashboard/src/app.rs)             |
| Every 15 minutes               | [Shelver](../modules/books.md)                                  | Files the new books and manga                                                                               | [`agenda.rs`](../../services/policy/src/agenda.rs)          |
| Every 20 minutes               | RSS of LazyLibrarian                                            | Reads the new releases                                                                                      | Its settings                                                |
| Every 30 minutes               | RSS of Radarr                                                   | Reads the new releases                                                                                      | Its settings                                                |
| Every hour                     | [Issues on Discord](../modules/discord.md)                      | Tells each Friend about their request                                                                       | [`main.rs`](../../services/discord-posts/src/main.rs)       |
| Every hour                     | Board of the Farm                                               | The Dashboard edits its message                                                                             | [`farm_post.rs`](../../services/dashboard/src/farm_post.rs) |
| Every hour                     | Aurral searches the missing tracks                              | Also looks for better versions                                                                              | Its own                                                     |
| Every 6 hours                  | Prowlarr gives its indexers to the apps                         | Pushes each change                                                                                          | Its own                                                     |
| Every 6 hours                  | LazyLibrarian searches the books you want                       | Searches the indexers                                                                                       | Its settings                                                |
| Every 8 hours                  | [Credit](../modules/ratio.md)                                   | Shares the upload, charges the downloads                                                                    | [`credit.rs`](../../services/ratio/src/credit.rs)           |
| Every day, from the last run   | Search of [cross-seed](../modules/ratio.md)                     | Searches your recent torrents again                                                                         | [`config.js`](../../services/cross-seed/config.js)          |
| Every week, from the last run  | Backup of Radarr, Sonarr and Prowlarr                           | Each keeps a copy of its database in `appdata`                                                              | Their own                                                   |

## At a fixed time

| Time                                       | Task                                                       | What it does                                                                    | Set in                                                |
| ------------------------------------------ | ---------------------------------------------------------- | ------------------------------------------------------------------------------- | ----------------------------------------------------- |
| 0:00                                       | Sync of [Recyclarr](../install/8-movies-and-shows.md)      | Updates the quality profiles                                                    | [Compose file](../../services/recyclarr/compose.yaml) |
| 0:00                                       | [Issues on Discord](../modules/discord.md)                 | Posts the whole list again                                                      | [`main.rs`](../../services/discord-posts/src/main.rs) |
| 0:00                                       | Private libraries                                          | Hides them from your own home page                                              | [`agenda.rs`](../../services/policy/src/agenda.rs)    |
| 0:00                                       | Cleanup of Kavita                                          | Empties its cache                                                               | Its own                                               |
| Monday at 0:00                             | Backup of Kavita                                           | Keeps a copy of its database                                                    | `policy`                                              |
| 0:30                                       | [Discord messages](../modules/discord.md)                  | Publishes what changed                                                          | [`main.rs`](../../services/discord-posts/src/main.rs) |
| 1:00                                       | Daily tasks of Radarr, Sonarr and Prowlarr                 | Refresh and clean up                                                            | [`arr.rs`](../../services/policy/src/arr.rs)          |
| 1:10                                       | Seerr starts its download sync over                        | Clears what is stuck                                                            | `policy`                                              |
| 1:30                                       | Jellyfin fetches subtitles and lyrics, updates its plugins | Also the photos of the Accounts and the volume of the music                     | `policy`                                              |
| Monday at 1:30                             | Upcoming episodes of Jellyfin                              | Reads TheMovieDb                                                                | `policy`                                              |
| 1:40, on the 1st, 8th, 15th, 22nd and 29th | Blocked tags of Seerr                                      | Hides the titles with a blocked tag                                             | `policy`                                              |
| Sunday at 1:45                             | Scrub of the data pool                                     | Reads every block to find errors                                                | TrueNAS                                               |
| Monday at 1:50                             | People of Jellyfin                                         | Refreshes the actors                                                            | `policy`                                              |
| 3:00                                       | Snapshots of `data` and `appdata`                          | See [Backup](backup.md#add-snapshots)                                           | TrueNAS                                               |
| 3:20                                       | Backup of SmartLists                                       | Keeps the smart lists of Jellyfin, if you use that plugin                       | `policy`                                              |
| 3:30                                       | [Backup](backup.md)                                        | Archives `appdata`, with most services stopped                                  | [Compose file](../../services/backup/compose.yaml)    |
| 3:45                                       | Scrub of the boot pool                                     | Once every 7 days                                                               | TrueNAS                                               |
| 3:50                                       | Scan of [Kavita](../modules/books.md)                      | Finds the new books                                                             | `policy`                                              |
| 4:05                                       | Scan of Jellyfin                                           | Finds the new and changed files                                                 | `policy`                                              |
| 4:10                                       | Metadata of Jellyfin                                       | Refreshes what changed                                                          | `policy`                                              |
| 4:15                                       | Intro Skipper                                              | Finds the intros and the credits                                                | `policy`                                              |
| 4:25                                       | Media segments of Jellyfin                                 | Reads what Intro Skipper found                                                  | `policy`                                              |
| 4:30                                       | Chapter images of Jellyfin                                 | Draws them                                                                      | `policy`                                              |
| 4:45                                       | Pass of [policy](../internals/policy.md)                   | Puts the settings back, looks after the idle Accounts, searches what is missing | [`agenda.rs`](../../services/policy/src/agenda.rs)    |
| 4:55                                       | Seerr reads Radarr                                         | Updates the movies                                                              | `policy`                                              |
| 5:00                                       | Seerr reads Sonarr                                         | Updates the shows                                                               | `policy`                                              |
| 5:05                                       | Seerr reads Jellyfin                                       | The whole Library                                                               | `policy`                                              |
| 5:10                                       | Seerr looks for what is gone                               | Lets people request it again                                                    | `policy`                                              |
| 5:15                                       | Images of Seerr                                            | Deletes the old ones                                                            | `policy`                                              |
| 5:20                                       | Jellyfin cleans up                                         | Cache, logs, and the devices unused for 30 days                                 | `policy`                                              |
| 5:25                                       | Database of Jellyfin                                       | Compacts it                                                                     | `policy`                                              |
| 5:30                                       | Trickplay of Jellyfin                                      | Draws the images of the seek bar                                                | `policy`                                              |
| Sunday at 5:30                             | SmartLists cleanup                                         | If you use that plugin                                                          | `policy`                                              |

The times kept by `policy` are in [`jellyfin.rs`](../../services/policy/src/jellyfin.rs),
[`seerr.rs`](../../services/policy/src/seerr.rs) and
[`kavita.rs`](../../services/policy/src/kavita.rs). When you move one, change its line in
[`night.rs`](../../services/dashboard/src/night.rs) too, or the Dashboard says it was
missed.

Left out: the small tasks an app keeps for itself, the checks of health, and what
TrueNAS does for itself.
