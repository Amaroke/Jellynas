use crate::compose::{all_services, doco_cd, label, re, service_blocks, set, text, texts, volumes};
use serde_json::Value;

const STOP_LABEL: &str = "docker-volume-backup.stop-during-backup";
const KEEP_RUNNING: [&str; 5] = ["backup", "caddy", "gluetun", "dozzle", "dashboard"];

fn backup() -> Value {
    all_services().remove("backup").unwrap()
}

fn mounts_appdata(service: &Value) -> bool {
    volumes(service)
        .iter()
        .any(|volume| volume.starts_with("${APPDATA_ROOT}"))
}

pub fn backup_setting(key: &str) -> Option<String> {
    text(&backup()["environment"][key])
}

pub fn backup_hour() -> u32 {
    let cron = backup_setting("BACKUP_CRON_EXPRESSION").unwrap();
    cron.split(' ').nth(1).unwrap().parse().unwrap()
}

#[test]
fn backup_mounts_the_appdata_read_only() {
    assert!(volumes(&backup()).contains(&"${APPDATA_ROOT}/:/backup/appdata:ro".to_string()));
}

#[test]
fn archives_land_in_the_backup_root() {
    assert!(volumes(&backup()).contains(&"${BACKUP_ROOT}/:/archive".to_string()));
}

#[test]
fn backup_mounts_no_data() {
    assert!(
        !volumes(&backup())
            .iter()
            .any(|volume| volume.starts_with("${DATA_ROOT}"))
    );
}

#[test]
fn backup_runs_every_week() {
    let cron = backup_setting("BACKUP_CRON_EXPRESSION").unwrap();
    assert!(re(r"^\d+ \d+ \* \* [0-6]$").is_match(&cron), "{cron}");
}

#[test]
fn archives_are_kept_30_days() {
    assert_eq!(
        Some("30".to_string()),
        backup_setting("BACKUP_RETENTION_DAYS")
    );
    let prefix = backup_setting("BACKUP_PRUNING_PREFIX").unwrap();
    assert!(
        backup_setting("BACKUP_FILENAME")
            .unwrap()
            .starts_with(&prefix)
    );
}

#[test]
fn a_failed_backup_notifies_discord() {
    assert_eq!(
        Some("discord://${DISCORD_ALERTS_WEBHOOK_TOKEN}@${DISCORD_ALERTS_WEBHOOK_ID}".to_string()),
        backup_setting("NOTIFICATION_URLS")
    );
    let level = backup_setting("NOTIFICATION_LEVEL");
    assert!(
        matches!(level.as_deref(), None | Some("error")),
        "{level:?}"
    );
}

#[test]
fn every_service_with_appdata_says_whether_it_stops() {
    let keep_running = set(KEEP_RUNNING);
    let mut undecided = Vec::new();
    let mut both = Vec::new();
    for (service, found) in all_services() {
        let stops = label(&found, STOP_LABEL).as_deref() == Some("true");
        if mounts_appdata(&found) && !stops && !keep_running.contains(&service) {
            undecided.push(service.clone());
        }
        if stops && keep_running.contains(&service) {
            both.push(service);
        }
    }
    assert!(undecided.is_empty(), "{undecided:?}");
    assert!(both.is_empty(), "{both:?}");
}

#[test]
fn only_services_with_appdata_stop() {
    for (service, found) in all_services() {
        if let Some(value) = label(&found, STOP_LABEL) {
            assert_eq!("true", value, "{service}");
            assert!(mounts_appdata(&found), "{service}");
        }
    }
}

#[test]
fn uptime_kuma_stops_with_the_services_it_watches() {
    let uptime_kuma = all_services().remove("uptime-kuma").unwrap();
    assert_eq!(Some("true".to_string()), label(&uptime_kuma, STOP_LABEL));
}

#[test]
fn autokuma_restarts_with_uptime_kuma() {
    let autokuma = all_services().remove("autokuma").unwrap();
    assert_eq!(Some("true".to_string()), label(&autokuma, STOP_LABEL));
    let uptime_kuma = &autokuma["depends_on"]["uptime-kuma"];
    assert_eq!(Some(true), uptime_kuma["restart"].as_bool());
}

#[test]
fn authelia_waits_for_lldap_when_the_backup_restarts_them() {
    let mut services = all_services();
    let lldap = services.remove("lldap").unwrap();
    assert_eq!(Some("true".to_string()), label(&lldap, STOP_LABEL));
    let entrypoint = &services["authelia"]["entrypoint"];
    let authelia = texts(entrypoint).join(" ");
    assert!(authelia.contains("until wget -q --spider http://lldap:17170/health"));
    assert!(authelia.contains("exec /app/entrypoint.sh \"$$@\""));
}

#[test]
fn doco_cd_waits_for_the_end_of_the_backup() {
    let doco_cd = service_blocks(&doco_cd()).remove("doco-cd").unwrap();
    assert_eq!(Some("true".to_string()), label(&doco_cd, STOP_LABEL));
}

#[test]
fn the_backup_leaves_out_the_old_settings_of_seerr_only() {
    let exclude = re(&backup_setting("BACKUP_EXCLUDE_REGEXP").unwrap());
    assert!(exclude.is_match("/backup/appdata/seerr/settings.old.json"));
    for kept in [
        "/backup/appdata/seerr/settings.json",
        "/backup/appdata/seerr/db/db.sqlite3",
        "/backup/appdata/seerr/settings.old.json.bak",
        "/backup/appdata/radarr/settings.old.json",
    ] {
        assert!(!exclude.is_match(kept), "{kept}");
    }
}

#[test]
fn the_backup_still_leaves_out_the_caches() {
    let exclude = re(&backup_setting("BACKUP_EXCLUDE_REGEXP").unwrap());
    for left_out in [
        "/backup/appdata/jellyfin/cache/images/a.jpg",
        "/backup/appdata/jellyfin/data/metadata/a.jpg",
        "/backup/appdata/jellyfin/data/transcodes/a.ts",
        "/backup/appdata/caddy/logs/public.log",
    ] {
        assert!(exclude.is_match(left_out), "{left_out}");
    }
    assert!(!exclude.is_match("/backup/appdata/jellyfin/data/jellyfin.db"));
}

#[test]
fn the_backup_leaves_out_what_the_services_rebuild() {
    let exclude = re(&backup_setting("BACKUP_EXCLUDE_REGEXP").unwrap());
    for left_out in [
        "/backup/appdata/kavita/backups/kavita_backup.zip",
        "/backup/appdata/radarr/MediaCover/12/poster.jpg",
        "/backup/appdata/sonarr/MediaCover/7/fanart.jpg",
        "/backup/appdata/lazylibrarian/cache/book/1.jpg",
        "/backup/appdata/recyclarr/resources/trash-guides/a.json",
    ] {
        assert!(exclude.is_match(left_out), "{left_out}");
    }
    for kept in [
        "/backup/appdata/kavita/kavita.db",
        "/backup/appdata/kavita/covers/v129.png",
        "/backup/appdata/radarr/radarr.db",
        "/backup/appdata/radarr/Backups/radarr_backup.zip",
        "/backup/appdata/sonarr/sonarr.db",
        "/backup/appdata/lazylibrarian/lazylibrarian.db",
        "/backup/appdata/recyclarr/recyclarr.yml",
    ] {
        assert!(!exclude.is_match(kept), "{kept}");
    }
}
