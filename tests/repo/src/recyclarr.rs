use crate::compose::{root, yaml};
use serde_json::json;

fn assert_profile(name: &str, min_format_score: i32) {
    let config = yaml(&root().join("services/recyclarr/recyclarr.yml"));
    for app in ["radarr", "sonarr"] {
        let profile = config[app][app]["quality_profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|profile| profile["name"] == name)
            .unwrap_or_else(|| panic!("no {name} for {app}"));
        assert_eq!(min_format_score, profile["min_format_score"], "{app}");
        assert_eq!(500, profile["min_upgrade_format_score"], "{app}");
        assert_eq!(
            json!({"allowed": true, "until_quality": "1080p", "until_score": 50000}),
            profile["upgrade"],
            "{app}"
        );
    }
}

#[test]
fn the_multi_profiles_refuse_any_unwanted_release_and_upgrade_until_the_file_is_compliant() {
    assert_profile("MULTi 1080p", 0);
}

#[test]
fn the_anime_profiles_need_french_and_upgrade_until_the_file_is_compliant() {
    assert_profile("Anime 1080p", 10000);
}
