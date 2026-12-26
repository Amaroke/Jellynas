use crate::compose::{re, root, text, texts, yaml};
use serde_json::{Value, json};

const KAVITA_COOKIE_DAYS: u64 = 7;
const ACCESS_TOKEN_HOURS: u64 = 1;

fn configuration() -> Value {
    yaml(&root().join("services/authelia/configuration.yml"))
}

fn oidc() -> Value {
    configuration()["identity_providers"]["oidc"].take()
}

fn client(id: &str) -> Value {
    let oidc = oidc();
    let mut clients = oidc["clients"].as_array().unwrap().iter();
    clients
        .find(|client| client["client_id"] == id)
        .unwrap_or_else(|| panic!("no client {id}"))
        .clone()
}

fn hours(duration: &str) -> u64 {
    let found = re(r"^(\d+)([hd])$").captures(duration).unwrap();
    let amount: u64 = found[1].parse().unwrap();
    if &found[2] == "d" {
        amount * 24
    } else {
        amount
    }
}

#[test]
fn kavita_asks_an_authorization_code_for_its_offline_access() {
    let kavita = client("kavita");
    assert!(texts(&kavita["scopes"]).contains(&"offline_access".to_string()));
    assert_eq!(json!(["code"]), kavita["response_types"]);
}

#[test]
fn the_refresh_token_of_kavita_outlives_its_session_cookie() {
    let name = text(&client("kavita")["lifespan"]).expect("kavita has no lifespan");
    let lifespan = &oidc()["lifespans"]["custom"][name.as_str()]["refresh_token"];
    let hours = hours(&text(lifespan).expect("no refresh_token lifespan"));
    assert!(
        hours >= KAVITA_COOKIE_DAYS * 24 + ACCESS_TOKEN_HOURS,
        "{hours}h"
    );
}

fn names_a_group(rule: &Value) -> bool {
    rule["subject"]
        .as_str()
        .is_some_and(|subject| subject.starts_with("group:jellynas_"))
}

#[test]
fn an_account_outside_jellynas_users_signs_in_nowhere() {
    let access = configuration()["access_control"].take();
    assert_eq!("deny", access["default_policy"]);
    let rules = access["rules"].as_array().unwrap();
    assert!(!rules.is_empty());
    for rule in rules {
        assert!(names_a_group(rule), "{rule}");
    }
    let policies = oidc()["authorization_policies"].take();
    let policies = policies.as_object().unwrap();
    assert!(!policies.is_empty());
    for (name, policy) in policies {
        assert_eq!("deny", policy["default_policy"], "{name}");
        for rule in policy["rules"].as_array().unwrap() {
            assert!(names_a_group(rule), "{name}: {rule}");
        }
    }
    for client in oidc()["clients"].as_array().unwrap() {
        let policy = client["authorization_policy"].as_str();
        assert!(
            policy.is_some_and(|policy| policies.contains_key(policy)),
            "{}",
            client["client_id"]
        );
    }
}
