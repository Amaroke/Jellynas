use crate::aurral::{Aurral, Found, Kind, items, text};
use crate::player::{Source, Track};
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

const LIMIT: u64 = 16 * 1024 * 1024;
const PAGE: usize = 1000;
pub const POPULAR: usize = 50;
const REFUSAL: &str = "Le bot musique lit les liens YouTube, Spotify, Deezer et Aurral vers un titre, un album, une playlist ou un artiste.";

static SPOTIFY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).expect("valid regex")
});
static SPOTIFY_TARGET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https://open\.spotify\.com/(intl-\w+/)?(track|album|playlist|artist)/\w+")
        .expect("valid regex")
});

#[derive(Debug, PartialEq)]
pub enum Link {
    Video(String),
    VideoList(String),
    Channel(String),
    Spotify(Kind, String),
    Deezer(Kind, String),
    Short(String),
    Artist(String),
    Album {
        reference: String,
        track: Option<String>,
    },
    Playlist(String),
}

impl Link {
    pub fn kind(&self) -> Option<Kind> {
        match self {
            Link::Video(_) | Link::Album { track: Some(_), .. } => Some(Kind::Song),
            Link::VideoList(id) if id.starts_with("OLAK5uy_") || id.starts_with("MPREb_") => {
                Some(Kind::Album)
            }
            Link::Album { track: None, .. } => Some(Kind::Album),
            Link::VideoList(_) | Link::Playlist(_) => Some(Kind::Playlist),
            Link::Channel(_) | Link::Artist(_) => Some(Kind::Artist),
            Link::Spotify(kind, _) | Link::Deezer(kind, _) => Some(*kind),
            Link::Short(_) => None,
        }
    }
}

pub fn is_link(text: &str) -> bool {
    let text = text.trim_start_matches('<');
    text.starts_with("https://") || text.starts_with("http://")
}

fn plain(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

fn kind(name: &str) -> Option<Kind> {
    [Kind::Song, Kind::Album, Kind::Playlist, Kind::Artist]
        .into_iter()
        .find(|kind| kind.name() == name)
}

fn handle(name: &str) -> bool {
    name.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.%@".contains(&byte))
}

fn youtube(path: &[&str], video: Option<String>, list: Option<String>) -> Option<Link> {
    let video = match path {
        ["playlist"] => return list.map(Link::VideoList),
        ["browse", id] if id.starts_with("MPREb_") && plain(id) => {
            return Some(Link::VideoList(id.to_string()));
        }
        ["browse", id] if id.starts_with("UC") && plain(id) => {
            return Some(Link::Channel(format!("channel/{id}")));
        }
        [root @ ("channel" | "c" | "user"), name, ..] if handle(name) => {
            return Some(Link::Channel(format!("{root}/{name}")));
        }
        [name, ..] if name.starts_with('@') && handle(name) => {
            return Some(Link::Channel(name.to_string()));
        }
        ["watch"] => video,
        ["shorts" | "live", id] => Some(id.to_string()),
        _ => None,
    };
    video.filter(|id| plain(id)).map(Link::Video)
}

fn read(link: &str, domain: &str, whole: bool) -> Option<Link> {
    let url = Url::parse(link.trim_matches(['<', '>'])).ok()?;
    let host = url.host_str()?;
    let mut path: Vec<&str> = url
        .path_segments()?
        .filter(|part| !part.is_empty())
        .collect();
    let param = |name: &str| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    };
    if [format!("aurral.{domain}"), format!("aurral.lan.{domain}")].contains(&host.into()) {
        return match path[..] {
            ["album", reference] | ["library", "album", reference] if plain(reference) => {
                Some(Link::Album {
                    reference: reference.into(),
                    track: param("track").filter(|track| !whole && !track.is_empty()),
                })
            }
            ["library", "playlists", id] if plain(id) => {
                Some(Link::Playlist(format!("shared:{id}")))
            }
            ["library", "artist", id] | ["artist", id] if plain(id) => {
                Some(Link::Artist(id.into()))
            }
            ["flows", id] if plain(id) => Some(Link::Playlist(format!("flow:{id}"))),
            ["discover", "playlists", "deezer", id] if plain(id) => {
                Some(Link::Deezer(Kind::Playlist, id.into()))
            }
            _ => None,
        };
    }
    match host {
        "youtu.be" | "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            let list = param("list").filter(|id| plain(id));
            let mix = |id: &String| id.starts_with("RD") && !id.starts_with("RDCLAK5uy_");
            if whole && let Some(list) = list.clone().filter(|id| !mix(id)) {
                return Some(Link::VideoList(list));
            }
            if host == "youtu.be" {
                return youtube(&["watch"], path.first().map(|id| id.to_string()), None);
            }
            youtube(&path, param("v"), list)
        }
        "open.spotify.com" | "www.deezer.com" | "deezer.com" => {
            if path.len() == 3 {
                path.remove(0);
            }
            let [name, id] = path[..] else { return None };
            let kind = kind(name).filter(|_| plain(id))?;
            Some(if host == "open.spotify.com" {
                Link::Spotify(kind, id.into())
            } else {
                Link::Deezer(kind, id.into())
            })
        }
        "link.deezer.com" | "deezer.page.link" | "spotify.link" | "spotify.app.link" => {
            Some(Link::Short(format!("https://{host}{}", url.path())))
        }
        _ => None,
    }
}

