use common::http;
use serde_json::Value;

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
    let agent = http::agent(30);
    move |method, path, body, kind| {
        let url = format!("{webhook}{path}");
        let headers = [("User-Agent", USER_AGENT.to_string())];
        let reply = http::call(&agent, method, &url, &headers, Some((kind, body)))?;
        Ok((reply.status, reply.json_or_text()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn an_answer_that_is_no_json_is_kept_as_text() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        thread::spawn(move || {
            for mut request in server.incoming_requests() {
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let agent = request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv("User-Agent"))
                    .map(|header| header.value.to_string())
                    .unwrap_or_default();
                let text = format!("{} {agent} {body}", request.method());
                let _ =
                    request.respond(tiny_http::Response::from_string(text).with_status_code(502));
            }
        });
        let send = sender(base);
        let (status, answer) = send("POST", "/x", b"hi".to_vec(), "text/plain").unwrap();
        assert_eq!(502, status);
        assert_eq!(Value::String(format!("POST {USER_AGENT} hi")), answer);
    }
}
