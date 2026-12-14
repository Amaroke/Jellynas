use crate::api::{Api, report, rules, settle};
use crate::arr::{Anime, Arr, has, labelled, retag, tag_id};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const TAG: &str = "nyaa-only";
pub const PRIVATE: &str = "private";
const PUBLIC: &str = "Nyaa";
const PREFIX: &str = "Nyaa only: no ";
const EVERY_RELEASE: &str = "/./";

struct Group {
    label: String,
    suffix: String,
    refused: String,
    items: Vec<Value>,
}

pub fn reserve(arr: &Arr, api: &impl Api) -> Result<usize, String> {
    let tags = api.get("/tag")?;
    let Some(anime) = labelled(&tags) else {
        return Ok(0);
    };
    let (list, _, _) = arr.rename;
    let items = api.get(list)?.as_array().cloned().unwrap_or_default();
    let groups = groups(arr, api, &items, &anime)?;
    let mut changed = open_private(arr, api, &tags, &items, &groups[0].items)?;
    let mut owned = vec![];
    for group in &groups {
        let (tag, added) = own_tag(arr, api, &tags, &group.label)?;
        changed += added;
        owned.push((group, tag));
    }
    changed += refuse(arr, api, &owned)?;
    for (group, tag) in &owned {
        changed += mark(arr, api, &items, &group.label, tag, &group.items)?;
    }
    for tag in tags.as_array().into_iter().flatten() {
        let label = tag["label"].as_str().unwrap_or_default();
        if label.starts_with(TAG) && !groups.iter().any(|group| group.label == label) {
            changed += mark(arr, api, &items, label, &tag["id"], &[])?;
        }
    }
    Ok(changed)
}

fn open_private(
    arr: &Arr,
    api: &impl Api,
    tags: &Value,
    items: &[Value],
    whole: &[Value],
) -> Result<usize, String> {
    let (tag, mut changed) = own_tag(arr, api, tags, PRIVATE)?;
    let open: Vec<Value> = items
        .iter()
        .map(|item| item["id"].clone())
        .filter(|id| !whole.contains(id))
        .collect();
    changed += mark(arr, api, items, PRIVATE, &tag, &open)?;
    let indexers = api.get("/indexer")?;
    let untagged: Vec<&Value> = indexers
        .as_array()
        .into_iter()
        .flatten()
        .filter(|indexer| is_private(indexer) && !has(indexer, &tag))
        .map(|indexer| &indexer["id"])
        .collect();
    if !untagged.is_empty() {
        let body = json!({"ids": untagged, "tags": [tag], "applyTags": "add"});
        api.send("PUT", "/indexer/bulk", &body)?;
        println!("{} {PRIVATE}: tagged {} indexers", arr.name, untagged.len());
        changed += 1;
    }
    Ok(changed)
}

fn is_private(indexer: &Value) -> bool {
    indexer["name"]
        .as_str()
        .is_some_and(|name| !name.starts_with(PUBLIC))
}

fn groups(arr: &Arr, api: &impl Api, items: &[Value], anime: &Value) -> Result<Vec<Group>, String> {
    let mut whole = vec![];
    let mut partial = vec![];
    for item in items.iter().filter(|item| has(item, anime)) {
        let id = &item["id"];
        if let Anime::Profile(_) = arr.anime {
            if item["hasFile"] == json!(true) {
                whole.push(id.clone());
            }
            continue;
        }
        let count = |name: &str| item["statistics"][name].as_u64().unwrap_or(0);
        let files = count("episodeFileCount");
        if files == 0 {
            continue;
        }
        let refused = if files < count("episodeCount") {
            let episodes = api.get(&format!("/episode?seriesId={id}"))?;
            all_but_missing(episodes.as_array().map_or(&[], Vec::as_slice))
        } else {
            None
        };
        match refused {
            Some(refused) => partial.push(Group {
                label: format!("{TAG}-{id}"),
                suffix: format!(" for {} ({id})", item["title"].as_str().unwrap_or_default()),
                refused,
                items: vec![id.clone()],
            }),
            None => whole.push(id.clone()),
        }
    }
    let mut groups = vec![Group {
        label: TAG.into(),
        suffix: String::new(),
        refused: EVERY_RELEASE.into(),
        items: whole,
    }];
    groups.extend(partial);
    Ok(groups)
}

