use crate::compose::{read, root};

fn multi_profile(app: &str) -> Vec<String> {
    let config = read(&root().join("services/recyclarr/recyclarr.yml"));
    let section = config
        .split(&format!("\n{app}:\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("no {app} in recyclarr.yml"));
    let lines: Vec<&str> = section.lines().collect();
    let start = lines
        .iter()
        .position(|line| line.trim() == "name: MULTi 1080p")
        .unwrap_or_else(|| panic!("no MULTi 1080p for {app}"));
    let next = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with("      - ") || line.starts_with("    custom_format"))
        .map_or(lines.len(), |offset| start + 1 + offset);
    lines[start..next]
        .iter()
        .map(|line| line.trim().to_string())
        .collect()
}

#[test]
fn the_multi_profiles_refuse_any_unwanted_release_and_upgrade_up_to_1080p() {
    for app in ["radarr", "sonarr"] {
        let profile = multi_profile(app);
        for line in [
            "min_format_score: 0",
            "min_upgrade_format_score: 500",
            "until_score: 4000",
            "allowed: true",
            "until_quality: 1080p",
        ] {
            assert!(profile.iter().any(|found| found == line), "{app}: {line}");
        }
    }
}
