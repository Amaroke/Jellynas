# NAS Access via Clone and check.sh

To check or fix the running NAS, go through `scripts/check.sh` on the Clone (the repo copy on the Host that holds `.env` and runs doco-cd). Follow `docs/agents/nas-access.md`. API keys stay on the NAS — never in the repo. This gives a single auditable entry point for Host operations.
