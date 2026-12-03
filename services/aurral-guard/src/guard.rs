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

fn move_target(body: &[u8]) -> Option<String> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let id = body["target"]["playlistId"].as_str()?.trim().to_string();
    (!id.is_empty()).then_some(id)
}

fn browser(aurral: &impl Aurral, call: &Call, id: &str, query: &str) -> Result<Reply, String> {
    let target = move_target(&call.body);
    for id in [Some(id), target.as_deref()].into_iter().flatten() {
        if !plain(id) {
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

fn owns(aurral: &impl Aurral, call: &Call, params: &Params, id: &str) -> Result<bool, String> {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for name in ["u", "p", "t", "s", "v", "c"] {
        if !params.get(name).is_empty() {
            query.append_pair(name, params.get(name));
        }
    }
    query.append_pair("f", "json");
    let url = format!("/rest/getPlaylists?{}", query.finish());
    let reply = aurral.send(&asking(call, url))?;
    let reply: Value = serde_json::from_slice(&reply.body).map_err(|error| error.to_string())?;
    let user = params.get("u").trim().to_lowercase();
    let owned = reply["subsonic-response"]["playlists"]["playlist"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|playlist| {
            playlist["id"].as_str().map(bare) == Some(bare(id))
                && playlist["owner"].as_str().map(str::to_lowercase) == Some(user.clone())
        });
    Ok(owned)
}

fn refused(format: &str) -> Reply {
    if format.eq_ignore_ascii_case("json") {
        let body = json!({"subsonic-response": {
            "status": "failed",
            "version": "1.16.1",
            "error": {"code": 50, "message": OWNER_ONLY},
        }});
        return Reply::new(200, "application/json; charset=utf-8", body.to_string());
    }
    Reply::new(
        200,
        "application/xml; charset=utf-8",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><subsonic-response xmlns="http://subsonic.org/restapi" status="failed" version="1.16.1"><error code="50" message="{OWNER_ONLY}"/></subsonic-response>"#
        ),
    )
}

fn subsonic(aurral: &impl Aurral, call: &Call, query: &str) -> Result<Reply, String> {
    let params = Params::new(query, &call.body);
    let id = params.get("playlistId");
    if id.is_empty() || owns(aurral, call, &params, id)? {
        return aurral.send(call);
    }
    Ok(refused(params.get("f")))
}

pub fn answer(aurral: &impl Aurral, call: &Call) -> Result<Reply, String> {
    let (path, query) = call.url.split_once('?').unwrap_or((&call.url, ""));
    let segments: Vec<&str> = path.split('/').collect();
    if path.contains(['%', '\\']) || segments.iter().any(|part| matches!(*part, "." | "..")) {
        return Ok(Reply::error(400, "Unknown address"));
    }
    match segments[..] {
        ["", "api", "playlists", "static-playlists", id, _, ..] => browser(aurral, call, id, query),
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
                let list = json!({"subsonic-response": {"playlists": {"playlist": [
                    {"id": "shared:mine", "owner": "theo"},
                    {"id": "shared:other", "owner": "vivien"},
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
        let login = "u=Theo&t=a&s=b&v=1.16.1&c=app";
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
            let body = format!("{login}&playlistId={id}");
            assert_eq!(
                allowed,
                changed("POST", "/rest/updatePlaylist", &body),
                "{id}"
            );
        }
    }

    #[test]
    fn an_app_creates_a_playlist() {
        assert!(changed("GET", "/rest/createPlaylist?u=theo&name=New", ""));
    }

    #[test]
    fn an_app_reads_the_refusal_in_its_own_format() {
        for (format, start) in [("json", "{"), ("xml", "<?xml")] {
            let url = format!("/rest/updatePlaylist?u=theo&playlistId=other&f={format}");
            let reply = answer(&fake(), &call("GET", &url, "")).unwrap();
            let body = String::from_utf8(reply.body).unwrap();
            assert!(body.starts_with(start) && body.contains(OWNER_ONLY));
        }
    }
}
