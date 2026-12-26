use common::http;
use serde_json::Value;

pub struct Api {
    name: String,
    url: String,
    header: (&'static str, String),
    agent: ureq::Agent,
}

impl Api {
    pub fn new(name: &str, url: &str, header: (&'static str, String), seconds: u64) -> Api {
        Api {
            name: name.into(),
            url: url.trim_end_matches('/').into(),
            header,
            agent: http::agent(seconds),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<Vec<u8>, String> {
        let reply = http::call(
            &self.agent,
            method,
            &format!("{}{path}", self.url),
            std::slice::from_ref(&self.header),
            body.map(|body| ("application/json", body.to_string().into_bytes())),
        )
        .map_err(|error| format!("{}: {error}", self.name))?;
        if !reply.ok() {
            return Err(format!("{} answered {}", self.name, reply.status));
        }
        Ok(reply.body)
    }

    pub fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        serde_json::from_slice(&self.send(method, path, body)?)
            .map_err(|error| format!("{}: {error}", self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::thread;

    #[test]
    fn an_app_is_called_with_its_key_and_may_answer_nothing() {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.server_addr().to_ip().unwrap());
        let app = thread::spawn(move || {
            for (status, reply) in [(200, r#"{"id": 3}"#), (200, ""), (500, "")] {
                let mut request = server.recv().unwrap();
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let keyed = request
                    .headers()
                    .iter()
                    .any(|header| header.field.equiv("x-api-key") && header.value == "key");
                assert!(keyed);
                assert_eq!("/indexer", request.url());
                assert_eq!(
                    if status == 200 && reply.is_empty() {
                        "{}"
                    } else {
                        ""
                    },
                    body
                );
                let answer = tiny_http::Response::from_string(reply).with_status_code(status);
                request.respond(answer).unwrap();
            }
        });
        let api = Api::new("Radarr", &url, ("x-api-key", "key".into()), 5);
        assert_eq!(Ok(json!({"id": 3})), api.call("GET", "/indexer", None));
        assert_eq!(Ok(vec![]), api.send("POST", "/indexer", Some(json!({}))));
        assert_eq!(
            Err("Radarr answered 500".to_string()),
            api.call("GET", "/indexer", None)
        );
        app.join().unwrap();
    }
}
