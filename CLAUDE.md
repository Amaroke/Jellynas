# Jellynas

## Architecture Decisions

The Architecture Decision Records live in `docs/adr/`.

Key ADRs referenced here:

- [ADR 0001](docs/adr/0001-rust-first.md): Rust first for new code
- [ADR 0002](docs/adr/0002-git-workflow.md): Git workflow — no direct commits to main
- [ADR 0003](docs/adr/0003-testing-approach.md): Testing approach
- [ADR 0004](docs/adr/0004-nas-access.md): NAS access via Clone and check.sh
- [ADR 0005](docs/adr/0005-language-english.md): English only for repository content

## Asking the Admin

For a choice with important consequences (data loss, cost, security,
architecture, hard to undo) or an approval, offer the Admin buttons
(AskUserQuestion) rather than a question in text. Decide the rest yourself and
say what you chose.

## Privacy

The repo is public. Before every push, pass the checklist of
`docs/agents/privacy.md`.

## Running the NAS

- `docs/agents/redeploy.md`: rebuild the NAS from its backup or from nothing.
- `docs/agents/add-a-service.md`: what a new service needs.
- `docs/agents/scheduled-tasks.md`: what runs when.

## Agent skills

### Issue tracker

Issues and specs live in the GitHub Issues of Amaroke/Jellynas. See
`docs/agents/issue-tracker.md`.

### Triage labels

The five default labels (needs-triage, needs-info, ready-for-agent,
ready-for-human, wontfix). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: CONTEXT.md at the repo root. See `docs/agents/domain.md`.
