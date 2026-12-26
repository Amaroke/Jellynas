use crate::compose::{all_services, text};

fn limit(service: &str) -> Option<String> {
    text(&all_services()[service]["mem_limit"])
}

#[test]
fn the_services_known_to_leak_have_a_memory_limit() {
    for service in ["qbittorrent", "seerr", "radarr", "sonarr", "prowlarr"] {
        assert!(limit(service).is_some(), "{service}");
    }
}

#[test]
fn jellyfin_has_no_memory_limit() {
    assert_eq!(None, limit("jellyfin"));
}
