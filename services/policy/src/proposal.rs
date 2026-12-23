use common::trash::Answer;
use serde_json::{Value, json};

const PRIMARY: u8 = 1;
const DANGER: u8 = 4;
const GREEN: u32 = 0x57F287;
const BLUE: u32 = 0x3498DB;
const GREY: u32 = 0x95A5A6;
const TITLE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Waiting,
    Approved,
    Declined,
    Withdrawn,
}

impl Stage {
    fn text(self) -> &'static str {
        match self {
            Stage::Waiting => "⏳ En attente de validation",
            Stage::Approved => "✅ Acceptée, le titre quitte Jellyfin",
            Stage::Declined => "🚫 Refusée, le titre reste",
            Stage::Withdrawn => "🚫 Refusée ou annulée, le titre n'est plus dans la Corbeille",
        }
    }

    fn color(self) -> u32 {
        match self {
            Stage::Waiting => BLUE,
            Stage::Approved => GREEN,
            Stage::Declined | Stage::Withdrawn => GREY,
        }
    }
}

fn button(answer: Answer, target: &str, label: &str, style: u8) -> Value {
    json!({"type": 2, "custom_id": answer.button(target), "label": label, "style": style})
}

pub fn body(target: &str, item: &str, names: &[String], stage: Stage) -> Value {
    let mut lines = vec![format!("**{}**", stage.text())];
    if !names.is_empty() {
        lines.push(format!("**Demandée par** : {}", names.join(", ")));
    }
    let title: String = item.chars().take(TITLE).collect();
    let components = match stage {
        Stage::Waiting => json!([{"type": 1, "components": [
            button(Answer::Approve, target, "Accepter", DANGER),
            button(Answer::Decline, target, "Refuser", PRIMARY),
        ]}]),
        _ => json!([]),
    };
    json!({
        "content": "",
        "embeds": [{
            "color": stage.color(),
            "title": format!("🗑️ Suppression · {title}"),
            "description": lines.join("\n"),
        }],
        "components": components,
        "allowed_mentions": {"parse": []},
    })
}
