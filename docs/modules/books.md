# Books and manga

Optional. Skip this page if you keep no books.

Requires [Accounts](../install/5-accounts.md), and
[Downloads](../install/7-downloads.md) for LazyLibrarian.

## What it does

[Kavita](https://www.kavitareader.com) is where everyone reads, in the browser or
in a reading app, and finds their page again on each device.

LazyLibrarian is optional. It finds books and manga, like Radarr does for movies.
You can also drop your files in the folders yourself.

## How it works

`policy` creates the libraries of Kavita and says who sees them:

| Library               | Folder                                 | Files             | Who sees it |
| --------------------- | -------------------------------------- | ----------------- | ----------- |
| Livres                | `/data/media/books`                    | EPUB, PDF         | Everyone    |
| Mangas                | `/data/media/manga`                    | CBZ, CBR and such | Everyone    |
| The name of the Admin | `/data/media/private/<username>/books` | All of these      | The Admin   |

Kavita only reads these folders. **Put each series in its own folder**, and never a
file at the root of a library: Kavita groups the volumes by folder.

### The Shelver

A downloaded book often says nothing of its series. Every 15 minutes, `policy`
repairs the new files:

- an EPUB without a series gets the one of the `.opf` file that LazyLibrarian left
  beside it,
- a manga named `<Title> <Issue>.cbz`, without any metadata, becomes
  `Tome <Issue> (<Title>, #NN).cbz`, with its series and its number inside.

It rewrites the file. A book that already has a series is never touched, and
neither is the Private library.

### What policy keeps

The sign-in of Kavita through Authelia, its libraries, and the settings of
LazyLibrarian: its folders, its names, and its link to qBittorrent. See
[`kavita.rs`](../../services/policy/src/kavita.rs) and
[`lazylibrarian.rs`](../../services/policy/src/lazylibrarian.rs).

It also removes any age rating from the Accounts, because most books carry none and
Kavita would hide them all.

## Set up Kavita

1. Open `https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and create a local user
   named `admin`. Do not use the name of an Account.
2. In Settings > Account > Auth Keys, create a key without an end date, and copy it
   to `KAVITA_API_KEY`.
3. In Settings > OpenID Connect, paste the value of `KAVITA_OIDC_CLIENT_SECRET` as
   the secret, and save.
4. Apply `.env`. Once `policy` has filled in the rest, restart Kavita, since it
   reads its sign-in when it starts:

   ```bash
   docker restart doco-cd
   docker logs policy 2>&1 | grep Kavita
   docker restart kavita
   ```

From then on, Kavita sends everyone to Authelia. To sign in as `admin`, open
`https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>/login?skipAutoLogin=true`.

**In a reading app**, use the OPDS address each person finds in Settings > Account.
It works with KOReader, Panels or Moon+ Reader. Mihon has its own [Kavita
extension](https://github.com/Kareadita/tach-extension).

## Set up LazyLibrarian (optional)

### 1. Lock it and take its key

1. Open `https://lazylibrarian.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`. In Config >
   Interface, set "User" and "Pass". **Until you do, it asks for nothing.**
2. Turn on "Enable API" and generate the "API Full Access key". Copy it to
   `LAZYLIBRARIAN_API_KEY`.
3. Save, restart it from its menu, and apply `.env` with
   `docker restart doco-cd`.

### 2. Connect the downloads

1. In qBittorrent, add a category `books` with the path `/data/torrents/books`.
2. In LazyLibrarian, Config > Downloaders, enter the login of qBittorrent.
3. In Prowlarr, Settings > Apps, add LazyLibrarian, with `http://prowlarr:9696`,
   `http://lazylibrarian:5299` and its key.

### 3. Give it its sources

**Hardcover**, for the books. Create a free account on
[Hardcover](https://hardcover.app) and copy the token of Settings > API.
LazyLibrarian has no field for it, so write it in its database, once:

```bash
. <(grep '^APPDATA_ROOT=' .env)
docker stop lazylibrarian
sqlite3 "$APPDATA_ROOT/lazylibrarian/lazylibrarian.db" \
  "UPDATE users SET hc_token='<token>' WHERE perms=65535"
docker start lazylibrarian
```

**ComicVine**, for the manga. Copy your key from
[ComicVine](https://comicvine.gamespot.com/api/) to Config > Processing > Comics.

### 4. Ask for a book

Search it in Authors, or in Comics for a manga, add it, and mark it as Wanted. It
arrives in Kavita by itself.

LazyLibrarian downloads without asking, even from a private tracker. A book weighs
little.

## Check that it works

1. Kavita shows the libraries, and a Friend does not see yours.
2. Put an EPUB in `media/books/<Series>/`. It appears in Kavita.
3. The logs of `policy` name the files that the Shelver repaired:

   ```bash
   docker logs policy 2>&1 | grep -E "Wrote the series|Filed"
   ```

## Troubleshooting

**The sign-in of Kavita fails.** The secret in Kavita and the digest of Authelia
come from two different values. Do [step 2 of the
Accounts](../install/5-accounts.md#2-create-the-keys-of-authelia) again, paste the
secret again, then restart Authelia and Kavita.

**Kavita mixes the volumes of a series.** They are not in a folder of their own, or
the file holds a wrong series. Kavita trusts the file first.

**A book is wanted and never found.** LazyLibrarian only knows the books that
Hardcover knows.
