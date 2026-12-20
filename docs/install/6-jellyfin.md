# 6. Jellyfin

Requires [Accounts](5-accounts.md).

## What it does

Jellyfin streams your movies, shows and anime, to a browser, a phone or a TV.

On top of it, this repo adds:

- a **Private library** that only the Admin sees,
- a button to **Hide** a title from your own view,
- a **bin** where a Friend asks for a title to be deleted,
- a watch history, and the [Sagas](../modules/sagas.md),
- a message on Discord when a Friend starts something.

![The home page of Jellyfin, with three films to resume and the ones added last](../images/jellyfin.png)

The films of this picture are by the [Blender Studio](https://studio.blender.org/films/),
under a Creative Commons license. The posters are mine.

## How it works

Jellyfin reads the media tree and cannot write to it, so it never deletes a file.

[`policy`](../internals/policy.md) then keeps its settings. It reads them when it
starts and every night, and puts back what differs. **Change these settings in
the code, not in Jellyfin**, or they come back the next night:

- The server: French interface and metadata, the theme, the hardware transcoding,
  the hours of the nightly tasks, the place where each library takes its
  metadata.
- Each Account: which libraries it sees, three sessions at once, lockout after
  three wrong passwords, no right to delete media.
- No collections. `policy` **deletes every collection** it finds, since the Sagas
  take their place.

The full list is in [`jellyfin.rs`](../../services/policy/src/jellyfin.rs).

The language of the subtitles and of the audio stays the choice of each person.

### Hide

On the page of a movie or a show, the crossed-out eye takes it out of everything
that person sees: the libraries, the search, the rows of the home page. Nobody
else is affected. They find it again in user icon > Paramètres > Masqués.

It takes up to a minute to reach the other devices. The apps for TV have no such
button, but they follow.

### The bin

On the same page, the bin asks for the title to be deleted from the NAS. It only
asks. You approve or decline it in the Requests panel of the
[Dashboard](../operate/dashboard.md).

Once approved, the title leaves within a minute: Radarr or Sonarr deletes the
files, and Seerr forgets its Requests, so it can be requested again. The torrents
stay in qBittorrent.

Behind the button is a playlist named "Corbeille" that every Account shares. On a
TV, adding a title to that playlist does the same. An episode there asks for its
whole show.

### The Private library

`policy` creates a library for each Admin, on
`/data/media/private/<username>/videos`, and shows it to nobody else. When you
approve a [Request](9-requests.md), you can send it there.

Every midnight, `policy` takes it out of your home page, so it does not show on a
shared screen. Settings > Home brings it back until the next midnight.

## Before you start

- **An Intel GPU is expected.** Without one, the container does not start. You need
  your own copy of the repo, without the `devices` lines of the
  [compose file](../../services/jellyfin/compose.yaml) and with
  `HardwareAccelerationType` set to `none` in `jellyfin.rs`.
- **Four plugins are not optional.** `policy` sets them, and stops at the first one
  it cannot find, before the rules of the Accounts. Until they are there, a Friend
  may see more than they should.

## Set it up

### 1. First start

1. Open `https://jellyfin.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` from your local network.
2. Create your own user, with **the same username as in lldap**.
3. Skip the libraries, and keep "Allow remote connections" checked.

### 2. Add the libraries

In Dashboard > Libraries. The names are yours, and everyone sees them:

| Content type | Folder               |
| ------------ | -------------------- |
| Movies       | `/data/media/movies` |
| Shows        | `/data/media/shows`  |
| Shows        | `/data/media/anime`  |

For each one, choose the metadata language. Leave "Save artwork into media
folders" and the "Metadata savers" unchecked: Jellyfin cannot write there.

### 3. Install the plugins

In Dashboard > Plugins. Two come from their own repository, which you add first
under Repositories:

| Plugin              | From                                                                                             | Needed                           |
| ------------------- | ------------------------------------------------------------------------------------------------ | -------------------------------- |
| LDAP Authentication | The catalog                                                                                      | Yes                              |
| Session Cleaner     | The catalog                                                                                      | Yes                              |
| Intro Skipper       | `https://intro-skipper.org/manifest.json`                                                        | Yes                              |
| JavaScript Injector | [Its page on GitHub](https://github.com/n00bcodr/Jellyfin-JavaScript-Injector) gives the address | Yes                              |
| TheTVDB             | The catalog                                                                                      | Advised, the shows read it first |
| Webhook             | The catalog                                                                                      | For the messages of step 6       |

Restart Jellyfin after that.

### 4. Connect lldap

In Dashboard > Plugins > LDAP Authentication:

| Setting                        | Value                                                 |
| ------------------------------ | ----------------------------------------------------- |
| LDAP Server                    | `lldap`                                               |
| LDAP Port                      | `3890`                                                |
| Secure LDAP, StartTLS          | Unchecked, the traffic stays inside the NAS           |
| LDAP Bind User                 | `uid=jellyfin,ou=people,dc=jellynas`                  |
| LDAP Bind User Password        | The password of the `jellyfin` user of lldap          |
| LDAP Base DN for searches      | `ou=people,dc=jellynas`                               |
| LDAP Search Filter             | `(memberof=cn=jellynas_users,ou=groups,dc=jellynas)`  |
| LDAP Search Attributes         | `uid, mail`                                           |
| LDAP Uid Attribute             | `uid`                                                 |
| LDAP Username Attribute        | `uid`                                                 |
| LDAP Password Attribute        | `userPassword`                                        |
| LDAP Admin Base DN             | `ou=people,dc=jellynas`                               |
| LDAP Admin Filter              | `(memberof=cn=jellynas_admins,ou=groups,dc=jellynas)` |
| Enable User Creation           | Checked                                               |
| Enable access to all libraries | Unchecked                                             |
| Allow Password Change          | Checked                                               |

Click both "Save and Test" buttons. Then, in Dashboard > Users, open your own user
and set its "Authentication Provider" to "LDAP-Authentication".

From then on, nobody can sign in while lldap is down. Open sessions go on.

### 5. Give policy its key

1. In Dashboard > API Keys, create a key and copy it to `JELLYFIN_API_KEY`.
2. Apply it:

   ```bash
   docker restart doco-cd
   ```

`policy` starts on the next deploy and writes every setting it changes to its logs.
Restart Jellyfin once more after that: it reads its network settings when it
starts.

### 6. Tell Discord who watches what (optional)

Each time a Friend starts a movie or an episode, Discord gets the title, the
Account and the device, in French. You, the music and the books never post.

Tell your Friends before you turn this on.

1. Create a webhook in a channel that only you can read.
2. Fill in `DISCORD_PLAYBACK_WEBHOOK_ID` and `DISCORD_PLAYBACK_WEBHOOK_TOKEN`
   from its URL, `https://discord.com/api/webhooks/<id>/<token>`.
3. Install the Webhook plugin and restart doco-cd. `policy` sets the plugin up.

## Check that it works

1. The logs of `policy` name no error about Jellyfin:

   ```bash
   docker logs policy 2>&1 | grep -i jellyfin
   ```

2. Sign in with the Account of a Friend, or with `test`. The libraries are there,
   and the Private library is not.
3. The page of a movie shows the eye and the bin.
4. Play a file and lower its quality. Dashboard > Activity shows a transcode, and
   the CPU of the NAS stays low.

## Troubleshooting

**"Cannot keep the settings of Jellyfin: http status: 404".** One of the four
plugins is missing or disabled. `policy` tries again every 30 seconds.

**The container does not start, with an error about `/dev/dri`.** The host has no
Intel GPU, or its driver is not loaded.

**A Friend cannot sign in any more.** Three wrong passwords lock the user. In
Dashboard > Users, untick "Disable this user". If the Account was
[idle](5-accounts.md#the-idle-accounts), enable it in lldap instead.

**Jellyfin sees every Friend with the same address.** It looks for Caddy when it
starts. Restart it after Caddy was recreated:

```bash
docker restart jellyfin
```

**The intros of a new episode are not skipped.** They are found at night, so that
it does not load the NAS while someone watches. Whether the app skips them is a
setting of each device, in Settings > Playback.

**The buttons are missing.** They exist in the browser and in the Android app
only.

Next: [Downloads](7-downloads.md).
