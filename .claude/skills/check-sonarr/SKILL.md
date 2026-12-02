---
name: check-sonarr
description: Show the shows and anime of Sonarr on the NAS as tables, relaunch the missing episodes, and say why the rest is still missing. Use when asked for the state, the library, a check or a search of Sonarr, the shows or the anime.
---

# Check Sonarr

Follow [the automation check](../../../docs/agents/automation-check.md) with the
app `sonarr`, including its NAS budget.

Sonarr files shows into `/data/media/shows`, anime into `/data/media/anime`, and
both into the Private library of the Admin. The `missing` facts count the aired episodes
missing per series.
