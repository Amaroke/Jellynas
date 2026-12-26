use crate::accounts::Account;
use crate::alerts::webhook;
use crate::api::{Api, merged, report, rules, settle};
use crate::jellyfin::TEST_ACCOUNT;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Map, Value, json};

const PLUGIN_ID: &str = "71552a5a5c5c4350a2aeebe451a30173";
const PLUGIN: &str = "/Plugins/71552a5a5c5c4350a2aeebe451a30173/Configuration";
const TEMPLATE: &str = r#"{
  "allowed_mentions": {"parse": []},
  "embeds": [
    {
      {{#if_equals ItemType 'Episode'}}
      "title": "{{{SeriesName}}} · S{{SeasonNumber00}}E{{EpisodeNumber00}} · {{{Name}}}",
      "thumbnail": {"url": "{{ServerUrl}}/Items/{{SeriesId}}/Images/Primary"},
      {{else}}
      "title": "{{{Name}}}{{#if_exist Year}} ({{Year}}){{/if_exist}}",
      "thumbnail": {"url": "{{ServerUrl}}/Items/{{ItemId}}/Images/Primary"},
      {{/if_equals}}
      "fields": [
        {"name": "Compte", "value": "{{{NotificationUsername}}}", "inline": true},
        {"name": "Appareil", "value": "{{{Client}}} · {{{DeviceName}}}", "inline": true}{{#if_exist PlayMethod}},
        {"name": "Lecture", "value": "{{#if_equals PlayMethod 'Transcode'}}Transcodage{{else}}{{#if_equals PlayMethod 'DirectStream'}}Direct Stream{{else}}Direct Play{{/if_equals}}{{/if_equals}}", "inline": true}{{/if_exist}}
      ]
    }
  ]
}
"#;

pub struct Watching {
    pub webhook: String,
    pub server: String,
}

impl Watching {
    pub fn new(id: &str, token: &str, server: &str) -> Self {
        Watching {
            webhook: webhook(id, token),
            server: server.into(),
        }
    }
}

fn guid(text: &str) -> String {
    text.replace('-', "").to_lowercase()
}

fn friends(users: &Value, accounts: &[Account]) -> Vec<String> {
    let mut ids: Vec<String> = users
        .as_array()
        .into_iter()
        .flatten()
        .filter(|user| user["Policy"]["IsAdministrator"] != json!(true))
        .filter(|user| {
            let name = user["Name"].as_str().unwrap_or_default();
            !name.eq_ignore_ascii_case(TEST_ACCOUNT)
                && !accounts
                    .iter()
                    .any(|account| account.admin && account.id.eq_ignore_ascii_case(name))
        })
        .filter_map(|user| user["Id"].as_str())
        .map(guid)
        .collect();
    ids.sort_unstable();
    ids
}

fn kept_order(current: &Value, wanted: Vec<String>) -> Value {
    let mut have: Vec<String> = current
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(guid)
        .collect();
    have.sort_unstable();
    if have == wanted {
        current.clone()
    } else {
        json!(wanted)
    }
}

pub fn destination(current: &Value, friends: Vec<String>, watching: &Watching) -> Value {
    let enabled = !friends.is_empty();
    merged(
        current,
        &rules(json!({
            "NotificationTypes": ["PlaybackStart"],
            "WebhookName": "Watching",
            "WebhookUri": watching.webhook,
            "EnableMovies": true,
            "EnableEpisodes": true,
            "EnableSeries": false,
            "EnableSeasons": false,
            "EnableAlbums": false,
            "EnableSongs": false,
            "EnableVideos": false,
            "SendAllProperties": false,
            "TrimWhitespace": false,
            "SkipEmptyMessageBody": false,
            "EnableWebhook": enabled,
            "Template": BASE64_STANDARD.encode(TEMPLATE),
            "UserFilter": kept_order(&current["UserFilter"], friends),
            "AvatarUrl": "",
            "Username": "",
            "MentionType": "None",
        })),
    )
}

pub fn wanted(current: &Value, friends: Vec<String>, watching: &Watching) -> Map<String, Value> {
    let first = current["DiscordOptions"]
        .as_array()
        .and_then(|options| options.first())
        .cloned()
        .unwrap_or(json!({}));
    rules(json!({
        "ServerUrl": watching.server,
        "DiscordOptions": [destination(&first, friends, watching)],
    }))
}

fn active(plugins: &Value) -> bool {
    plugins.as_array().into_iter().flatten().any(|plugin| {
        plugin["Id"].as_str().map(guid) == Some(PLUGIN_ID.into())
            && plugin["Status"] == json!("Active")
    })
}

pub fn enforce(api: &impl Api, accounts: &[Account], watching: &Watching) -> Result<usize, String> {
    if !active(&api.get("/Plugins")?) {
        println!("Jellyfin watching: the Webhook plugin is not active, skipped");
        return Ok(0);
    }
    let users = api.get("/Users")?;
    let current = api.get(PLUGIN)?;
    let wanted = wanted(&current, friends(&users, accounts), watching);
    let changes = settle(api, "POST", PLUGIN, &current, &wanted)?;
    Ok(report("Jellyfin", "watching", &[&changes]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    const RENEE: &str = "1d1c0e1a2b3c4d5e6f708192a3b4c5d6";
    const NORA: &str = "0a1b2c3d4e5f60718293a4b5c6d7e8f9";

    fn watching() -> Watching {
        Watching::new("123", "secret", "https://jellyfin.example.org:443")
    }

    fn users() -> Value {
        json!([
            {"Id": RENEE, "Name": "renee", "Policy": {"IsAdministrator": false}},
            {"Id": "ffffffffffffffffffffffffffffffff", "Name": "amaroke", "Policy": {"IsAdministrator": true}},
            {"Id": "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee", "Name": "Lena_t", "Policy": {"IsAdministrator": false}},
            {"Id": NORA, "Name": "nora", "Policy": {"IsAdministrator": false}},
            {"Id": "dddddddddddddddddddddddddddddddd", "Name": "Test", "Policy": {"IsAdministrator": false}},
        ])
    }

    fn admins() -> Vec<Account> {
        vec![Account {
            id: "lena_t".into(),
            name: "Léna".into(),
            admin: true,
            ..Default::default()
        }]
    }

    fn plugins() -> Value {
        json!([
            {"Id": "c83d86bba1e04c35a113e2101cf4ee6b", "Status": "Active"},
            {"Id": PLUGIN_ID, "Status": "Active"},
        ])
    }

    fn in_line() -> BTreeMap<String, Value> {
        let mut configuration = wanted(&json!({}), friends(&users(), &admins()), &watching());
        configuration.insert("GenericOptions".into(), json!([{"WebhookName": "kept"}]));
        configuration["DiscordOptions"][0]["EmbedColor"] = json!("#00a4dc");
        BTreeMap::from([
            ("/Plugins".into(), plugins()),
            ("/Users".into(), users()),
            (PLUGIN.into(), Value::Object(configuration)),
        ])
    }

    #[test]
    fn only_the_friends_are_followed() {
        assert_eq!(vec![NORA, RENEE], friends(&users(), &admins()));
    }

    #[test]
    fn a_missing_plugin_is_skipped() {
        let mut pages = in_line();
        pages.insert(
            "/Plugins".into(),
            json!([{"Id": "other", "Status": "Active"}]),
        );
        pages.remove(PLUGIN);
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), enforce(&fake, &admins(), &watching()));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_plugin_waiting_for_a_restart_is_skipped() {
        let mut pages = in_line();
        pages.insert(
            "/Plugins".into(),
            json!([{"Id": PLUGIN_ID, "Status": "Restart"}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), enforce(&fake, &admins(), &watching()));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_plugin_in_line_needs_nothing() {
        let fake = Fake::new(in_line());
        assert_eq!(Ok(0), enforce(&fake, &admins(), &watching()));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_fresh_plugin_posts_the_playbacks_of_the_friends() {
        let mut pages = in_line();
        pages.insert(
            PLUGIN.into(),
            json!({"ServerUrl": "", "DiscordOptions": [], "GenericOptions": []}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&fake, &admins(), &watching()));
        assert_eq!(vec![format!("POST {PLUGIN}")], fake.paths());
        let saved = fake.body(0);
        assert_eq!(
            json!("https://jellyfin.example.org:443"),
            saved["ServerUrl"]
        );
        let options = saved["DiscordOptions"].as_array().unwrap();
        assert_eq!(1, options.len());
        let discord = &options[0];
        assert_eq!(json!(["PlaybackStart"]), discord["NotificationTypes"]);
        assert_eq!(
            json!("https://discord.com/api/webhooks/123/secret"),
            discord["WebhookUri"]
        );
        assert_eq!(json!([NORA, RENEE]), discord["UserFilter"]);
        assert_eq!(json!(true), discord["EnableWebhook"]);
        assert_eq!(json!(true), discord["EnableMovies"]);
        assert_eq!(json!(true), discord["EnableEpisodes"]);
        for kind in ["Series", "Seasons", "Albums", "Songs", "Videos"] {
            assert_eq!(json!(false), discord[format!("Enable{kind}")]);
        }
        assert_eq!(json!(""), discord["Username"]);
        assert_eq!(json!(""), discord["AvatarUrl"]);
        let template = BASE64_STANDARD
            .decode(discord["Template"].as_str().unwrap())
            .unwrap();
        assert_eq!(TEMPLATE.as_bytes(), template);
        assert!(!TEMPLATE.contains("flags"));
    }

    #[test]
    fn a_destination_changed_by_hand_comes_back() {
        let mut pages = in_line();
        let configuration = pages.get_mut(PLUGIN).unwrap();
        configuration["DiscordOptions"][0]["NotificationTypes"] =
            json!(["PlaybackStart", "PlaybackStop"]);
        configuration["DiscordOptions"][0]["Username"] = json!("Jellyfin");
        configuration["DiscordOptions"][0]["UserFilter"] = json!([]);
        let second = configuration["DiscordOptions"][0].clone();
        configuration["DiscordOptions"]
            .as_array_mut()
            .unwrap()
            .push(second);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&fake, &admins(), &watching()));
        let saved = fake.body(0);
        let options = saved["DiscordOptions"].as_array().unwrap();
        assert_eq!(1, options.len());
        assert_eq!(json!(["PlaybackStart"]), options[0]["NotificationTypes"]);
        assert_eq!(json!(""), options[0]["Username"]);
        assert_eq!(json!([NORA, RENEE]), options[0]["UserFilter"]);
        assert_eq!(json!("#00a4dc"), options[0]["EmbedColor"]);
        assert_eq!(json!([{"WebhookName": "kept"}]), saved["GenericOptions"]);
    }

    #[test]
    fn the_order_of_the_friends_is_kept() {
        let mut pages = in_line();
        pages.get_mut(PLUGIN).unwrap()["DiscordOptions"][0]["UserFilter"] =
            json!([RENEE.to_uppercase(), "0a1b2c3d-4e5f-6071-8293-a4b5c6d7e8f9"]);
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), enforce(&fake, &admins(), &watching()));
    }

    #[test]
    fn without_a_friend_nothing_is_posted() {
        let mut pages = in_line();
        pages.insert("/Users".into(), json!([users()[1]]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&fake, &admins(), &watching()));
        let discord = &fake.body(0)["DiscordOptions"][0];
        assert_eq!(json!(false), discord["EnableWebhook"]);
        assert_eq!(json!([]), discord["UserFilter"]);
    }
}
