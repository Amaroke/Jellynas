use serde_json::Value;
use std::time::Duration;

const API: &str = "https://discord.com/api/v10/webhooks";
pub const SILENT: u64 = 4096;
const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";

pub type Send<'a> = dyn Fn(&str, &str, Vec<u8>, &str) -> Result<(u16, Value), String> + 'a;

pub fn url(id: &str, token: &str) -> Option<String> {
    let (id, token) = (id.trim(), token.trim());
    (!id.is_empty() && !token.is_empty()).then(|| format!("{API}/{id}/{token}"))
}

pub fn sender(
    webhook: String,
) -> impl Fn(&str, &str, Vec<u8>, &str) -> Result<(u16, Value), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    move |method, path, body, kind| {
        let request = ureq::http::Request::builder()
            .method(method)
            .uri(format!("{webhook}{path}"))
            .header("Content-Type", kind)
            .header("User-Agent", USER_AGENT)
            .body(body)
            .map_err(|error| error.to_string())?;
        let mut response = agent.run(request).map_err(|error| error.to_string())?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| error.to_string())?;
        Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }
}
