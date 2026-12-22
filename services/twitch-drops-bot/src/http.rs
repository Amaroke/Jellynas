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
    let reply = http::send_json(agent, method, url, headers, body)?;
    Ok(Reply {
        status: reply.status,
        cookie: reply.cookie(|_| true),
        body: reply.json_or_text(),
    })
}
