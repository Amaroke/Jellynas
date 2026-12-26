use crate::compose::{all_services, label};
use serde_json::Value;

fn waits_for_health(service: &Value) -> Vec<(&String, &Value)> {
    service["depends_on"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, fields)| fields["condition"] == "service_healthy")
        .collect()
}

#[test]
fn a_service_starts_once_the_services_it_tests_at_startup_are_healthy() {
    let services = all_services();
    for (service, dependency) in [
        ("prowlarr", "flaresolverr"),
        ("radarr", "prowlarr"),
        ("radarr", "qbittorrent"),
        ("sonarr", "prowlarr"),
        ("sonarr", "qbittorrent"),
    ] {
        assert!(
            waits_for_health(&services[service])
                .iter()
                .any(|(name, _)| *name == dependency),
            "{service} waits for {dependency}"
        );
    }
}

#[test]
fn a_service_waits_only_for_a_health_that_has_a_healthcheck() {
    let services = all_services();
    for (name, service) in &services {
        for (dependency, _) in waits_for_health(service) {
            assert!(
                services[dependency]["healthcheck"].is_object(),
                "{name} waits for {dependency}, which has no healthcheck"
            );
        }
    }
}

#[test]
fn a_service_still_starts_when_a_switchable_service_it_waits_for_is_shut_down() {
    let services = all_services();
    for (name, service) in &services {
        for (dependency, fields) in waits_for_health(service) {
            if label(&services[dependency], "dashboard.switchable").is_some() {
                assert_eq!(false, fields["required"], "{name} waits for {dependency}");
            }
        }
    }
}
