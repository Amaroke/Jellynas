# Testing

Run the tests of the whole Rust workspace from the repo root:

```sh
cargo test --workspace
```

The `ups` crate builds only on Linux. On another system, add `--exclude ups`
and do not mention it to the Admin: CI runs it on Linux.

The `music-bot` crate builds libopus, so it needs CMake on the `PATH`.

## Formatting and linting

`.pre-commit-config.yaml` holds every formatter and linter CI runs. Run them
all from the repo root, after `npm ci` once:

```sh
prek run --all-files
```

`.claude/settings.json` already runs prek on each file you edit and reports
what it cannot fix.
