use crate::api::{Api, Http, encode};
use serde_json::{Value, json};

const HELD_MINUTES: i64 = 10;
const REPLACED: &str = "discord://";

pub struct Beszel {
    pub base: String,
    pub email: String,
    pub password: String,
    pub webhook: String,
    pub disk: Option<String>,
    pub temperature: Option<String>,
    pub memory: Option<String>,
}

pub fn webhook(id: &str, token: &str) -> String {
    format!("{REPLACED}{token}@{id}")
}

fn threshold(name: &str, value: Option<&str>, default: i64) -> Result<i64, String> {
    value.map_or(Ok(default), |value| {
        value
            .parse()
            .map_err(|_| format!("{name} must be a whole number, got {value:?}"))
    })
}

fn items(page: &Value) -> impl Iterator<Item = &Value> {
    page["items"].as_array().into_iter().flatten()
}

impl Beszel {
    pub fn enforce(&self) -> Result<usize, String> {
        let anonymous = Http {
            base: self.base.clone(),
            header: None,
        };
        let (token, user) = self.sign_in(&anonymous)?;
        let api = Http {
            base: self.base.clone(),
            header: Some(("Authorization", token)),
        };
        self.keep(&api, &user)
    }

    fn sign_in(&self, api: &impl Api) -> Result<(String, String), String> {
        let login = api
            .post(
                "/collections/users/auth-with-password",
                &json!({"identity": self.email, "password": self.password}),
            )
            .map_err(|error| {
                format!("cannot sign in with BESZEL_EMAIL and BESZEL_PASSWORD: {error}")
            })?;
        match (login["token"].as_str(), login["record"]["id"].as_str()) {
            (Some(token), Some(user)) => Ok((token.into(), user.into())),
            _ => Err("Beszel gave no token".into()),
        }
    }

