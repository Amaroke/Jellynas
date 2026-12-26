use crate::compose::{
    all_services, check_compose, holds_docker_socket, included_compose_files, read, root,
    service_blocks, services_with_doco_cd, set, text, texts, volumes, yaml,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

const PUBLIC_ALIASES: [&str; 5] = [
    "jellyfin.${DOMAIN}",
    "seerr.${DOMAIN}",
    "auth.${DOMAIN}",
    "aurral.${DOMAIN}",
    "kavita.${DOMAIN}",
];
const ZONE_MEMBERS: &[(&str, &[&str])] = &[
    ("jellyfin-zone", &["caddy", "jellyfin", "lldap"]),
    ("seerr-zone", &["caddy", "seerr", "radarr", "sonarr"]),
    (
        "identity-zone",
        &["caddy", "authelia", "lldap", "policy", "ratio"],
    ),
    (
        "aurral-zone",
        &["caddy", "aurral", "aurral-guard", "gluetun"],
    ),
    ("kavita-zone", &["caddy", "kavita"]),
    (
        "dashboard-docker-zone",
        &["dashboard", "dashboard-socket-proxy"],
    ),
    ("autokuma-docker-zone", &["autokuma", "socket-proxy"]),
    (
        "uptime-kuma-docker-zone",
        &["uptime-kuma", "uptime-kuma-socket-proxy"],
    ),
    ("dozzle-docker-zone", &["dozzle", "dozzle-socket-proxy"]),
    ("check-docker-zone", &["check-socket-proxy"]),
];
const PROXIES: [&str; 5] = [
    "socket-proxy",
    "dashboard-socket-proxy",
    "uptime-kuma-socket-proxy",
    "dozzle-socket-proxy",
    "check-socket-proxy",
];
const INSPECTORS: [&str; 2] = ["uptime-kuma-socket-proxy", "dozzle-socket-proxy"];
const OUTSIDE_INTERNAL_ZONE: [&str; 7] = [
    "jellyfin",
    "seerr",
    "authelia",
    "lldap",
    "aurral",
    "aurral-guard",
    "kavita",
];
const PROXY_TEMPLATE_IMAGE: &str = "lscr.io/linuxserver/socket-proxy:3.4.10-r0-ls110";
const DIRECT_ADDRESSES: [&str; 5] = [
    "jellyfin:8096",
    "seerr:5055",
    "authelia:9091",
    "aurral:3001",
    "kavita:5000",
];
const READ_ONLY_SOCKET: &str = "/var/run/docker.sock:/var/run/docker.sock:ro";

fn proxy_template() -> PathBuf {
    root().join("services/socket-proxy/haproxy.cfg")
}

fn networks(service: &Value) -> BTreeSet<String> {
    match service["networks"].as_object() {
        Some(mapped) => mapped.keys().cloned().collect(),
        None => texts(&service["networks"]).into_iter().collect(),
    }
}

fn network_mode(service: &Value) -> Option<String> {
    text(&service["network_mode"])
}

fn allowed_flags(service: &Value) -> BTreeSet<String> {
    service["environment"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(_, value)| *value == "1")
        .map(|(flag, _)| flag.clone())
        .collect()
}

fn zone_members(zone: &str) -> BTreeSet<String> {
    all_services()
        .into_iter()
        .filter(|(_, service)| networks(service).contains(zone))
        .map(|(name, _)| name)
        .collect()
}

fn service(name: &str) -> Value {
    all_services().remove(name).expect(name)
}

#[test]
fn the_zones_are_declared_once_at_the_root() {
    let compose = yaml(&root().join("compose.yaml"));
    let declared: BTreeSet<String> = compose["networks"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let mut zones = set(ZONE_MEMBERS.iter().map(|(zone, _)| *zone));
    zones.insert("internal-zone".to_string());
    assert_eq!(zones, declared);
}

#[test]
fn every_zone_holds_its_members_only() {
    for (zone, members) in ZONE_MEMBERS {
        assert_eq!(set(members.iter().copied()), zone_members(zone), "{zone}");
    }
}

#[test]
fn every_other_service_sits_in_the_internal_zone() {
    let outside = set(OUTSIDE_INTERNAL_ZONE.into_iter().chain(PROXIES));
    let expected: BTreeSet<String> = all_services()
        .into_iter()
        .filter(|(name, service)| network_mode(service).is_none() && !outside.contains(name))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(expected, zone_members("internal-zone"));
}

#[test]
fn no_service_falls_back_on_the_default_network() {
    for (name, service) in all_services() {
        assert!(
            !networks(&service).is_empty() || network_mode(&service).is_some(),
            "{name}"
        );
    }
}

#[test]
fn only_the_vpn_and_the_beszel_agent_borrow_another_network() {
    let borrowed: BTreeMap<String, String> = all_services()
        .into_iter()
        .filter_map(|(name, service)| network_mode(&service).map(|mode| (name, mode)))
        .collect();
    let expected: BTreeMap<String, String> = [
        ("qbittorrent", "service:gluetun"),
        ("slskd", "service:gluetun"),
        ("beszel-agent", "host"),
    ]
    .into_iter()
    .map(|(service, mode)| (service.to_string(), mode.to_string()))
    .collect();
    assert_eq!(expected, borrowed);
}

#[test]
fn caddy_answers_the_public_names_inside_the_nas() {
    let caddy = service("caddy");
    for zone in ["seerr-zone", "aurral-zone", "kavita-zone", "internal-zone"] {
        let found = texts(&caddy["networks"][zone]["aliases"]);
        assert_eq!(set(PUBLIC_ALIASES), found.into_iter().collect(), "{zone}");
    }
}

#[test]
fn only_caddy_names_the_public_services_directly() {
    let mut paths: Vec<PathBuf> = included_compose_files()
        .into_iter()
        .filter(|path| path.parent().unwrap().file_name().unwrap() != "caddy")
        .collect();
    let mut scripts: Vec<PathBuf> = fs::read_dir(root().join("services/music-bot/src"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .collect();
    scripts.sort();
    paths.extend(scripts);
    for path in paths {
        let text = read(&path);
        for address in DIRECT_ADDRESSES {
            assert!(!text.contains(address), "{}: {address}", path.display());
        }
    }
}

#[test]
fn only_the_proxies_backup_and_doco_cd_hold_the_docker_socket() {
    let holders: BTreeSet<String> = services_with_doco_cd()
        .into_iter()
        .filter(|(_, service)| holds_docker_socket(service))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        set(PROXIES.into_iter().chain(["backup", "doco-cd"])),
        holders
    );
}

#[test]
fn every_proxy_reads_the_socket_read_only_and_allows_no_write() {
    for name in PROXIES {
        let proxy = service(name);
        assert!(
            volumes(&proxy).contains(&READ_ONLY_SOCKET.to_string()),
            "{name}"
        );
        assert_eq!("0", proxy["environment"]["POST"], "{name}");
    }
}

#[test]
fn every_proxy_runs_the_template_that_refuses_an_inspect() {
    let expected = vec![proxy_template().canonicalize().unwrap()];
    for path in included_compose_files() {
        for (name, service) in service_blocks(&path) {
            if PROXIES.contains(&name.as_str()) {
                let sources: Vec<PathBuf> = volumes(&service)
                    .iter()
                    .filter_map(|volume| volume.strip_suffix(":/templates/haproxy.cfg:ro"))
                    .map(|source| path.parent().unwrap().join(source).canonicalize().unwrap())
                    .collect();
                assert_eq!(expected, sources, "{name}");
            }
        }
    }
}

#[test]
fn the_template_refuses_an_inspect_before_any_allow() {
    let text = read(&proxy_template());
    let deny = text
        .find("/containers/+[^/]+/+json } !allow_inspect")
        .unwrap();
    assert!(deny < text.find("http-request allow").unwrap());
    assert!(text.contains("acl allow_inspect env(ALLOW_INSPECT) -m bool"));
}

#[test]
fn the_template_refuses_an_attach() {
    assert!(read(&proxy_template()).contains("/containers/+[^/]+/+attach }"));
}

#[test]
fn every_proxy_runs_the_image_the_template_was_copied_from() {
    for name in PROXIES {
        assert_eq!(
            PROXY_TEMPLATE_IMAGE,
            service(name)["image"],
            "{name}: copy /templates/haproxy.cfg of the new image into haproxy.cfg, keep the inspect and attach denies, then bump PROXY_TEMPLATE_IMAGE"
        );
    }
}

#[test]
fn only_uptime_kuma_and_dozzle_may_inspect_a_container() {
    let inspectors = set(PROXIES
        .into_iter()
        .filter(|name| allowed_flags(&service(name)).contains("ALLOW_INSPECT")));
    assert_eq!(set(INSPECTORS), inspectors);
}

#[test]
fn the_shared_proxy_lists_and_measures_the_containers_only() {
    assert_eq!(
        set(["CONTAINERS", "INFO", "PING", "VERSION"]),
        allowed_flags(&service("socket-proxy"))
    );
}

#[test]
fn the_uptime_kuma_proxy_reads_the_state_of_a_container() {
    assert_eq!(
        set(["CONTAINERS", "INFO", "PING", "VERSION", "ALLOW_INSPECT"]),
        allowed_flags(&service("uptime-kuma-socket-proxy"))
    );
}

#[test]
fn the_dozzle_proxy_reads_the_logs_and_events() {
    assert_eq!(
        set([
            "CONTAINERS",
            "EVENTS",
            "INFO",
            "PING",
            "VERSION",
            "ALLOW_INSPECT",
            "ALLOW_LOGS",
        ]),
        allowed_flags(&service("dozzle-socket-proxy"))
    );
}

#[test]
fn the_check_proxy_lists_the_containers_and_reads_their_logs_only() {
    assert_eq!(
        set(["CONTAINERS", "PING", "VERSION", "ALLOW_LOGS"]),
        allowed_flags(&service("check-socket-proxy"))
    );
}

#[test]
fn only_the_check_tool_reaches_the_check_proxy() {
    let tool = service_blocks(&check_compose());
    let readers: BTreeSet<String> = tool
        .iter()
        .filter(|(_, service)| networks(service).contains("check-docker-zone"))
        .map(|(name, _)| name.clone())
        .collect();
    assert_eq!(set(["check"]), readers);
    assert_eq!(
        "jellynas_check-docker-zone",
        yaml(&check_compose())["networks"]["check-docker-zone"]["name"]
    );
}

#[test]
fn only_the_shared_proxy_publishes_a_port() {
    for name in PROXIES.into_iter().filter(|name| *name != "socket-proxy") {
        assert!(service(name)["ports"].is_null(), "{name}");
    }
}

#[test]
fn every_reader_names_its_own_proxy() {
    for (reader, variable, proxy) in [
        ("dozzle", "DOCKER_HOST", "tcp://dozzle-socket-proxy:2375"),
        (
            "autokuma",
            "AUTOKUMA__DOCKER__HOSTS",
            "tcp://socket-proxy:2375",
        ),
        ("beszel-agent", "DOCKER_HOST", "tcp://127.0.0.1:2375"),
    ] {
        assert_eq!(proxy, service(reader)["environment"][variable], "{reader}");
    }
}

#[test]
fn the_dashboard_proxy_only_starts_stops_restarts_and_reads_logs() {
    assert_eq!(
        set([
            "CONTAINERS",
            "EVENTS",
            "INFO",
            "PING",
            "VERSION",
            "ALLOW_START",
            "ALLOW_STOP",
            "ALLOW_RESTARTS",
            "ALLOW_LOGS",
        ]),
        allowed_flags(&service("dashboard-socket-proxy"))
    );
}

#[test]
fn only_caddy_publishes_a_port_to_the_network() {
    for (name, service) in all_services() {
        let listed = service["ports"].as_array().map_or(0, Vec::len);
        let ports = texts(&service["ports"]);
        assert_eq!(listed, ports.len(), "{name}: write each port as text");
        for port in ports {
            if name == "caddy" {
                assert_eq!(
                    "0.0.0.0:${CADDY_HTTPS_PORT:-443}:${CADDY_HTTPS_PORT:-443}",
                    port
                );
            } else {
                assert!(port.starts_with("127.0.0.1:"), "{name}: {port}");
            }
        }
    }
}

#[test]
fn a_service_on_the_network_of_gluetun_turns_unhealthy_without_it() {
    for (name, service) in all_services() {
        if network_mode(&service).as_deref() == Some("service:gluetun") {
            let healthcheck = texts(&service["healthcheck"]["test"]).join(" ");
            assert!(healthcheck.contains("getent hosts "), "{name}");
        }
    }
}