fn all_but_missing(episodes: &[Value]) -> Option<String> {
    let number = |episode: &Value, name: &str| episode[name].as_i64();
    let has_file = |episode: &&Value| episode["hasFile"] == json!(true);
    let held: BTreeSet<i64> = episodes
        .iter()
        .filter(has_file)
        .flat_map(|episode| {
            [
                number(episode, "seasonNumber"),
                number(episode, "sceneSeasonNumber"),
            ]
        })
        .flatten()
        .collect();
    let absolutes = ["absoluteEpisodeNumber", "sceneAbsoluteEpisodeNumber"];
    let taken: BTreeSet<i64> = episodes
        .iter()
        .filter(has_file)
        .flat_map(|episode| absolutes.map(|name| number(episode, name)))
        .flatten()
        .collect();
    let mut named = BTreeSet::new();
    let mut absolute = BTreeSet::new();
    for episode in episodes
        .iter()
        .filter(|episode| !has_file(episode) && episode["monitored"] == json!(true))
    {
        for (season, count) in [
            ("seasonNumber", "episodeNumber"),
            ("sceneSeasonNumber", "sceneEpisodeNumber"),
        ] {
            let (Some(season), Some(count)) = (number(episode, season), number(episode, count))
            else {
                continue;
            };
            named.insert(format!(r"S0*{season}[ ._-]?E0*{count}(?![\dE]|[ ._-]?E\d)"));
            if season > 0 && !held.contains(&season) {
                named.insert(format!(r"S0*{season}(?![\dE]|[ ._+&-]+(?:S|E)\d)"));
            }
        }
        for count in absolutes {
            if let Some(count) =
                number(episode, count).filter(|count| *count > 0 && !taken.contains(count))
            {
                absolute.insert(count.to_string());
            }
        }
    }
    if named.is_empty() {
        return None;
    }
    let range = r"(?!-\d{1,3}(?![\dp]))";
    let named = named.into_iter().collect::<Vec<_>>().join("|");
    let mut refused = format!(r"^(?!.*(?<![a-z0-9])(?<!S\d\d[ ._+&-])(?:{named}){range})");
    if !absolute.is_empty() {
        let absolute = absolute.into_iter().collect::<Vec<_>>().join("|");
        refused += &format!(
            r"(?!(?!.*(?<![a-z0-9])S\d).*[ ._](?:-[ ._]|EP?[ ._]?)0*(?:{absolute})(?![\dp]|[ ._-]?bit){range})"
        );
    }
    Some(format!("/{refused}/i"))
}

fn own_tag(arr: &Arr, api: &impl Api, tags: &Value, label: &str) -> Result<(Value, usize), String> {
    if let Some(id) = tag_id(tags, label) {
        return Ok((id, 0));
    }
    let id = api.post("/tag", &json!({"label": label}))?["id"].clone();
    if !id.is_number() {
        return Err(format!("{} tags: no id for {label}", arr.name));
    }
    println!("{} tags: added {label}", arr.name);
    Ok((id, 1))
}

fn refuse(arr: &Arr, api: &impl Api, groups: &[(&Group, Value)]) -> Result<usize, String> {
    let indexers = api.get("/indexer")?;
    let mut wanted = vec![];
    for indexer in indexers.as_array().into_iter().flatten() {
        let Some(name) = indexer["name"].as_str().filter(|_| is_private(indexer)) else {
            continue;
        };
        for (group, tag) in groups {
            wanted.push(rules(json!({
                "name": format!("{PREFIX}{name}{}", group.suffix),
                "enabled": true,
                "required": [],
                "ignored": [group.refused],
                "indexerId": indexer["id"],
                "tags": [tag],
            })));
        }
    }
    let profiles = api.get("/releaseprofile")?;
    let ours: Vec<&Value> = profiles
        .as_array()
        .into_iter()
        .flatten()
        .filter(|profile| {
            profile["name"]
                .as_str()
                .is_some_and(|name| name.starts_with(PREFIX))
        })
        .collect();
    let mut changed = 0;
    for rule in &wanted {
        let name = &rule["name"];
        match ours.iter().find(|profile| profile["name"] == *name) {
            Some(profile) => {
                let path = format!("/releaseprofile/{}", profile["id"]);
                let changes = settle(api, "PUT", &path, profile, rule)?;
                changed += report(arr.name, &format!("release profile {name}"), &[&changes]);
            }
            None => {
                api.send("POST", "/releaseprofile", &Value::Object(rule.clone()))?;
                println!("{} release profile {name}: added", arr.name);
                changed += 1;
            }
        }
    }
    for profile in ours {
        if wanted.iter().any(|rule| rule["name"] == profile["name"]) {
            continue;
        }
        let path = format!("/releaseprofile/{}", profile["id"]);
        api.send("DELETE", &path, &json!({}))?;
        println!("{} release profile {}: removed", arr.name, profile["name"]);
        changed += 1;
    }
    Ok(changed)
}

