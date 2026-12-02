---
name: check-radarr
description: Show the movies of Radarr on the NAS as tables, relaunch the missing ones, and say why the rest is still missing. Use when asked for the state, the library, a check or a search of Radarr or of the movies.
---

# Check Radarr

Follow [the automation check](../../../docs/agents/automation-check.md) with the
app `radarr`, including its NAS budget.

Radarr files movies into `/data/media/movies` and the Private library of the Admin. A movie
is missing only once released: weigh `status` and `isAvailable` in the
`missing` facts.
