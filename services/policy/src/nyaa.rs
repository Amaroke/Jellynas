use crate::api::{Api, report, rules, settle};
use crate::arr::{Anime, Arr, labelled, retag};
use serde_json::{Value, json};

const TAG: &str = "nyaa-only";
const PUBLIC: &str = "Nyaa";
const PREFIX: &str = "Nyaa only: no ";
const EVERY_RELEASE: &str = "/./";

pub fn reserve(arr: &Arr, api: &impl Api) -> Result<usize, String> {
    let tags = api.get("/tag")?;
    let Some(anime) = labelled(&tags) else {
        return Ok(0);
    };
    let (tag, added) = own_tag(arr, api, &tags)?;
    Ok(added + refuse(arr, api, &tag)? + mark(arr, api, &anime, &tag)?)
}

fn own_tag(arr: &Arr, api: &impl Api, tags: &Value) -> Result<(Value, usize), String> {
    let found = tags
        .as_array()
        .into_iter()
        .flatten()
        .find(|tag| tag["label"] == json!(TAG));
    if let Some(tag) = found {
        return Ok((tag["id"].clone(), 0));
    }
    let id = api.post("/tag", &json!({"label": TAG}))?["id"].clone();
    if !id.is_number() {
        return Err(format!("{} tags: no id for {TAG}", arr.name));
    }
    println!("{} tags: added {TAG}", arr.name);
    Ok((id, 1))
}

fn refuse(arr: &Arr, api: &impl Api, tag: &Value) -> Result<usize, String> {
    let indexers = api.get("/indexer")?;
    let private: Vec<(String, &Value)> = indexers
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|indexer| Some((indexer["name"].as_str()?, &indexer["id"])))
        .filter(|(name, _)| !name.starts_with(PUBLIC))
        .map(|(name, id)| (format!("{PREFIX}{name}"), id))
        .collect();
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
    for (name, indexer) in &private {
        let wanted = rules(json!({
            "name": name,
            "enabled": true,
            "required": [],
            "ignored": [EVERY_RELEASE],
            "indexerId": indexer,
            "tags": [tag],
        }));
        match ours.iter().find(|profile| profile["name"] == json!(name)) {
            Some(profile) => {
                let path = format!("/releaseprofile/{}", profile["id"]);
                let changes = settle(api, "PUT", &path, profile, &wanted)?;
                changed += report(arr.name, &format!("release profile {name}"), &[&changes]);
            }
            None => {
                api.send("POST", "/releaseprofile", &Value::Object(wanted))?;
                println!("{} release profile {name}: added", arr.name);
                changed += 1;
            }
        }
    }
    for profile in ours {
        if private
            .iter()
            .any(|(name, _)| profile["name"] == json!(name))
        {
            continue;
        }
        let path = format!("/releaseprofile/{}", profile["id"]);
        api.send("DELETE", &path, &json!({}))?;
        println!("{} release profile {}: removed", arr.name, profile["name"]);
        changed += 1;
    }
    Ok(changed)
}

fn complete(arr: &Arr, item: &Value) -> bool {
    match arr.anime {
        Anime::Profile(_) => item["hasFile"] == json!(true),
        Anime::SeriesType => {
            let count = |name: &str| item["statistics"][name].as_u64().unwrap_or(0);
            let files = count("episodeFileCount");
            files > 0 && files >= count("episodeCount")
        }
    }
}

fn mark(arr: &Arr, api: &impl Api, anime: &Value, tag: &Value) -> Result<usize, String> {
    let (list, _, _) = arr.rename;
    let mut add = vec![];
    let mut remove = vec![];
    for item in api.get(list)?.as_array().into_iter().flatten() {
        let has = |tag: &Value| {
            item["tags"]
                .as_array()
                .is_some_and(|tags| tags.contains(tag))
        };
        match (has(anime) && complete(arr, item), has(tag)) {
            (true, false) => add.push(item["id"].clone()),
            (false, true) => remove.push(item["id"].clone()),
            _ => {}
        }
    }
    retag(arr, api, TAG, tag, add, remove)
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
                json!([{"id": 4, "label": "anime"}, {"id": 9, "label": "nyaa-only"}]),
            ),
            (
                "/indexer".into(),
                json!([
                    {"id": 1, "name": "Nyaa.si (Prowlarr)"},
                    {"id": 3, "name": "Alpha (Prowlarr)"},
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

    #[test]
    fn only_a_complete_anime_series_is_kept_to_nyaa() {
        let series = |id: i64, tags: Value, files: i64, episodes: i64| {
            json!({"id": id, "tags": tags,
                "statistics": {"episodeFileCount": files, "episodeCount": episodes}})
        };
        let fake = Fake::new(pages(
            "/series",
            json!([
                series(1, json!([4]), 12, 12),
                series(2, json!([4, 9]), 34, 35),
                series(3, json!([4]), 0, 0),
                series(4, json!([]), 10, 10),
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
            json!({"seriesIds": [2], "tags": [9], "applyTags": "remove"}),
            fake.body(1)
        );
    }

    #[test]
    fn only_an_anime_movie_with_a_file_is_kept_to_nyaa() {
        let fake = Fake::new(pages(
            "/movie",
            json!([
                {"id": 1, "tags": [4], "hasFile": true},
                {"id": 2, "tags": [4], "hasFile": false},
                {"id": 3, "tags": [], "hasFile": true},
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
