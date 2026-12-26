# Add a service

`cargo test -p repo-tests` names what is forgotten. The list:

1. `services/<name>/compose.yaml`, and its line in `compose.yaml`.
2. Its variables in `.env.example`, each with a comment.
3. A monitor, by labels. A service without a page uses `kuma.<name>.docker.name`:

   ```yaml
   labels:
     kuma.radarr.http.name: Radarr
     kuma.radarr.http.url: http://radarr:7878/ping
   ```

4. What the backup does with it. A service with a database stops during the copy:

   ```yaml
   labels:
     docker-volume-backup.stop-during-backup: "true"
   ```

   One that may run during the copy goes in the list at the top of
   `tests/repo/src/backup.rs`. What stays out of the archive is
   `BACKUP_EXCLUDE_REGEXP` in `services/backup/compose.yaml`.

5. Its network zone, as `tests/repo/src/network_zones.rs` expects, and its folders of
   `DATA_ROOT` in `tests/repo/src/mounts.rs`, if it mounts any.
6. Its row in the Dashboard.
7. Its name in [redeploy.md](redeploy.md), with what it needs by hand, if anything.
8. Its task in [scheduled-tasks.md](scheduled-tasks.md), if it runs on a clock.
9. Its box in `tools/architecture/draw.js`, then `npm run architecture` to draw
   `docs/architecture.png` again.

## Renovate

Renovate follows every version of the repo. Minor updates merge alone once CI passes
and they are a day old. Majors wait for a human. doco-cd never deploys itself.

| When                                        | Then in `renovate.json` or the file                                          |
| ------------------------------------------- | ---------------------------------------------------------------------------- |
| A package is installed in a Dockerfile      | Pin it in an `ARG` ending in `_VERSION`, under a `# renovate:` comment       |
| An image moves to another Alpine            | Change the tag, the `# renovate:` comments and the package versions together |
| A new tool is pinned in `ci.yml`            | Add it to `customManagers`                                                   |
| An image has unusual tags, as linuxserver's | Add a `versioning` rule                                                      |
| A service must update by hand only          | Add a rule with `"automerge": false`                                         |

## Locally

`music-bot` needs CMake. `ups` only builds on Linux:

```sh
cargo test --workspace --exclude ups
cargo clippy --workspace --all-targets --exclude ups -- -D warnings
prek run --all-files
```
