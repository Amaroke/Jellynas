use serde_json::Value;
use std::time::Duration;

pub struct Reply {
    pub status: u16,
    pub cookie: Option<String>,
    pub body: Value,
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

pub fn send(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Reply, String> {
    let mut request = ureq::http::Request::builder().method(method).uri(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let sent = match body {
        Some(body) => agent.run(
            request
                .header("Content-Type", "application/json")
                .body(body.to_string())
                .map_err(|error| error.to_string())?,
        ),
        None => agent.run(request.body(()).map_err(|error| error.to_string())?),
    };
    let mut response = sent.map_err(|error| error.to_string())?;
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(str::to_string);
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    Ok(Reply {
        status: response.status().as_u16(),
        cookie,
        body: serde_json::from_str(&text).unwrap_or(Value::String(text)),
    })
}