    fn limits(&self) -> Result<[(&'static str, i64); 4], String> {
        Ok([
            (
                "Disk",
                threshold("BESZEL_DISK_ALERT_PERCENT", self.disk.as_deref(), 85)?,
            ),
            (
                "Temperature",
                threshold(
                    "BESZEL_TEMPERATURE_ALERT_CELSIUS",
                    self.temperature.as_deref(),
                    80,
                )?,
            ),
            (
                "Memory",
                threshold("BESZEL_MEMORY_ALERT_PERCENT", self.memory.as_deref(), 90)?,
            ),
            ("Status", 0),
        ])
    }

    fn keep(&self, api: &impl Api, user: &str) -> Result<usize, String> {
        let limits = self.limits()?;
        Ok(self.notify(api, user)? + alert(api, user, &limits)?)
    }

    fn notify(&self, api: &impl Api, user: &str) -> Result<usize, String> {
        let path = "/collections/user_settings/records";
        let page = api.get(&format!("{path}?filter={}", owned(user)))?;
        let record = match items(&page).next() {
            Some(record) => record.clone(),
            None => api.post(path, &json!({"user": user}))?,
        };
        let id = record["id"].as_str().ok_or("Beszel gave no settings")?;
        let settings = &record["settings"];
        let mut webhooks: Vec<Value> = settings["webhooks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|hook| !hook.as_str().is_some_and(|url| url.starts_with(REPLACED)))
            .cloned()
            .collect();
        webhooks.push(json!(self.webhook));
        let mut whole = settings.as_object().cloned().unwrap_or_default();
        whole.insert("webhooks".into(), json!(webhooks));
        let wanted = Value::Object(whole);
        if *settings == wanted {
            return Ok(0);
        }
        api.send(
            "PATCH",
            &format!("{path}/{id}"),
            &json!({"settings": wanted}),
        )?;
        println!("Beszel notifications: set the Discord webhook");
        Ok(1)
    }
}

fn owned(user: &str) -> String {
    encode(&format!("user='{user}'"))
}

fn alert(api: &impl Api, user: &str, limits: &[(&str, i64)]) -> Result<usize, String> {
    let page = api.get("/collections/systems/records?perPage=500")?;
    let systems: Vec<&str> = items(&page)
        .filter_map(|system| system["id"].as_str())
        .collect();
    if systems.is_empty() {
        return Err("Beszel has no system yet, check that beszel-agent runs".into());
    }
    let alerts = api.get(&format!(
        "/collections/alerts/records?perPage=500&filter={}",
        owned(user)
    ))?;
    let mut changed = 0;
    for &(name, value) in limits {
        let held = |system: &str| {
            items(&alerts).any(|alert| {
                alert["system"] == json!(system)
                    && alert["name"] == json!(name)
                    && alert["value"].as_f64() == Some(value as f64)
                    && alert["min"].as_f64() == Some(HELD_MINUTES as f64)
            })
        };
        let missing: Vec<&str> = systems.iter().copied().filter(|id| !held(id)).collect();
        if missing.is_empty() {
            continue;
        }
        api.send(
            "POST",
            "/beszel/user-alerts",
            &json!({
                "name": name,
                "value": value,
                "min": HELD_MINUTES,
                "systems": missing,
                "overwrite": true,
            }),
        )?;
        println!("Beszel alerts: set {name} on {} system(s)", missing.len());
        changed += 1;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    const HOOK: &str = "discord://abcd@1234";
    const SETTINGS: &str = "/collections/user_settings/records";
    const LOGIN: &str = "/collections/users/auth-with-password";

    fn beszel() -> Beszel {
        Beszel {
            base: "http://beszel:8090/api".into(),
            email: "admin@example.com".into(),
            password: "secret".into(),
            webhook: webhook("1234", "abcd"),
            disk: None,
            temperature: None,
            memory: None,
        }
    }

    fn alerts(limits: &[(&str, i64)]) -> Value {
        let items: Vec<Value> = ["sys-1", "sys-2"]
            .iter()
            .flat_map(|system| {
                limits.iter().map(move |(name, value)| {
                    json!({"system": system, "name": name, "value": value, "min": 10})
                })
            })
            .collect();
        json!({"items": items})
    }

    fn pages(webhooks: Value, alerts: Value) -> BTreeMap<String, Value> {
        BTreeMap::from([
            (
                format!("{SETTINGS}?filter=user%3D%27user-1%27"),
                json!({"items": [{
                    "id": "settings-1",
                    "user": "user-1",
                    "settings": {"chartTime": "1h", "webhooks": webhooks},
                }]}),
            ),
            (
                "/collections/systems/records?perPage=500".into(),
                json!({"items": [{"id": "sys-1"}, {"id": "sys-2"}]}),
            ),
            (
                "/collections/alerts/records?perPage=500&filter=user%3D%27user-1%27".into(),
                alerts,
            ),
        ])
    }

    fn defaults() -> Value {
        alerts(&beszel().limits().unwrap())
    }

    #[test]
    fn a_beszel_in_line_needs_nothing() {
        let fake = Fake::new(pages(json!([HOOK]), defaults()));
        assert_eq!(Ok(0), beszel().keep(&fake, "user-1"));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn the_four_alerts_are_set_on_every_system_with_defaults() {
        let fake = Fake::new(pages(json!([HOOK]), json!({"items": []})));
        assert_eq!(Ok(4), beszel().keep(&fake, "user-1"));
        assert_eq!(vec!["POST /beszel/user-alerts"; 4], fake.paths());
        for (index, (name, value)) in [
            ("Disk", 85),
            ("Temperature", 80),
            ("Memory", 90),
            ("Status", 0),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                json!({
                    "name": name,
                    "value": value,
                    "min": 10,
                    "systems": ["sys-1", "sys-2"],
                    "overwrite": true,
                }),
                fake.body(index)
            );
        }
    }

    #[test]
    fn only_the_system_that_lost_an_alert_gets_it_back() {
        let mut kept = defaults();
        kept["items"].as_array_mut().unwrap().remove(0);
        let fake = Fake::new(pages(json!([HOOK]), kept));
        assert_eq!(Ok(1), beszel().keep(&fake, "user-1"));
        assert_eq!(json!("Disk"), fake.body(0)["name"]);
        assert_eq!(json!(["sys-1"]), fake.body(0)["systems"]);
    }

    #[test]
    fn the_thresholds_come_from_the_environment() {
        let beszel = Beszel {
            disk: Some("90".into()),
            temperature: Some("65".into()),
            memory: Some("95".into()),
            ..beszel()
        };
        assert_eq!(
            Ok([
                ("Disk", 90),
                ("Temperature", 65),
                ("Memory", 95),
                ("Status", 0)
            ]),
            beszel.limits()
        );
    }

    #[test]
    fn a_threshold_that_is_no_whole_number_changes_nothing() {
        let beszel = Beszel {
            disk: Some("85%".into()),
            ..beszel()
        };
        let fake = Fake::new(pages(json!([]), json!({"items": []})));
        let error = beszel.keep(&fake, "user-1").unwrap_err();
        assert!(error.contains("BESZEL_DISK_ALERT_PERCENT"), "{error}");
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn an_older_discord_webhook_is_replaced_and_the_rest_kept() {
        let telegram = "telegram://token@telegram?chats=1";
        let fake = Fake::new(pages(json!(["discord://old@9", telegram]), defaults()));
        assert_eq!(Ok(1), beszel().keep(&fake, "user-1"));
        assert_eq!(vec![format!("PATCH {SETTINGS}/settings-1")], fake.paths());
        assert_eq!(
            json!({"chartTime": "1h", "webhooks": [telegram, HOOK]}),
            fake.body(0)["settings"]
        );
    }

    #[test]
    fn missing_user_settings_are_created_with_the_webhook() {
        let mut pages = pages(json!([]), defaults());
        pages.insert(
            format!("{SETTINGS}?filter=user%3D%27user-1%27"),
            json!({"items": []}),
        );
        pages.insert(
            SETTINGS.into(),
            json!({"id": "settings-9", "user": "user-1", "settings": {"chartTime": "1h"}}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), beszel().keep(&fake, "user-1"));
        assert_eq!(
            vec![
                format!("POST {SETTINGS}"),
                format!("PATCH {SETTINGS}/settings-9")
            ],
            fake.paths()
        );
        assert_eq!(json!({"user": "user-1"}), fake.body(0));
        assert_eq!(json!([HOOK]), fake.body(1)["settings"]["webhooks"]);
    }

    #[test]
    fn a_beszel_without_a_system_is_an_error() {
        let mut pages = pages(json!([HOOK]), defaults());
        pages.insert(
            "/collections/systems/records?perPage=500".into(),
            json!({"items": []}),
        );
        assert!(beszel().keep(&Fake::new(pages), "user-1").is_err());
    }

    #[test]
    fn the_login_gives_the_token_and_the_user() {
        let fake = Fake::new(BTreeMap::from([(
            LOGIN.into(),
            json!({"token": "token-1", "record": {"id": "user-1"}}),
        )]));
        assert_eq!(
            Ok(("token-1".to_string(), "user-1".to_string())),
            beszel().sign_in(&fake)
        );
        assert_eq!(
            json!({"identity": "admin@example.com", "password": "secret"}),
            fake.body(0)
        );
    }

    #[test]
    fn a_refused_login_names_its_variables() {
        let error = beszel().sign_in(&Fake::new(BTreeMap::new())).unwrap_err();
        assert!(error.contains("BESZEL_EMAIL"), "{error}");
    }
}
