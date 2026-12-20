# Contributing

How a change gets into this repo, and what each file at its root is for. The NAS follows
`main`, so a merge is a deploy.

## Set up your computer

You need Git, [rustup](https://rustup.rs), Node.js and
[prek](https://github.com/j178/prek). Rust installs its own version from
[`rust-toolchain.toml`](../rust-toolchain.toml).

```bash
npm ci
prek install
```

`prek` then runs the linters before each commit. They format the files, and refuse a
secret.

`music-bot` needs CMake. `ups` only builds on Linux, so leave it out elsewhere:

```bash
cargo test --workspace --exclude ups
cargo clippy --workspace --all-targets --exclude ups -- -D warnings
prek run --all-files
```

If you use VS Code, [`.vscode`](../.vscode) recommends the extensions, formats on save,
and has tasks for all this. Those that start with "NAS" need two variables on your
computer: `JELLYNAS_SSH`, such as `admin@nas`, and `JELLYNAS_CLONE`, the path of the Clone.

## A change, step by step

1. **An issue** says what is wanted. Its first line says who asked, and its label is
   `from:admin` or `from:friend`. See the
   [issue tracker](agents/issue-tracker.md) and the
   [labels](agents/triage-labels.md).
2. **A branch** from an up-to-date `main`. Nobody commits on `main`.
3. **A test that fails**, then the code. New code is in Rust.
4. **The page of `docs/`** that talks about it, in the same pull request.
5. **The [privacy checklist](agents/privacy.md)**, before each push. This repo is public.
6. **A pull request** with `Closes #<issue>`. A change you can see comes with two
   screenshots, as [front-end](agents/front-end.md) says.

Everything in the repo is in English, except what the Friends read.

The reasons behind these rules are in five short decisions: [Rust first](adr/0001-rust-first.md),
[Git workflow](adr/0002-git-workflow.md), [testing](adr/0003-testing-approach.md),
[access to the NAS](adr/0004-nas-access.md) and [English](adr/0005-language-english.md).

## What CI checks

[`ci.yml`](../.github/workflows/ci.yml) runs on each pull request:

| Job      | Checks                                               |
| -------- | ---------------------------------------------------- |
| Secrets  | No secret anywhere in the git history                |
| Lint     | Every linter, on every file                          |
| Compose  | The compose files are valid with `.env.example`      |
| Images   | Every image builds, and Caddy accepts its file       |
| Rust     | Clippy and the tests                                 |
| Renovate | Its config is valid                                  |
| Publish  | On `main` only: pushes the images that the NAS pulls |

[`codeql.yml`](../.github/workflows/codeql.yml) looks for security flaws. It reads Rust
only after the merge and once a week.

### The tests of the repo itself

[`tests/repo`](../tests/repo/src) reads the compose files and the docs, and fails when they
stop agreeing with each other. For example: a service without a monitor, a container in the
wrong network, a `.env` variable the docs name and nothing uses, a dead link, or a task
whose time is wrong in the table.

## Add a service

1. `services/<name>/compose.yaml`, then its line in [`compose.yaml`](../compose.yaml).
2. Its variables in [`.env.example`](../.env.example), with a comment for each.
3. Its [monitor](operate/monitoring.md#for-whoever-adds-a-service), its
   [row in the Dashboard](internals/dashboard.md#where-a-row-comes-from) and what the
   [backup](operate/backup.md#for-whoever-adds-a-service) does with it.
4. Its [network zone](internals/network-and-deploy.md#the-network-zones).
5. Its page in `docs/`, or its line in an existing one.
6. `cargo test -p repo-tests` tells what you forgot.

## Updates

[Renovate](https://github.com/apps/renovate) follows every version written in the repo:
images, crates, GitHub Actions, linters, and yt-dlp.

- **Minor updates** come as one pull request. It merges by itself once CI passes and the
  versions are a day old. The NAS deploys it at once.
- **Major updates** wait for someone to read the release notes and merge them.
- doco-cd is the exception: it does not deploy itself. See
  [Deploy](install/4-deploy.md).

[`renovate.json`](../renovate.json) needs a change in these cases:

| You                                              | Then                                                                                 |
| ------------------------------------------------ | ------------------------------------------------------------------------------------ |
| Install a package in a Dockerfile                | Pin it in an `ARG` that ends in `_VERSION`, under a `# renovate:` comment            |
| Move an image to another Alpine                  | Change the tag, the `# renovate:` comments and the versions of the packages together |
| Pin a new tool in `ci.yml`                       | Add it to `customManagers`                                                           |
| Use an image with unusual tags, as linuxserver's | Add a `versioning` rule                                                              |
| Want a service to update by hand only            | Add a rule with `"automerge": false`                                                 |

An Alpine package leaves its repository when a newer one comes out. So a package update that
waits too long breaks the next build.

## Claude Code

Much of this repo is written with Claude Code. [`CLAUDE.md`](../CLAUDE.md) and
[`docs/agents`](agents) tell it the rules above.
[`settings.json`](../.claude/settings.json) lets it run the checks without asking, and a
[hook](../.claude/hooks/format.mjs) formats each file it writes.

Its skills are in [`.claude/skills`](../.claude/skills). One of them, `merge-all-prs`, is
the only one allowed to merge, and only when I start it.

## The files at the root

| File                                                                               | What it is for                                              |
| ---------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| [`compose.yaml`](../compose.yaml)                                                  | The whole stack: the services it includes, and the networks |
| [`.env.example`](../.env.example)                                                  | Every setting, explained                                    |
| [`.doco-cd.yml`](../.doco-cd.yml)                                                  | What doco-cd deploys, and how                               |
| [`Dockerfile`](../Dockerfile), [`docker-bake.hcl`](../docker-bake.hcl)             | Build all the homemade services at once                     |
| [`Cargo.toml`](../Cargo.toml)                                                      | The Rust workspace                                          |
| [`CONTEXT.md`](../CONTEXT.md)                                                      | The words of the project, such as Friend or Farm            |
| [`CLAUDE.md`](../CLAUDE.md)                                                        | The rules for Claude Code                                   |
| [`.pre-commit-config.yaml`](../.pre-commit-config.yaml)                            | The linters and their versions                              |
| [`package.json`](../package.json)                                                  | The version of Prettier                                     |
| [`renovate.json`](../renovate.json)                                                | The updates                                                 |
| `.prettierrc.json`, `.yamllint.yaml`, `.markdownlint-cli2.jsonc`, `.gitleaks.toml` | The settings of the linters                                 |
| `.editorconfig`, `.gitattributes`, `.gitignore`                                    | What every editor and Git itself must respect               |
| `.git-blame-ignore-revs`                                                           | The commits that only moved spaces, which `git blame` skips |

The license is [MIT](../LICENSE).
