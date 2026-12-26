use crate::publish::Discord;
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;

pub fn load(path: &Path) -> Map<String, Value> {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

pub fn save(path: &Path, saved: &Map<String, Value>) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_string_pretty(saved).map_err(|error| error.to_string())?;
    common::files::replace(path, text + "\n").map_err(|error| error.to_string())
}

pub fn post(discord: &dyn Discord, hook: &str, body: &Value) -> Result<String, String> {
    let (status, reply) = discord.send("POST", &format!("{hook}?wait=true"), Some(body))?;
    match (status, reply["id"].as_str()) {
        (200..300, Some(id)) => Ok(id.to_string()),
        _ => Err(format!("Discord answered {status} to the post: {reply}")),
    }
}
