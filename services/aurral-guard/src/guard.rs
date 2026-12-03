use serde_json::{Value, json};

const OWNER_ONLY: &str = "Only the playlist owner can change this";

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

pub trait Aurral {
    fn send(&self, call: &Call) -> Result<Reply, String>;
}

impl Reply {
    pub fn new(status: u16, kind: &str, body: String) -> Self {
        Reply {
            status,
            headers: vec![("Content-Type".into(), kind.into())],
            body: body.into_bytes(),
        }
    }

    pub fn error(status: u16, message: &str) -> Self {
        Self::new(
            status,
            "application/json",
            json!({ "error": message }).to_string(),
        )
    }
}

struct Params {
    query: Vec<(String, String)>,
    body: Vec<(String, String)>,
}

impl Params {
    fn new(query: &str, body: &[u8]) -> Self {
        Params {
            query: form_urlencoded::parse(query.as_bytes())
                .into_owned()
                .collect(),
            body: form_urlencoded::parse(body).into_owned().collect(),
        }
    }

    fn get(&self, name: &str) -> &str {
        self.query
            .iter()
            .chain(&self.body)
            .find(|(key, _)| key == name)
            .map_or("", |(_, value)| value)
    }
}

fn plain(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
}

fn asking(call: &Call, url: String) -> Call {
    Call {
        method: "GET".into(),
        url,
        headers: call
            .headers
            .iter()
            .filter(|(name, _)| !name.to_ascii_lowercase().starts_with("content-"))
            .cloned()
            .collect(),
        body: vec![],
    }
}

fn move_target(body: &[u8]) -> Result<Option<String>, serde_json::Error> {
    let body: Value = serde_json::from_slice(body)?;
    let id = body["target"]["playlistId"].as_str().unwrap_or("").trim();
    Ok((!id.is_empty()).then(|| id.to_string()))
}

fn browser(
    aurral: &impl Aurral,
    call: &Call,
    id: &str,
    action: &str,
    query: &str,
) -> Result<Reply, String> {
    let mut ids = vec![id.to_string()];
    if action == "track-moves" {
        match move_target(&call.body) {
            Ok(target) => ids.extend(target),
            Err(_) => return Ok(Reply::error(400, "Unreadable request")),
        }
    }
    for id in ids {
        if !plain(&id) {
            return Ok(Reply::error(400, "Unknown playlist"));
        }
        let people = format!("/api/playlists/static-playlists/{id}/people?{query}");
        let reply = aurral.send(&asking(call, people))?;
        if !matches!(reply.status, 200 | 409) {
            return Ok(reply);
        }
    }
    aurral.send(call)
}

fn bare(id: &str) -> String {
    let id = id.trim().replace("%3A", ":").replace("%3a", ":");
    id.strip_prefix("shared:").unwrap_or(&id).to_string()
}

fn playlists_url(params: &Params) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for name in ["u", "p", "t", "s", "v", "c"] {
        if !params.get(name).is_empty() {
            query.append_pair(name, params.get(name));
        }
    }
    query.append_pair("f", "json");
    format!("/rest/getPlaylists?{}", query.finish())
}

fn owns(playlists: &Value, user: &str, id: &str) -> bool {
    playlists["playlist"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|playlist| {
            playlist["id"].as_str().map(bare) == Some(bare(id))
                && playlist["owner"].as_str().map(str::to_lowercase)
                    == Some(user.trim().to_lowercase())
        })
}

fn refused(asked: Reply, format: &str, code: i64, message: &str) -> Reply {
    let (kind, body) = if format.eq_ignore_ascii_case("json") {
        let body = json!({"subsonic-response": {
            "status": "failed",
            "version": "1.16.1",
            "error": {"code": code, "message": message},
        }});
        ("application/json; charset=utf-8", body.to_string())
    } else {
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><subsonic-response xmlns="http://subsonic.org/restapi" status="failed" version="1.16.1"><error code="{code}" message="{}"/></subsonic-response>"#,
            message
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('"', "&quot;")
        );
        ("application/xml; charset=utf-8", body)
    };
    let mut reply = Reply::new(200, kind, body);
    reply.headers.extend(
        asked
            .headers
            .into_iter()
            .filter(|(name, _)| name.to_ascii_lowercase().starts_with("access-control-")),
    );
    reply
}

fn form(call: &Call) -> bool {
    call.headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .all(|(_, value)| {
            let kind = value.split(';').next().unwrap_or("").trim();
            kind == "application/x-www-form-urlencoded"
        })
}

