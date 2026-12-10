use crate::api::{Api, rules, settle};
use serde_json::{Value, json};

const PREFIX: &str = "hidden-";
const KINDS: &str = "Movie,Series";
const ALL_FIELDS: &str = "AirTime,CanDelete,CanDownload,ChannelInfo,Chapters,Trickplay,ChildCount,CumulativeRunTimeTicks,CustomRating,DateCreated,DateLastMediaAdded,DisplayPreferencesId,Etag,ExternalUrls,Genres,ItemCounts,MediaSourceCount,MediaSources,OriginalTitle,Overview,ParentId,Path,People,PlayAccess,ProductionLocations,ProviderIds,PrimaryImageAspectRatio,RecursiveItemCount,Settings,SeriesStudio,SortName,SpecialEpisodeNumbers,Studios,Taglines,Tags,RemoteTrailers,MediaStreams,SeasonUserData,DateLastRefreshed,DateLastSaved,RefreshState,ChannelImage,EnableMediaSourceDisplay,Width,Height,ExtraIds,LocalTrailerCount,IsHD,SpecialFeatureCount";

fn tag(user: &str) -> String {
    format!("{PREFIX}{user}")
}

fn preferences(user: &str) -> String {
    format!("/DisplayPreferences/jellynas-hidden?userId={user}&client=jellynas")
}

fn tagged_items(user: &str) -> String {
    format!(
        "/Items?recursive=true&tags={}&includeItemTypes={KINDS}&fields=Tags",
        tag(user)
    )
}

fn items(ids: &[&str]) -> String {
    format!(
        "/Items?ids={}&recursive=true&includeItemTypes={KINDS}&fields=Tags",
        ids.join(",")
    )
}

pub fn whole_item(id: &str) -> String {
    format!("/Items?ids={id}&fields={ALL_FIELDS}")
}

fn item_id(key: &str) -> Option<&str> {
    key.strip_prefix(PREFIX).filter(|id| is_item_id(id))
}

pub fn is_item_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hidden(prefs: &Value) -> Vec<&str> {
    let mut ids: Vec<&str> = prefs["CustomPrefs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, name)| name.as_str().is_some_and(|name| !name.is_empty()))
        .filter_map(|(key, _)| item_id(key))
        .collect();
    ids.sort_unstable();
    ids
}

pub fn found(page: &Value) -> Vec<Value> {
    page["Items"].as_array().cloned().unwrap_or_default()
}

fn ids(items: &[Value]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| item["Id"].as_str())
        .collect()
}

pub fn retag(api: &(impl Api + ?Sized), id: &str, tag: &str, on: bool) -> Result<(), String> {
    let mut item = found(&api.get(&whole_item(id))?)
        .into_iter()
        .next()
        .ok_or(format!("Jellyfin has no item {id}"))?;
    let mut tags: Vec<Value> = item["Tags"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|kept| kept.as_str() != Some(tag))
        .collect();
    if on {
        tags.push(json!(tag));
    }
    item["Tags"] = json!(tags);
    api.send("POST", &format!("/Items/{id}"), &item)
}

