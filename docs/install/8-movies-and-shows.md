# 8. Movies and shows

Requires [Jellyfin](6-jellyfin.md) and [Downloads](7-downloads.md).

## What it does

Radarr finds movies. Sonarr finds shows and anime, and keeps looking for new
episodes. Recyclarr gives both the same rules on what makes a good file.

## How it works

1. You add a title, or approve a [Request](9-requests.md).
2. Radarr or Sonarr searches the indexers, scores each release and sends the best
   one to qBittorrent.
3. Once it is done, the file is hardlinked into the media tree under a clean name,
   and Jellyfin shows it.

Two profiles decide what is good. They are made for French speakers, from those of
the [TRaSH Guides](https://trash-guides.info/):

| Profile       | For              | Required                                 | Replaced by a better file                  |
| ------------- | ---------------- | ---------------------------------------- | ------------------------------------------ |
| `MULTi 1080p` | Movies and shows | French and original audio, 1080p or 720p | Never                                      |
| `Anime 1080p` | Anime            | Original audio and French subtitles      | Until it is in 1080p with French subtitles |

Both look for **small files**: H265 first, at most 60 MB per minute, which is about
7 GB for a movie of two hours. They refuse 4K, AV1 and remuxes.

`policy` keeps the rest:

- the names of the files and folders, with the TMDB or TheTVDB id, so Jellyfin
  never mistakes a title for another,
- hardlinks on, and a bin, `.recycle`, that keeps what you delete for 30 days,
- the `Anime 1080p` profile on every Japanese animated movie,
- every night, a search for all that is missing,
- every 5 minutes, a search for a better file of one anime episode, so that the
  old ones improve without flooding the indexers.

## Before you start

**Change the quality rules in
[`recyclarr.yml`](../../services/recyclarr/recyclarr.yml), never in Radarr or
Sonarr.** Recyclarr writes them again every midnight. If you do not want French
audio, this is the file to rewrite, and it takes your own copy of the repo.

## Set it up

### 1. Open Radarr and Sonarr

Do this in each one, at `https://radarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and
`https://sonarr.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`:

1. Choose "Forms (Login Page)", "Authentication Required" on "Enabled", and create
   a login.
2. In Settings > Download Clients, add qBittorrent, with `gluetun` as the host,
   `8080` as the port, its login, and the category `movies` in Radarr or `shows`
   in Sonarr.
3. In Settings > General, copy the API key to `RADARR_API_KEY` or
   `SONARR_API_KEY`.

### 2. Connect Prowlarr

In Prowlarr, Settings > Apps, add Radarr and Sonarr. Keep "Full Sync":

| Field           | Radarr                 | Sonarr                 |
| --------------- | ---------------------- | ---------------------- |
| Prowlarr Server | `http://prowlarr:9696` | `http://prowlarr:9696` |
| Server          | `http://radarr:7878`   | `http://sonarr:8989`   |
| API Key         | Its own                | Its own                |

The indexers show up in both apps. From now on, change them in Prowlarr only.

### 3. Create the quality profiles

1. Put a new key in `RECYCLARR_API_KEY`. Recyclarr does not start without it:

   ```bash
   openssl rand -hex 32
   ```

2. Apply `.env`, wait for the deploy, then ask for a first sync:

   ```bash
   docker restart doco-cd
   docker exec recyclarr recyclarr sync
   ```

3. In Settings > Profiles of Radarr and Sonarr, delete every profile but
   `MULTi 1080p` and `Anime 1080p`.

### 4. Bring your own files (optional)

1. In Settings > Download Clients, untick "Enable" on qBittorrent, so nothing
   downloads while you work.
2. Copy your files, one folder per title, to `media/movies`, `media/shows` or
   `media/anime` under `DATA_ROOT`, and give them to `PUID`:

   ```bash
   . <(grep -E '^(DATA_ROOT|PUID|PGID)=' .env)
   chown -R "$PUID:$PGID" "$DATA_ROOT"/media/{movies,shows,anime}
   ```

3. In Library Import, choose the folder and check each guess. For a wrong one,
   search `tmdb:` in Radarr or `tvdb:` in Sonarr, followed by the id. In Sonarr, set
   "Series Type" to "Anime" for an anime. Leave the search for what is missing
   unticked.
4. Choose the profile, and import.
5. Unmonitor what you do not want, then tick "Enable" again. `policy` searches what
   is missing at night.

`policy` renames everything at its next pass. Jellyfin takes a renamed file for a
new one, so import before your Friends start watching: what was seen is forgotten.

## Check that it works

1. The sync of Recyclarr ended with `Succeeded` for both apps.
2. In Radarr, add a movie and tick "Start search". It appears in Activity > Queue,
   then in `media/movies`, then in Jellyfin.
3. The file is there twice but takes its space once. The second column is 2 or
   more:

   ```bash
   ls -l "$DATA_ROOT"/media/movies/*/
   ```

## Troubleshooting

**Nothing is found.** Open the movie or the episode, then Interactive Search. Each
release shows its score and why it is refused. With `Anime 1080p`, a release needs
10000 points, which French subtitles in its name give.

**An anime finds nothing at all.** There is no indexer named "Nyaa", or the "Series
Type" is not "Anime". See [Downloads](7-downloads.md#how-it-works).

**A download is done but does not arrive.** Activity > Queue gives the reason, and
"Manual Import" settles it. Discord tells you when that happens, see
[Monitoring](../operate/monitoring.md).

**A setting comes back after I changed it.** `policy` or Recyclarr keeps it. Change
it in [`arr.rs`](../../services/policy/src/arr.rs) or in `recyclarr.yml`.

**I deleted a file by mistake.** Take it back from `.recycle`, in `media/movies` or
`media/shows`, within 30 days.

**A movie I deleted does not come back.** Deleting a file stops the watch on it.
Monitor the title again.

Next: [Requests](9-requests.md).
