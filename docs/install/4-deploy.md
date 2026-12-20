# 4. Deploy

Requires [Settings](2-settings.md) and [Domain](3-domain.md).

## What it does

This page starts everything, then keeps it up to date. You start one container,
[doco-cd](https://doco.cd). It watches the `main` branch of this repo on GitHub
and applies what changes there.

## How it works

Every minute, except between 3:00 and 4:00 while the [backup](../operate/backup.md)
runs, doco-cd reads `main`:

1. If `main` has a new commit, it copies the repo and applies
   [`compose.yaml`](../../compose.yaml) with your `.env`.
2. It recreates only the services whose settings, files or image changed.
3. It removes the services that left the repo.

The NAS compiles nothing. GitHub builds the images of the homemade services after
each merge, and doco-cd pulls them when they change, a few minutes later.

doco-cd goes out to GitHub. Nothing comes in, so there is no port to open and no
key to give away.

What you set in the web page of a service is stored in `appdata`, not in git. A
deploy never touches it.

## Before you start

- **Following `main` means that each change I merge here reaches your NAS within
  minutes**, updates included. If you want to choose when, use your own copy of
  the repo and write its address in
  [`services/doco-cd/compose.yaml`](../../services/doco-cd/compose.yaml).
- **doco-cd holds the Docker socket**, which is full control of the machine. Any
  tool that runs Compose needs it.
- **Never run `docker compose up` from the Clone.** It would recreate the services
  from another folder, and doco-cd would recreate them again a minute later. The
  commands `logs`, `exec`, `stop`, `start` and `restart` are safe.

## Set it up

From the Clone:

```bash
docker compose -f services/doco-cd/compose.yaml up -d
docker logs -f doco-cd
```

The first deploy downloads every image. Depending on your connection, count
several minutes.

Some services then restart in a loop or stay unhealthy. That is expected: they
wait for an account or a key that the next pages create. Follow the pages in
order, up to [Requests](9-requests.md), then pick the modules you want.

You do not need everything. Once you have the [Dashboard](../operate/dashboard.md),
its Shutdown button turns off what you do not use, and a deploy leaves it off.

## Day to day

**After a change of `.env`**, restart doco-cd. It deploys again within a minute,
and recreates the services that read the changed values:

```bash
docker restart doco-cd
```

**Before you run a script of the repo**, update the Clone:

```bash
git pull --ff-only
```

**When doco-cd itself has an update**, recreate it by hand. It cannot do it
itself, since it runs outside of what it deploys:

```bash
git pull --ff-only
docker compose -f services/doco-cd/compose.yaml up -d
```

## Check that it works

```bash
docker ps --format 'table {{.Names}}\t{{.Status}}'
```

The list is long, and `caddy` is healthy. The address of the Dashboard opens from
your local network.

## Troubleshooting

**A merge did not reach the NAS.** Read the logs. They name each deploy, and the
reason when one fails. doco-cd tries a failed deploy again a minute later.

```bash
docker logs --since 15m doco-cd
```

**A change in a web page was undone.** [policy](../internals/policy.md) keeps some
settings and puts them back every night. Each page says which ones.

**A service stays unhealthy.** doco-cd does not restart it, on purpose: a busy disk
can make a healthy service miss its checks, and a restart makes it worse. Read its
logs, then restart it yourself with `docker restart` and its name.

To know how the services are isolated from each other, read [Network and
deploy](../internals/network-and-deploy.md).

Next: [Accounts](5-accounts.md).
