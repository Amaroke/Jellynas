use serde_json::Value;
use std::time::Duration;

const BODY_LIMIT: u64 = 64 * 1024 * 1024;
pub const JSON: &str = "application/json";
pub const FORM: &str = "application/x-www-form-urlencoded";

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    headers: Vec<(String, String)>,
}

impl Reply {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json_or_text(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| Value::String(self.text()))
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn cookie(&self, wanted: impl Fn(&str) -> bool) -> Option<String> {
        self.headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
            .filter_map(|(_, value)| value.split(';').next())
            .find(|pair| pair.split_once('=').is_some_and(|(name, _)| wanted(name)))
            .map(str::to_string)
    }

    pub fn qbittorrent_session(&self) -> Option<String> {
        self.cookie(|name| name == "SID" || name.starts_with("QBT_SID"))
    }
}

pub fn agent(seconds: u64) -> ureq::Agent {
    through(None, seconds)
}

pub fn agent_through(proxy: Option<&str>, seconds: u64) -> Result<ureq::Agent, String> {
    let proxy = proxy
        .filter(|url| !url.is_empty())
        .map(ureq::Proxy::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    Ok(through(proxy, seconds))
}

fn through(proxy: Option<ureq::Proxy>, seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .http_status_as_error(false)
        .proxy(proxy)
        .build()
        .into()
}

pub fn call(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(&str, String)],
    body: Option<(&str, Vec<u8>)>,
) -> Result<Reply, String> {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (name, value) in headers {
        builder = builder.header(*name, value.as_str());
    }
    let sent = match body {
        Some((kind, bytes)) => builder
            .header("content-type", kind)
            .body(bytes)
            .map(|request| agent.run(request)),
        None => builder.body(()).map(|request| agent.run(request)),
    };
    let mut response = sent
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())?;
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_string())))
        .collect();
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(|error| error.to_string())?;
    Ok(Reply {
        status,
        body,
        headers,
    })
}

pub fn send_json(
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
    let body = body.map(|body| (JSON, body.to_string().into_bytes()));
    call(agent, method, url, &headers, body)
}

pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

pub fn form(fields: &[(&str, String)]) -> Vec<u8> {
    fields
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn start(handler: impl Fn(tiny_http::Request) + Send + 'static) -> String {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        thread::spawn(move || server.incoming_requests().for_each(handler));
        base
    }

    fn reply(headers: &[(&str, &str)]) -> Reply {
        Reply {
            status: 200,
            body: vec![],
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        }
    }

    #[test]
    fn a_call_carries_its_headers_and_body_and_an_error_status_is_a_reply() {
        let base = start(|mut request| {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let value = |name: &'static str| {
                request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv(name))
                    .map(|header| header.value.to_string())
                    .unwrap_or_default()
            };
            let text = format!(
                "{} {} {} {body}",
                request.method(),
                value("X-Api-Key"),
                value("Content-Type")
            );
            let retry = tiny_http::Header::from_bytes("Retry-After", "7").unwrap();
            let _ = request.respond(
                tiny_http::Response::from_string(text)
                    .with_status_code(429)
                    .with_header(retry),
            );
        });
        let headers = [("X-Api-Key", "key".to_string())];
        let body = Some((JSON, b"{}".to_vec()));
        let found = call(&agent(5), "PUT", &base, &headers, body).unwrap();
        assert_eq!(429, found.status);
        assert!(!found.ok());
        assert_eq!("PUT key application/json {}", found.text());
        assert_eq!(Some("7"), found.header("retry-after"));
    }

    #[test]
    fn only_an_agent_given_a_proxy_goes_through_it() {
        let proxy = start(|request| {
            let _ = request.respond(tiny_http::Response::from_string("proxy"));
        });
        let base = start(|request| {
            let _ = request.respond(tiny_http::Response::from_string("direct"));
        });
        assert!(agent(5).config().proxy().is_none());
        assert!(agent_through(None, 5).unwrap().config().proxy().is_none());
        assert!(
            agent_through(Some(""), 5)
                .unwrap()
                .config()
                .proxy()
                .is_none()
        );
        let through = agent_through(Some(&proxy), 5).unwrap();
        assert!(through.config().proxy().is_some());
        let found = call(&agent(5), "GET", &base, &[], None).unwrap();
        assert_eq!("direct", found.text());
    }

    #[test]
    fn a_body_that_is_no_json_is_kept_as_text() {
        let mut found = reply(&[]);
        found.body = b"{\"a\": 1}".to_vec();
        assert_eq!(serde_json::json!({"a": 1}), found.json_or_text());
        found.body = b"Ok.".to_vec();
        assert_eq!(serde_json::json!("Ok."), found.json_or_text());
    }

    #[test]
    fn the_session_cookie_of_qbittorrent_is_kept_whatever_its_port() {
        let found = reply(&[
            ("set-cookie", "other=1; path=/"),
            (
                "set-cookie",
                "QBT_SID_8080=abc; HttpOnly; SameSite=Lax; path=/",
            ),
        ]);
        assert_eq!(
            Some("QBT_SID_8080=abc".to_string()),
            found.qbittorrent_session()
        );
        assert_eq!(
            Some("SID=x".to_string()),
            reply(&[("Set-Cookie", "SID=x; path=/")]).qbittorrent_session()
        );
        assert_eq!(
            None,
            reply(&[("set-cookie", "other=1")]).qbittorrent_session()
        );
    }

    #[test]
    fn encode_escapes_everything_but_the_unreserved_characters() {
        assert_eq!("a-b_c.d~e", encode("a-b_c.d~e"));
        assert_eq!(
            "%24Title%7B%20%28%23%24PadNum%29%7D",
            encode("$Title{ (#$PadNum)}")
        );
        assert_eq!("Ren%C3%A9e", encode("Renée"));
    }

    #[test]
    fn send_json_carries_a_json_body_and_borrowed_headers() {
        let base = start(|mut request| {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let kind = request
                .headers()
                .iter()
                .find(|header| header.field.equiv("Content-Type"))
                .map(|header| header.value.to_string())
                .unwrap_or_default();
            let token = request
                .headers()
                .iter()
                .find(|header| header.field.equiv("Authorization"))
                .map(|header| header.value.to_string())
                .unwrap_or_default();
            let text = format!("{} {token} {kind} {body}", request.method());
            let _ = request.respond(tiny_http::Response::from_string(text));
        });
        let body = serde_json::json!({"a": 1});
        let headers = [("Authorization", "secret")];
        let found = send_json(&agent(5), "POST", &base, &headers, Some(&body)).unwrap();
        assert_eq!("POST secret application/json {\"a\":1}", found.text());
        let found = send_json(&agent(5), "GET", &base, &[], None).unwrap();
        assert_eq!("GET   ", found.text());
    }

    #[test]
    fn a_form_encodes_every_reserved_byte() {
        let body = form(&[("hashes", "a|b".into()), ("json", "{\"x\": 1}".into())]);
        assert_eq!(
            "hashes=a%7Cb&json=%7B%22x%22%3A%201%7D",
            String::from_utf8(body).unwrap()
        );
    }
}
