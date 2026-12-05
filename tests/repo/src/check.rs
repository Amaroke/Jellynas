use crate::compose::{re, read, root, section, service_blocks};
use std::collections::BTreeSet;

fn tool() -> crate::compose::Services {
    let mut services = service_blocks(&root().join("services/check/compose.yaml"));
    services.remove("verify");
    services
}

fn mounts(lines: &[String]) -> Vec<String> {
    let mount = re(r"^      - (\S+)$");
    section(lines, "volumes")
        .iter()
        .filter_map(|line| mount.captures(line).map(|found| found[1].to_string()))
        .collect()
}

#[test]
fn the_check_tool_holds_no_docker_socket() {
    for (service, lines) in tool() {
        for mount in mounts(&lines) {
            assert!(!mount.contains("docker.sock"), "{service}: {mount}");
        }
    }
}

#[test]
fn the_check_tool_writes_only_where_the_repair_writes() {
    let services = tool();
    let writable = |service: &str| -> BTreeSet<String> {
        mounts(&services[service])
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
    for (service, lines) in tool() {
        assert!(
            mounts(&lines).contains(&"../..:/clone:ro".to_string()),
            "{service}"
        );
        assert!(
            section(&lines, "environment")
                .contains(&"      CHECK_ANY_BRANCH: ${CHECK_ANY_BRANCH:-}".to_string()),
            "{service}"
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
