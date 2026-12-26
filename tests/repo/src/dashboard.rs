use crate::compose::{
    all_services, caddyfile, included_compose_files, label, re, read, root,
    services_with_doco_cd as services, set, text,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const ESSENTIAL: [&str; 12] = [
    "caddy",
    "authelia",
    "lldap",
    "socket-proxy",
    "dashboard-socket-proxy",
    "uptime-kuma-socket-proxy",
    "doco-cd",
    "gluetun",
    "ups",
    "uptime-kuma",
    "dashboard",
    "backup",
];
const SECRET: &str = r"\$\{[A-Z_]*(KEY|PASSWORD|SECRET|TOKEN|USERNAME|EMAIL)[A-Z_]*";
const WIDGETS: [&str; 13] = [
    "jellyfin",
    "music-bot",
    "seerr",
    "aurral",
    "qbittorrent",
    "gluetun",
    "slskd",
    "prowlarr",
    "radarr",
    "sonarr",
    "beszel",
    "uptime-kuma",
    "ups",
];
const DOCKER_WIDGETS: [&str; 2] = ["doco-cd", "backup"];
const SECTIONS: [&str; 6] = [
    "Watch",
    "Downloads",
    "Automation",
    "Discord",
    "Observation",
    "Hosting",
];

fn labels(service: &Value) -> BTreeMap<String, String> {
    service["labels"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.starts_with("dashboard."))
        .map(|(key, value)| (key.clone(), text(value).expect(key)))
        .collect()
}

fn services_where(keep: impl Fn(&BTreeMap<String, String>) -> bool) -> BTreeSet<String> {
    services()
        .into_iter()
        .filter(|(_, service)| keep(&labels(service)))
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn no_essential_service_can_be_turned_off() {
    let switchable = services_where(|labels| {
        labels.get("dashboard.switchable").map(String::as_str) == Some("true")
    });
    let essential = set(ESSENTIAL);
    assert_eq!(
        BTreeSet::<&String>::new(),
        switchable.intersection(&essential).collect()
    );
}

#[test]
fn every_essential_service_has_a_card() {
    let listed = services_where(|labels| labels.contains_key("dashboard.section"));
    let essential = set(ESSENTIAL);
    assert_eq!(
        BTreeSet::<&String>::new(),
        essential.difference(&listed).collect()
    );
}

#[test]
fn every_card_sits_in_a_known_section() {
    for (name, service) in services() {
        let found = labels(&service);
        if !found.is_empty() {
            let section = found.get("dashboard.section").map(String::as_str);
            assert!(
                section.is_some_and(|section| SECTIONS.contains(&section)),
                "{name}: {section:?}"
            );
        }
    }
}

#[test]
fn switchable_is_only_ever_true() {
    for (name, service) in services() {
        let found = labels(&service);
        let switchable = found
            .get("dashboard.switchable")
            .map_or("true", String::as_str);
        assert_eq!("true", switchable, "{name}");
    }
}

#[test]
fn doco_cd_leaves_the_running_state_of_every_switchable_service_to_the_dashboard() {
    for (name, service) in services() {
        let switchable = labels(&service)
            .get("dashboard.switchable")
            .map(String::as_str)
            == Some("true");
        let autostart = label(&service, "cd.doco.deployment.autostart").as_deref() == Some("false");
        assert_eq!(switchable, autostart, "{name}");
    }
}

#[test]
fn every_widget_is_a_known_kind() {
    for (name, service) in services() {
        if let Some(kind) = labels(&service).get("dashboard.widget") {
            assert!(
                WIDGETS.contains(&kind.as_str()) || DOCKER_WIDGETS.contains(&kind.as_str()),
                "{name}: {kind}"
            );
        }
    }
}

#[test]
fn the_dashboard_knows_where_every_widget_lives() {
    let dashboard = all_services().remove("dashboard").unwrap();
    for kind in WIDGETS {
        let variable = format!("{}_URL", kind.to_uppercase().replace('-', "_"));
        assert!(dashboard["environment"][&variable].is_string(), "{kind}");
    }
}

#[test]
fn the_dashboard_knows_where_the_native_sections_come_from() {
    let dashboard = all_services().remove("dashboard").unwrap();
    assert_eq!("http://ratio:8000", dashboard["environment"]["RATIO_URL"]);
}

#[test]
fn every_child_card_sits_under_a_card_of_its_own_section() {
    let all: BTreeMap<String, BTreeMap<String, String>> = services()
        .into_iter()
        .map(|(name, service)| (name, labels(&service)))
        .filter(|(_, found)| found.contains_key("dashboard.section"))
        .collect();
    for (name, found) in &all {
        let Some(parent) = found.get("dashboard.parent") else {
            continue;
        };
        let above = all.get(parent);
        assert!(above.is_some(), "{name}: {parent}");
        let above = above.unwrap();
        assert_eq!(
            found.get("dashboard.section"),
            above.get("dashboard.section"),
            "{name}"
        );
        assert!(!above.contains_key("dashboard.parent"), "{name}");
    }
}

#[test]
fn no_card_carries_a_description() {
    let described = services_where(|labels| labels.contains_key("dashboard.description"));
    assert!(described.is_empty(), "{described:?}");
}

#[test]
fn every_order_is_a_positive_number() {
    for (name, service) in services() {
        if let Some(order) = labels(&service).get("dashboard.order") {
            assert!(
                order.parse::<u32>().is_ok_and(|order| order > 0),
                "{name}: {order}"
            );
        }
    }
}

#[test]
fn every_card_of_a_section_has_its_own_order() {
    let mut taken: BTreeMap<(String, String), String> = BTreeMap::new();
    for (name, service) in services() {
        let mut found = labels(&service);
        if found.contains_key("dashboard.parent") {
            continue;
        }
        let mut part = |key: &str| {
            found
                .remove(key)
                .unwrap_or_else(|| panic!("{name} has no {key}"))
        };
        let place = (part("dashboard.section"), part("dashboard.order"));
        if let Some(other) = taken.insert(place.clone(), name.clone()) {
            panic!("{other} and {name} share {place:?}");
        }
    }
}

#[test]
fn every_monitor_is_a_web_address() {
    let address = re(r"^https?://\S+$");
    for (name, service) in services() {
        if let Some(monitor) = labels(&service).get("dashboard.monitor") {
            assert!(address.is_match(monitor), "{name}: {monitor}");
        }
    }
}

#[test]
fn every_service_has_a_card() {
    let missing = services_where(|labels| !labels.contains_key("dashboard.name"));
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn no_label_holds_a_secret() {
    let secret = re(SECRET);
    for (name, service) in services() {
        for (key, value) in labels(&service) {
            assert!(!secret.is_match(&value), "{name} {key}");
        }
    }
}

#[test]
fn no_label_holds_a_personal_value() {
    let address = re(r"\b\d{1,3}(\.\d{1,3}){3}\b");
    let url = re(r"https?://([^/\s]+)");
    let allowed = re(r"^([a-z0-9-]+\.)*\$\{DOMAIN\}:|^[a-z0-9_-]+(:\d+)?$");
    for (name, service) in services() {
        for (key, value) in labels(&service) {
            assert!(!address.is_match(&value), "{name} {key}");
            for host in url.captures_iter(&value) {
                assert!(allowed.is_match(&host[1]), "{name} {key}: {}", &host[1]);
            }
        }
    }
}

#[test]
fn every_link_has_a_lan_name() {
    let caddyfile = caddyfile();
    let routed: BTreeSet<String> = [
        r"(?m)^\s*import lan ([a-z0-9-]+) ",
        r"(?m)^\s*host ([a-z0-9-]+)\.lan\.",
    ]
    .into_iter()
    .flat_map(|pattern| {
        re(pattern)
            .captures_iter(&caddyfile)
            .map(|found| found[1].to_string())
            .collect::<Vec<_>>()
    })
    .collect();
    let lan = re(r"^https://[a-z0-9-]+\.lan\.\$\{DOMAIN\}:");
    let first = re(r"^https://([a-z0-9-]+)\.");
    for (name, service) in services() {
        if let Some(href) = labels(&service).get("dashboard.href") {
            assert!(lan.is_match(href), "{name}: {href}");
            assert!(
                routed.contains(&first.captures(href).unwrap()[1]),
                "{name}: {href}"
            );
        }
    }
}

#[test]
fn every_variable_is_documented() {
    let documented: BTreeSet<String> = re(r"(?m)^([A-Z][A-Z0-9_]*)=")
        .captures_iter(&read(&root().join(".env.example")))
        .map(|found| found[1].to_string())
        .collect();
    let variable = re(r"\$\{([A-Z][A-Z0-9_]*)");
    for path in included_compose_files() {
        let text = read(&path);
        let undocumented: BTreeSet<String> = variable
            .captures_iter(&text)
            .map(|found| found[1].to_string())
            .filter(|name| !documented.contains(name))
            .collect();
        assert!(
            undocumented.is_empty(),
            "{}: {undocumented:?}",
            path.display()
        );
    }
}