fn subsonic(aurral: &impl Aurral, call: &Call, query: &str) -> Result<Reply, String> {
    if !call.body.is_empty() && !form(call) {
        return Ok(Reply::error(400, "Unreadable request"));
    }
    let params = Params::new(query, &call.body);
    let id = params.get("playlistId");
    if id.is_empty() {
        return aurral.send(call);
    }
    let asked = aurral.send(&asking(call, playlists_url(&params)))?;
    let reply: Value = serde_json::from_slice(&asked.body).map_err(|error| error.to_string())?;
    let reply = &reply["subsonic-response"];
    if owns(&reply["playlists"], params.get("u"), id) {
        return aurral.send(call);
    }
    let error = &reply["error"];
    let code = error["code"].as_i64().unwrap_or(50);
    let message = error["message"].as_str().unwrap_or(OWNER_ONLY);
    Ok(refused(asked, params.get("f"), code, message))
}

pub fn answer(aurral: &impl Aurral, call: &Call) -> Result<Reply, String> {
    let (path, query) = call.url.split_once('?').unwrap_or((&call.url, ""));
    let segments: Vec<&str> = path.split('/').collect();
    if call.url.contains('#')
        || path.contains(['%', '\\'])
        || segments.iter().any(|part| matches!(*part, "." | ".."))
    {
        return Ok(Reply::error(400, "Unknown address"));
    }
    if call.method == "OPTIONS" {
        return aurral.send(&Call {
            url: path.into(),
            body: vec![],
            ..call.clone()
        });
    }
    match segments[..] {
        ["", "api", "playlists", "static-playlists", id, action, ..] => {
            browser(aurral, call, id, action, query)
        }
        ["", "rest", _] => subsonic(aurral, call, query),
        _ => Ok(Reply::error(400, "Unknown address")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        owned: &'static str,
        sent: RefCell<Vec<Call>>,
    }

    impl Aurral for Fake {
        fn send(&self, call: &Call) -> Result<Reply, String> {
            self.sent.borrow_mut().push(call.clone());
            if call.url.starts_with("/rest/getPlaylists") {
                if call.url.contains("t=wrong") {
                    let error = json!({"subsonic-response": {"error": {"code": 41, "message": "Token authentication failed"}}});
                    return Ok(Reply::new(200, "application/json", error.to_string()));
                }
                let list = json!({"subsonic-response": {"playlists": {"playlist": [
                    {"id": "shared:mine", "owner": "renee"},
                    {"id": "shared:other", "owner": "vera"},
                ]}}});
                return Ok(Reply::new(200, "application/json", list.to_string()));
            }
            if call.url.contains("/people?") {
                return Ok(if call.url.contains(self.owned) {
                    Reply::new(200, "application/json", "{}".into())
                } else {
                    Reply::error(403, OWNER_ONLY)
                });
            }
            Ok(Reply::new(200, "text/plain", "changed".into()))
        }
    }

    fn fake() -> Fake {
        Fake {
            owned: "/mine/",
            sent: RefCell::new(vec![]),
        }
    }

    fn call(method: &str, url: &str, body: &str) -> Call {
        Call {
            method: method.into(),
            url: url.into(),
            headers: vec![
                ("Authorization".into(), "Bearer session".into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: body.into(),
        }
    }

    fn changed(method: &str, url: &str, body: &str) -> bool {
        answer(&fake(), &call(method, url, body)).unwrap().body == b"changed"
    }

    const API: &str = "/api/playlists/static-playlists";

    #[test]
    fn an_owner_changes_the_tracks_of_their_playlist() {
        let fake = fake();
        let edit = call("POST", &format!("{API}/mine/tracks?x=1"), "{}");
        assert_eq!(b"changed".to_vec(), answer(&fake, &edit).unwrap().body);
        let sent = fake.sent.borrow();
        assert_eq!(format!("{API}/mine/people?x=1"), sent[0].url);
        assert_eq!(
            vec![("Authorization".to_string(), "Bearer session".to_string())],
            sent[0].headers
        );
        assert_eq!(edit, sent[1]);
    }

    #[test]
    fn nobody_else_changes_them() {
        for (method, rest) in [
            ("POST", "tracks"),
            ("POST", "track-removals"),
            ("POST", "track-moves"),
            ("PUT", "track-order"),
            ("DELETE", "tracks/1"),
            ("POST", "tracks/1/research"),
        ] {
            let fake = fake();
            let edit = call(method, &format!("{API}/other/{rest}"), "{}");
            assert_eq!(403, answer(&fake, &edit).unwrap().status, "{rest}");
            assert_eq!(1, fake.sent.borrow().len(), "{rest}");
        }
    }

    #[test]
    fn a_track_moves_only_to_a_playlist_of_the_same_owner() {
        let url = format!("{API}/mine/track-moves");
        assert!(changed("POST", &url, r#"{"target":{"name":"New"}}"#));
        assert!(changed("POST", &url, r#"{"target":{"playlistId":"mine"}}"#));
        assert!(!changed(
            "POST",
            &url,
            r#"{"target":{"playlistId":" other "}}"#
        ));
    }

    #[test]
    fn an_address_that_could_hide_another_playlist_is_refused() {
        for url in [
            format!("{API}/mine/tracks/../../other/tracks"),
            format!("{API}/mine/tracks/%2e%2e/%2e%2e/other/tracks"),
            format!("{API}/mine/tracks\\..\\..\\other\\tracks"),
            "/api/settings".to_string(),
        ] {
            assert!(!changed("POST", &url, "{}"), "{url}");
        }
    }

    #[test]
    fn an_app_changes_only_the_playlists_of_its_user() {
        let login = "u=Renee&t=a&s=b&v=1.16.1&c=app";
        for (id, allowed) in [
            ("shared%3Amine", true),
            ("shared%253Amine", true),
            ("mine", true),
            ("shared%3Aother", false),
            ("other", false),
            ("unknown", false),
        ] {
            for method in ["updatePlaylist.view", "createPlaylist"] {
                let url = format!("/rest/{method}?{login}&playlistId={id}&songId=1");
                assert_eq!(allowed, changed("GET", &url, ""), "{method} {id}");
            }
            let edit = posted("application/x-www-form-urlencoded", id);
            let reply = answer(&fake(), &edit).unwrap();
            assert_eq!(allowed, reply.body == b"changed", "{id}");
        }
    }

    fn posted(kind: &str, id: &str) -> Call {
        let mut edit = call(
            "POST",
            "/rest/updatePlaylist",
            &format!("u=renee&playlistId={id}"),
        );
        edit.headers = vec![("Content-Type".into(), kind.into())];
        edit
    }

    #[test]
    fn a_request_aurral_would_read_otherwise_is_refused() {
        let multipart = "multipart/form-data; boundary=X; a=application/x-www-form-urlencoded";
        let reply = answer(&fake(), &posted(multipart, "mine")).unwrap();
        assert_eq!(400, reply.status);
        assert!(!changed(
            "GET",
            "/rest/updatePlaylist?u=renee#&playlistId=mine",
            ""
        ));
        assert!(!changed(
            "POST",
            &format!("{API}/mine/track-moves"),
            r#"{"target":{"playlistId":"other"},"x":1e999}"#
        ));
    }

    #[test]
    fn a_preflight_reaches_aurral_without_its_parameters() {
        let fake = fake();
        let edit = call("OPTIONS", "/rest/updatePlaylist?playlistId=other", "x");
        answer(&fake, &edit).unwrap();
        let sent = fake.sent.borrow();
        assert_eq!("/rest/updatePlaylist", sent[0].url);
        assert!(sent[0].body.is_empty());
    }

    #[test]
    fn a_wrong_password_is_told_as_such() {
        let url = "/rest/updatePlaylist?u=renee&t=wrong&s=b&playlistId=mine";
        let reply = answer(&fake(), &call("GET", url, "")).unwrap();
        assert!(
            String::from_utf8(reply.body)
                .unwrap()
                .contains("code=\"41\"")
        );
    }

    #[test]
    fn an_app_creates_a_playlist() {
        assert!(changed("GET", "/rest/createPlaylist?u=renee&name=New", ""));
    }

    #[test]
    fn an_app_reads_the_refusal_in_its_own_format() {
        for (format, start) in [("json", "{"), ("xml", "<?xml")] {
            let url = format!("/rest/updatePlaylist?u=renee&playlistId=other&f={format}");
            let reply = answer(&fake(), &call("GET", &url, "")).unwrap();
            let body = String::from_utf8(reply.body).unwrap();
            assert!(body.starts_with(start) && body.contains(OWNER_ONLY));
        }
    }
}
