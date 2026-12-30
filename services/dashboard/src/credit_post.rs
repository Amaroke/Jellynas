use crate::farm_post::figure;
use crate::webhook::{self, Send};
use crate::widgets::epoch;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

const RENEWED: u64 = 48 * 3600;
const LONGEST_NAME: usize = 16;
const LONGEST_LIST: usize = 1400;
const RULES: &str = "Ce que le serveur permet de télécharger sur les différentes sources est partagé entre tous les comptes selon leurs heures de visionnage des 30 derniers jours, avec un maximum à partir de 20 h. Chaque film ou série demandé sur Seerr retire sa taille du quota de la personne. Rien n'est bloqué à zéro, c'est juste pour éviter qu'une seule personne prenne tout.";

#[derive(Clone, Deserialize, Serialize)]
struct Last {
    message_id: String,
    posted: u64,
    passed: u64,
}

pub struct Poster {
    url: String,
    state: PathBuf,
    last: Option<Last>,
}

impl Poster {
    pub fn new(id: &str, token: &str, state: PathBuf) -> Option<Poster> {
        Some(Poster {
            url: webhook::url(id, token)?,
            last: fs::read(&state)
                .ok()
                .and_then(|saved| serde_json::from_slice(&saved).ok()),
            state,
        })
    }

    pub fn post(&mut self, credit: &Value) -> Result<Option<String>, String> {
        let send = webhook::sender(self.url.clone());
        self.publish(credit, &send)
    }

    fn publish(&mut self, credit: &Value, send: &Send) -> Result<Option<String>, String> {
        let time = |key: &str| credit[key].as_str().and_then(epoch);
        let (Some(passed), Some(next)) = (time("passed_at"), time("next_at")) else {
            return Ok(None);
        };
        if self.last.as_ref().is_some_and(|last| last.passed == passed) {
            return Ok(None);
        }
        let mut sent = json!({
            "content": content(credit, passed, next),
            "allowed_mentions": {"parse": []},
        });
        let body = sent.to_string().into_bytes();
        let kind = "application/json";
        if let Some(last) = self.last.clone()
            && passed < last.posted + RENEWED
        {
            let path = format!("/messages/{}", last.message_id);
            let (status, answer) = send("PATCH", &path, body.clone(), kind)?;
            match status {
                200..=299 => return Ok(Some(self.keep(Last { passed, ..last }, "edited"))),
                404 => {}
                _ => return Err(format!("Discord answered {status}: {answer}")),
            }
        }
        sent["flags"] = json!(webhook::SILENT);
        let (status, answer) = send("POST", "?wait=true", sent.to_string().into_bytes(), kind)?;
        let message_id = match (status, answer["id"].as_str()) {
            (200..=299, Some(id)) => id.to_string(),
            _ => return Err(format!("Discord answered {status}: {answer}")),
        };
        let last = Last {
            message_id,
            posted: passed,
            passed,
        };
        Ok(Some(self.keep(last, "posted")))
    }

    fn keep(&mut self, last: Last, done: &str) -> String {
        let kept = match common::files::replace(&self.state, json!(last).to_string()) {
            Ok(()) => String::new(),
            Err(error) => format!(", but cannot save {}: {error}", self.state.display()),
        };
        let text = format!("Credit message {done}, message {}{kept}", last.message_id);
        self.last = Some(last);
        text
    }
}

fn name(account: &Value) -> String {
    let name = account["name"].as_str().unwrap_or_default();
    let mut escaped = String::new();
    for letter in name.chars().take(LONGEST_NAME) {
        if letter.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(letter);
    }
    escaped
}

fn watched(account: &Value) -> String {
    let hours = account["hours"].as_f64();
    hours.map_or(String::new(), |hours| {
        format!(" ({} h)", figure(Some(hours), 1))
    })
}

fn amounts(credit: f64, earned: f64, spent: f64) -> String {
    let size = |value: f64| figure(Some(value), 1);
    let spent = if spent >= 0.05 {
        format!(" / -{}", size(spent))
    } else {
        String::new()
    };
    format!("**{} Go** (+{}{spent})", size(credit), size(earned))
}

