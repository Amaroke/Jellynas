use crate::miner::{Campaign, Drop, key};
use jiff::Timestamp;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MINE: &str = "mine";
pub const MASK: &str = "mask";

const CAMPAIGNS: usize = 5;
const NAME: usize = 200;
const REWARDS: usize = 800;
const PURPLE: u32 = 0x0091_46FF;
const PRIMARY: u8 = 1;
const SECONDARY: u8 = 2;

pub struct Game {
    pub name: String,
    pub until: i64,
    pub embed: Value,
}

struct Dated {
    start: i64,
    end: i64,
    campaign: Campaign,
}

fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.into();
    }
    let kept: String = text.chars().take(limit - 1).collect();
    format!("{kept}…")
}

fn reward(drop: &Drop) -> String {
    let benefits: Vec<&str> = drop
        .benefits
        .iter()
        .map(|benefit| benefit.name.as_str())
        .collect();
    let name = if benefits.is_empty() {
        drop.name.clone()
    } else {
        benefits.join(" + ")
    };
    format!("• {} ({} min)", cut(&name, NAME), drop.required_minutes)
}

fn rewards(drops: &[Drop]) -> String {
    let mut lines = Vec::new();
    let mut length = 0;
    for (index, drop) in drops.iter().enumerate() {
        let line = reward(drop);
        length += line.chars().count() + 1;
        if length > REWARDS {
            lines.push(format!("• et {} de plus", drops.len() - index));
            break;
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn seconds(date: &str) -> Result<i64, String> {
    date.parse::<Timestamp>()
        .map(Timestamp::as_second)
        .map_err(|error| format!("Twitch Drops Miner gave the date {date}: {error}"))
}

fn game(campaigns: &[Dated]) -> Game {
    let first = &campaigns[0].campaign;
    let mut notes = Vec::new();
    if !campaigns.iter().any(|dated| dated.campaign.linked) {
        notes.push("⚠️ Compte non lié".to_string());
    }
    if campaigns.len() > CAMPAIGNS {
        notes.push(format!(
            "Et {} campagne(s) de plus",
            campaigns.len() - CAMPAIGNS
        ));
    }
    let fields: Vec<Value> = campaigns
        .iter()
        .take(CAMPAIGNS)
        .map(|dated| {
            json!({
                "name": cut(&dated.campaign.name, NAME),
                "value": format!(
                    "Du <t:{}:f> au <t:{}:f>\n{}",
                    dated.start,
                    dated.end,
                    rewards(&dated.campaign.drops)
                ),
            })
        })
        .collect();
    let mut embed = json!({
        "title": cut(&first.game_name, NAME),
        "description": notes.join("\n"),
        "color": PURPLE,
        "fields": fields,
    });
    if let Some(art) = &first.game_box_art_url {
        let url = art.replace("{width}", "285").replace("{height}", "380");
        embed["thumbnail"] = json!({"url": url});
    }
    Game {
        name: first.game_name.clone(),
        until: campaigns.iter().map(|dated| dated.end).max().unwrap_or(0),
        embed,
    }
}

pub fn idle(name: &str) -> Game {
    Game {
        name: name.into(),
        until: i64::MAX,
        embed: json!({
            "title": cut(name, NAME),
            "description": "Aucun drop à récupérer pour l'instant",
            "color": PURPLE,
        }),
    }
}

pub fn games(campaigns: Vec<Campaign>, now: i64) -> Result<BTreeMap<String, Game>, String> {
    let mut grouped: BTreeMap<String, Vec<Dated>> = BTreeMap::new();
    for campaign in campaigns {
        let dated = Dated {
            start: seconds(&campaign.starts_at)?,
            end: seconds(&campaign.ends_at)?,
            campaign,
        };
        if dated.end > now && !dated.campaign.finished {
            grouped
                .entry(key(&dated.campaign.game_name))
                .or_default()
                .push(dated);
        }
    }
    Ok(grouped
        .into_iter()
        .map(|(key, mut campaigns)| {
            campaigns.sort_by(|left, right| {
                (left.start, &left.campaign.id).cmp(&(right.start, &right.campaign.id))
            });
            (key, game(&campaigns))
        })
        .collect())
}

fn button(id: &str, label: &str, style: u8) -> Value {
    json!({"type": 2, "custom_id": id, "label": label, "style": style})
}

pub fn body(embed: &Value) -> Value {
    let buttons = [
        button(MINE, "Miner", PRIMARY),
        button(MASK, "Masquer", SECONDARY),
    ];
    json!({
        "embeds": [embed],
        "components": [{"type": 1, "components": buttons}],
        "allowed_mentions": {"parse": []},
    })
}
