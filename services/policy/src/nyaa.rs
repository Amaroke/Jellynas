use crate::api::{Api, report, rules, settle};
use crate::arr::{Arr, has, mark_anime, retag, tag_id};
use serde_json::{Value, json};

const TAG: &str = "nyaa-only";
pub const PRIVATE: &str = "private";
const UPGRADE: &str = "upgrade";
const PUBLIC: &str = "Nyaa";
const PREFIX: &str = "Nyaa only: no ";

pub fn reserve(arr: &Arr, api: &impl Api, only: bool) -> Result<usize, String> {
    let (anime, mut changed) = mark_anime(arr, api)?;
    let tags = api.get("/tag")?;
    let (list, _, _) = arr.rename;
    let items = api.get(list)?.as_array().cloned().unwrap_or_default();
    let upgrade = tag_id(&tags, UPGRADE);
    let upgraded = |item: &Value| upgrade.as_ref().is_some_and(|tag| has(item, tag));
    let anime: Vec<Value> = items
        .iter()
        .filter(|item| only && has(item, &anime) && !upgraded(item))
        .map(|item| item["id"].clone())
        .collect();
    changed += open_private(arr, api, &tags, &items, &anime)?;
    let (tag, added) = own_tag(arr, api, &tags, TAG)?;
    changed += added + refuse(arr, api, &tag)?;
    changed += mark(arr, api, &items, TAG, &tag, &anime)?;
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

fn refuse(arr: &Arr, api: &impl Api, tag: &Value) -> Result<usize, String> {
    let indexers = api.get("/indexer")?;
    let mut wanted = vec![];
    for indexer in indexers.as_array().into_iter().flatten() {
        let Some(name) = indexer["name"].as_str().filter(|_| is_private(indexer)) else {
            continue;
        };
        wanted.push(rules(json!({
            "name": format!("{PREFIX}{name}"),
            "enabled": true,
            "required": [],
            "ignored": ["/./"],
            "indexerId": indexer["id"],
            "tags": [tag],
        })));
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
        assert_eq!(Ok(1), reserve(&sonarr(), &fake, true));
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
        assert_eq!(Ok(1), reserve(&sonarr(), &fake, true));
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
        assert_eq!(Ok(1), reserve(&sonarr(), &fake, true));
        assert_eq!(vec!["DELETE /releaseprofile/6"], fake.paths());
    }

    fn series(id: i64, kind: &str, tags: Value) -> Value {
        json!({"id": id, "title": "Blue Box", "seriesType": kind, "tags": tags})
    }

    #[test]
    fn every_anime_is_kept_to_nyaa_even_without_a_file() {
        let fake = Fake::new(pages(
            "/series",
            json!([
                series(1, "anime", json!([4, 8])),
                series(2, "anime", json!([4, 9])),
                series(3, "standard", json!([8])),
            ]),
        ));
        assert_eq!(Ok(2), reserve(&sonarr(), &fake, true));
        assert_eq!(
            vec!["PUT /series/editor", "PUT /series/editor"],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [8], "applyTags": "remove"}),
            fake.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [9], "applyTags": "add"}),
            fake.body(1)
        );
    }

    #[test]
    fn the_other_works_keep_the_private_trackers() {
        let mut pages = pages("/series", json!([series(3, "standard", json!([]))]));
        pages.insert(
            "/indexer".into(),
            json!([
                {"id": 1, "name": "Nyaa.si (Prowlarr)", "tags": []},
                {"id": 3, "name": "Alpha (Prowlarr)", "tags": []},
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(2), reserve(&sonarr(), &fake, true));
        assert_eq!(
            vec!["PUT /series/editor", "PUT /indexer/bulk"],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [3], "tags": [8], "applyTags": "add"}),
            fake.body(0)
        );
        assert_eq!(
            json!({"ids": [3], "tags": [8], "applyTags": "add"}),
            fake.body(1)
        );
    }

    #[test]
    fn the_former_profile_of_a_series_goes() {
        let mut pages = pages("/series", json!([series(2, "anime", json!([4, 9]))]));
        pages.insert(
            "/releaseprofile".into(),
            json!([
                profile(5, "Alpha (Prowlarr)", 3),
                profile(6, "Alpha (Prowlarr) for Blue Box (2)", 3),
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), reserve(&sonarr(), &fake, true));
        assert_eq!(vec!["DELETE /releaseprofile/6"], fake.paths());
    }

    #[test]
    fn every_anime_movie_is_kept_to_nyaa_even_without_a_file() {
        let mut pages = pages(
            "/movie",
            json!([
                {"id": 1, "qualityProfileId": 2, "tags": [4], "hasFile": false},
                {"id": 3, "qualityProfileId": 1, "tags": [8], "hasFile": true},
            ]),
        );
        pages.insert(
            "/qualityprofile".into(),
            json!([{"id": 1, "name": "MULTi 1080p"}, {"id": 2, "name": "Anime 1080p"}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), reserve(&radarr(), &fake, true));
        assert_eq!(
            json!({"movieIds": [1], "tags": [9], "applyTags": "add"}),
            fake.body(0)
        );
    }

    #[test]
    fn an_anime_tagged_upgrade_opens_to_the_private_trackers_until_the_tag_goes() {
        let page = |tags: Value| {
            let mut pages = pages(
                "/series",
                json!([series(1, "anime", tags), series(2, "anime", json!([4, 9]))]),
            );
            let labels = pages.get_mut("/tag").unwrap().as_array_mut().unwrap();
            labels.push(json!({"id": 10, "label": "upgrade"}));
            Fake::new(pages)
        };
        let tagged = page(json!([4, 9, 10]));
        assert_eq!(Ok(2), reserve(&sonarr(), &tagged, true));
        assert_eq!(
            json!({"seriesIds": [1], "tags": [8], "applyTags": "add"}),
            tagged.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [9], "applyTags": "remove"}),
            tagged.body(1)
        );
        let untagged = page(json!([4, 8]));
        assert_eq!(Ok(2), reserve(&sonarr(), &untagged, true));
        assert_eq!(
            json!({"seriesIds": [1], "tags": [8], "applyTags": "remove"}),
            untagged.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [1], "tags": [9], "applyTags": "add"}),
            untagged.body(1)
        );
    }

    #[test]
    fn a_lifted_rule_opens_the_private_trackers_to_the_anime() {
        let fake = Fake::new(pages(
            "/series",
            json!([
                series(2, "anime", json!([4, 9])),
                series(3, "standard", json!([8])),
            ]),
        ));
        assert_eq!(Ok(2), reserve(&sonarr(), &fake, false));
        assert_eq!(
            vec!["PUT /series/editor", "PUT /series/editor"],
            fake.paths()
        );
        assert_eq!(
            json!({"seriesIds": [2], "tags": [8], "applyTags": "add"}),
            fake.body(0)
        );
        assert_eq!(
            json!({"seriesIds": [2], "tags": [9], "applyTags": "remove"}),
            fake.body(1)
        );
    }
}
