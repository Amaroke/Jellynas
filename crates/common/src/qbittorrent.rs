use crate::http::{self, Reply};
use serde::de::DeserializeOwned;
use std::cell::RefCell;

pub struct Client {
    url: String,
    user: String,
    password: String,
    agent: ureq::Agent,
    cookie: RefCell<Option<String>>,
}

impl Client {
    pub fn new(url: &str, user: &str, password: &str) -> Client {
        Client {
            url: url.trim_end_matches('/').into(),
            user: user.into(),
            password: password.into(),
            agent: http::agent(30),
            cookie: RefCell::new(None),
        }
    }

    pub fn json<T: DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let reply = self.send(path, None)?;
        serde_json::from_slice(&reply.body).map_err(|error| format!("qBittorrent: {error}"))
    }

    pub fn post(&self, path: &str, fields: &[(&str, String)]) -> Result<(), String> {
        self.send(path, Some(http::form(fields))).map(|_| ())
    }

    fn open(&self, path: &str, body: Option<Vec<u8>>) -> Result<Reply, String> {
        let headers: Vec<(&str, String)> = self
            .cookie
            .borrow()
            .iter()
            .map(|cookie| ("cookie", cookie.clone()))
            .collect();
        let method = if body.is_some() { "POST" } else { "GET" };
        let url = format!("{}{path}", self.url);
        let body = body.map(|bytes| (http::FORM, bytes));
        http::call(&self.agent, method, &url, &headers, body)
            .map_err(|error| format!("qBittorrent is unreachable: {error}"))
    }

    fn login(&self) -> Result<(), String> {
        *self.cookie.borrow_mut() = None;
        let body = http::form(&[
            ("username", self.user.clone()),
            ("password", self.password.clone()),
        ]);
        let reply = self.open("/api/v2/auth/login", Some(body))?;
        let accepted = reply.status == 204 || (reply.ok() && reply.text().trim() == "Ok.");
        if !accepted {
            return Err(
                "qBittorrent refused the login, check QBITTORRENT_USER and QBITTORRENT_PASSWORD"
                    .into(),
            );
        }
        *self.cookie.borrow_mut() = reply.qbittorrent_session();
        Ok(())
    }

    fn send(&self, path: &str, body: Option<Vec<u8>>) -> Result<Reply, String> {
        if self.cookie.borrow().is_none() {
            self.login()?;
        }
        let mut reply = self.open(path, body.clone())?;
        if reply.status == 403 {
            self.login()?;
            reply = self.open(path, body)?;
        }
        if !reply.ok() {
            return Err(format!(
                "qBittorrent answered HTTP {} to {path}",
                reply.status
            ));
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use std::thread;

    fn start(password: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let calls = Arc::new(Mutex::new(vec![]));
        let seen = Arc::clone(&calls);
        thread::spawn(move || {
            let mut logins = 0;
            for mut request in server.incoming_requests() {
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let path = request.url().to_string();
                let cookie = request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv("Cookie"))
                    .map(|header| header.value.to_string())
                    .unwrap_or_default();
                seen.lock()
                    .unwrap()
                    .push(format!("{} {path} {body}", request.method()));
                if path.ends_with("/login") {
                    let accepted = body.contains(&format!("password={password}"));
                    logins += 1;
                    let session = format!("SID={logins}; path=/");
                    let header = tiny_http::Header::from_bytes("Set-Cookie", session).unwrap();
                    let text = if accepted { "Ok." } else { "Fails." };
                    let _ =
                        request.respond(tiny_http::Response::from_string(text).with_header(header));
                    continue;
                }
                let code = match (cookie.as_str(), path.as_str()) {
                    ("SID=2", "/broken") => 500,
                    ("SID=2", _) => 200,
                    _ => 403,
                };
                let _ = request
                    .respond(tiny_http::Response::from_string("{\"a\": 1}").with_status_code(code));
            }
        });
        (base, calls)
    }

    #[test]
    fn an_ended_session_logs_in_again_and_sends_the_same_call() {
        let (base, calls) = start("secret");
        let client = Client::new(&format!("{base}/"), "admin", "secret");
        client.post("/start", &[("hashes", "a|b".into())]).unwrap();
        assert_eq!(json!({"a": 1}), client.json::<Value>("/info").unwrap());
        let login = "POST /api/v2/auth/login username=admin&password=secret";
        assert_eq!(
            vec![
                login,
                "POST /start hashes=a%7Cb",
                login,
                "POST /start hashes=a%7Cb",
                "GET /info "
            ],
            *calls.lock().unwrap()
        );
        assert_eq!(
            Err("qBittorrent answered HTTP 500 to /broken".to_string()),
            client.json::<Value>("/broken")
        );
    }

    #[test]
    fn a_refused_login_names_the_variables_to_check() {
        let (base, _) = start("secret");
        let client = Client::new(&base, "admin", "wrong");
        let error = client.post("/start", &[]).unwrap_err();
        assert!(error.contains("QBITTORRENT_PASSWORD"), "{error}");
    }
}
