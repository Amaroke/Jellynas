# Automation check

The procedure the `checkup` CLI tool follows. Reaching the NAS is in
[nas-access.md](nas-access.md).

Run it with `checkup all` for all apps, or `checkup <app>` for one:
radarr, sonarr, lazylibrarian, aurral, cross-seed.

The Admin wants to see the state of their libraries first and act on it, not a
technical diagnosis. The check relaunches the missing items on its own, then the
report leads with tables of the library and offers what is left, and it names
only the problems that stop downloads or lose files.

## NAS budget

Use one check report as the snapshot for the whole request. Keep its facts and
each later API reply in the conversation cache. Reuse them instead of rerunning
the check or rereading an endpoint. A snapshot younger than 15 minutes remains
current unless the Admin asks for a fresh check or a change needs a readback.

Run one NAS command at a time and wait for it before starting the next. Do not
fan out checks, log reads, API calls, agents, or retries. Read an extra endpoint
only when the snapshot cannot answer a report question. Fetch the smallest
resource that answers it, then reuse that reply.

A completed search, repair, cleanup, or fix invalidates only the facts it can
change. Read back that state once before reporting, and keep the rest of the
snapshot.

## 1. Run the check

Run the check of the app as [nas-access.md](nas-access.md) shows. Done when you
hold its JSON report, or the reason it could not run.

## 2. Read the library

The `facts` of the report hold the library, row by row:

- Radarr: `movies` (id, title, year, monitored, status, isAvailable, hasFile,
  quality, sizeGB, rootFolder) and `missing` (the monitored movies without a
  file).
- Sonarr: `series` (id, title, year, monitored, status, seriesType,
  episodeFiles, episodesWanted, episodesTotal, sizeGB, rootFolder) and
  `missing` (aired episodes missing per series). `episodesWanted` counts the
  aired monitored episodes, so a series is complete when `episodeFiles`
  reaches it.
- LazyLibrarian: `authors` (AuthorID, AuthorName, Status, HaveBooks,
  TotalBooks, UnignoredBooks), `wanted` (BookID, BookName, Status), `snatched`
  and `stats`.
- Aurral: `status` (the download worker and the counts of tracks per state),
  `failed` (id, artist, track, album, error), `lossy` (the tracks kept in MP3
  or AAC, with their format) and `broken` (the files a browser cannot play).

For Radarr and Sonarr, also read the queue, `GET /api/v3/queue?pageSize=200`.
A grab of a private tracker waits there stopped, under the client of that
tracker, `qBittorrent <display name of the tracker>`, until the
Admin starts it in qBittorrent: its movie or its episodes are **to approve**,
not missing.

A root folder under `/data/media/private/<user>` belongs to the Private library
of that user.

## 3. Trace the problems

The report holds `findings` (most severe first), `errors` (endpoints that did
not answer) and the rest of the `facts`. Trace each finding and error to a cause
you can name, upstream when needed: a symptom in the app often starts in
Prowlarr, ratio, Gluetun or qBittorrent, whose state the report carries too.
Use the cached report before reading further with `check.sh api` or the logs as
[nas-access.md](nas-access.md) shows. Read one narrow resource at a time, and
reuse its reply for every finding it explains. Use the README of this repo for
how each service is meant to work.

These are how the stack is meant to run. Leave them out of the problems, and
mention them in one line only when they explain why something is not
downloading:

- **A private tracker on the Paused sync profile.** ratio keeps a tracker out
  of Radarr, Sonarr and LazyLibrarian while its Account ratio is under its
  Ratio floor. The check raises no finding for it, the `prowlarr` facts show
  the profile.
- **A private tracker paused after timeouts.** Prowlarr, Radarr and Sonarr pause
  an indexer that times out. ratio tests the indexers of a tracker again on its
  next run once that tracker answers, which lifts the pause.
- **Private tracker grabs waiting stopped in qBittorrent.** They are to approve.
- **No upgrade.** No profile allows upgrades, so a file below the cutoff stays.
- **ratio could not read the profile of a tracker once.** A low finding, it
  tries again on its next run.
- **qBittorrent answering 403.** It is reachable, it only refuses the request
  without login.
- **Errors 521 or 522 from servarr.com.** The update and time servers of Radarr
  and Sonarr are down, nothing on the NAS.
