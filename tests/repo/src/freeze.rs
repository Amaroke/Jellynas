use crate::compose::{all_services, read, root, text, yaml};
use serde_json::json;

const TOLERATED_FREEZE_SECONDS: u32 = 120;

fn seconds(value: &str) -> u32 {
    let value = value.trim();
    if let Some(minutes) = value.strip_suffix('m') {
        return minutes.parse::<u32>().unwrap() * 60;
    }
    value.trim_end_matches('s').parse().unwrap()
}

#[test]
fn doco_cd_leaves_the_unhealthy_services_running() {
    let config = yaml(&root().join(".doco-cd.yml"));
    assert_eq!(json!(false), config["reconciliation"]);
}

#[test]
fn gluetun_and_aurral_stay_healthy_through_a_freeze_of_two_minutes() {
    let services = all_services();
    for service in ["gluetun", "aurral"] {
        let setting = |key: &str| {
            text(&services[service]["healthcheck"][key])
                .unwrap_or_else(|| panic!("{service} sets no {key}"))
        };
        let tolerated = seconds(&setting("interval")) * setting("retries").parse::<u32>().unwrap();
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
