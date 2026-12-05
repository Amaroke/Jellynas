#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
env_file=${CHECK_ENV_FILE:-$root/.env}

case "${1:-}" in
  nas | farm | clean-nas) exec sh "$root/scripts/nas.sh" "$@" ;;
  repair-aurral | clean-slskd) service=repair ;;
  *) service=check ;;
esac

value() {
  sed -n "s/^$1=//p" "$env_file" | tr -d "\"'"
}

compose() {
  docker compose -f "$root/services/check/compose.yaml" --env-file "$env_file" --profile repair "$@"
}

install -d -o "$(value PUID)" -g "$(value PGID)" "$(value APPDATA_ROOT)/check"
compose pull --quiet "$service"
compose run --rm -T "$service" "$@"
