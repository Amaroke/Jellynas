use crate::compose::{all_services, re};

fn limit(service: &str) -> Option<String> {
    let mem_limit = re(r"^    mem_limit: (\S+)$");
    all_services()[service]
        .iter()
        .find_map(|line| mem_limit.captures(line).map(|found| found[1].to_string()))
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
