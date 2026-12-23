# Inside policy

How [`services/policy`](../../services/policy) works, for whoever changes it. What it
keeps in each app is on the page of that app.

Jellyfin, Radarr and the others keep their settings in their own databases, changed by
hand in their pages. Nothing in git says what they should be. `policy` holds the settings
I chose, in code, and puts them back every night. So a change made by mistake, or by an
update, does not last.

A setting `policy` does not name is yours. It never touches it.

## Change or drop a setting

Each app has one file. To keep another value, change it there. To stop keeping it, remove
its line:

| App               | File                                                             |
| ----------------- | ---------------------------------------------------------------- |
| Jellyfin          | [`jellyfin.rs`](../../services/policy/src/jellyfin.rs)           |
| Radarr and Sonarr | [`arr.rs`](../../services/policy/src/arr.rs)                     |
| Seerr             | [`seerr.rs`](../../services/policy/src/seerr.rs)                 |
| Aurral            | [`aurral.rs`](../../services/policy/src/aurral.rs)               |
| Kavita            | [`kavita.rs`](../../services/policy/src/kavita.rs)               |
| LazyLibrarian     | [`lazylibrarian.rs`](../../services/policy/src/lazylibrarian.rs) |
| Beszel            | [`beszel.rs`](../../services/policy/src/beszel.rs)               |

You can also turn `policy` off in the [Dashboard](../operate/dashboard.md). You then lose
everything below, the Private libraries and the idle Accounts included.

## One pass

A pass runs at start, then at 4:45 each night. If something fails, it starts again 30
seconds later:

1. **The idle Accounts**, once a day.
2. **The Private libraries**: reads the Accounts in lldap, and creates a folder for each
   Admin.
3. **The settings** of each app, one after the other. An app that fails does not stop the
   next ones.
4. **The searches** of what is missing in Radarr and Sonarr, at the pass of 4:45, and never at
   a start later in the day. Otherwise each deploy would search everything again.

An app is only kept if its API key is in `.env`.

### How a setting is put back

`policy` reads the page of the app, compares the fields it knows, and writes the page only
if one differs. It sends back the rest as it was. The logs name what changed:

```bash
docker logs policy --since 24h
```

### Order matters in Jellyfin

The plugins come before the rules of the Accounts. If LDAP Authentication, Session
Cleaner, Intro Skipper or JavaScript Injector is missing, the whole pass of Jellyfin stops
there, and no Account gets its rules.

## Between two passes

Every minute, it wakes up and does what is due:

| What                                                                              | When             |
| --------------------------------------------------------------------------------- | ---------------- |
| [`hiding.rs`](../../services/policy/src/hiding.rs): the items people hide         | Every minute     |
| [`health.rs`](../../services/policy/src/health.rs): the warnings of the apps      | Every minute     |
| [`trash.rs`](../../services/policy/src/trash.rs): the deletions people ask        | Every minute     |
| [`nyaa.rs`](../../services/policy/src/nyaa.rs): the tags, then one Upgrade search | Every 5 minutes  |
| [`shelver.rs`](../../services/policy/src/shelver.rs): the books and manga         | Every 15 minutes |
| The Private libraries, hidden from the home page                                  | At 0:00          |
| The daily tasks of Radarr, Sonarr and Prowlarr                                    | At 1:00          |

Every time is in [`agenda.rs`](../../services/policy/src/agenda.rs).

## The idle Accounts

[`activity.rs`](../../services/policy/src/activity.rs) finds the last sign of life of each
Account, in Jellyfin, Kavita, Seerr, Aurral and Authelia. If a single one of them cannot
be read, nothing happens that day. A missing source would make someone look absent.

[`idle.rs`](../../services/policy/src/idle.rs) decides what is due for each Account. The
rules themselves are in
[Accounts](../install/5-accounts.md#the-idle-accounts).

## The scripts in Jellyfin

Hiding an item, the bin, the watch history and the Sagas tab live in the web page of
Jellyfin, which has no place for them. So `policy` gives small scripts to the JavaScript Injector plugin, from
[`src/scripts`](../../services/policy/src/scripts). They only exist in the browser. An app
on a TV does not load them.

## Files

In `${APPDATA_ROOT}/policy`:

| File            | Holds                                                 |
| --------------- | ----------------------------------------------------- |
| `idle.json`     | Where each idle Account is, and the dates             |
| `upgrades.json` | When each title was last searched in a better version |

It also reads the databases of Aurral and Authelia, read-only, for the last sign-ins.

It writes one column of the databases of Sonarr and Radarr: the `SceneName` of a file,
the name the scores of Recyclarr are read from. Before each search of an Upgrade, it adds
to that name what the file holds and the name does not say, read from the streams
ffprobe found in it: `x265` for HEVC video, `MULTi` for French and original audio,
`VOSTFR` for French subtitles that are not forced, with original audio, and `JNOK` for
a file compliant with the rules of [Upgrades](../modules/upgrades.md). The original
language and the anime come from the movie or series of the file. Commentary
tracks do not count. The words of the name are read whole, as the custom formats read
them, so `Multi-Subs` is no MULTi. The tags go before the `-GROUP` at the end. A name
without `SceneName` starts from the downloaded file, then from the file of the Library,
the order Sonarr and Radarr read them in. The file itself is never touched, so it keeps
seeding. The API of Sonarr and Radarr does not change that column.

Each pass reads only the files added since the last one: `judged-full` in `upgrades.json`
keeps the last `Id` seen in each table. Without it, the next pass reads them all.

Its health check fails when no pass has fully succeeded for 49 hours: two nights, and one
hour of margin.

## Try a change

```bash
cargo test -p policy
```

`Fake`, in [`api.rs`](../../services/policy/src/api.rs), plays the app: you give it the
pages it answers, and you check what `policy` sent. No test talks to a real app.

## The shared crate

[`crates/common`](../../crates/common) holds what several services need:

| File                                           | Gives                                                                                |
| ---------------------------------------------- | ------------------------------------------------------------------------------------ |
| [`http.rs`](../../crates/common/src/http.rs)   | A small HTTP client, with the proxy of the VPN and the session of qBittorrent        |
| [`files.rs`](../../crates/common/src/files.rs) | A write that never leaves half a file: to a second file, then renamed over the first |
