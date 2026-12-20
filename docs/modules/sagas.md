# Sagas

Optional. Requires [Jellyfin](../install/6-jellyfin.md), and
[Requests](../install/9-requests.md) for the posters.

## What it does

A Saga is a franchise drawn as a road of posters, in the order to watch it. Each
Friend sees what they watched, what comes next, and how long until the next film.

It opens from a Sagas tab on the home page of Jellyfin, in the browser only. The
apps for TV and phones that do not use the web page have no such tab.

![Three Sagas, with how much of each is watched](../images/sagas.png)

![One Saga: the next film to watch, then the road of its posters](../images/saga.png)

## How it works

- `sagas` serves its page on the name of Jellyfin, under `/sagas/`. So it uses the
  session you already have, and answers only someone who is signed in.
- Every 10 minutes, it looks in Jellyfin for the titles you own. Once a day, it
  reads the French titles, posters, dates and cast from Seerr.
- What you watched is read by your own browser, with your own session. `sagas` never
  sees it.
- A season is one step, like a movie. It counts as watched once every episode is.
- A click on a step opens it in Jellyfin, or in Seerr if you do not own it.

There are two orders, release and story. Another version of the same world, such as
the Dune of David Lynch, gets its own road beside the main one.

A Filmography follows a director or an actor instead of a franchise. It only has the
release order.

### The Sagas replace the collections

`policy` deletes every collection of Jellyfin, the ones you made by hand included, and
turns off what creates them. To keep yours, remove that step first, in
[`jellyfin.rs`](../../services/policy/src/jellyfin.rs).

## Set it up

`sagas` needs no variable of its own. It uses `JELLYFIN_API_KEY` and
`SEERR_API_KEY`, which you already set. `policy` adds the tab to Jellyfin.

The list of Sagas is in [`services/sagas/sagas`](../../services/sagas/sagas), one file
each. They are my picks. To add yours, read
[Inside Sagas](../internals/sagas.md#add-a-saga).

## Check that it works

1. Open Jellyfin in a browser and sign in. The Sagas tab is next to the others.
2. Open a Saga you own a part of. What you own is in colour, the rest is grey.

## Troubleshooting

**No Sagas tab.** It comes from `policy`, through the JavaScript Injector plugin. Check
that the plugin is installed, run `docker restart policy`, then reload the page
without its cache.

**"Connecte-toi à Jellyfin pour voir les Sagas".** Sign in to Jellyfin in the same
browser, at the same address.

**A title you own is grey.** `sagas` matches on the TMDB id. Open the title in
Jellyfin and check that it was identified as the right one.

**The missing titles have no poster.** `SEERR_API_KEY` is empty, or Seerr did not
answer. `sagas` tries again every 10 minutes.
