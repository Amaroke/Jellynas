use common::http;
use common::trash::{Answer, POSTED, preferences};
use serde_json::{Value, json};

pub struct Jellyfin {
    agent: ureq::Agent,
    url: String,
    authorization: String,
}

impl Jellyfin {
    pub fn new(url: &str, key: &str) -> Jellyfin {
        Jellyfin {
            agent: http::agent(30),
            url: url.trim_end_matches('/').into(),
            authorization: format!("MediaBrowser Token=\"{key}\""),
        }
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
        let url = format!("{}{path}", self.url);
        let headers = [("Authorization", self.authorization.as_str())];
        let reply = http::send_json(&self.agent, method, &url, &headers, body)
            .map_err(|error| format!("Jellyfin is unreachable: {error}"))?;
        if !reply.ok() {
            return Err(format!("Jellyfin answered HTTP {}", reply.status));
        }
        Ok(reply.json_or_text())
    }

    pub fn answer(&self, answer: Answer, target: &str) -> Result<(), String> {
        let users = self.call("GET", "/Users", None)?;
        let admin = users
            .as_array()
            .into_iter()
            .flatten()
            .find(|user| user["Policy"]["IsAdministrator"] == json!(true))
            .and_then(|user| user["Id"].as_str())
            .ok_or("Jellyfin has no Admin to decide on the trash")?;
        let path = preferences(admin);
        let mut prefs = self.call("GET", &path, None)?;
        let custom = prefs["CustomPrefs"]
            .as_object_mut()
            .filter(|custom| custom.contains_key(&format!("{POSTED}{target}")))
            .ok_or("this title is no longer proposed")?;
        custom.remove(&format!("{}{target}", answer.opposite().mark()));
        custom.insert(format!("{}{target}", answer.mark()), json!("yes"));
        self.call("POST", &path, Some(&prefs)).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::trash::{APPROVED, DECLINED, POSTED, preferences};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use std::thread;
    use tiny_http::{Method, Response, Server};

    const MOVIE: &str = "0123456789abcdef0123456789abcdef";

    fn jellyfin(prefs: Value) -> (Jellyfin, Arc<Mutex<Vec<Value>>>) {
        let server = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr());
        let saved = Arc::new(Mutex::new(vec![]));
        let kept = Arc::clone(&saved);
        thread::spawn(move || {
            for mut request in server.incoming_requests() {
                let page = match request.url() {
                    "/Users" => json!([
                        {"Id": "friend", "Policy": {"IsAdministrator": false}},
                        {"Id": "admin", "Policy": {"IsAdministrator": true}}
                    ]),
                    url if url == preferences("admin") => prefs.clone(),
                    _ => {
                        let _ = request.respond(Response::empty(404));
                        continue;
                    }
                };
                if *request.method() == Method::Post {
                    let body = serde_json::from_reader(request.as_reader()).unwrap();
                    kept.lock().unwrap().push(body);
                }
                let _ = request.respond(Response::from_string(page.to_string()));
            }
        });
        (Jellyfin::new(&url, "key"), saved)
    }

    fn mark(prefix: &str) -> String {
        format!("{prefix}{MOVIE}")
    }

    #[test]
    fn an_answer_is_kept_on_the_admin_and_replaces_the_opposite_one() {
        for (answer, opposite) in [(Answer::Approve, DECLINED), (Answer::Decline, APPROVED)] {
            let mut custom = json!({"kept": "yes"});
            custom[mark(POSTED)] = json!("77");
            custom[mark(opposite)] = json!("Heat");
            let (jellyfin, saved) = jellyfin(json!({"Id": "x", "CustomPrefs": custom}));
            assert_eq!(Ok(()), jellyfin.answer(answer, MOVIE));
            let saved = saved.lock().unwrap();
            assert_eq!(1, saved.len());
            assert_eq!(json!("x"), saved[0]["Id"]);
            let custom = &saved[0]["CustomPrefs"];
            assert_eq!(json!("yes"), custom["kept"]);
            assert!(custom[mark(answer.mark())].is_string());
            assert!(custom.get(mark(opposite)).is_none());
        }
    }

    #[test]
    fn a_title_no_longer_proposed_is_not_answered() {
        let (jellyfin, saved) = jellyfin(json!({"CustomPrefs": {}}));
        assert!(jellyfin.answer(Answer::Approve, MOVIE).is_err());
        assert!(saved.lock().unwrap().is_empty());
    }
}
