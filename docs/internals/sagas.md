# Inside Sagas

How [`services/sagas`](../../services/sagas) works, for whoever changes it or adds a
Saga. To use it, read [Sagas](../modules/sagas.md).

`sagas` is one small Rust program. The files of the Sagas, the page, its script and
its style are all compiled into it. It writes nothing on disk.

## One refresh

A thread in [`main.rs`](../../services/sagas/src/main.rs) loops every 10 minutes:

1. **Reads the Library.** Every movie and show that has a TMDB id, then the episodes
   of the shows that a Saga names.
2. **Reads the details from Seerr**, once a day, one title at a time: French title,
   poster, date, seasons and cast. If one title fails, the old details are kept and
   the whole list is read again 10 minutes later.

Both are read through Caddy, at the public names, since `sagas` sits in
`internal-zone` and the two apps do not.

## Who may read it

The page itself is open, and holds nothing. The two API calls need the token of a
Jellyfin session, in the `X-Emby-Token` header. `sagas` asks Jellyfin who it belongs
to, and remembers a good answer for 10 minutes.

| Call                                 | Gives                                         |
| ------------------------------------ | --------------------------------------------- |
| `GET /sagas/api/sagas`               | Every Saga, with its counts and its next film |
| `GET /sagas/api/sagas/<id>`          | One Saga, with its steps and its orders       |
| `GET /sagas/`, `app.js`, `style.css` | The page                                      |

Caddy sends `/sagas/` to it on both names of Jellyfin. On the `.lan` one, only from
the local network, like everything else there.

## How a step is decided

[`saga.rs`](../../services/sagas/src/saga.rs) turns each step into what the page
draws:

- **Owned** when Jellyfin has its TMDB id, and for a show, that season.
- **Its date** comes from Seerr, or from the file when Seerr has none. The release
  order sorts on it, so a film that moves needs no change.
- **Its poster** comes from Jellyfin when you own it, from TMDB otherwise.
- **The next one to come out** is the closest date after today.

The page, [`app.js`](../../services/sagas/web/app.js), adds what depends on the
person. It asks Jellyfin directly for what they watched, and picks the next step on
the main line first.

On a screen of at least 1100 pixels, the parallel branches run beside the main road.
On a smaller one, they go below it.

## Add a Saga

Each Saga is a JSON file. Here is a short one, cut down from
[`dune.json`](../../services/sagas/sagas/dune.json):

```json
{
  "id": "dune",
  "name": "Dune",
  "accent": "#d9a441",
  "branches": [
    { "id": "villeneuve", "name": "Denis Villeneuve" },
    { "id": "lynch", "name": "David Lynch", "parallel": true }
  ],
  "nodes": [
    {
      "id": "dune-2021",
      "type": "movie",
      "tmdb": 438631,
      "title": "Dune",
      "released": "2021-09-15",
      "branch": "villeneuve",
      "group": "Paul Atréides",
      "introduces": [{ "name": "Paul Atreides", "actor": "Timothée Chalamet" }]
    }
  ],
  "story": ["dune-2021"]
}
```

| Field         | What it says                                                                               |
| ------------- | ------------------------------------------------------------------------------------------ |
| `branches`    | The first one is the main line. `parallel` marks a version that stands apart               |
| `type`        | `movie`, or `tv` with a `season`                                                           |
| `released`    | Only used until Seerr gives a date                                                         |
| `joins`       | The steps of other branches this one crosses into                                          |
| `introduces`  | The characters who first appear here. The photo is found by the name of the actor          |
| `special`     | For a film that Sonarr files as special episodes: the TMDB id of the show and the episodes |
| `story`       | Every step once, in the order of the story                                                 |
| `filmography` | `true` for a director or an actor, without `story`                                         |

Then add the file to `FILES` in `saga.rs`, and run:

```bash
cargo test -p sagas
```

The tests refuse a step missing from the story, a join to nothing, or a date that is
not one. `sagas` does the same check when it starts, and stops on a broken file.

The [`update-sagas`](../../.claude/skills/update-sagas/SKILL.md) skill of Claude Code
finds the new films and seasons of the Sagas and writes their steps.
