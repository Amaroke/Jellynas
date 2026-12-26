use crate::api::{Api, report};
use common::discord::WEBHOOKS;
use serde_json::{Map, Value, json};

pub const NAME: &str = "Discord alerts";
const EVENTS: [&str; 1] = ["onManualInteractionRequired"];
const OPTIONS: [&str; 2] = ["includeHealthWarnings", "includeManualGrabs"];
const MASK: &str = "********";

pub fn webhook(id: &str, token: &str) -> String {
    format!("{WEBHOOKS}/{id}/{token}")
}

fn discord(connection: &&Value) -> bool {
    connection["implementation"] == json!("Discord")
}

fn event(connection: &Value, key: &str) -> bool {
    OPTIONS.contains(&key)
        || key
            .strip_prefix("on")
            .is_some_and(|rest| connection.get(format!("supportsOn{rest}")).is_some())
}

fn wanted(connection: &Value, webhook: &str) -> (Value, Map<String, Value>) {
    let mut whole = connection.clone();
    let mut changes = Map::new();
    let mut settings = vec![("name", json!(NAME)), ("tags", json!([]))];
    if let Some(map) = connection.as_object() {
        for (key, value) in map {
            if value.is_boolean() && event(connection, key) {
                settings.push((key.as_str(), json!(EVENTS.contains(&key.as_str()))));
            }
        }
    }
    for (key, value) in settings {
        if whole[key] != value {
            whole[key] = value.clone();
            changes.insert(key.into(), value);
        }
    }
    for field in whole["fields"].as_array_mut().into_iter().flatten() {
        let value = &field["value"];
        if field["name"] == json!("webHookUrl") && *value != json!(webhook) && *value != json!(MASK)
        {
            field["value"] = json!(webhook);
            changes.insert("webHookUrl".into(), json!(webhook));
        }
    }
    (whole, changes)
}

pub fn enforce(app: &str, api: &impl Api, webhook: &str) -> Result<usize, String> {
    let list = api.get("/notification")?;
    let mut found: Vec<&Value> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(discord)
        .collect();
    found.sort_by_key(|connection| connection["name"] != json!(NAME));
    let Some((kept, extra)) = found.split_first() else {
        let schema = api.get("/notification/schema")?;
        let template = schema
            .as_array()
            .into_iter()
            .flatten()
            .find(discord)
            .ok_or(format!("{app} offers no Discord connection"))?;
        let (whole, _) = wanted(template, webhook);
        api.send("POST", "/notification?forceSave=true", &whole)?;
        println!("{app} connections: added {NAME}");
        return Ok(1);
    };
    let mut changed = 0;
    for connection in extra {
        let id = &connection["id"];
        api.send("DELETE", &format!("/notification/{id}"), &Value::Null)?;
        let name = connection["name"].as_str().unwrap_or_default();
        println!("{app} connections: removed {name}");
        changed += 1;
    }
    let (whole, changes) = wanted(kept, webhook);
    if !changes.is_empty() {
        let id = &kept["id"];
        api.send("PUT", &format!("/notification/{id}?forceSave=true"), &whole)?;
    }
    Ok(changed + report(app, "Discord connection", &[&changes]))
}

