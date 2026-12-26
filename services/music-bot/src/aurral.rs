use crate::matching::same;
use crate::player::{Source, Track};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::Value;
use std::time::Duration;

const LIMIT: u64 = 64 * 1024 * 1024;
const PAGE: usize = 500;
const CANDIDATES: &str = "100";
const COVER_SIZE: &str = "300";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Artist,
    Album,
    Playlist,
    Song,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Artist => "artist",
            Kind::Album => "album",
            Kind::Playlist => "playlist",
            Kind::Song => "track",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Artist => "Artiste",
            Kind::Album => "Album",
            Kind::Playlist => "Playlist",
            Kind::Song => "Titre",
        }
    }

    pub fn noun(self) -> String {
        let ending = if self == Kind::Playlist { "e" } else { "" };
        format!("un{ending} {}", self.label().to_lowercase())
    }

    pub fn of(id: &str) -> Option<Kind> {
        match id.split_once(':').filter(|_| !id.contains(' '))?.0 {
            "artist" => Some(Kind::Artist),
            "album" => Some(Kind::Album),
            "shared" | "flow" => Some(Kind::Playlist),
            "song" => Some(Kind::Song),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: String,
    pub name: String,
    pub label: String,
}

#[derive(Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub tracks: Vec<Track>,
}

pub struct Aurral {
    url: String,
    username: String,
    password: String,
    agent: ureq::Agent,
}

pub fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}

pub fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn track(song: &Value) -> Track {
    Track {
        title: text(song, "title"),
        artist: text(song, "artist"),
        album: text(song, "album"),
        source: Source::Aurral {
            id: text(song, "id"),
            cover: text(song, "coverArt"),
        },
    }
}

fn hit(kind: Kind, item: &Value) -> Hit {
    let name = text(item, if kind == Kind::Song { "title" } else { "name" });
    let by = text(
        item,
        if kind == Kind::Playlist {
            "owner"
        } else {
            "artist"
        },
    );
    let label = if by.is_empty() {
        name.clone()
    } else {
        format!("{name}, {by}")
    };
    Hit {
        id: text(item, "id"),
        name,
        label,
    }
}

