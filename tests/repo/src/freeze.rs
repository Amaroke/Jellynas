use crate::compose::{all_services, read, root, section};

const TOLERATED_FREEZE_SECONDS: u32 = 120;

fn seconds(value: &str) -> u32 {
    let value = value.trim();
    if let Some(minutes) = value.strip_suffix('m') {
        return minutes.parse::<u32>().unwrap() * 60;
    }
    value.trim_end_matches('s').parse().unwrap()
}

fn health_setting(lines: &[String], key: &str) -> Option<String> {
    let prefix = format!("      {key}: ");
    lines
        .iter()
        .find_map(|line| line.strip_prefix(&prefix).map(str::to_string))
}

#[test]
fn doco_cd_leaves_the_unhealthy_services_running() {
    let config = read(&root().join(".doco-cd.yml"));
    assert!(
        config.lines().any(|line| line == "reconciliation: false"),
        "{config}"
    );
}

#[test]
fn gluetun_and_aurral_stay_healthy_through_a_freeze_of_two_minutes() {
    let services = all_services();
    for service in ["gluetun", "aurral"] {
        let healthcheck = section(&services[service], "healthcheck");
        let interval = health_setting(&healthcheck, "interval")
            .unwrap_or_else(|| panic!("{service} sets no interval"));
        let retries = health_setting(&healthcheck, "retries")
            .unwrap_or_else(|| panic!("{service} sets no retries"));
        let tolerated = seconds(&interval) * retries.parse::<u32>().unwrap();
        assert!(
            tolerated >= TOLERATED_FREEZE_SECONDS,
            "{service} turns unhealthy after {tolerated} s"
        );
    }
}

#[test]
fn the_nas_swaps_to_a_compressed_ram_disk() {
    let script = read(&root().join("scripts/zram.sh"));
    for line in [
        "echo zstd > /sys/block/zram0/comp_algorithm",
        "echo 4G > /sys/block/zram0/disksize",
        "sysctl -q vm.swappiness=100",
    ] {
        assert!(script.lines().any(|found| found.trim() == line), "{line}");
    }
}
