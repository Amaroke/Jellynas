---
name: check-farm
description: Show the state of the Farm as tables, with the Account ratio, the Ratio tiers and the Seed count of each Tracker, the disk budget, and the torrents at risk of a Hit and run. Use when asked for the state or a check of the Farm, of the ratio or of a private tracker account, or to flip a Switch of the Farm.
---

# Check Farm

Reach the NAS as [nas-access.md](../../../docs/agents/nas-access.md) shows, and
keep to the NAS budget of
[the automation check](../../../docs/agents/automation-check.md).

## 1. Run the check

Run the check `farm`. Done when you hold its JSON report, or the reason it could
not run.

## 2. Write the report

In the language of the conversation, in this order:

1. **Verdict**: one line, whether every Account ratio holds over its Ratio floor
   and whether a torrent at risk of a Hit and run is stopped.
2. **Trackers**: one row per entry of `trackers`, with its Account ratio, the
   Ratio tier it stands on and the GB to the next one, whether it is paused, and
   its Seed count. In `tiers`, a positive `gap_gb` is the upload missing to reach
   the tier, a negative one the download left before falling under it.
3. **Disk budget**: the GB used, the budget and the room left, from `disk`.
4. **Hit and run**: one row per torrent of `atRisk`, in the order of the report,
   with its Tracker, its name and the time left. A `stopped` one comes first: its
   time is not running. A Tracker whose Seeding goal is a ratio has no
   time left to show, so give `uploadLeftGb` instead.
5. **Problems**: each finding and error, with its cause. Say "none" when there is
   none.

Show as unknown what the report lacks: an absent `atRisk`, a null figure, or the
risk on a Tracker whose `seedingGoal` is empty. A null `updatedAt` means ratio
has just started and fills its board within a minute.

## 3. Change a Switch

The check only reads. When the Admin asks for a change, or a Switch would fix a
problem of the report, offer it as a button that names the Switch, its new
position and what that changes. `switches` holds the position of each one:

- `hold:<name>`: while that Tracker is paused, keeps Radarr and Sonarr off it.
- `clean_public`: removes each Public torrent that has seeded enough.

After a yes to that exact change, send it:

```sh
ssh jellynas "sudo sh /mnt/tank/jellynas/scripts/check.sh \
  api ratio POST /controls '{\"name\":\"hold:<name>\",\"value\":false}'"
```

Done when the `switches` of the reply show the new position.
