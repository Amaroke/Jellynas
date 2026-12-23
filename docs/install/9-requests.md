# 9. Requests

Requires [Movies and shows](8-movies-and-shows.md).

## What it does

Seerr is the page where a Friend asks for a movie or a show. You approve it, and
the rest happens by itself.

## How it works

1. A Friend signs in with their Account and sends a Request.
2. You approve it, in Seerr or on the [Dashboard](../operate/dashboard.md).
3. Seerr hands it to Radarr or Sonarr, which download it.
4. Seerr sees it arrive in Jellyfin, marks it "Available" and tells Discord.

Seerr has no access to your files, only to the three apps.

`policy` keeps three things in Seerr: its network settings, the scan of Radarr and
Sonarr, which shows as requested what you added there yourself, and the `private` tag
it puts on what it sends, which lets a first search use
[every indexer](7-downloads.md#how-it-works).

## Set it up

### 1. First start

1. Open `https://seerr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from your local network and
   choose Jellyfin.
2. Enter `jellyfin.<DOMAIN>` as the host, `CADDY_HTTPS_PORT` as the port, turn SSL
   on and leave the URL base empty. Seerr cannot reach Jellyfin directly, only
   through Caddy.
3. Sign in with your own Account, which becomes the Admin of Seerr.
4. Sync the libraries and turn all of them on, your Private library included.
   Otherwise, a Request you send there never shows as available.
5. Skip Radarr and Sonarr for now.

### 2. Settings

| Where                       | What to set                                                                                          |
| --------------------------- | ---------------------------------------------------------------------------------------------------- |
| General                     | "Application URL" to `https://seerr.<DOMAIN>:<CADDY_HTTPS_PORT>`, and your language                  |
| General > API Key           | Copy it to `SEERR_API_KEY`, then run `docker restart doco-cd`                                        |
| Jellyfin > External URL     | `https://jellyfin.<DOMAIN>:<CADDY_HTTPS_PORT>`                                                       |
| Users                       | Turn on "Enable Jellyfin Sign-In" and "Enable New Jellyfin Sign-In", turn off "Enable Local Sign-In" |
| Users > Default Permissions | "Request" only. Without "Auto-Approve", you choose where each title goes                             |

### 3. Connect Radarr and Sonarr

In Settings > Services, add one server of each. Tick "Default Server" and leave
"Enable Automatic Search" on:

| Field                 | Radarr               | Sonarr              |
| --------------------- | -------------------- | ------------------- |
| Hostname              | `radarr`             | `sonarr`            |
| Port                  | `7878`               | `8989`              |
| API Key               | `RADARR_API_KEY`     | `SONARR_API_KEY`    |
| Quality Profile       | `MULTi 1080p`        | `MULTi 1080p`       |
| Root Folder           | `/data/media/movies` | `/data/media/shows` |
| Minimum Availability  | Released             | Not asked           |
| Anime Series Type     | Not asked            | Anime               |
| Anime Quality Profile | Not asked            | `Anime 1080p`       |
| Anime Root Folder     | Not asked            | `/data/media/anime` |
| Season Folders        | Not asked            | On                  |

Click "Test" to fill the lists.

### 4. Tell Discord (optional)

1. Create a webhook in the channel of your Friends.
2. In Settings > Notifications > Discord, turn the agent on, paste the URL and turn
   on "Enable Mentions".
3. Choose the messages to send. I keep them all except "Request Automatically
   Submitted".

This webhook lives in Seerr, not in `.env`. The [bin](6-jellyfin.md#the-bin) uses
it too, and stays silent without it.

A Friend who adds their Discord id in their Seerr profile is mentioned when their
Request moves.

## Check that it works

1. Sign in with the Account of a Friend, or `test`, and ask for a movie.
2. As the Admin, approve it. It appears in Radarr within seconds.
3. A few minutes after it lands in Jellyfin, Seerr shows it as available.

## Day to day

**To send a Request to your Private library**, click "Edit Request" before you
approve it, and choose `/data/media/private/<username>/videos` as the root folder.
Your Friends then see the title as available in Seerr, but not in Jellyfin.

**To take a title away**, use the bin of Jellyfin rather than Radarr, so that Seerr
forgets it too and it can be asked for again.

## Troubleshooting

**The sign-in fails during the first start.** Seerr reaches Jellyfin by its public
name. The [domain](3-domain.md) must work first.

**The Dashboard cannot approve.** "Enable CSRF Protection" is on. `policy` turns it
off, but Seerr only reads it when it starts:

```bash
docker restart seerr
```

**A Request stays "Processing".** Radarr or Sonarr found nothing. Look there, with
Interactive Search.

You now have a complete NAS. Open the [Dashboard](../operate/dashboard.md), set up
the [backup](../operate/backup.md), then pick the modules you want:
[music](../modules/music.md), [books](../modules/books.md),
[Sagas](../modules/sagas.md), [ratio](../modules/ratio.md),
[Discord messages](../modules/discord.md), [music bot](../modules/music-bot.md),
[Twitch drops](../modules/twitch.md) and [UPS](../modules/ups.md).