- **Missing movies with the status announced.** Not released yet.
- **Failures "Manually marked as failed".** The Admin marked them.
- **A few Gluetun restarts.** The VPN came back on its own when the containers
  run healthy.

## 4. Relaunch the missing items

policy searches every missing item each night. The check relaunches the ones
in its report right away, without asking: a search changes nothing but the
queue, and a grab of a private tracker still waits for the Admin.

Pick the targets:

- Radarr: the movies of `missing` that are released (`isAvailable`) and not to
  approve.
- Sonarr: the aired missing episodes that are not to approve, their ids from
  `GET /api/v3/episode?seriesId=<id>`.
- LazyLibrarian: the books of `wanted`.
- Aurral: none here, its skill relaunches its tracks.

Take ten at most, the oldest first, and leave the rest to the night. Send
nothing to a private tracker that is paused or on the Paused profile, and say so
in the report.
Every target goes in one call:

```text
Radarr  POST /api/v3/command {"name": "MoviesSearch", "movieIds": [1, 2]}
Sonarr  POST /api/v3/command {"name": "EpisodeSearch", "episodeIds": [1, 2]}
LazyLibrarian  GET cmd=searchBook&id=<BookID>, once per book
```

Send one search command at a time, with five seconds between dispatches. Keep
each reply in the conversation cache. The reply names the command: wait 30
seconds, then read it with `GET /api/v3/command/<id>` at most twice, 30 seconds
apart, until its `status` is `completed`. Once it completes, read what it grabbed
from `GET '/api/v3/history/since?date=<start>&eventType=1'`, or
`GET 'cmd=getSnatched'`, once for the whole batch.

When a target grabs nothing, find why on three of them at most. An interactive
search lists every release the indexers return and why the app refused each:

```text
Radarr  GET /api/v3/release?movieId=<id>
Sonarr  GET '/api/v3/release?seriesId=<id>&seasonNumber=<n>'
```

Each release carries its `rejections`. A refusal shared by most releases, such
as a language, a size or a custom format, is a problem of step 5. Releases that
are all refused for a missing French audio track are expected: the profiles
refuse them.

Done when every target is searched, grabbed or explained, or held back with its
reason.

## 5. Write the report

In the language of the conversation, with these sections:

1. **Verdict**: one line, whether new releases come in and why not.
2. **Library**: tables built from the facts of step 2.
   - Radarr: the movies missing (title, year, status, to approve, folder), then
     the movies below the cutoff when the Admin asks, then a count by root
     folder.
   - Sonarr: one row per incomplete series (title, files over wanted, to
     approve, status, folder), then a count of the complete ones by root
     folder.
   - LazyLibrarian: one row per author (have over total), then the wanted
     books.
   - Aurral: the broken files, then the failed tracks, then a count of the
     lossy tracks by format.
     Keep the ids in the rows: they are what a search needs.
3. **Searches**: what step 4 launched, what each grabbed, and why the others
   grabbed nothing.
4. **Problems**: only what stops downloads or loses files, each with its cause
   and evidence, most severe first. Say "none" when there is none.
5. **Actions**: the searches of step 6 that fit the tables, then for each
   problem with a fix the exact change and what it changes.

## 6. Launch another search

Any other search waits for the Admin to pick it: a bulk search, a cutoff search,
or the missing items step 4 left to the night. Each is one `check.sh api` call
as [nas-access.md](nas-access.md) shows.

```text
Radarr  {"name": "MissingMoviesSearch", "monitored": true}
Radarr  {"name": "CutOffUnmetMoviesSearch"}
Sonarr  {"name": "SeriesSearch", "seriesId": 1}
Sonarr  {"name": "MissingEpisodeSearch", "monitored": true}
Sonarr  {"name": "CutoffUnmetEpisodeSearch"}
LazyLibrarian  cmd=forceBookSearch
```

A bulk search fires many queries. Each private tracker has a Query Limit in
Prowlarr and Nyaa has its own, and an app pauses an indexer that hits one for
hours. Send one bulk search at a time, never several in a row.

Sonarr searches an anime series episode by episode, so to fetch a few episodes
search their ids rather than the whole series.

## 7. Apply a fix

Apply a fix only after the Admin said yes to that one fix. One fix at a time,
then read back the state it changed to show it took. A change that belongs in
the repo (a compose file, `policy`, `ratio`, `recyclarr.yml`) is a pull request,
and is applied on the NAS too when Radarr or Sonarr would wait for a sync.