fn content(credit: &Value, passed: u64, next: u64) -> String {
    let mut list = String::new();
    let mut hidden = 0;
    for account in credit["accounts"].as_array().into_iter().flatten() {
        let [left, earned, spent] = ["credit_gb", "earned_gb", "spent_gb"]
            .map(|key| account[key].as_f64().unwrap_or_default());
        let line = format!(
            "{}{} :\n\u{2003}{}\n",
            name(account),
            watched(account),
            amounts(left, earned, spent)
        );
        if hidden > 0 || list.chars().count() + line.chars().count() > LONGEST_LIST {
            hidden += 1;
        } else {
            list.push_str(&line);
        }
    }
    if hidden > 0 {
        list.push_str(&format!("et {hidden} autres\n"));
    }
    format!(
        "{RULES}\n\n{list}\n-# Entre parenthèses : heures sur 30 jours, puis total gagné / total dépensé\n-# Calculé <t:{passed}:R>, prochain calcul <t:{next}:t>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn credit(passed: &str) -> Value {
        json!({
            "passed_at": passed,
            "next_at": "2026-12-05T16:00:00+00:00",
            "admin": {"name": "Amaroke", "earned_gb": 12.34},
            "accounts": [
                {"account": "otto", "name": "Otto", "hours": 44.7, "weight": 2.0, "part": 0.571, "credit_gb": 1042.5, "earned_gb": 7.05, "spent_gb": 0.0},
                {"account": "renee", "name": "Renée", "hours": 0.0, "weight": 0.0, "part": 0.429, "credit_gb": -3.2, "earned_gb": 5.29, "spent_gb": 8.5},
            ],
        })
    }

    fn at(day: u32, hour: u32) -> Value {
        credit(&format!("2026-12-{day:02}T{hour:02}:00:00+00:00"))
    }

    #[test]
    fn each_account_has_its_hours_then_its_credit_without_the_admin() {
        let mut credit = at(5, 8);
        credit["accounts"][0]["name"] = json!("Lena_t");
        let text = content(&credit, 1, 2);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            vec![
                "Lena\\_t (44,7 h) :",
                "\u{2003}**1 042,5 Go** (+7,0)",
                "Renée (0,0 h) :",
                "\u{2003}**-3,2 Go** (+5,3 / -8,5)",
            ],
            lines[2..6]
        );
        assert!(!text.contains("Amaroke"));
        assert!(text.ends_with("-# Calculé <t:1:R>, prochain calcul <t:2:t>"));
    }

    #[test]
    fn the_admin_has_no_line_even_with_the_credit_of_disabled_accounts() {
        let mut credit = at(5, 8);
        credit["admin"]["credit_gb"] = json!(30.4);
        let text = content(&credit, 1, 2);
        assert!(!text.contains("Amaroke"));
    }

    #[test]
    fn hours_never_read_are_left_out() {
        let mut credit = at(5, 8);
        credit["accounts"][0]["hours"] = Value::Null;
        assert!(content(&credit, 1, 2).contains("\nOtto :\n"));
    }

    #[test]
    fn many_accounts_with_long_names_still_fit_in_one_message() {
        let mut many = at(5, 8);
        let mut line = many["accounts"][0].clone();
        line["name"] = json!("a".repeat(40));
        many["accounts"] = json!(vec![line; 80]);
        let text = content(&many, 1_800_000_000, 1_800_028_800);
        assert!(text.chars().count() <= 2000);
        assert!(text.contains(" autres\n"));
    }

    #[test]
    fn each_pass_edits_the_message_until_it_is_48_hours_old() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("credit-discord.json");
        let calls = RefCell::new(vec![]);
        let send = |method: &str, path: &str, body: Vec<u8>, _: &str| {
            let sent: Value = serde_json::from_slice(&body).unwrap();
            let silent = sent["flags"] == json!(4096);
            assert_eq!(method == "POST", silent);
            calls.borrow_mut().push(format!("{method} {path}"));
            Ok((200, json!({"id": format!("m{}", calls.borrow().len())})))
        };
        let mut poster = Poster::new("1", "token", file.clone()).unwrap();
        assert!(poster.publish(&Value::Null, &send).unwrap().is_none());
        poster.publish(&at(5, 8), &send).unwrap();
        assert!(poster.publish(&at(5, 8), &send).unwrap().is_none());
        let mut poster = Poster::new("1", "token", file).unwrap();
        assert!(poster.publish(&at(5, 8), &send).unwrap().is_none());
        poster.publish(&at(7, 0), &send).unwrap();
        poster.publish(&at(7, 8), &send).unwrap();
        assert_eq!(
            vec!["POST ?wait=true", "PATCH /messages/m1", "POST ?wait=true"],
            *calls.borrow()
        );
    }

    #[test]
    fn a_deleted_message_is_posted_again_and_a_refused_one_is_tried_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("credit-discord.json");
        let mut poster = Poster::new("1", "token", file).unwrap();
        let status = RefCell::new(200);
        let calls = RefCell::new(vec![]);
        let send = |method: &str, _: &str, _: Vec<u8>, _: &str| {
            calls.borrow_mut().push(method.to_string());
            let answer = if method == "PATCH" {
                *status.borrow()
            } else {
                200
            };
            Ok((answer, json!({"id": "m"})))
        };
        poster.publish(&at(5, 8), &send).unwrap();
        *status.borrow_mut() = 500;
        assert!(poster.publish(&at(5, 16), &send).is_err());
        *status.borrow_mut() = 404;
        assert!(poster.publish(&at(5, 16), &send).unwrap().is_some());
        assert_eq!(vec!["POST", "PATCH", "PATCH", "POST"], *calls.borrow());
    }

    #[test]
    fn no_webhook_means_no_poster() {
        assert!(Poster::new(" ", "token", PathBuf::from("x")).is_none());
    }
}