pub fn parse(link: &str, domain: &str, whole: bool) -> Result<Link, String> {
    read(link, domain, whole).ok_or_else(|| REFUSAL.into())
}

fn track(artist: String, title: String, album: &str) -> Track {
    Track {
        title,
        artist,
        album: album.into(),
        source: Source::Unknown,
    }
}

fn names(list: &[Value]) -> String {
    let names: Vec<String> = list.iter().map(|item| text(item, "name")).collect();
    names.join(", ")
}

pub struct Links {
    aurral: Arc<Aurral>,
    agent: ureq::Agent,
    spotify: String,
    deezer: String,
}

impl Links {
    pub fn new(aurral: Arc<Aurral>) -> Links {
        Links {
            aurral,
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(30)))
                .build()
                .into(),
            spotify: "https://open.spotify.com".into(),
            deezer: "https://api.deezer.com".into(),
        }
    }

    fn page(&self, url: &str) -> Result<String, String> {
        self.agent
            .get(url)
            .header("User-Agent", "Mozilla/5.0")
            .call()
            .and_then(|mut reply| reply.body_mut().with_config().limit(LIMIT).read_to_string())
            .map_err(|error| format!("{url} did not answer: {error}"))
    }

    pub fn target(&self, short: &str) -> Result<String, String> {
        if short.starts_with("https://spotify.") {
            return SPOTIFY_TARGET
                .find(&self.page(short)?)
                .map(|target| target.as_str().into())
                .ok_or_else(|| format!("{short} leads to no music"));
        }
        let reply = self
            .agent
            .get(short)
            .config()
            .max_redirects(0)
            .max_redirects_will_error(false)
            .build()
            .call()
            .map_err(|error| error.to_string())?;
        reply
            .headers()
            .get("location")
            .and_then(|target| target.to_str().ok())
            .map(String::from)
            .ok_or_else(|| format!("{short} leads nowhere"))
    }

    pub fn open(&self, link: Link) -> Result<Found, String> {
        match link {
            Link::Video(_) | Link::VideoList(_) | Link::Channel(_) => {
                Err("YouTube links open with yt-dlp".into())
            }
            Link::Short(url) => Err(format!("{url} leads to another short link")),
            Link::Spotify(kind, id) => self.spotify(kind, &id),
            Link::Deezer(kind, id) => self.deezer(kind, &id),
            Link::Artist(reference) => self.artist(&reference),
            Link::Album { reference, track } => self.album(&reference, track.as_deref()),
            Link::Playlist(id) => self
                .aurral
                .open(Kind::Playlist, &id)?
                .ok_or_else(|| "Aurral has no such playlist".into()),
        }
    }

    fn spotify(&self, kind: Kind, id: &str) -> Result<Found, String> {
        let page = self.page(&format!("{}/embed/{}/{id}", self.spotify, kind.name()))?;
        let data: Value = SPOTIFY
            .captures(&page)
            .and_then(|found| serde_json::from_str(&found[1]).ok())
            .ok_or("Spotify changed its pages")?;
        let entity = &data["props"]["pageProps"]["state"]["data"]["entity"];
        let name = text(entity, "name");
        if name.is_empty() {
            return Err("Spotify does not share this link".into());
        }
        let tracks = if kind == Kind::Song {
            vec![track(names(items(entity, "artists")), name.clone(), "")]
        } else {
            let album = if kind == Kind::Album {
                name.as_str()
            } else {
                ""
            };
            items(entity, "trackList")
                .iter()
                .map(|item| {
                    let artists = text(item, "subtitle").replace('\u{a0}', " ");
                    track(artists, text(item, "title"), album)
                })
                .collect()
        };
        Ok(Found { name, tracks })
    }

    fn deezer(&self, kind: Kind, id: &str) -> Result<Found, String> {
        let read = |path: &str| -> Result<Value, String> {
            let reply: Value = serde_json::from_str(&self.page(&format!("{}{path}", self.deezer))?)
                .map_err(|error| error.to_string())?;
            match reply["error"]["message"].as_str() {
                Some(error) => Err(format!("Deezer refused the link: {error}")),
                None => Ok(reply),
            }
        };
        let path = format!("/{}/{id}", kind.name());
        let head = read(&path)?;
        let name = text(
            &head,
            if kind == Kind::Artist {
                "name"
            } else {
                "title"
            },
        );
        let mut found = vec![];
        if kind == Kind::Song {
            found.push(head);
        } else if kind == Kind::Artist {
            found = items(&read(&format!("{path}/top?limit={POPULAR}"))?, "data").to_vec();
        } else {
            loop {
                let mut page = read(&format!("{path}/tracks?limit={PAGE}&index={}", found.len()))?;
                let Some(tracks) = page["data"].as_array_mut().filter(|list| !list.is_empty())
                else {
                    break;
                };
                found.append(tracks);
                if page["next"].is_null() {
                    break;
                }
            }
        }
        let tracks = found
            .iter()
            .map(|item| {
                let album = match kind {
                    Kind::Album => name.clone(),
                    _ => text(&item["album"], "title"),
                };
                track(text(&item["artist"], "name"), text(item, "title"), &album)
            })
            .collect();
        Ok(Found { name, tracks })
    }

    fn artist(&self, reference: &str) -> Result<Found, String> {
        let artists = self.aurral.api("/library/artists")?;
        let name = artists
            .as_array()
            .into_iter()
            .flatten()
            .find(|artist| artist["id"] == reference || artist["mbid"] == reference)
            .map(|artist| text(artist, "name"));
        let Some(name) = name else {
            return Ok(Found {
                name: "Cet artiste".into(),
                tracks: vec![],
            });
        };
        let hits = self.aurral.search(&name, &[(Kind::Artist, 25)])?;
        match hits
            .iter()
            .find(|hit| hit.name.to_lowercase() == name.to_lowercase())
        {
            Some(hit) => self.aurral.tracks(Kind::Artist, &hit.id),
            None => Ok(Found {
                name,
                tracks: vec![],
            }),
        }
    }

    fn album(&self, reference: &str, wanted: Option<&str>) -> Result<Found, String> {
        let mut group = reference.to_string();
        if reference.bytes().all(|byte| byte.is_ascii_digit()) {
            let album = self.aurral.api(&format!("/library/albums/{reference}"))?;
            group = text(&album, "releaseGroupMbid");
            if group.is_empty() {
                let query = format!("{} {}", text(&album, "title"), text(&album, "artistName"));
                let mut found = self
                    .aurral
                    .open(Kind::Album, &query)?
                    .ok_or("Aurral has no such album")?;
                if let Some(wanted) = wanted {
                    found.tracks.retain(|track| {
                        matches!(&track.source, Source::Aurral { id, .. } if id.ends_with(wanted))
                    });
                }
                return Ok(found);
            }
        }
        let path = format!("/artists/release-group/{group}");
        let name = text(&self.aurral.api(&path)?, "title");
        let songs = self.aurral.api(&format!("{path}/tracks"))?;
        let tracks: Vec<Track> = songs
            .as_array()
            .into_iter()
            .flatten()
            .filter(|song| {
                wanted.is_none_or(|wanted| song["mbid"] == wanted || song["id"] == wanted)
            })
            .map(|song| track(names(items(song, "credits")), text(song, "title"), &name))
            .collect();
        Ok(Found { name, tracks })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aurral::tests::{json, ok, serve, song};
    use serde_json::json;

    fn links(url: &str) -> Links {
        Links {
            spotify: url.into(),
            deezer: url.into(),
            ..Links::new(Arc::new(Aurral::new(url, "music-bot", "secret")))
        }
    }

    fn labels(found: &Found) -> Vec<String> {
        found.tracks.iter().map(Track::label).collect()
    }

    #[test]
    fn every_accepted_link_is_read() {
        let album = |track: Option<&str>| Link::Album {
            reference: "63463632-53a6".into(),
            track: track.map(String::from),
        };
        for (link, expected) in [
            (
                "https://youtu.be/dQw4w9WgXcQ?si=x",
                Link::Video("dQw4w9WgXcQ".into()),
            ),
            (
                "<https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1>",
                Link::Video("dQw4w9WgXcQ".into()),
            ),
            (
                "https://music.youtube.com/playlist?list=OLAK5uy_1",
                Link::VideoList("OLAK5uy_1".into()),
            ),
            (
                "https://open.spotify.com/intl-fr/track/11dF?si=x",
                Link::Spotify(Kind::Song, "11dF".into()),
            ),
            (
                "https://open.spotify.com/playlist/37i9",
                Link::Spotify(Kind::Playlist, "37i9".into()),
            ),
            (
                "https://www.deezer.com/fr/album/302127",
                Link::Deezer(Kind::Album, "302127".into()),
            ),
            (
                "https://link.deezer.com/s/abc",
                Link::Short("https://link.deezer.com/s/abc".into()),
            ),
            (
                "https://spotify.link/abc?x=1",
                Link::Short("https://spotify.link/abc".into()),
            ),
            (
                "https://open.spotify.com/artist/4tZ",
                Link::Spotify(Kind::Artist, "4tZ".into()),
            ),
            (
                "https://www.youtube.com/@daft.punk/videos",
                Link::Channel("@daft.punk".into()),
            ),
            (
                "https://music.youtube.com/channel/UCx",
                Link::Channel("channel/UCx".into()),
            ),
            (
                "https://music.youtube.com/browse/MPREb_1",
                Link::VideoList("MPREb_1".into()),
            ),
            (
                "https://aurral.nas.org/library/artist/12",
                Link::Artist("12".into()),
            ),
            (
                "https://aurral.nas.org/artist/63463632-53a6",
                Link::Artist("63463632-53a6".into()),
            ),
            (
                "https://aurral.nas.org:50000/album/63463632-53a6",
                album(None),
            ),
            (
                "https://aurral.lan.nas.org/album/63463632-53a6?track=t1",
                album(Some("t1")),
            ),
            (
                "https://aurral.nas.org/library/playlists/9134",
                Link::Playlist("shared:9134".into()),
            ),
            (
                "https://aurral.nas.org/flows/7",
                Link::Playlist("flow:7".into()),
            ),
            (
                "https://aurral.nas.org/discover/playlists/deezer/5",
                Link::Deezer(Kind::Playlist, "5".into()),
            ),
        ] {
            assert!(is_link(link), "{link}");
            assert_eq!(Ok(expected), parse(link, "nas.org", false), "{link}");
        }
    }

    #[test]
    fn any_other_link_is_refused() {
        for link in [
            "https://example.com/track/1",
            "https://open.spotify.com/episode/1",
            "https://www.youtube.com/watch?v=--exec%20rm",
            "https://aurral.nas.org/library/albums",
            "https://aurral.nas.org/album/..%2Fusers",
            "http://",
        ] {
            assert_eq!(Err(REFUSAL.into()), parse(link, "nas.org", false), "{link}");
        }
        assert!(!is_link("daft punk"));
    }

    #[test]
    fn a_link_to_a_track_in_a_list_gives_the_list_when_asked() {
        for (link, kind) in [
            ("https://www.youtube.com/watch?v=a&list=PL1", Kind::Playlist),
            ("https://youtu.be/a?list=OLAK5uy_1", Kind::Album),
            ("https://www.youtube.com/watch?v=a&list=RDa", Kind::Song),
            ("https://aurral.nas.org/album/1?track=2", Kind::Album),
        ] {
            let kind_of = |whole| parse(link, "nas.org", whole).unwrap().kind();
            assert_eq!(
                (Some(Kind::Song), Some(kind)),
                (kind_of(false), kind_of(true))
            );
        }
    }

    #[test]
    fn a_short_spotify_link_is_followed() {
        let (url, _) = serve(|_, _| None);
        assert!(links(&url).target(&url).is_err());
        let page = "<a href=\"https://open.spotify.com/intl-fr/album/7xt?si=1\">";
        assert_eq!(
            Some("https://open.spotify.com/intl-fr/album/7xt"),
            SPOTIFY_TARGET.find(page).map(|found| found.as_str())
        );
    }

    #[test]
    fn a_deezer_artist_gives_its_popular_tracks() {
        let (url, _) = serve(|path, query| match path {
            "/artist/27" => json(json!({"name": "Daft Punk"})),
            "/artist/27/top" if query["limit"] == "50" => json(json!({
                "data": [{"title": "One", "artist": {"name": "Daft Punk"}}], "next": "more"
            })),
            _ => None,
        });
        let found = links(&url)
            .open(Link::Deezer(Kind::Artist, "27".into()))
            .unwrap();
        assert_eq!("Daft Punk", found.name);
        assert_eq!(vec!["Daft Punk - One"], labels(&found));
    }

    #[test]
    fn an_aurral_artist_is_found_by_either_id() {
        let (url, _) = serve(|path, _| match path {
            "/api/library/artists" => json(json!([{"id": "12", "mbid": "m1", "name": "Air"}])),
            "/rest/search3" => ok(json!({"searchResult3": {"artist": [
                {"id": "artist:2", "name": "Airbourne"}, {"id": "artist:1", "name": "Air"}
            ]}})),
            "/rest/getArtist" => {
                ok(json!({"artist": {"name": "Air", "album": [{"id": "album:1"}]}}))
            }
            "/rest/getAlbum" => ok(json!({"album": {"name": "Moon", "song": [song(1)]}})),
            _ => None,
        });
        let open = |id: &str| labels(&links(&url).open(Link::Artist(id.into())).unwrap());
        assert_eq!(vec!["Artist - Song 1"], open("12"));
        assert_eq!(vec!["Artist - Song 1"], open("m1"));
        assert_eq!(Vec::<String>::new(), open("13"));
    }

    #[test]
    fn a_spotify_playlist_is_read_without_a_key() {
        let (url, queries) = serve(|_, _| {
            let data = json!({"props": {"pageProps": {"state": {"data": {"entity": {
                "name": "Hits",
                "trackList": [{"title": "Babydoll", "subtitle": "Jamie Miller,\u{a0}Air"}]
            }}}}}});
            let page = format!(
                r#"<html><script id="__NEXT_DATA__" type="application/json">{data}</script>"#
            );
            Some(("text/html".into(), page.into_bytes()))
        });
        let found = links(&url)
            .open(Link::Spotify(Kind::Playlist, "37i9".into()))
            .unwrap();
        assert_eq!("Hits", found.name);
        assert_eq!(vec!["Jamie Miller, Air - Babydoll"], labels(&found));
        assert_eq!("/embed/playlist/37i9", queries.lock().unwrap()[0].0);
    }

    #[test]
    fn a_deezer_playlist_is_read_to_its_end() {
        let (url, _) = serve(|path, query| {
            if path == "/playlist/5" {
                return json(json!({"title": "Party"}));
            }
            let first = query["index"] == "0";
            json(json!({
                "data": [{"title": if first { "One" } else { "Two" }, "artist": {"name": "Air"}}],
                "next": first.then_some("more"),
            }))
        });
        let found = links(&url)
            .open(Link::Deezer(Kind::Playlist, "5".into()))
            .unwrap();
        assert_eq!("Party", found.name);
        assert_eq!(vec!["Air - One", "Air - Two"], labels(&found));
    }

    #[test]
    fn an_unknown_deezer_link_is_an_error() {
        let (url, _) = serve(|_, _| json(json!({"error": {"message": "no data"}})));
        let error = links(&url)
            .open(Link::Deezer(Kind::Song, "5".into()))
            .unwrap_err();
        assert!(error.ends_with("no data"), "{error}");
    }

    fn release_group(path: &str) -> Option<(String, Vec<u8>)> {
        match path {
            "/api/library/albums/12" => json(json!({"releaseGroupMbid": "g1"})),
            "/api/library/albums/13" => json(json!({"title": "Moon", "artistName": "Air"})),
            "/api/artists/release-group/g1" => json(json!({"title": "Discovery"})),
            "/api/artists/release-group/g1/tracks" => json(json!([
                {"mbid": "t1", "title": "One", "credits": [{"name": "Air"}]},
                {"mbid": "t2", "title": "Two", "credits": [{"name": "Air"}, {"name": "Beck"}]}
            ])),
            "/rest/search3" => ok(json!({"searchResult3": {"album": [{"id": "album:m"}]}})),
            "/rest/getAlbum" => ok(json!({"album": {"name": "Moon", "song": [song(1)]}})),
            _ => None,
        }
    }

    #[test]
    fn an_aurral_album_gives_all_its_tracks_or_the_one_named() {
        let (url, _) = serve(|path, _| release_group(path));
        let open = |reference: &str, track: Option<&str>| {
            let link = Link::Album {
                reference: reference.into(),
                track: track.map(String::from),
            };
            labels(&links(&url).open(link).unwrap())
        };
        assert_eq!(vec!["Air - One", "Air, Beck - Two"], open("g1", None));
        assert_eq!(vec!["Air, Beck - Two"], open("12", Some("t2")));
        assert_eq!(vec!["Artist - Song 1"], open("13", None));
        assert_eq!(vec!["Artist - Song 1"], open("13", Some("song:1")));
        assert_eq!(Vec::<String>::new(), open("13", Some("song:2")));
    }
}
