# Music

Optional. Skip this page if you keep no music.

Requires [Accounts](../install/5-accounts.md) and the VPN of
[Downloads](../install/7-downloads.md).

## What it does

[Aurral](https://github.com/lklynet/aurral) gives each Friend their own music
service: they look for an artist, add an album, make playlists and listen in the
browser or in an app on their phone.

Aurral downloads the albums itself, from Soulseek, a network where people share
their own music folders.

| Service        | Role                                                    |
| -------------- | ------------------------------------------------------- |
| `aurral`       | Finds, files and plays the music                        |
| `slskd`        | Downloads from Soulseek, through the VPN                |
| `aurral-guard` | Homemade. Keeps each playlist in the hands of its owner |

## How it works

- Aurral asks `slskd` for an album, in FLAC first. What it cannot find there, it
  takes from YouTube with yt-dlp, then replaces it with FLAC once Soulseek has it.
- The music lives in `media/aurral`. Aurral alone writes there, and `slskd` shares
  that folder, read-only. Many people on Soulseek refuse to send files to someone
  who shares nothing.
- `slskd` uses the network of Gluetun. Others see the address of the VPN.

### Shared playlists

Everyone sees and plays the playlists of the others, and changes only their own.

Aurral cannot share a playlist read-only, so two pieces add it. `policy` invites
every Friend to every playlist each night. And Caddy sends each request that
changes a playlist to `aurral-guard`, which asks Aurral who owns it and lets only
the owner through.

This has a price for the owner: an imported playlist no longer syncs, and an app
that saves a playlist by writing all of it again is refused.

### What policy keeps

Every night, `policy` puts back the address of `slskd`, the FLAC quality, and the
rights of the Friends: they add artists, albums and playlists, and delete nothing.
It also makes "follow an artist" mean its new releases only, so one click never
downloads thirty albums. The list is in
[`aurral.rs`](../../services/policy/src/aurral.rs).

## Before you start

Other people on Soulseek see your username, what you take from them and what you
share. Take a username that says nothing about you.

## Set it up

### 1. Fill in .env

| Variable                                 | What to put                                                                             |
| ---------------------------------------- | --------------------------------------------------------------------------------------- |
| `SOULSEEK_USERNAME`, `SOULSEEK_PASSWORD` | A new login. There is no sign-up, the first connection creates it                       |
| `SLSKD_USERNAME`, `SLSKD_PASSWORD`       | A login for the page of `slskd`                                                         |
| `SLSKD_API_KEY`                          | From `openssl rand -hex 24`                                                             |
| `AURRAL_API_KEY`                         | From `openssl rand -hex 32`                                                             |
| `AURRAL_OIDC_CLIENT_SECRET`              | Already set with the [Accounts](../install/5-accounts.md#2-create-the-keys-of-authelia) |
| `SLSKD_LISTEN_PORT`                      | A second port forwarded by your VPN, if you have one                                    |

With a second port, also add it to `VPN_FORWARDED_PORT`, after the one of
qBittorrent:

```dotenv
VPN_FORWARDED_PORT=41234,52345
SLSKD_LISTEN_PORT=52345
```

Without it, `slskd` still downloads, but some people cannot reach you.

```bash
docker restart doco-cd
```

### 2. Open Aurral

1. Open `https://aurral.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` and create the first admin
   user. Keep it for emergencies.
2. In Settings > Downloads > slskd, turn it on, enter `http://gluetun:5030` and
   `SLSKD_API_KEY`, and test.
3. In Settings > Downloads, leave Prowlarr and qBittorrent off.
   [`ratio`](ratio.md) could not hold back what Aurral downloads from a private
   tracker.
4. Restart `policy` to set the rest:

   ```bash
   docker restart policy
   ```

From then on, everyone signs in with Authelia. Aurral creates their user at the
first sign-in.

### 3. Connect an app (each Friend)

An app cannot open the page of Authelia, so it needs a password of its own:

1. In Aurral, Settings > Profile > "Set password". It must differ from the password
   of the Account.
2. In the app, enter `https://aurral.<DOMAIN>:<CADDY_HTTPS_PORT>`, the username and
   that password.

Any Subsonic app works, such as [Tempus](https://github.com/eddyizm/tempus) on
Android, [Amperfy](https://github.com/BLeeEZ/amperfy) on iPhone or
[Feishin](https://github.com/jeffvli/feishin) on a computer.

For better suggestions, each Friend can link ListenBrainz in Settings > Listening.

## Check that it works

1. `https://slskd.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` says it is connected.
2. Add an album in Aurral. It lands in `media/aurral` and plays.
3. Sign in as a Friend and open the playlist of someone else. It plays, and a
   change is refused.

## Troubleshooting

**`slskd` connects to nothing after Gluetun restarted.** It kept the old network:

```bash
docker restart slskd
```

**Nobody can change a playlist, but the music plays.** `aurral-guard` is down.

**A new playlist is invisible to the others.** They get it at the next pass of
`policy`, at night.

**The new albums do not show in my shares.** `slskd` looks at the folder when it
starts. Click "Rescan" in Shares.

**Before you delete a user of Aurral**, delete their playlists. Otherwise they go to
another Friend.
