use crate::compose::{read, root};

fn profile(app: &str, name: &str) -> Vec<String> {
    let config = read(&root().join("services/recyclarr/recyclarr.yml"));
    let section = config
        .split(&format!("\n{app}:\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("no {app} in recyclarr.yml"));
    let lines: Vec<&str> = section.lines().collect();
    let wanted = format!("name: {name}");
    let start = lines
        .iter()
        .position(|line| line.trim().trim_start_matches("- ") == wanted)
        .unwrap_or_else(|| panic!("no {name} for {app}"));
    let next = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with("      - ") || line.starts_with("    custom_format"))
        .map_or(lines.len(), |offset| start + 1 + offset);
    lines[start..next]
        .iter()
        .map(|line| line.trim().to_string())
        .collect()
}

fn assert_profile(name: &str, expected: [&str; 5]) {
    for app in ["radarr", "sonarr"] {
        let profile = profile(app, name);
        for line in expected {
            assert!(
                profile.iter().any(|found| found == line),
                "{app} {name}: {line}"
            );
        }
    }
}

#[test]
fn the_multi_profiles_refuse_any_unwanted_release_and_upgrade_until_the_file_is_compliant() {
    assert_profile(
        "MULTi 1080p",
        [
            "min_format_score: 0",
            "min_upgrade_format_score: 500",
            "until_score: 50000",
            "allowed: true",
            "until_quality: 1080p",
        ],
    );
}

#[test]
fn the_anime_profiles_need_french_and_upgrade_until_the_file_is_compliant() {
    assert_profile(
        "Anime 1080p",
        [
            "min_format_score: 10000",
            "min_upgrade_format_score: 500",
            "until_score: 50000",
            "allowed: true",
            "until_quality: 1080p",
        ],
    );
}
