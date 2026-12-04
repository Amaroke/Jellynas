use crate::farm_post::figure;
use crate::webhook::{self, Send};
use crate::widgets::epoch;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

const RENEWED: u64 = 48 * 3600;
const LONGEST_NAME: usize = 16;
const LONGEST_TABLE: usize = 1600;
const HEAD: [&str; 6] = ["Compte", "Poids", "Part", "Crédit", "Gagné", "Dépensé"];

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
        let body = json!({
            "content": content(credit, passed, next),
            "allowed_mentions": {"parse": []},
        })
        .to_string()
        .into_bytes();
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
        let (status, answer) = send("POST", "?wait=true", body, kind)?;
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
        let kept = match fs::write(&self.state, json!(last).to_string()) {
            Ok(()) => String::new(),
            Err(error) => format!(", but cannot save {}: {error}", self.state.display()),
        };
        let text = format!("Credit message {done}, message {}{kept}", last.message_id);
        self.last = Some(last);
        text
    }
}

fn percent(value: &Value) -> String {
    format!("{} %", figure(value.as_f64().map(|part| part * 100.0), 0))
}

fn weight(value: &Value) -> String {
    let text = figure(value.as_f64(), 2);
    text.trim_end_matches('0').trim_end_matches(',').into()
}

fn content(credit: &Value, passed: u64, next: u64) -> String {
    let size = |value: &Value| figure(value.as_f64(), 1);
    let name = |value: &Value| -> String {
        let name = value["name"].as_str().unwrap_or_default();
        name.replace('`', "'").chars().take(LONGEST_NAME).collect()
    };
    let admin = &credit["admin"];
    let mut rows = vec![
        HEAD.map(String::from),
        [
            name(admin),
            "-".into(),
            percent(&credit["admin_share"]),
            "-".into(),
            size(&admin["earned_day_gb"]),
            "-".into(),
        ],
    ];
    for line in credit["accounts"].as_array().into_iter().flatten() {
        rows.push([
            name(line),
            weight(&line["weight"]),
            percent(&line["part"]),
            size(&line["credit_gb"]),
            size(&line["earned_day_gb"]),
            size(&line["spent_day_gb"]),
        ]);
    }
    let widths: [usize; 6] = std::array::from_fn(|column| {
        let cells = rows.iter().map(|row| row[column].chars().count());
        cells.max().unwrap_or_default()
    });
    let mut table: Vec<String> = rows
        .iter()
        .map(|row| {
            let mut text = format!("{:<width$}", row[0], width = widths[0]);
            for (cell, width) in row.iter().zip(widths).skip(1) {
                text.push_str(&format!(" {cell:>width$}"));
            }
            text
        })
        .collect();
    let fitting = LONGEST_TABLE / (widths.iter().sum::<usize>() + widths.len());
    if table.len() > fitting {
        table.truncate(fitting);
        table.push("...".into());
    }
    format!(
        "Calculé <t:{passed}:f>, prochain calcul <t:{next}:t>\nRatio de tous les trackers **{}**, part de l'Admin sur 24 h **{}**, partagé sur 24 h **{} Go**\n```\n{}\n```\nTailles en Go, gagné et dépensé sur 24 h. La part de chaque compte porte sur ce que l'Admin partage.",
        figure(credit["ratio"].as_f64(), 2),
        percent(&credit["admin_share"]),
        size(&credit["shared_day_gb"]),
        table.join("\n"),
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
            "ratio": 2.29,
            "admin_share": 0.5,
            "shared_day_gb": 12.34,
            "admin": {"name": "Amaroke", "earned_day_gb": 12.34},
            "accounts": [
                {"account": "niixe", "name": "Niixe", "weight": 2.0, "part": 0.571, "credit_gb": 1042.5, "earned_day_gb": 7.05, "spent_day_gb": 0.0},
                {"account": "theo", "name": "Théo", "weight": 1.5, "part": 0.429, "credit_gb": -3.2, "earned_day_gb": 5.29, "spent_day_gb": 8.5},
            ],
        })
    }

    fn at(day: u32, hour: u32) -> Value {
        credit(&format!("2026-12-{day:02}T{hour:02}:00:00+00:00"))
    }

    #[test]
    fn the_table_lines_up_with_the_admin_first() {
        let text = content(&at(5, 8), 1, 2);
        let table: Vec<&str> = text.split("```").nth(1).unwrap().trim().lines().collect();
        assert_eq!(
            vec![
                "Compte  Poids Part  Crédit Gagné Dépensé",
                "Amaroke     - 50 %       -  12,3       -",
                "Niixe       2 57 % 1 042,5   7,0     0,0",
                "Théo      1,5 43 %    -3,2   5,3     8,5",
            ],
            table
        );
        assert!(text.contains("<t:1:f>") && text.contains("<t:2:t>") && text.contains("**2,29**"));
    }

    #[test]
    fn many_accounts_with_long_names_still_fit_in_one_message() {
        let mut many = at(5, 8);
        let mut line = many["accounts"][0].clone();
        line["name"] = json!("a".repeat(40));
        many["accounts"] = json!(vec![line; 80]);
        assert!(content(&many, 1_800_000_000, 1_800_028_800).chars().count() <= 2000);
    }

    #[test]
    fn each_pass_edits_the_message_until_it_is_48_hours_old() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("credit-discord.json");
        let calls = RefCell::new(vec![]);
        let send = |method: &str, path: &str, _: Vec<u8>, _: &str| {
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
