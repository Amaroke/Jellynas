# Git Workflow — No Direct Commits to Main

Never commit directly to `main`; it deploys to production (NAS) within a minute via doco-cd. Every change: branch from up-to-date `main` (named after the issue), commit there, push, open PR with `Closes #<issue>`. Leave issue open — GitHub closes on merge. Only merge when a skill directs it (e.g., `merge-all-prs`) or the Admin asks explicitly.