fn mark(
    arr: &Arr,
    api: &impl Api,
    items: &[Value],
    label: &str,
    tag: &Value,
    wanted: &[Value],
) -> Result<usize, String> {
    let mut add = vec![];
    let mut remove = vec![];
    for item in items {
        match (wanted.contains(&item["id"]), has(item, tag)) {
            (true, false) => add.push(item["id"].clone()),
            (false, true) => remove.push(item["id"].clone()),
            _ => {}
        }
    }
    retag(arr, api, label, tag, add, remove)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use crate::arr::{radarr, sonarr};
    use std::collections::BTreeMap;

    fn profile(id: i64, name: &str, indexer: i64) -> Value {
        json!({
            "id": id, "name": format!("{PREFIX}{name}"), "enabled": true, "required": [],
            "ignored": ["/./"], "indexerId": indexer, "tags": [9],
        })
    }

    fn pages(list: &str, items: Value) -> BTreeMap<String, Value> {
        BTreeMap::from([
            (
                "/tag".into(),
                json!([
                    {"id": 4, "label": "anime"},
                    {"id": 8, "label": "private"},
                    {"id": 9, "label": "nyaa-only"},
                ]),
            ),
            (
                "/indexer".into(),
                json!([
                    {"id": 1, "name": "Nyaa.si (Prowlarr)", "tags": []},
                    {"id": 3, "name": "Alpha (Prowlarr)", "tags": [8]},
                ]),
            ),
            (
                "/releaseprofile".into(),
                json!([profile(5, "Alpha (Prowlarr)", 3)]),
            ),
            (list.into(), items),
        ])
    }

    #[test]
    fn each_private_indexer_is_refused_and_nyaa_is_not() {
        let mut pages = pages("/series", json!([]));
        pages.insert("/releaseprofile".into(), json!([]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), reserve(&sonarr(), &fake));
        assert_eq!(vec!["POST /releaseprofile"], fake.paths());
        let mut wanted = profile(5, "Alpha (Prowlarr)", 3);
        wanted.as_object_mut().unwrap().remove("id");
        assert_eq!(wanted, fake.body(0));
    }

    #[test]
    fn a_profile_changed_by_hand_comes_back() {
        let mut pages = pages("/series", json!([]));
        let mut changed = profile(5, "Alpha (Prowlarr)", 3);
        changed["enabled"] = json!(false);
        pages.insert("/releaseprofile".into(), json!([changed]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), reserve(&sonarr(), &fake));
        assert_eq!(vec!["PUT /releaseprofile/5"], fake.paths());
        assert_eq!(profile(5, "Alpha (Prowlarr)", 3), fake.body(0));
    }

    #[test]
    fn only_the_profile_of_a_gone_indexer_is_removed() {
        let mut pages = pages("/series", json!([]));
        pages.insert(
            "/releaseprofile".into(),
            json!([
                profile(5, "Alpha (Prowlarr)", 3),
                profile(6, "Beta (Prowlarr)", 8),
                {"id": 7, "name": "Mine", "ignored": ["cam"], "indexerId": 0, "tags": []},
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), reserve(&sonarr(), &fake));
        assert_eq!(vec!["DELETE /releaseprofile/6"], fake.paths());
    }

    fn series(id: i64, tags: Value, files: i64, episodes: i64) -> Value {
        json!({"id": id, "title": "Blue Box", "tags": tags,
            "statistics": {"episodeFileCount": files, "episodeCount": episodes}})
    }

    fn episode(season: i64, number: i64, absolute: i64, held: bool) -> Value {
        json!({"seasonNumber": season, "episodeNumber": number,
            "absoluteEpisodeNumber": absolute, "hasFile": held, "monitored": true})
    }

    #[test]
    fn a_complete_anime_series_is_kept_to_nyaa() {
        let fake = Fake::new(pages(
            "/series",
            json!([
                series(1, json!([4]), 12, 12),
                series(3, json!([4, 8, 9]), 0, 0),
                series(4, json!([8]), 10, 10),
                series(5, json!([4, 9]), 24, 24),
            ]),
        ));
        assert_eq!(Ok(2), reserve(&sonarr(), &fake));
        assert_eq!(
            vec!["PUT /series/editor", "PUT /series/editor"],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [9], "applyTags": "add"}),
            fake.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [3], "tags": [9], "applyTags": "remove"}),
            fake.body(1)
        );
    }

    #[test]
    fn only_a_complete_anime_leaves_the_private_indexers() {
        let mut pages = pages(
            "/series",
            json!([
                series(1, json!([4, 8, 9]), 12, 12),
                series(2, json!([4]), 0, 12),
                series(3, json!([]), 10, 10),
            ]),
        );
        pages.insert(
            "/indexer".into(),
            json!([
                {"id": 1, "name": "Nyaa.si (Prowlarr)", "tags": []},
                {"id": 3, "name": "Alpha (Prowlarr)", "tags": []},
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(3), reserve(&sonarr(), &fake));
        assert_eq!(
            vec![
                "PUT /series/editor",
                "PUT /series/editor",
                "PUT /indexer/bulk"
            ],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [2, 3], "tags": [8], "applyTags": "add"}),
            fake.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [8], "applyTags": "remove"}),
            fake.body(1)
        );
        assert_eq!(
            json!({"ids": [3], "tags": [8], "applyTags": "add"}),
            fake.body(2)
        );
    }

    #[test]
    fn a_series_with_an_episode_missing_gets_its_own_rule() {
        let mut pages = pages("/series", json!([series(2, json!([4, 8, 9]), 1, 2)]));
        pages.insert(
            "/tag".into(),
            json!([
                {"id": 4, "label": "anime"},
                {"id": 8, "label": "private"},
                {"id": 9, "label": "nyaa-only"},
                {"id": 10, "label": "nyaa-only-2"},
            ]),
        );
        let episodes = json!([episode(1, 1, 1, true), episode(1, 2, 2, false)]);
        pages.insert("/episode?seriesId=2".into(), episodes.clone());
        let fake = Fake::new(pages);
        assert_eq!(Ok(3), reserve(&sonarr(), &fake));
        assert_eq!(
            vec![
                "POST /releaseprofile",
                "PUT /series/editor",
                "PUT /series/editor"
            ],
            fake.paths()
        );
        let added = fake.body(0);
        assert_eq!(
            json!("Nyaa only: no Alpha (Prowlarr) for Blue Box (2)"),
            added["name"]
        );
        assert_eq!(json!([10]), added["tags"]);
        assert_eq!(
            json!([all_but_missing(episodes.as_array().unwrap())]),
            added["ignored"]
        );
        assert_eq!(
            json!({"seriesIds": [2], "tags": [9], "applyTags": "remove"}),
            fake.body(1)
        );
        assert_eq!(
            json!({"seriesIds": [2], "tags": [10], "applyTags": "add"}),
            fake.body(2)
        );
    }

    #[test]
    fn a_series_complete_again_loses_its_own_rule() {
        let mut pages = pages("/series", json!([series(2, json!([4, 10]), 2, 2)]));
        pages.insert(
            "/tag".into(),
            json!([
                {"id": 4, "label": "anime"},
                {"id": 8, "label": "private"},
                {"id": 9, "label": "nyaa-only"},
                {"id": 10, "label": "nyaa-only-2"},
            ]),
        );
        pages.insert(
            "/releaseprofile".into(),
            json!([
                profile(5, "Alpha (Prowlarr)", 3),
                profile(6, "Alpha (Prowlarr) for Blue Box (2)", 3),
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(3), reserve(&sonarr(), &fake));
        assert_eq!(
            vec![
                "DELETE /releaseprofile/6",
                "PUT /series/editor",
                "PUT /series/editor"
            ],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [2], "tags": [10], "applyTags": "remove"}),
            fake.body(2)
        );
    }

    fn refused(episodes: &[Value], title: &str) -> bool {
        let pattern = all_but_missing(episodes).unwrap();
        let pattern = pattern.strip_prefix('/').unwrap();
        let pattern = pattern.strip_suffix("/i").unwrap();
        fancy_regex::Regex::new(&format!("(?i){pattern}"))
            .unwrap()
            .is_match(title)
            .unwrap()
    }

    #[test]
    fn only_the_missing_episode_is_taken_from_a_private_tracker() {
        let episodes = [
            episode(1, 10, 10, true),
            episode(2, 9, 34, true),
            episode(2, 10, 35, false),
        ];
        for title in [
            "Blue Box S02E10 VOSTFR 1080p WEB x264 AAC -Tsundere-Raws (NF)",
            "Blue.Box.S02E10.MULTi.1080p.WEB.x265-KAF",
            "Blue.Box.S02E10-1080p",
            "[Tsundere-Raws] Blue Box - 35 VOSTFR (NF) [WEB 1080p x264 AAC].mkv",
        ] {
            assert!(!refused(&episodes, title), "{title}");
        }
        for title in [
            "Blue Box S02E09 VOSTFR 1080p WEB x264 AAC -Tsundere-Raws (NF)",
            "Blue Box S01E10 VOSTFR 1080p",
            "Blue Box S02E100 VOSTFR 1080p",
            "Blue Box S02E09E10 VOSTFR 1080p",
            "Blue Box S02E10E11 VOSTFR 1080p",
            "Blue Box S02E10-11 VOSTFR 1080p",
            "Blue Box S02 MULTi 1080p",
            "Blue Box S01E05 - 35 VOSTFR",
            "[Tsundere-Raws] Blue Box - 10 VOSTFR (NF) [WEB 1080p x264 AAC].mkv",
            "Blue Box Integrale VOSTFR 1080p",
        ] {
            assert!(refused(&episodes, title), "{title}");
        }
    }

    #[test]
    fn an_absolute_number_a_held_episode_has_too_is_refused() {
        let mut missing = episode(2, 10, 35, false);
        missing["sceneAbsoluteEpisodeNumber"] = json!(10);
        let episodes = [episode(1, 10, 10, true), missing];
        assert!(refused(&episodes, "[Tsundere-Raws] Blue Box - 10 VOSTFR"));
        assert!(!refused(&episodes, "[Tsundere-Raws] Blue Box - 35 VOSTFR"));
    }

    #[test]
    fn a_season_without_any_file_can_come_as_a_pack() {
        let episodes = [
            episode(1, 1, 1, true),
            episode(2, 1, 2, false),
            episode(2, 2, 3, false),
        ];
        for title in ["Blue.Box.S02.MULTi.1080p", "Blue Box S02E01 VOSTFR"] {
            assert!(!refused(&episodes, title), "{title}");
        }
        for title in [
            "Blue.Box.S01.MULTi.1080p",
            "Blue.Box.S01-S02.MULTi.1080p",
            "Blue.Box.S02-S03.MULTi.1080p",
        ] {
            assert!(refused(&episodes, title), "{title}");
        }
    }

    #[test]
    fn the_scene_number_of_a_missing_episode_counts_too() {
        let mut missing = episode(1, 35, 35, false);
        missing["sceneSeasonNumber"] = json!(2);
        missing["sceneEpisodeNumber"] = json!(10);
        let episodes = [episode(1, 34, 34, true), missing];
        assert!(!refused(&episodes, "Blue Box S02E10 VOSTFR 1080p"));
        assert!(!refused(&episodes, "Blue Box S01E35 VOSTFR 1080p"));
        assert!(refused(&episodes, "Blue Box S01E34 VOSTFR 1080p"));
    }

    #[test]
    fn only_an_anime_movie_with_a_file_is_kept_to_nyaa() {
        let fake = Fake::new(pages(
            "/movie",
            json!([
                {"id": 1, "tags": [4], "hasFile": true},
                {"id": 2, "tags": [4, 8], "hasFile": false},
                {"id": 3, "tags": [8], "hasFile": true},
            ]),
        ));
        assert_eq!(Ok(1), reserve(&radarr(), &fake));
        assert_eq!(
            json!({"movieIds": [1], "tags": [9], "applyTags": "add"}),
            fake.body(0)
        );
    }

    #[test]
    fn nothing_is_done_before_the_anime_tag_exists() {
        let fake = Fake::new(BTreeMap::from([("/tag".into(), json!([]))]));
        assert_eq!(Ok(0), reserve(&sonarr(), &fake));
        assert!(fake.paths().is_empty());
    }
}
