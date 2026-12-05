#!/bin/sh
set -eu

usage() {
  echo "Usage: nas.sh nas|farm" >&2
  echo "       nas.sh clean-nas docker|temporary|recycled|backups..." >&2
  exit 2
}

root=$(cd "$(dirname "$0")/.." && pwd)
env_file=${CHECK_ENV_FILE:-$root/.env}

clone() {
  git -c safe.directory="$root" -C "$root" "$@"
}

if [ -z "${CHECK_ANY_BRANCH:-}" ]; then
  if [ "$(clone branch --show-current)" != main ] || [ -n "$(clone status --porcelain)" ]; then
    echo "The Clone must be on main without local changes" >&2
    exit 1
  fi
fi

compose() {
  CLONE_ROOT=$root docker compose -f "$root/services/check/compose.yaml" --env-file "$env_file" "$@"
}

value() {
  sed -n "s/^$1=//p" "$env_file" | tr -d "\"'"
}

sizes() {
  while IFS= read -r path; do
    echo "nas|$1|$(du -sb -- "$path" | cut -f1)|$path"
  done
}

temporary() {
  find /tmp -mindepth 1 -maxdepth 1 ! -name '.*' ! -name 'systemd-private-*' -mtime +0
  if [ -n "${SUDO_USER:-}" ]; then
    find "$(getent passwd "$SUDO_USER" | cut -d: -f6)" -mindepth 1 -maxdepth 1 -type f ! -name '.*' -mtime +0
  fi
  find "$root" -maxdepth 1 -type f -name '.env.bak*'
  find "$(value APPDATA_ROOT)" -mindepth 2 -maxdepth 3 -name '*.before-*' -prune
}

build_cache() {
  cache=$(docker system df --format '{{.Type}}|{{.Reclaimable}}' | sed -n 's/^Build Cache|\([0-9.]*\)\([kMGT]\{0,1\}\)B.*/\1\2/p' | tr k K)
  [ "$cache" = 0 ] || echo "nas|docker|$(numfmt --from=si "$cache")|build cache"
}

orphan_volumes() {
  docker volume ls -qf dangling=true -f label=com.docker.volume.anonymous | while read -r volume; do
    folder=$(docker volume inspect -f '{{.Mountpoint}}' "$volume")
    echo "nas|docker|$(du -sb "$folder" | cut -f1)|volume $volume"
  done
}

unused_images() {
  used=$(docker ps -aq | xargs docker inspect -f '{{.Image}}')
  docker images --no-trunc --format '{{.ID}}|{{.Repository}}:{{.Tag}}' | grep -v jellynas-check | while IFS='|' read -r id name; do
    case "$used" in
      *"$id"*) ;;
      *) echo "nas|docker|$(docker image inspect -f '{{.Size}}' "$id")|image $name" ;;
    esac
  done
}

nas_facts() {
  docker ps -a --format '{{.Names}}' | grep -v '^jellynas-check' | while read -r name; do
    state=$(docker inspect -f '{{.State.Status}}{{if .State.Health}} {{.State.Health.Status}}{{end}}{{if eq (index .Config.Labels "dashboard.switchable") "true"}} switchable{{end}}' "$name") || continue
    echo "state|$name|$state"
  done
  zpool list -Hp -o name,capacity,health | tr '\t' '|' | sed 's/^/nas|pool|/'
  for folder in "$(value APPDATA_ROOT)" "$(value DATA_ROOT)"; do
    dataset=$(df --output=source "$folder" | tail -1)
    if taken=$(zfs list -Hp -t snapshot -o creation -s creation "$dataset"); then
      last=$(echo "$taken" | tail -1)
      echo "nas|snapshot|$dataset|${last:-none}"
    fi
  done
  find "$(value BACKUP_ROOT)" -maxdepth 1 -type f -name 'appdata-*' -printf 'nas|archive|%Ts|%s|%p\n'
  find "$(value APPDATA_ROOT)/kavita/backups" -maxdepth 1 -type f -name 'kavita_backup_*' -printf 'nas|kavita|%Ts|%s|%p\n'
  echo "nas|home-ip|$(curl -s --max-time 10 https://api.ipify.org)"
  echo "nas|vpn-ip|$(docker exec gluetun wget -qO- -T 10 https://api.ipify.org)"
  build_cache
  unused_images
  orphan_volumes
  temporary | sizes temporary
}

farm_facts() {
  appdata=$(value APPDATA_ROOT)
  for name in ratio qbittorrent gluetun; do
    echo "state|$name|$(docker inspect -f '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}' "$name" 2>/dev/null || echo missing)"
  done
  jq -r '.origins | to_entries[] | "torrent|\(.key)|\(.value[1])"' "$appdata/ratio/state.json"
  sed -n 's/^TRACKER_\([0-9]*\)_NAME=..*/\1/p' "$env_file" | while read -r slot; do
    name=$(value "TRACKER_${slot}_NAME" | tr '[:upper:]' '[:lower:]')
    echo "definition|$name|"
    for id in $(value "TRACKER_${slot}_INDEXER_IDS" | tr ',' ' '); do
      file=$(sqlite3 -readonly "file:$appdata/prowlarr/prowlarr.db?mode=ro" \
        "select json_extract(Settings, '$.definitionFile') from Indexers where Id = $id")
      find "$appdata/prowlarr/Definitions" -name "$file.yml" -exec sed "s/^/definition|$name|/" {} +
    done
  done
}

shown=/run/jellynas-check-nas.json

nas_report() {
  compose pull --quiet check
  (
    set +e
    nas_facts 2>/dev/null
  ) | compose run --rm -T check nas | (umask 077 && tee "$shown")
}

clean_nas() {
  for kind in "$@"; do
    case "$kind" in
      docker | temporary | recycled | backups) ;;
      *) usage ;;
    esac
  done
  if [ -z "$(find "$shown" -mmin -60 2>/dev/null)" ]; then
    echo "Run check.sh nas first: only what it listed within the hour is deleted" >&2
    exit 1
  fi
  appdata=$(value APPDATA_ROOT)
  backup=$(value BACKUP_ROOT)
  data=$(value DATA_ROOT)
  : "${appdata:?is not set in .env}" "${backup:?is not set in .env}" "${data:?is not set in .env}"
  for kind in "$@"; do
    if [ "$kind" = docker ]; then
      docker builder prune -af | tail -1
      docker image prune -af | tail -1
      docker volume prune -f | tail -1
      continue
    fi
    jq -r --arg kind "$kind" '.facts.leftovers[] | select(.kind == $kind) | .items[].path' "$shown" | while IFS= read -r path; do
      [ "$kind" != recycled ] || path="$data${path#/data}"
      case "$path" in
        */../* | */..) echo "Refused $path" >&2 ;;
        /tmp/?* | /home/?* | "$root"/.env.bak* | "$appdata"/?* | "$backup"/?* | "$data"/media/?*)
          if [ -e "$path" ] && rm -rf -- "$path"; then
            echo "Deleted $path"
          else
            echo "Not found $path" >&2
          fi
          ;;
        *) echo "Refused $path" >&2 ;;
      esac
    done
  done
}

case "${1:-}" in
  farm)
    compose pull --quiet check
    (
      set +e
      farm_facts
    ) | compose run --rm -T check farm
    ;;
  nas)
    nas_report
    ;;
  clean-nas)
    shift
    [ $# -gt 0 ] || usage
    clean_nas "$@"
    ;;
  *)
    usage
    ;;
esac
