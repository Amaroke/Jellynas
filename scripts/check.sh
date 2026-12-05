#!/bin/sh
set -eu

usage() {
  echo "Usage: check.sh radarr|sonarr|lazylibrarian|aurral|nas|farm" >&2
  echo "       check.sh clean-nas docker|temporary|recycled|backups..." >&2
  echo "       check.sh repair-aurral|clean-slskd" >&2
  echo "       check.sh api radarr|sonarr|prowlarr|lazylibrarian|aurral|discord-posts|ratio METHOD PATH [JSON|-]" >&2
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
  docker compose -f "$root/services/check/compose.yaml" --env-file "$env_file" "$@"
}

facts() {
  for name in "$@"; do
    state=$(docker inspect -f '{{.State.Status}} {{if .State.Health}}{{.State.Health.Status}}{{end}}' "$name" 2>/dev/null || echo missing)
    echo "state|$name|$state"
  done
  docker inspect -f '{{range .Mounts}}{{println .Destination}}{{end}}' lazylibrarian 2>/dev/null |
    sed '/^$/d; s/^/mount|lazylibrarian|/'
  appdata=$(sed -n 's/^APPDATA_ROOT=//p' "$env_file" | tr -d "\"'")
  db="$appdata/$1/$1.db"
  if [ -f "$db" ] && command -v sqlite3 >/dev/null; then
    sqlite3 -readonly "file:$db?immutable=1" \
      "select ProviderId || '|' || ifnull(DisabledTill, '') from IndexerStatus" 2>/dev/null |
      sed "s/^/indexer|$1|/"
  fi
  for name in "$@"; do
    docker logs -t --since 24h "$name" 2>&1 | sed "s/^/log|$name|/"
  done
}

audio() {
  case "$1" in
    radarr) folders="b.Path like '/data/media/movies/%'" ;;
    sonarr) folders="b.Path like '/data/media/shows/%' or b.Path like '/data/media/anime/%'" ;;
    *) return 0 ;;
  esac
  db="$(value APPDATA_ROOT)/jellyfin/data/data/jellyfin.db"
  [ -f "$db" ] && command -v sqlite3 >/dev/null || return 0
  sqlite3 -readonly "file:$db?immutable=1" "
    with quebec as (
      select distinct ItemId from MediaStreamInfos
      where StreamType = 0 and (Title like '%vfq%' or Title like '%qu_bec%'))
    select 'audio|$1|' || b.Path || '|' || ifnull(s.Language, '') || '|' ||
      replace(replace(ifnull(s.Title, ''), char(10), ' '), '|', ' ')
    from quebec q
    join MediaStreamInfos s on s.ItemId = q.ItemId and s.StreamType = 0
    join BaseItems b on b.Id = q.ItemId
    where $folders" 2>/dev/null
}

jobs() {
  appdata=$(sed -n 's/^APPDATA_ROOT=//p' "$env_file" | tr -d "\"'")
  db="$appdata/aurral/aurral.db"
  [ -f "$db" ] && command -v sqlite3 >/dev/null || return 0
  sqlite3 "file:$db?mode=ro" "
    select 'job|aurral|' ||
      case when status = 'done' then 'lossy' else 'failed' end || '|' ||
      id || '|' || replace(artist_name, '|', '/') || '|' ||
      replace(track_name, '|', '/') || '|' ||
      replace(ifnull(album_name, ''), '|', '/') || '|' ||
      ifnull(quality_format, '') || '|' ||
      replace(replace(ifnull(error, status), char(10), ' '), '|', '/')
    from download_jobs
    where status in ('failed', 'blocked')
      or (status = 'done' and quality_format in ('mp3', 'm4a', 'aac', 'ogg', 'opus'))"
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

history_folder() {
  install -d -o "$(value PUID)" -g "$(value PGID)" "$(value APPDATA_ROOT)/check"
}

case "${1:-}" in
  radarr | sonarr | lazylibrarian)
    compose pull --quiet check
    { facts "$1" prowlarr gluetun qbittorrent ratio; audio "$1"; } | compose run --rm -T check "$1"
    ;;
  aurral)
    history_folder
    compose pull --quiet check
    { facts aurral slskd gluetun; jobs; } | compose run --rm -T check aurral
    ;;
  repair-aurral | clean-slskd)
    history_folder
    compose --profile repair pull --quiet repair
    compose --profile repair run --rm -T repair "$1"
    ;;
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
  api)
    shift
    compose pull --quiet check
    compose run --rm -T check api "$@"
    ;;
  *)
    usage
    ;;
esac