fn block(api: &impl Api, user: &Value, id: &str, tag: &str) -> Result<usize, String> {
    let mut blocked: Vec<Value> = user["Policy"]["BlockedTags"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if blocked.iter().any(|kept| kept.as_str() == Some(tag)) {
        return Ok(0);
    }
    blocked.push(json!(tag));
    settle(
        api,
        "POST",
        &format!("/Users/{id}/Policy"),
        &user["Policy"],
        &rules(json!({"BlockedTags": blocked})),
    )?;
    Ok(1)
}

fn account(api: &impl Api, user: &Value, errors: &mut Vec<String>) -> Result<usize, String> {
    let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
    let tag = tag(id);
    let mut changed = block(api, user, id, &tag)?;
    let prefs = api.get(&preferences(id))?;
    let wanted = hidden(&prefs);
    let tagged = found(&api.get(&tagged_items(id))?);
    let tagged = ids(&tagged);
    let mut apply = |item: &str, on: bool| match retag(api, item, &tag, on) {
        Ok(()) => changed += 1,
        Err(error) => errors.push(error),
    };
    for item in tagged.iter().filter(|item| !wanted.contains(item)) {
        apply(item, false);
    }
    let missing: Vec<&str> = wanted
        .iter()
        .copied()
        .filter(|want| !tagged.contains(want))
        .collect();
    if !missing.is_empty() {
        let kept = found(&api.get(&items(&missing))?);
        for item in ids(&kept) {
            apply(item, true);
        }
    }
    Ok(changed)
}

pub fn sync(api: &impl Api) -> Result<usize, String> {
    let users = api.get("/Users")?;
    let mut changed = 0;
    let mut errors = vec![];
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        match account(api, user, &mut errors) {
            Ok(count) => changed += count,
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(changed)
    } else {
        Err(errors.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    const SHOW: &str = "0123456789abcdef0123456789abcdef";
    const MOVIE: &str = "fedcba9876543210fedcba9876543210";

    fn user(id: &str, blocked: Value) -> Value {
        json!({"Id": id, "Name": id, "Policy": {"BlockedTags": blocked, "MaxActiveSessions": 3}})
    }

    fn prefs(hidden: &[(&str, &str)]) -> Value {
        let mut custom = json!({"chromecastVersion": "stable"});
        for (id, name) in hidden {
            custom[format!("hidden-{id}")] = json!(name);
        }
        json!({"Id": "x", "CustomPrefs": custom})
    }

    fn item(id: &str, tags: Value) -> Value {
        json!({"Id": id, "Name": id, "Overview": "kept", "DisplayOrder": "absolute", "Tags": tags})
    }

    fn server(users: Value, user_prefs: &[(&str, Value)], tagged: &[(&str, &[&str])]) -> Fake {
        let mut pages = BTreeMap::new();
        pages.insert("/Users".to_string(), users);
        for (id, found) in user_prefs {
            pages.insert(preferences(id), found.clone());
        }
        for (id, found) in tagged {
            let listed: Vec<Value> = found.iter().map(|item| json!({"Id": item})).collect();
            pages.insert(tagged_items(id), json!({"Items": listed}));
        }
        Fake::new(pages)
    }

    fn with(fake: Fake, path: String, page: Value) -> Fake {
        let mut pages = fake.pages;
        pages.insert(path, page);
        Fake::new(pages)
    }

    fn stored(fake: Fake, id: &str, tags: Value) -> Fake {
        with(fake, whole_item(id), json!({"Items": [item(id, tags)]}))
    }

    fn listed(fake: Fake, ids: &[&str], kept: &[&str]) -> Fake {
        let kept: Vec<Value> = kept.iter().map(|id| json!({"Id": id})).collect();
        with(fake, items(ids), json!({"Items": kept}))
    }

    #[test]
    fn every_account_blocks_its_own_tag() {
        let fake = server(
            json!([user("aa", json!([]))]),
            &[("aa", prefs(&[]))],
            &[("aa", &[])],
        );
        assert_eq!(Ok(1), sync(&fake));
        assert_eq!(vec!["POST /Users/aa/Policy"], fake.paths());
        assert_eq!(json!(["hidden-aa"]), fake.body(0)["BlockedTags"]);
        assert_eq!(json!(3), fake.body(0)["MaxActiveSessions"]);
    }

    #[test]
    fn a_tag_blocked_by_the_admin_stays_blocked() {
        let fake = server(
            json!([user("aa", json!(["adult"]))]),
            &[("aa", prefs(&[]))],
            &[("aa", &[])],
        );
        assert_eq!(Ok(1), sync(&fake));
        assert_eq!(json!(["adult", "hidden-aa"]), fake.body(0)["BlockedTags"]);
    }

    #[test]
    fn an_account_in_line_needs_nothing() {
        let fake = server(
            json!([user("aa", json!(["adult", "hidden-aa"]))]),
            &[("aa", prefs(&[(SHOW, "Show")]))],
            &[("aa", &[SHOW])],
        );
        assert_eq!(Ok(0), sync(&fake));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_hidden_show_gets_the_tag_of_its_account() {
        let fake = server(
            json!([user("aa", json!(["hidden-aa"]))]),
            &[("aa", prefs(&[(SHOW, "Show")]))],
            &[("aa", &[])],
        );
        let fake = listed(fake, &[SHOW], &[SHOW]);
        let fake = stored(fake, SHOW, json!(["anime"]));
        assert_eq!(Ok(1), sync(&fake));
        assert_eq!(vec![format!("POST /Items/{SHOW}")], fake.paths());
        assert_eq!(json!(["anime", "hidden-aa"]), fake.body(0)["Tags"]);
        assert_eq!(json!("kept"), fake.body(0)["Overview"]);
        assert_eq!(json!("absolute"), fake.body(0)["DisplayOrder"]);
    }

    #[test]
    fn a_show_hidden_again_loses_the_tag() {
        let fake = server(
            json!([user("aa", json!(["hidden-aa"]))]),
            &[("aa", prefs(&[]))],
            &[("aa", &[MOVIE])],
        );
        let fake = stored(fake, MOVIE, json!(["hidden-bb", "hidden-aa"]));
        assert_eq!(Ok(1), sync(&fake));
        assert_eq!(vec![format!("POST /Items/{MOVIE}")], fake.paths());
        assert_eq!(json!(["hidden-bb"]), fake.body(0)["Tags"]);
    }

    #[test]
    fn a_season_or_an_episode_cannot_be_hidden() {
        let fake = server(
            json!([user("aa", json!(["hidden-aa"]))]),
            &[("aa", prefs(&[(SHOW, "Season 1")]))],
            &[("aa", &[])],
        );
        let fake = listed(fake, &[SHOW], &[]);
        assert_eq!(Ok(0), sync(&fake));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_key_that_is_no_item_id_is_ignored() {
        let fake = server(
            json!([user("aa", json!(["hidden-aa"]))]),
            &[("aa", prefs(&[("../Users", "x"), ("ABC", "y")]))],
            &[("aa", &[])],
        );
        assert_eq!(Ok(0), sync(&fake));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn each_account_hides_only_for_itself() {
        let fake = server(
            json!([
                user("aa", json!(["hidden-aa"])),
                user("bb", json!(["hidden-bb"]))
            ]),
            &[("aa", prefs(&[(MOVIE, "Movie")])), ("bb", prefs(&[]))],
            &[("aa", &[]), ("bb", &[])],
        );
        let fake = listed(fake, &[MOVIE], &[MOVIE]);
        let fake = stored(fake, MOVIE, json!([]));
        assert_eq!(Ok(1), sync(&fake));
        assert_eq!(json!(["hidden-aa"]), fake.body(0)["Tags"]);
    }

    #[test]
    fn a_failing_account_does_not_stop_the_next_ones() {
        let fake = server(
            json!([
                user("aa", json!(["hidden-aa"])),
                user("bb", json!(["hidden-bb"]))
            ]),
            &[
                ("aa", prefs(&[(SHOW, "Show")])),
                ("bb", prefs(&[(MOVIE, "Movie")])),
            ],
            &[("aa", &[]), ("bb", &[])],
        );
        let fake = listed(fake, &[SHOW], &[SHOW]);
        let fake = listed(fake, &[MOVIE], &[MOVIE]);
        let fake = stored(fake, MOVIE, json!([]));
        let result = sync(&fake);
        assert!(result.is_err());
        assert_eq!(vec![format!("POST /Items/{MOVIE}")], fake.paths());
        assert_eq!(json!(["hidden-bb"]), fake.body(0)["Tags"]);
    }
}
