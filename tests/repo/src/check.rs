use crate::compose::{Services, check_compose, read, root, service_blocks, text, volumes};
use std::collections::BTreeSet;

fn tool() -> Services {
    let mut services = service_blocks(&check_compose());
    services.remove("verify");
    services
}

#[test]
fn the_check_tool_writes_only_where_the_repair_writes() {
    let services = tool();
    let writable = |service: &str| -> BTreeSet<String> {
        volumes(&services[service])
            .into_iter()
            .filter(|mount| !mount.ends_with(":ro"))
            .collect()
    };
    let check = writable("check");
    let repair = writable("repair");
    assert_eq!(
        BTreeSet::<&String>::new(),
        check.difference(&repair).collect()
    );
}

#[test]
fn the_check_tool_reads_the_clone_read_only() {
    for (name, service) in tool() {
        assert!(
            volumes(&service).contains(&"../..:/clone:ro".to_string()),
            "{name}"
        );
        assert_eq!(
            Some("${CHECK_ANY_BRANCH:-}".to_string()),
            text(&service["environment"]["CHECK_ANY_BRANCH"]),
            "{name}"
        );
    }
}

#[test]
fn the_launcher_gathers_no_fact() {
    let launcher = read(&root().join("scripts/check.sh"));
    for gathering in [
        "docker inspect",
        "docker logs",
        "sqlite3",
        "git ",
        "CHECK_ANY_BRANCH",
    ] {
        assert!(!launcher.contains(gathering), "{gathering}");
    }
    assert!(launcher.contains("${CHECK_ENV_FILE:-$root/.env}"));
}
