# Jellynas

## Architecture Decisions

See `docs/adr/README.md` for the Architecture Decision Records index.

Key ADRs referenced here:

- [ADR 0001](docs/adr/0001-rust-first.md): Rust first for new code
- [ADR 0002](docs/adr/0002-git-workflow.md): Git workflow — no direct commits to main
- [ADR 0003](docs/adr/0003-testing-approach.md): Testing approach
- [ADR 0004](docs/adr/0004-nas-access.md): NAS access via Clone and check.sh
- [ADR 0005](docs/adr/0005-language-english.md): English only for repository content

## Asking the Admin

When you need a choice or an approval from the Admin, offer buttons
(AskUserQuestion) rather than a question in text.

## Agent skills

### Issue tracker

Issues and specs live in the GitHub Issues of Amaroke/Jellynas. See
`docs/agents/issue-tracker.md`.

### Triage labels

The five default labels (needs-triage, needs-info, ready-for-agent,
ready-for-human, wontfix). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: CONTEXT.md at the repo root. See `docs/agents/domain.md`.
