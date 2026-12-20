use common::http;
use serde_json::Value;

pub struct Reply {
    pub status: u16,
    pub cookie: Option<String>,
    pub body: Value,
}

pub fn agent() -> ureq::Agent {
    http::agent(30)
}

pub fn send(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&Value>,
) -> Result<Reply, String> {
    let headers: Vec<(&str, String)> = headers
        .iter()
        .map(|(name, value)| (*name, value.to_string()))
        .collect();
    let body = body.map(|body| (http::JSON, body.to_string().into_bytes()));
    let reply = http::call(agent, method, url, &headers, body)?;
    Ok(Reply {
        status: reply.status,
        cookie: reply.cookie(|_| true),
        body: reply.json_or_text(),
    })
}
