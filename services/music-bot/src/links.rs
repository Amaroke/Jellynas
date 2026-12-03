use crate::aurral::{Aurral, Found, Kind, items, text};
use crate::player::{Source, Track};
use regex::Regex;
use reqwest::Url;
use serde_json::Value;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

const LIMIT: u64 = 16 * 1024 * 1024;
const PAGE: usize = 1000;
const REFUSAL: &str = "The music bot plays YouTube, Spotify, Deezer and Aurral links to a track, an album or a playlist.";

static SPOTIFY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<script id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).expect("valid regex")
});

#[derive(Debug, PartialEq)]
pub enum Link {
    Video(String),
    VideoList(String),
    Spotify(Kind, String),
    Deezer(Kind, String),
    DeezerShort(String),
    Album {
        reference: String,
        track: Option<String>,
    },
    Playlist(String),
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
    [Kind::Song, Kind::Album, Kind::Playlist]
        .into_iter()
        .find(|kind| kind.name() == name)
}

fn read(link: &str, domain: &str) -> Option<Link> {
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
                    track: param("track").filter(|track| !track.is_empty()),
                })
            }
            ["library", "playlists", id] if plain(id) => {
                Some(Link::Playlist(format!("shared:{id}")))
            }
            ["flows", id] if plain(id) => Some(Link::Playlist(format!("flow:{id}"))),
            ["discover", "playlists", "deezer", id] if plain(id) => {
                Some(Link::Deezer(Kind::Playlist, id.into()))
            }
            _ => None,
        };
    }
    match host {
        "youtu.be" => path
            .first()
            .filter(|id| plain(id))
            .map(|id| Link::Video(id.to_string())),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com" => {
            let id = match path[..] {
                ["watch"] => param("v"),
                ["shorts" | "live", id] => Some(id.into()),
                ["playlist"] => {
                    return param("list").filter(|id| plain(id)).map(Link::VideoList);
                }
                _ => None,
            };
            id.filter(|id| plain(id)).map(Link::Video)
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
        "link.deezer.com" | "deezer.page.link" => {
            Some(Link::DeezerShort(format!("https://{host}{}", url.path())))
        }
        _ => None,
    }
}

pub fn parse(link: &str, domain: &str) -> Result<Link, String> {
    read(link, domain).ok_or_else(|| REFUSAL.into())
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

    pub fn open(&self, link: Link, domain: &str) -> Result<Found, String> {
        match link {
            Link::Video(_) | Link::VideoList(_) => Err("YouTube links open with yt-dlp".into()),
            Link::Spotify(kind, id) => self.spotify(kind, &id),
            Link::Deezer(kind, id) => self.deezer(kind, &id),
            Link::DeezerShort(url) => {
                let reply = self
                    .agent
                    .get(&url)
                    .config()
                    .max_redirects(0)
                    .max_redirects_will_error(false)
                    .build()
                    .call()
                    .map_err(|error| error.to_string())?;
                let target = reply
                    .headers()
                    .get("location")
                    .and_then(|target| target.to_str().ok())
                    .unwrap_or_default();
                match parse(target, domain)? {
                    Link::Deezer(kind, id) => self.deezer(kind, &id),
                    _ => Err(REFUSAL.into()),
                }
            }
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
        let name = text(&head, "title");
        let mut found = vec![];
        if kind == Kind::Song {
            found.push(head);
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
                Link::DeezerShort("https://link.deezer.com/s/abc".into()),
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
            assert_eq!(Ok(expected), parse(link, "nas.org"), "{link}");
        }
    }

    #[test]
    fn any_other_link_is_refused() {
        for link in [
            "https://example.com/track/1",
            "https://open.spotify.com/artist/1",
            "https://www.youtube.com/watch?v=--exec%20rm",
            "https://aurral.nas.org/library/albums",
            "https://aurral.nas.org/album/..%2Fusers",
            "http://",
        ] {
            assert_eq!(Err(REFUSAL.into()), parse(link, "nas.org"), "{link}");
        }
        assert!(!is_link("daft punk"));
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
            .open(Link::Spotify(Kind::Playlist, "37i9".into()), "nas.org")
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
            .open(Link::Deezer(Kind::Playlist, "5".into()), "nas.org")
            .unwrap();
        assert_eq!("Party", found.name);
        assert_eq!(vec!["Air - One", "Air - Two"], labels(&found));
    }

    #[test]
    fn an_unknown_deezer_link_is_an_error() {
        let (url, _) = serve(|_, _| json(json!({"error": {"message": "no data"}})));
        let error = links(&url)
            .open(Link::Deezer(Kind::Song, "5".into()), "nas.org")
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
            labels(&links(&url).open(link, "nas.org").unwrap())
        };
        assert_eq!(vec!["Air - One", "Air, Beck - Two"], open("g1", None));
        assert_eq!(vec!["Air, Beck - Two"], open("12", Some("t2")));
        assert_eq!(vec!["Artist - Song 1"], open("13", None));
        assert_eq!(vec!["Artist - Song 1"], open("13", Some("song:1")));
        assert_eq!(Vec::<String>::new(), open("13", Some("song:2")));
    }
}