impl Aurral {
    pub fn new(url: &str, username: &str, password: &str) -> Aurral {
        Aurral {
            url: url.trim_end_matches('/').into(),
            username: username.into(),
            password: password.into(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(60)))
                .build()
                .into(),
        }
    }

    fn send(
        &self,
        method: &str,
        params: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>, String> {
        let form = [
            ("v", "1.16.1"),
            ("c", "music-bot"),
            ("f", "json"),
            ("u", &self.username),
            ("p", &self.password),
        ];
        self.agent
            .post(format!("{}/rest/{method}", self.url))
            .send_form(form.into_iter().chain(params.iter().copied()))
            .map_err(|error| format!("Aurral did not answer {method}: {error}"))
    }

    fn call(&self, method: &str, params: &[(&str, &str)]) -> Result<Value, String> {
        let mut reply: Value = self
            .send(method, params)?
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_json()
            .map_err(|error| format!("Aurral gave no JSON to {method}: {error}"))?;
        let reply = reply["subsonic-response"].take();
        if reply["status"] == "ok" {
            Ok(reply)
        } else {
            Err(format!(
                "Aurral refused {method}: {}",
                text(&reply["error"], "message")
            ))
        }
    }

    pub fn api(&self, path: &str) -> Result<Value, String> {
        let login = BASE64_STANDARD.encode(format!("{}:{}", self.username, self.password));
        self.agent
            .get(format!("{}/api{path}", self.url))
            .header("Authorization", format!("Basic {login}"))
            .call()
            .and_then(|mut reply| reply.body_mut().with_config().limit(LIMIT).read_json())
            .map_err(|error| format!("Aurral did not answer {path}: {error}"))
    }

    fn playlists(&self, query: &str, count: usize) -> Result<Vec<Hit>, String> {
        let reply = self.call("getPlaylists", &[])?;
        let query = query.to_lowercase();
        Ok(items(&reply["playlists"], "playlist")
            .iter()
            .map(|item| hit(Kind::Playlist, item))
            .filter(|hit| hit.name.to_lowercase().contains(&query))
            .take(count)
            .collect())
    }

    pub fn search(&self, query: &str, wanted: &[(Kind, usize)]) -> Result<Vec<Hit>, String> {
        let count = |kind| {
            let found = wanted.iter().find(|(other, _)| *other == kind);
            found.map_or(0, |(_, count)| *count).to_string()
        };
        let reply = if wanted.iter().any(|(kind, _)| *kind != Kind::Playlist) {
            self.call(
                "search3",
                &[
                    ("query", query),
                    ("artistCount", &count(Kind::Artist)),
                    ("albumCount", &count(Kind::Album)),
                    ("songCount", &count(Kind::Song)),
                ],
            )?
        } else {
            Value::Null
        };
        let mut hits = vec![];
        for &(kind, count) in wanted {
            let key = match kind {
                Kind::Playlist => {
                    hits.extend(self.playlists(query, count)?);
                    continue;
                }
                Kind::Artist => "artist",
                Kind::Album => "album",
                Kind::Song => "song",
            };
            let found = items(&reply["searchResult3"], key);
            hits.extend(found.iter().map(|item| hit(kind, item)));
        }
        Ok(hits)
    }

    pub fn open(&self, kind: Kind, wanted: &str) -> Result<Option<Found>, String> {
        if Kind::of(wanted) == Some(kind) {
            return self.tracks(kind, wanted).map(Some);
        }
        let hits = self.search(wanted, &[(kind, 25)])?;
        let best = hits
            .iter()
            .find(|hit| hit.name.to_lowercase() == wanted.to_lowercase())
            .or(hits.first());
        best.map(|hit| self.tracks(kind, &hit.id)).transpose()
    }

    pub fn tracks(&self, kind: Kind, id: &str) -> Result<Found, String> {
        let id = [("id", id)];
        Ok(match kind {
            Kind::Song => {
                let track = track(&self.call("getSong", &id)?["song"]);
                Found {
                    name: track.label(),
                    tracks: vec![track],
                }
            }
            Kind::Playlist => {
                let playlist = self.call("getPlaylist", &id)?["playlist"].take();
                Found {
                    name: text(&playlist, "name"),
                    tracks: items(&playlist, "entry").iter().map(track).collect(),
                }
            }
            Kind::Album => {
                let album = self.call("getAlbum", &id)?["album"].take();
                let mut songs = items(&album, "song").to_vec();
                songs.sort_by_key(|song| (song["discNumber"].as_u64(), song["track"].as_u64()));
                Found {
                    name: text(&album, "name"),
                    tracks: songs.iter().map(track).collect(),
                }
            }
            Kind::Artist => {
                let artist = self.call("getArtist", &id)?["artist"].take();
                let mut tracks = vec![];
                for album in items(&artist, "album") {
                    tracks.extend(self.tracks(Kind::Album, &text(album, "id"))?.tracks);
                }
                Found {
                    name: text(&artist, "name"),
                    tracks,
                }
            }
        })
    }

    pub fn library(&self) -> Result<Vec<Track>, String> {
        let mut tracks = vec![];
        loop {
            let reply = self.call(
                "search3",
                &[
                    ("query", ""),
                    ("artistCount", "0"),
                    ("albumCount", "0"),
                    ("songCount", &PAGE.to_string()),
                    ("songOffset", &tracks.len().to_string()),
                ],
            )?;
            let songs = items(&reply["searchResult3"], "song");
            tracks.extend(songs.iter().map(track));
            if songs.len() < PAGE {
                return Ok(tracks);
            }
        }
    }

    pub fn find(&self, wanted: &Track) -> Result<Option<Track>, String> {
        let query = crate::matching::plain(&wanted.title);
        if query.trim().is_empty() {
            return Ok(None);
        }
        let reply = self.call(
            "search3",
            &[
                ("query", &query),
                ("artistCount", "0"),
                ("albumCount", "0"),
                ("songCount", CANDIDATES),
            ],
        )?;
        Ok(items(&reply["searchResult3"], "song")
            .iter()
            .map(track)
            .find(|song| same(wanted, song)))
    }

    pub fn stream(&self, id: &str) -> Result<String, String> {
        let salt = format!("{:016x}", fastrand::u64(..));
        let token = format!("{:x}", md5::compute(format!("{}{salt}", self.password)));
        reqwest::Url::parse_with_params(
            &format!("{}/rest/stream", self.url),
            [
                ("v", "1.16.1"),
                ("c", "music-bot"),
                ("u", &self.username),
                ("t", &token),
                ("s", &salt),
                ("id", id),
                ("format", "flac"),
            ],
        )
        .map(String::from)
        .map_err(|error| error.to_string())
    }

    pub fn cover(&self, id: &str) -> Result<Option<(String, Vec<u8>)>, String> {
        let mut reply = match self.send("getCoverArt", &[("id", id), ("size", COVER_SIZE)]) {
            Ok(reply) => reply,
            Err(error) if error.ends_with("404") => return Ok(None),
            Err(error) => return Err(error),
        };
        let Some(format) = reply
            .headers()
            .get("content-type")
            .and_then(|kind| kind.to_str().ok()?.strip_prefix("image/"))
            .map(String::from)
        else {
            return Ok(None);
        };
        let image = reply
            .body_mut()
            .read_to_vec()
            .map_err(|error| error.to_string())?;
        Ok(Some((format!("cover.{format}"), image)))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::thread;

    pub type Queries = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

    pub fn serve(
        reply: impl Fn(&str, &HashMap<String, String>) -> Option<(String, Vec<u8>)> + Send + 'static,
    ) -> (String, Queries) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr());
        let queries = Queries::default();
        let seen = queries.clone();
        thread::spawn(move || {
            for mut request in server.incoming_requests() {
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let joint = if request.url().contains('?') {
                    '&'
                } else {
                    '?'
                };
                let target = format!("http://x{}{joint}{body}", request.url());
                let target = reqwest::Url::parse(&target).unwrap();
                let query: HashMap<String, String> = target.query_pairs().into_owned().collect();
                let path = target.path().to_string();
                let answer = reply(&path, &query);
                seen.lock().unwrap().push((path, query));
                let response = match answer {
                    Some((kind, data)) => tiny_http::Response::from_data(data)
                        .with_header(tiny_http::Header::from_bytes("Content-Type", kind).unwrap()),
                    None => tiny_http::Response::from_data(vec![]).with_status_code(404),
                };
                let _ = request.respond(response);
            }
        });
        (url, queries)
    }

    pub fn json(value: Value) -> Option<(String, Vec<u8>)> {
        Some(("application/json".into(), value.to_string().into_bytes()))
    }

    pub fn ok(mut value: Value) -> Option<(String, Vec<u8>)> {
        value["status"] = "ok".into();
        json(json!({"subsonic-response": value}))
    }

    pub fn song(number: usize) -> Value {
        json!({
            "id": format!("song:{number}"),
            "title": format!("Song {number}"),
            "artist": "Artist",
            "album": "Album",
            "coverArt": "album:1",
            "track": number,
        })
    }

    fn aurral(
        reply: impl Fn(&str, &HashMap<String, String>) -> Option<(String, Vec<u8>)> + Send + 'static,
    ) -> (Aurral, Queries) {
        let (url, queries) = serve(reply);
        (Aurral::new(&url, "music-bot", "secret"), queries)
    }

    fn titles(tracks: &[Track]) -> Vec<&str> {
        tracks.iter().map(|track| track.title.as_str()).collect()
    }

    #[test]
    fn only_an_id_names_its_kind() {
        assert_eq!(Some(Kind::Playlist), Kind::of("flow:2"));
        assert_eq!(None, Kind::of("album: Discovery"));
        assert_eq!(None, Kind::of("album"));
    }

    #[test]
    fn a_search_asks_one_kind_and_signs_in() {
        let (aurral, queries) = aurral(|_, _| {
            ok(json!({"searchResult3": {"album": [
                {"id": "album:1", "name": "Discovery", "artist": "Daft Punk"}
            ]}}))
        });
        let hits = aurral.search("disco", &[(Kind::Album, 25)]).unwrap();
        assert_eq!("Discovery, Daft Punk", hits[0].label);
        let (path, query) = queries.lock().unwrap()[0].clone();
        assert_eq!("/rest/search3", path);
        for (key, value) in [
            ("u", "music-bot"),
            ("p", "secret"),
            ("query", "disco"),
            ("albumCount", "25"),
            ("artistCount", "0"),
            ("songCount", "0"),
        ] {
            assert_eq!(value, query[key], "{key}");
        }
    }

    #[test]
    fn playlists_and_flows_are_found_by_a_part_of_their_name() {
        let (aurral, _) = aurral(|_, _| {
            ok(json!({"playlists": {"playlist": [
                {"id": "shared:1", "name": "Party", "owner": "alice"},
                {"id": "flow:2", "name": "Party flow"},
                {"id": "shared:3", "name": "Sleep"}
            ]}}))
        });
        let hits = aurral.search("PART", &[(Kind::Playlist, 25)]).unwrap();
        let labels: Vec<&str> = hits.iter().map(|hit| hit.label.as_str()).collect();
        assert_eq!(vec!["Party, alice", "Party flow"], labels);
    }

    #[test]
    fn album_tracks_come_in_disc_and_track_order() {
        let (aurral, _) = aurral(|_, _| {
            let mut last = song(1);
            last["discNumber"] = 2.into();
            let mut songs = vec![last];
            for number in [3, 2] {
                let mut found = song(number);
                found["discNumber"] = 1.into();
                songs.push(found);
            }
            ok(json!({"album": {"name": "Discovery", "song": songs}}))
        });
        let found = aurral.open(Kind::Album, "album:1").unwrap().unwrap();
        assert_eq!("Discovery", found.name);
        assert_eq!(vec!["Song 2", "Song 3", "Song 1"], titles(&found.tracks));
    }

    #[test]
    fn an_artist_gives_the_tracks_of_every_album() {
        let (aurral, _) = aurral(|path, query| match path {
            "/rest/getArtist" => ok(json!({"artist": {"name": "Daft Punk", "album": [
                {"id": "album:1"}, {"id": "album:2"}
            ]}})),
            _ => {
                let number = query["id"].strip_prefix("album:")?.parse().ok()?;
                ok(json!({"album": {"song": [song(number)]}}))
            }
        });
        let found = aurral.open(Kind::Artist, "artist:1").unwrap().unwrap();
        assert_eq!(vec!["Song 1", "Song 2"], titles(&found.tracks));
    }

    #[test]
    fn typed_text_opens_the_exact_name_first() {
        let (aurral, queries) = aurral(|path, _| match path {
            "/rest/getPlaylists" => ok(json!({"playlists": {"playlist": [
                {"id": "shared:1", "name": "Party hard"},
                {"id": "shared:2", "name": "Party"}
            ]}})),
            _ => ok(json!({"playlist": {"name": "Party", "entry": [song(1)]}})),
        });
        let found = aurral.open(Kind::Playlist, "party").unwrap().unwrap();
        assert_eq!(1, found.tracks.len());
        assert_eq!("shared:2", queries.lock().unwrap()[1].1["id"]);
        assert_eq!(None, aurral.open(Kind::Playlist, "jazz").unwrap());
    }

    #[test]
    fn the_library_is_read_page_after_page() {
        let (aurral, _) = aurral(|_, query| {
            let offset: usize = query["songOffset"].parse().ok()?;
            let songs: Vec<Value> = (offset..(offset + PAGE).min(700)).map(song).collect();
            ok(json!({"searchResult3": {"song": songs}}))
        });
        let tracks = aurral.library().unwrap();
        assert_eq!(700, tracks.len());
        assert_eq!("Artist - Song 699", tracks[699].label());
    }

    #[test]
    fn a_track_is_found_by_its_title_and_artist() {
        let (aurral, _) = aurral(|_, _| {
            let mut other = song(1);
            other["artist"] = "Someone else".into();
            ok(json!({"searchResult3": {"song": [other, song(1)]}}))
        });
        let mut wanted = track(&song(1));
        wanted.source = Source::Unknown;
        assert_eq!(Some(track(&song(1))), aurral.find(&wanted).unwrap());
        wanted.artist = "Nobody".into();
        assert_eq!(None, aurral.find(&wanted).unwrap());
    }

    #[test]
    fn a_refusal_of_aurral_is_an_error() {
        let (aurral, _) = aurral(|_, _| {
            json(json!({"subsonic-response": {
                "status": "failed", "error": {"code": 40, "message": "Wrong username or password"}
            }}))
        });
        let error = aurral.library().unwrap_err();
        assert!(error.ends_with("Wrong username or password"), "{error}");
    }

    #[test]
    fn the_stream_hides_the_password() {
        let url = Aurral::new("http://aurral/", "music-bot", "secret")
            .stream("song:recording:1")
            .unwrap();
        assert!(url.starts_with("http://aurral/rest/stream?"));
        assert!(url.contains("id=song%3Arecording%3A1"));
        assert!(!url.contains("secret"));
    }

    #[test]
    fn a_track_without_a_cover_has_none() {
        let (aurral, _) = aurral(|_, query| {
            (query["id"] == "album:1").then(|| ("image/webp".into(), b"image".to_vec()))
        });
        assert_eq!(
            Some(("cover.webp".into(), b"image".to_vec())),
            aurral.cover("album:1").unwrap()
        );
        assert_eq!(None, aurral.cover("album:2").unwrap());
    }
}
