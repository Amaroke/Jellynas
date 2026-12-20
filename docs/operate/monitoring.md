# Monitoring

Requires [Deploy](../install/4-deploy.md).

## What it does

It tells you on Discord that something broke, before a Friend does.

| Service       | What it watches                                                       |
| ------------- | --------------------------------------------------------------------- |
| `beszel`      | The machine: disk, memory, temperature, and the use of each container |
| `uptime-kuma` | Whether each service answers, every minute                            |
| `autokuma`    | Writes the checks of Uptime Kuma, from the labels of each service     |
| `dozzle`      | Nothing by itself. It shows the logs of every container               |
| `policy`      | The warnings of Radarr, Sonarr and Prowlarr                           |

All of them are reached from your local network only, each with its own login.

## How it works

Every alert ends in one Discord channel:

| Who            | When                                                                            |
| -------------- | ------------------------------------------------------------------------------- |
| Beszel         | Disk over 85 %, memory over 90 %, or a sensor over 80 °C, for 10 minutes        |
| Beszel         | The machine has not been measured for 10 minutes                                |
| Uptime Kuma    | A service does not answer after 2 more tries, and when it comes back            |
| `policy`       | Radarr, Sonarr or Prowlarr has shown a warning for 2 hours, and when it is gone |
| Radarr, Sonarr | A download that cannot be imported waits for you                                |
| `backup`       | The nightly backup failed                                                       |
| `ups`          | The power went out, or came back                                                |
| The Dashboard  | What Recyclarr changed in the quality profiles                                  |

Why 2 hours for `policy`? A tracker that is down for a few minutes, or that reached its
limit of the day, would post a message each time. So the alerts of the apps themselves
are off, and `policy` waits to see if it lasts.

`policy` also keeps the alerts of Beszel. Change their limits in `.env`, not in Beszel,
or the next pass puts them back.

## Set it up

### 1. Create the webhook of the alerts

1. In Discord, create a server with only you on it. Its messages say what runs on your
   NAS and what is broken.
2. In Server Settings > Integrations > Webhooks, create one and copy its URL,
   `https://discord.com/api/webhooks/<id>/<token>`.
3. Split it in `.env`:

   ```dotenv
   DISCORD_ALERTS_WEBHOOK_ID=<id>
   DISCORD_ALERTS_WEBHOOK_TOKEN=<token>
   ```

4. From the Clone, send a test:

   ```bash
   . <(grep -E '^DISCORD_ALERTS_WEBHOOK_(ID|TOKEN)=' .env)
   curl -H 'Content-Type: application/json' \
     -d '{"content": "Test alert from the NAS"}' \
     "https://discord.com/api/webhooks/$DISCORD_ALERTS_WEBHOOK_ID/$DISCORD_ALERTS_WEBHOOK_TOKEN"
   ```

### 2. Beszel

1. Set `BESZEL_EMAIL` and `BESZEL_PASSWORD`, then restart doco-cd. Beszel creates this
   login at its first start only.
2. Beszel then creates a key. Print the public half:

   ```bash
   . <(grep '^APPDATA_ROOT=' .env)
   cat "$APPDATA_ROOT"/beszel/id_ed25519 | ssh-keygen -y -f /dev/stdin
   ```

   The `cat` is needed: `ssh-keygen` refuses to open the file itself when others may
   read it.

3. Copy the line to `BESZEL_AGENT_KEY`, between double quotes since it has a space:

   ```dotenv
   BESZEL_AGENT_KEY="ssh-ed25519 AAAA..."
   ```

4. If you want other limits, set them. Empty keeps the default:

   | Variable                           | Default |
   | ---------------------------------- | ------- |
   | `BESZEL_DISK_ALERT_PERCENT`        | 85      |
   | `BESZEL_MEMORY_ALERT_PERCENT`      | 90      |
   | `BESZEL_TEMPERATURE_ALERT_CELSIUS` | 80      |

5. Restart doco-cd. The system `NAS` shows up at
   `https://beszel.lan.<DOMAIN>:<CADDY_HTTPS_PORT>` within a minute.

### 3. Uptime Kuma

1. Open `https://uptime-kuma.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`, choose SQLite, and create
   the admin.
2. Leave two-factor authentication off. AutoKuma signs in with the password alone.
3. Copy the login to `UPTIME_KUMA_USERNAME` and `UPTIME_KUMA_PASSWORD`, and restart
   doco-cd.

Within a minute, AutoKuma creates one monitor per service and the Discord notification.

### 4. The status page

The Dashboard reads the uptimes from a status page:

1. In Uptime Kuma, Status Pages, "New Status Page". Name it `NAS`, with the slug `nas`.
2. Add every monitor, and save.

Anyone on your local network can read that page without a login. Add the monitor of a new
service to it by hand.

### 5. Dozzle

Dozzle refuses to start until it has a user. From the Clone:

```bash
. <(grep '^APPDATA_ROOT=' .env)
mkdir -p "$APPDATA_ROOT"/dozzle
read -rp 'Username: ' user
read -rsp 'Password: ' password
echo
printf '%s\n' "$password" |
  docker compose run --rm --no-deps -T dozzle generate "$user" \
  > "$APPDATA_ROOT"/dozzle/users.yml
unset password
docker compose restart dozzle
```

It is at `https://dozzle.lan.<DOMAIN>:<CADDY_HTTPS_PORT>`.

## Check that it works

1. The test message arrived in the channel.
2. Turn Dozzle off in the [Dashboard](dashboard.md). After about three minutes, Discord
   says it is down. Turn it back on.

## Watch it from outside

Uptime Kuma runs on the NAS. It cannot tell you that the NAS is off, that your internet
is down, or that the port of your router is closed. Only a service outside your home can.
Give the address of Jellyfin to a free one, such as UptimeRobot.

## Troubleshooting

**Beszel restarts in a loop, with "users: cannot be blank".** It started once without its
login. Turn it off, delete `data.db` and `auxiliary.db` in `${APPDATA_ROOT}/beszel`, and
start it again.

**No temperature in Beszel.** In a virtual machine, the sensors of the real one are not
visible.

**Uptime Kuma stays empty.** Read what AutoKuma says:

```bash
docker logs autokuma --tail 30
```

**A service I removed stays down forever.** AutoKuma never deletes a monitor. Delete it in
Uptime Kuma, and from the status page.

**My change to a monitor came back.** AutoKuma wrote it again. Change the `kuma.*` labels
of the service instead.

**Jellyfin sends an alert at 3:30.** The [backup](backup.md) stops it for a few minutes,
and it can take longer than Uptime Kuma to come back.

## For whoever adds a service

Each service carries its own check:

```yaml
labels:
  kuma.radarr.http.name: Radarr
  kuma.radarr.http.url: http://radarr:7878/ping
```

A service without a page to open uses `kuma.<name>.docker.name`, which only checks that
the container runs. A public app is checked at its public name, so through Caddy and its
certificate. The tests fail when a service has no monitor.

The code of the alerts is in [`beszel.rs`](../../services/policy/src/beszel.rs),
[`alerts.rs`](../../services/policy/src/alerts.rs) and
[`health.rs`](../../services/policy/src/health.rs) of `policy`.
