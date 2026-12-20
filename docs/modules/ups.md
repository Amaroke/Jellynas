# UPS

Optional. Requires [Deploy](../install/4-deploy.md), TrueNAS, and a UPS plugged into
the NAS over USB.

## What it does

When the power goes out, the NAS runs on the battery of the UPS. `ups` tells you on
Discord, then shuts TrueNAS down cleanly before the battery is empty.

## How it works

- `ups` reads the UPS every 5 seconds: is there power, how much charge, how much time
  left.
- It starts the shutdown when the charge reaches 50 %, or earlier if the UPS says its
  battery is low. It needs two readings in a row on battery, so one bad reading never
  stops the NAS.
- It asks TrueNAS itself to shut down, through its API.
- It also gives the Dashboard the result of the last snapshots and scrubs, since it
  already holds a key of TrueNAS.

I wrote it because the UPS service of TrueNAS misread mine: it saw it on battery while
the power was on, and would have shut the NAS down. If yours is read well by TrueNAS,
you can use that service and skip this page. Never run both.

## Before you start

- The API key lets `ups` shut the NAS down. Keep it in `.env` only.
- `ups` only knows the UPS of vendor `2b89`, unless you set another one. It reads the
  two reports mine sends, laid out as mine does. Another brand may need a change in
  [`device.rs`](../../services/ups/src/device.rs), so test it as below before you
  trust it.
- Nothing turns the NAS back on when the power returns. That is a setting of the BIOS
  of your machine.

## Set it up

1. In TrueNAS, in System > Services, leave the UPS service off.
2. In the menu of your user, at the top right, open My API Keys and add one. Copy it to
   `TRUENAS_API_KEY`.
3. On the NAS, find the vendor of your UPS. It is the first half of the `ID`:

   ```bash
   lsusb
   ```

   ```dotenv
   UPS_VENDOR_ID=2b89
   UPS_SHUTDOWN_CHARGE=50
   ```

4. Set the [webhook of the alerts](../operate/monitoring.md#1-create-the-webhook-of-the-alerts)
   if you have not yet. Without it, `ups` still shuts the NAS down, but tells nobody.
5. Restart doco-cd:

   ```bash
   docker restart doco-cd
   ```

## Check that it works

1. The UPS row of the [Dashboard](../operate/dashboard.md) shows the power and the
   charge.
2. Unplug the UPS from the wall for a minute, not the NAS. Discord gets a message, the
   row says it runs on battery, and both come back once you plug it in.

## Troubleshooting

**The row says it cannot read the UPS.** Look at the logs:

```bash
docker logs ups --tail 20
```

`no USB device of vendor` means a wrong `UPS_VENDOR_ID` or a loose cable.
`unexpected reports` means your model speaks differently, and the code needs a change.

**The container restarts in a loop.** `TRUENAS_API_KEY` is empty, or
`UPS_SHUTDOWN_CHARGE` is not a number from 0 to 100.

**The logs say "Cannot shut TrueNAS down".** TrueNAS refused the key. `ups` tries again
every 5 seconds. Create a new key.

## For whoever changes it

| File                                              | Does                                                     |
| ------------------------------------------------- | -------------------------------------------------------- |
| [`device.rs`](../../services/ups/src/device.rs)   | Finds the UPS and reads it, straight from its USB device |
| [`watch.rs`](../../services/ups/src/watch.rs)     | Decides when to tell, and when to shut down              |
| [`truenas.rs`](../../services/ups/src/truenas.rs) | Talks to TrueNAS over its websocket                      |
| [`night.rs`](../../services/ups/src/night.rs)     | Sums up the snapshots and the scrubs                     |

On port 8000, for the Docker network only: `/status` gives the UPS, `/night` the
snapshots and scrubs, and `/health` fails once the UPS has not been read for 30
seconds.
