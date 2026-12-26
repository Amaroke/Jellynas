#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
env_file=${CHECK_ENV_FILE:-$root/.env}

case "${1:-}" in
  nas | farm | clean-nas) service= ;;
  repair-aurral | clean-slskd) service=repair ;;
  verify) service=verify ;;
  *) service=check ;;
esac

value() {
  sed -n "s/^$1=//p" "$env_file" | tr -d "\"'"
}

compose() {
  CLONE_ROOT=$root docker compose -f "$root/services/check/compose.yaml" --env-file "$env_file" --profile repair --profile verify "$@"
}

devices() {
  while IFS= read -r folder; do
    if [ -d "$folder" ]; then
      echo "device|$folder|$(stat -c %d "$folder")"
    fi
  done
}

if [ -z "$service" ]; then
  . "$root/scripts/nas.sh"
  exit
fi

install -d -o "$(value PUID)" -g "$(value PGID)" "$(value APPDATA_ROOT)/check"
compose pull --quiet "$service"
if [ "$service" = verify ]; then
  compose run --rm -T verify verify roots | devices | compose run --rm -T verify verify
else
  compose run --rm -T "$service" "$@"
fi
