---
name: check-nas
description: Show the health of the whole NAS as one table, then offer to delete its leftovers. Use when asked for the state, the health or a check of the NAS, or to clean it or free space on it.
---

# Check NAS

Reach the NAS as [nas-access.md](../../../docs/agents/nas-access.md) shows, and
keep to the NAS budget of
[the automation check](../../../docs/agents/automation-check.md).

## 1. Run the check

Run the check `nas`. Done when you hold its JSON report, or the reason it could
not run.

## 2. Write the report

In the language of the conversation, in this order:

1. **Verdict**: one line, whether the NAS is sound.
2. **Health**: one row per entry of `health`, in the order of the report, with
   its item, its status and its detail. An `unknown` row was not read: show it
   as unknown.
3. **Leftovers**: one row per group of `leftovers`, with what it holds and the
   space it frees. Say "none" when the list is empty.

The snapshot rows stay a problem until #443 is done. Name that issue there.

Trace each other problem to a cause you can name, reading as little as it takes,
and offer its fix.

## 3. Offer the cleaning

When there are leftovers, offer one multiple choice with a box per group, its
size and its main items in the description. `recycled` holds only books and
manga whose pages the Library still has. Say that a deletion is final while the
NAS takes no snapshot.

Delete the groups the Admin ticks, within an hour of the check, whose list it
follows:

```sh
ssh jellynas 'sudo sh /mnt/tank/jellynas/scripts/check.sh clean-nas docker temporary'
```

The groups are `docker`, `temporary`, `recycled` and `backups`. Each line of the
reply names what went. Done when every ticked group is deleted or has the reason
it was refused, with the space freed in one line.
