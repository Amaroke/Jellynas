# Testing

Run the tests of the whole Rust workspace from the repo root:

```sh
cargo test --workspace
```

The `ups` crate builds only on Linux. On another system, add `--exclude ups`
and do not mention it to the Admin: CI runs it on Linux.

The `music-bot` crate builds libopus, so it needs CMake on the `PATH`.

## The docs

The tests of `tests/repo` read the docs as a reader would. Run them after every
change of a page:

```sh
cargo test -p repo-tests docs
```

They check that:

- every relative link and anchor leads somewhere,
- every service appears in `README.md` or in the pages of `docs/`, those of
  `docs/agents` and `docs/adr` left out,
- every variable the docs name exists in `.env.example` or in the code. A name
  that ends with `_` stands for every variable that starts with it.

## Formatting and linting

`.pre-commit-config.yaml` holds every formatter and linter CI runs. Run them
all from the repo root, after `npm ci` once:

```sh
prek run --all-files
```

`.claude/settings.json` already runs prek on each file you edit and reports
what it cannot fix.