pub fn retire(app: &str, api: &impl Api) -> Result<usize, String> {
    let list = api.get("/notification")?;
    let mut removed = 0;
    for connection in list
        .as_array()
        .into_iter()
        .flatten()
        .filter(discord)
        .filter(|connection| connection["name"] == json!(NAME))
    {
        let id = &connection["id"];
        api.send("DELETE", &format!("/notification/{id}"), &Value::Null)?;
        println!("{app} connections: removed {NAME}");
        removed += 1;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    const HOOK: &str = "https://discord.com/api/webhooks/1/secret";

    fn connection(id: u64, name: &str, url: &str) -> Value {
        json!({
            "id": id,
            "name": name,
            "implementation": "Discord",
            "configContract": "DiscordSettings",
            "onGrab": false,
            "onDownload": false,
            "onHealthIssue": false,
            "includeHealthWarnings": false,
            "onHealthRestored": false,
            "onManualInteractionRequired": true,
            "supportsOnGrab": true,
            "supportsOnDownload": true,
            "supportsOnHealthIssue": true,
            "supportsOnHealthRestored": true,
            "supportsOnManualInteractionRequired": true,
            "tags": [],
            "fields": [
                {"name": "webHookUrl", "value": url},
                {"name": "username", "value": ""},
            ],
        })
    }

    fn pages(list: Value) -> BTreeMap<String, Value> {
        let mut template = connection(0, "", "");
        template.as_object_mut().unwrap().remove("id");
        template["onGrab"] = json!(true);
        template["fields"][0]["value"] = Value::Null;
        BTreeMap::from([
            ("/notification".into(), list),
            (
                "/notification/schema".into(),
                json!([{"implementation": "Slack", "fields": []}, template]),
            ),
        ])
    }

    #[test]
    fn a_connection_in_line_needs_nothing() {
        let fake = Fake::new(pages(json!([connection(3, NAME, HOOK)])));
        assert_eq!(Ok(0), enforce("Radarr", &fake, HOOK));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_missing_connection_is_added_from_the_schema_without_a_test() {
        let fake = Fake::new(pages(json!([{"id": 1, "implementation": "Slack"}])));
        assert_eq!(Ok(1), enforce("Radarr", &fake, HOOK));
        assert_eq!(vec!["POST /notification?forceSave=true"], fake.paths());
        let added = fake.body(0);
        assert_eq!(json!(NAME), added["name"]);
        assert_eq!(json!(HOOK), added["fields"][0]["value"]);
        assert_eq!(json!(false), added["onGrab"]);
        assert_eq!(json!(false), added["onHealthIssue"]);
        assert_eq!(json!(true), added["onManualInteractionRequired"]);
        assert_eq!(json!(true), added["supportsOnGrab"]);
    }

    #[test]
    fn only_manual_interaction_stays_on() {
        let mut noisy = connection(3, NAME, "https://discord.com/api/webhooks/9/old");
        noisy["onGrab"] = json!(true);
        noisy["onDownload"] = json!(true);
        noisy["onManualInteractionRequired"] = json!(false);
        noisy["includeManualGrabs"] = json!(true);
        noisy["onHealthIssue"] = json!(true);
        noisy["includeHealthWarnings"] = json!(true);
        let fake = Fake::new(pages(json!([noisy])));
        assert_eq!(Ok(1), enforce("Sonarr", &fake, HOOK));
        assert_eq!(vec!["PUT /notification/3?forceSave=true"], fake.paths());
        let saved = fake.body(0);
        for key in [
            "onGrab",
            "onDownload",
            "includeManualGrabs",
            "onHealthRestored",
            "onHealthIssue",
            "includeHealthWarnings",
        ] {
            assert_eq!(json!(false), saved[key], "{key}");
        }
        for key in EVENTS {
            assert_eq!(json!(true), saved[key], "{key}");
        }
        assert_eq!(json!(HOOK), saved["fields"][0]["value"]);
        assert_eq!(json!(""), saved["fields"][1]["value"]);
    }

    #[test]
    fn an_event_the_app_lacks_is_not_added() {
        let mut prowlarr = connection(3, NAME, HOOK);
        prowlarr
            .as_object_mut()
            .unwrap()
            .remove("onManualInteractionRequired");
        let fake = Fake::new(pages(json!([prowlarr])));
        assert_eq!(Ok(0), enforce("Prowlarr", &fake, HOOK));
    }

    #[test]
    fn a_second_discord_connection_is_removed_and_the_named_one_kept() {
        let other = connection(2, "Mine", HOOK);
        let kept = connection(5, NAME, HOOK);
        let slack = json!({"id": 4, "name": "Slack", "implementation": "Slack"});
        let fake = Fake::new(pages(json!([other, slack, kept])));
        assert_eq!(Ok(1), enforce("Radarr", &fake, HOOK));
        assert_eq!(vec!["DELETE /notification/2"], fake.paths());
    }

    #[test]
    fn a_discord_connection_of_another_name_is_taken_over_without_its_tags() {
        let mut mine = connection(2, "Mine", HOOK);
        mine["tags"] = json!([4]);
        let fake = Fake::new(pages(json!([mine])));
        assert_eq!(Ok(1), enforce("Radarr", &fake, HOOK));
        assert_eq!(vec!["PUT /notification/2?forceSave=true"], fake.paths());
        assert_eq!(json!(NAME), fake.body(0)["name"]);
        assert_eq!(json!([]), fake.body(0)["tags"]);
    }

    #[test]
    fn a_masked_webhook_is_left_alone() {
        let fake = Fake::new(pages(json!([connection(3, NAME, MASK)])));
        assert_eq!(Ok(0), enforce("Radarr", &fake, HOOK));
    }

    #[test]
    fn a_setting_that_is_no_event_is_left_alone() {
        let mut poster = connection(3, NAME, HOOK);
        poster["includePoster"] = json!(true);
        poster["onlyOnce"] = json!(true);
        let fake = Fake::new(pages(json!([poster])));
        assert_eq!(Ok(0), enforce("Radarr", &fake, HOOK));
    }

    #[test]
    fn retiring_removes_only_the_connection_of_policy() {
        let mine = connection(2, "Mine", HOOK);
        let kept = connection(5, NAME, HOOK);
        let fake = Fake::new(pages(json!([mine, kept])));
        assert_eq!(Ok(1), retire("Prowlarr", &fake));
        assert_eq!(vec!["DELETE /notification/5"], fake.paths());
    }

    #[test]
    fn the_webhook_joins_its_id_and_token() {
        assert_eq!(HOOK, webhook("1", "secret"));
    }
}
