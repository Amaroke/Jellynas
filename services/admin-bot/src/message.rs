use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const LAUNCH: &str = "launch";
pub const REFUSE: &str = "refuse";
pub const PAUSE: &str = "pause";
pub const RESUME: &str = "resume";

const PRIMARY: u8 = 1;
const SECONDARY: u8 = 2;
const DANGER: u8 = 4;
const GIGABYTE: f64 = 1e9;
const TEXT: usize = 1000;
const SILENT: u64 = 4096;
const RED: u32 = 0xED4245;
const GREEN: u32 = 0x57F287;
const BLUE: u32 = 0x3498DB;
const PURPLE: u32 = 0x9B59B6;
const GREY: u32 = 0x95A5A6;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Release {
    pub quality: String,
    pub score: Option<i64>,
    pub languages: Vec<String>,
    pub size: u64,
}

impl Release {
    pub fn of(value: &Value) -> Release {
        Release {
            quality: value["quality"]["quality"]["name"]
                .as_str()
                .unwrap_or("?")
                .to_string(),
            score: value["customFormatScore"].as_i64(),
            languages: value["languages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|language| language["name"].as_str())
                .map(french)
                .collect(),
            size: value["size"].as_f64().unwrap_or_default() as u64,
        }
    }

    fn line(&self) -> String {
        let mut parts = vec![self.quality.clone()];
        if let Some(score) = self.score {
            parts.push(format!("score {score}"));
        }
        if !self.languages.is_empty() {
            parts.push(self.languages.join(", "));
        }
        if self.size > 0 {
            parts.push(format!("{:.1} Go", self.size as f64 / GIGABYTE));
        }
        parts.join(" · ")
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Info {
    pub title: String,
    pub upgrade: bool,
    pub release: String,
    pub proposed: Release,
    pub current: Option<Release>,
    pub indexer: String,
    pub ratio: Option<f64>,
    #[serde(default)]
    pub loose: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "stage", content = "reason", rename_all = "snake_case")]
pub enum Stage {
    Waiting,
    Running,
    Paused,
    Blocked(String),
    Imported,
    Done,
    Refused,
    Failed(String),
    Gone,
}

impl Stage {
    pub fn open(&self) -> bool {
        matches!(
            self,
            Stage::Waiting | Stage::Running | Stage::Paused | Stage::Blocked(_)
        )
    }

    fn text(&self) -> String {
        match self {
            Stage::Waiting => "⏳ En attente de ta validation".into(),
            Stage::Running => "⬇️ Lancé".into(),
            Stage::Paused => "⏸️ En pause".into(),
            Stage::Blocked(reason) => format!("⚠️ Bloqué : {}", cut(reason)),
            Stage::Imported => "✅ Importé".into(),
            Stage::Done => "✅ Terminé".into(),
            Stage::Refused => "🚫 Refusé".into(),
            Stage::Failed(reason) => format!("❌ Échec : {}", cut(reason)),
            Stage::Gone => "❔ Retiré de la file".into(),
        }
    }

    fn color(&self) -> u32 {
        match self {
            Stage::Failed(_) | Stage::Blocked(_) => RED,
            Stage::Imported | Stage::Done => GREEN,
            Stage::Waiting | Stage::Paused => BLUE,
            Stage::Running => PURPLE,
            Stage::Refused | Stage::Gone => GREY,
        }
    }

    fn buttons(&self) -> Vec<Value> {
        match self {
            Stage::Waiting => vec![
                button(LAUNCH, "Lancer", PRIMARY),
                button(REFUSE, "Refuser", DANGER),
            ],
            Stage::Running => vec![button(PAUSE, "Pause", SECONDARY)],
            Stage::Paused => vec![button(RESUME, "Reprendre", PRIMARY)],
            _ => vec![],
        }
    }
}

fn french(language: &str) -> String {
    match language {
        "French" => "Français",
        "English" => "Anglais",
        "Japanese" => "Japonais",
        "German" => "Allemand",
        "Spanish" => "Espagnol",
        "Italian" => "Italien",
        "Korean" => "Coréen",
        "Chinese" => "Chinois",
        "Unknown" => "Inconnue",
        other => other,
    }
    .to_string()
}

fn cut(text: &str) -> String {
    if text.chars().count() <= TEXT {
        return text.into();
    }
    let kept: String = text.chars().take(TEXT - 1).collect();
    format!("{kept}…")
}

fn button(id: &str, label: &str, style: u8) -> Value {
    json!({"type": 2, "custom_id": id, "label": label, "style": style})
}

pub struct Report {
    pub cutoff: (u64, u64),
    pub missing: (u64, u64),
    pub upgrades: (usize, usize),
    pub arrived: usize,
    pub waiting: usize,
}

fn plural(count: usize, word: &str) -> String {
    let ending = if count > 1 { "s" } else { "" };
    format!("{count} {word}{ending}")
}

pub fn report(report: &Report) -> Value {
    let lines = [
        format!("🎬 Films sous le cutoff : {}", report.cutoff.0),
        format!("📺 Épisodes sous le cutoff : {}", report.cutoff.1),
        format!("🎬 Films manquants : {}", report.missing.0),
        format!("📺 Épisodes manquants : {}", report.missing.1),
        format!(
            "⬆️ Upgrades en 24 h : {}, {}",
            plural(report.upgrades.0, "film"),
            plural(report.upgrades.1, "épisode")
        ),
        format!("📥 Nouveaux grabs en 24 h : {}", report.arrived),
        format!("⏳ En attente de validation : {}", report.waiting),
    ];
    json!({
        "embeds": [{
            "title": "📊 Suivi des téléchargements",
            "description": lines.join("\n"),
        }],
        "flags": SILENT,
        "allowed_mentions": {"parse": []},
    })
}

pub fn body(info: &Info, stage: &Stage) -> Value {
    let mut lines = vec![format!("**{}**", stage.text())];
    if let Some(current) = &info.current {
        lines.push(format!("**Actuel** : {}", current.line()));
    }
    let label = if info.upgrade { "Proposé" } else { "Release" };
    lines.push(format!("**{label}** : {}", info.proposed.line()));
    let mut source = format!("**Source** : {}", info.indexer);
    if let Some(ratio) = info.ratio {
        source.push_str(&format!(" · ratio {ratio:.2}"));
    }
    lines.push(source);
    let kind = if info.loose {
        "🧲 qBittorrent"
    } else if info.upgrade {
        "⬆️ Upgrade"
    } else {
        "🆕 Nouveau"
    };
    let buttons = stage.buttons();
    let components = if buttons.is_empty() {
        json!([])
    } else {
        json!([{"type": 1, "components": buttons}])
    };
    json!({
        "content": "",
        "embeds": [{
            "color": stage.color(),
            "title": cut(&format!("{kind} · {}", info.title)),
            "description": lines.join("\n"),
            "footer": {"text": cut(&info.release)},
        }],
        "components": components,
        "allowed_mentions": {"parse": []},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_without_a_score_or_size_keeps_its_quality() {
        let release = Release::of(&json!({"quality": {"quality": {"name": "HDTV-720p"}}}));
        assert_eq!("HDTV-720p", release.line());
    }

    #[test]
    fn only_a_stage_left_open_keeps_buttons() {
        for stage in [Stage::Imported, Stage::Refused, Stage::Gone] {
            assert!(!stage.open());
            assert!(stage.buttons().is_empty());
        }
        assert!(Stage::Blocked("x".into()).open());
    }
}
