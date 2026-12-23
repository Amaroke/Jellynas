---
name: update-sagas
description: Add the new movies and seasons of the Sagas, add a Saga, or change its branches and orders, then open a pull request. Use when asked to update, complete or add a Saga.
---

# Update the Sagas

Each Saga is one JSON file of `services/sagas/sagas/`, laid out as in
[Fields](#fields). The `sagas` service already reads from Seerr, once a
day, the title, poster, release date and cast of every step of the files: a
date that moves or a poster that comes out needs no change. What stays by hand
is a **new step**: a movie newly announced, a new season of a show, a show or
spin-off the file does not know yet.

## 1. Find the new steps

Read the keys on the NAS as in [nas-access.md](../../../docs/agents/nas-access.md),
only inside the heredoc, from the environment of the `sagas` container:

```sh
ssh jellynas sudo sh -s <<'NAS'
eval "$(docker inspect sagas --format '{{range .Config.Env}}{{println .}}{{end}}' | grep -E '^(DOMAIN|CADDY_HTTPS_PORT|SEERR_API_KEY)=')"
B="https://seerr.$DOMAIN:$CADDY_HTTPS_PORT"
curl -s -H "X-Api-Key: $SEERR_API_KEY" "$B/api/v1/movie/78?language=en" | jq '{title, releaseDate, collection}'
NAS
```

For each Saga asked, or every Saga when none is named:

- Each movie: `/api/v1/movie/{tmdb}` gives its `collection`, and
  `/api/v1/collection/{id}` lists every movie of that collection, announced
  ones included.
- Each show: `/api/v1/tv/{tmdb}` lists its `seasons`. A season numbered 1 or
  more that the file lacks is a new step, even with no date yet.
- A spin-off or a new show of the franchise: `/api/v1/search?query=...`, the
  query encoded with `jq -sRr @uri`.
- A Filmography, such as `hayao-miyazaki`: `/api/v1/person/608/combined_credits`
  lists under `crew` the titles with the `job` `Director`. Leave out the shorts
  and the episodes of shows. For an actor, such as `mads-mikkelsen`, search the
  name for the person id and read `cast`: keep the films with at least 500 votes
  and the main films out since 2025.

Done when every movie, collection and show of the Saga is checked and each
title found is either in the file or left out on purpose, as a documentary or
a making-of is.

## 2. Write the steps

Add each new step to `nodes` with its TMDB id, `type` `movie` or `tv`, the
`season` of a show, the `released` date Seerr gives (a far guess such as
`2099-12-31` when none is known), its `branch` and `group`, and up to five
`introduces` taken from the Seerr cast, a character met earlier left out.
Then insert its key in `story` where its story takes place.

An anime film is often filed by Sonarr as a special of its show rather than as
a movie of Radarr. When the specials of the show on TVDB hold it, add
`"special": { "show": <tmdb of the show>, "episodes": [<numbers>] }` with the
numbers of Sonarr, read from `/api/v3/episode?seriesId=<id>&seasonNumber=0`.

A Filmography holds `"filmography": true` and no `story`. For an actor,
`introduces` names only the character they play.

Mark a branch `"parallel": true` when it stands apart from the main line: a
remake, a reboot, another continuity. The first branch is always the main
line.

A new Saga is a new file plus its name in `FILES` of
`services/sagas/src/saga.rs`.

Done when this passes:

```sh
cargo test -q -p sagas
```

## Fields

| Field         | What it says                                                                           |
| ------------- | -------------------------------------------------------------------------------------- |
| `branches`    | The first one is the main line. `parallel` marks a version that stands apart           |
| `nodes`       | The steps: `id`, `type`, `tmdb`, `title`, `released`, `branch`, `group`                |
| `type`        | `movie`, or `tv` with a `season`                                                       |
| `released`    | Only used until Seerr gives a date                                                     |
| `joins`       | The steps of other branches this one crosses into                                      |
| `introduces`  | The characters who first appear here, with `name` and `actor`                          |
| `special`     | A film that Sonarr files as special episodes: the TMDB id of the show and the episodes |
| `story`       | Every step once, in the order of the story                                             |
| `filmography` | `true` for a director or an actor, without `story`                                     |

`services/sagas/sagas/dune.json` is a short example. The tests refuse a step missing
from the story, a join to nothing, or a date that is not one, and `sagas` stops on a
broken file when it starts.

## 3. Ship

Open an issue, then a pull request that closes it, as for any change (ADR
0002). The release date of each new step goes in the pull request body.
