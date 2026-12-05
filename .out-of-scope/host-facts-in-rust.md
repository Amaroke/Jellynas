# Host facts of check.sh in Rust

The fact gathering of `check.sh nas`, `farm` and `clean-nas` stays in shell, in
`scripts/nas.sh`. It is not ported to Rust on its own.

## Why this is out of scope

The other sections of `check.sh` moved into the check tool because their facts
come from the APIs of the services. These three read and change the Host
itself:

- `nas` reads `zpool`, `zfs`, `du`, `/tmp`, the home of the sudo user, the
  backups, `docker system df`, the images and volumes, and runs
  `docker exec gluetun` for the VPN address.
- `farm` reads a variable number of `TRACKER_N_*` blocks of `.env`, which
  compose cannot pass to the tool without the whole `.env`.
- `clean-nas` deletes files and prunes Docker on the Host.

A Rust port would need either a binary installed on the Host or a tool given
the Host's disks, `.env` and a writable Docker socket. Both widen what runs
with root reach on the NAS, for code that already works and rarely changes.

The Rust first rule of `CLAUDE.md` asks for a port when a script changes
substantially. A port with no other change behind it brings nothing to the
Friends or the Admin. If `nas.sh` ever needs a substantial change, the port
comes with that change, under its own issue.

## Prior requests

- #702: "Port the Host facts of check.sh nas, farm and clean-nas to Rust"
