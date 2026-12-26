mod saga;

use common::{health, http};
use saga::{Details, Kind, Library, Saga};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use std::{env, process, thread};
use tiny_http::{Header, Request, Response, Server};

const PORT: u16 = 8000;
const PREFIX: &str = "/sagas";
const LIBRARY_EVERY: Duration = Duration::from_secs(10 * 60);
const DETAILS_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const SESSION_KEPT: Duration = Duration::from_secs(10 * 60);
const INDEX: &str = include_str!("../web/index.html");
const SCRIPT: &str = include_str!("../web/app.js");
const STYLE: &str = include_str!("../web/style.css");
const FONTS: [(&str, &[u8]); 4] = [
    (
        "big-shoulders-display-latin.woff2",
        include_bytes!("../web/fonts/big-shoulders-display-latin.woff2"),
    ),
    (
        "big-shoulders-display-latin-ext.woff2",
        include_bytes!("../web/fonts/big-shoulders-display-latin-ext.woff2"),
    ),
    (
        "noto-sans-latin.woff2",
        include_bytes!("../web/fonts/noto-sans-latin.woff2"),
    ),
    (
        "noto-sans-latin-ext.woff2",
        include_bytes!("../web/fonts/noto-sans-latin-ext.woff2"),
    ),
];

struct Client {
    base: String,
    header: (&'static str, String),
    agent: ureq::Agent,
}

impl Client {
    fn new(base: String, header: (&'static str, String)) -> Self {
        Client {
            base,
            header,
            agent: http::agent(30),
        }
    }

    fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let headers = std::slice::from_ref(&self.header);
        let reply = http::call(&self.agent, "GET", &url, headers, None)
            .map_err(|error| format!("{path}: {error}"))?;
        if !reply.ok() {
            return Err(format!("{path}: HTTP {}", reply.status));
        }
        serde_json::from_slice(&reply.body).map_err(|error| format!("{path}: {error}"))
    }
}

struct Sources {
    jellyfin: Client,
    seerr: Option<Client>,
    agent: ureq::Agent,
}

impl Sources {
    fn library(&self, sagas: &[Saga]) -> Result<Library, String> {
        let items = self.jellyfin.get(
            "/Items?Recursive=true&IncludeItemTypes=Movie,Series&Fields=ProviderIds&HasTmdbId=true",
        )?;
        let wanted: BTreeSet<String> = sagas
            .iter()
            .flat_map(Saga::shows)
            .map(|tmdb| tmdb.to_string())
            .collect();
        let mut episodes = BTreeMap::new();
        for show in items["Items"].as_array().into_iter().flatten() {
            let (Some("Series"), Some(id), Some(tmdb)) = (
                show["Type"].as_str(),
                show["Id"].as_str(),
                show["ProviderIds"]["Tmdb"].as_str(),
            ) else {
                continue;
            };
            if wanted.contains(tmdb) {
                let found = self
                    .jellyfin
                    .get(&format!("/Shows/{id}/Episodes?IsMissing=false"))?;
                episodes.insert(id.to_string(), found);
            }
        }
        Ok(saga::library_from(&items, &episodes))
    }

    fn details(&self, sagas: &[Saga], kept: &Details) -> (Details, usize) {
        let Some(seerr) = &self.seerr else {
            return (kept.clone(), 0);
        };
        let wanted: BTreeSet<(Kind, u64)> = sagas.iter().flat_map(Saga::wanted).collect();
        let mut details = Details::new();
        let mut failed = 0;
        for (kind, tmdb) in wanted {
            let path = match kind {
                Kind::Movie => format!("/api/v1/movie/{tmdb}?language=fr"),
                Kind::Tv => format!("/api/v1/tv/{tmdb}?language=fr"),
            };
            match seerr.get(&path) {
                Ok(found) => {
                    details.insert((kind, tmdb), saga::detail_from(kind, &found));
                }
                Err(error) => {
                    failed += 1;
                    eprintln!("Seerr: {error}");
                    if let Some(old) = kept.get(&(kind, tmdb)) {
                        details.insert((kind, tmdb), old.clone());
                    }
                }
            }
            thread::sleep(Duration::from_millis(200));
        }
        println!(
            "Seerr: read {} titles of the Sagas, {failed} failed",
            details.len()
        );
        (details, failed)
    }

    fn signed_in(&self, token: &str) -> bool {
        let url = format!("{}/Users/Me", self.jellyfin.base);
        let headers = [("Authorization", format!("MediaBrowser Token=\"{token}\""))];
        http::call(&self.agent, "GET", &url, &headers, None).is_ok_and(|reply| reply.ok())
    }
}

#[derive(Default)]
struct State {
    library: Library,
    details: Details,
}

fn today() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

fn refresh(sources: &Sources, sagas: &[Saga], state: &RwLock<State>) {
    let mut details_at: Option<Instant> = None;
    loop {
        match sources.library(sagas) {
            Ok(library) => {
                println!(
                    "Jellyfin: {} movies and {} shows in the Library",
                    library.movies.len(),
                    library.shows.len()
                );
                state.write().unwrap().library = library;
            }
            Err(error) => eprintln!("Jellyfin: {error}"),
        }
        if details_at.is_none_or(|at| at.elapsed() >= DETAILS_EVERY) {
            let kept = state.read().unwrap().details.clone();
            let (details, failed) = sources.details(sagas, &kept);
            state.write().unwrap().details = details;
            if failed == 0 {
                details_at = Some(Instant::now());
            }
        }
        thread::sleep(LIBRARY_EVERY);
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).unwrap()
}

fn send(request: Request, status: u16, kind: &str, body: String) {
    let response = Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", kind))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header("X-Content-Type-Options", "nosniff"));
    let _ = request.respond(response);
}

fn token(request: &Request) -> Option<String> {
    let value = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("X-Emby-Token"))?
        .value
        .as_str()
        .trim()
        .to_string();
    (!value.is_empty() && value.len() < 200).then_some(value)
}

struct Sessions {
    known: Mutex<HashMap<String, Instant>>,
}

impl Sessions {
    fn allows(&self, sources: &Sources, token: &str) -> bool {
        let mut known = self.known.lock().unwrap();
        known.retain(|_, at| at.elapsed() < SESSION_KEPT);
        if known.contains_key(token) {
            return true;
        }
        drop(known);
        if !sources.signed_in(token) {
            return false;
        }
        self.known
            .lock()
            .unwrap()
            .insert(token.to_string(), Instant::now());
        true
    }
}

pub enum Route<'a> {
    Redirect,
    Page(&'static str, &'static str),
    Font(&'static [u8]),
    List,
    One(&'a str),
    Missing,
}

pub fn route(path: &str) -> Route<'_> {
    let path = path.split('?').next().unwrap_or_default();
    let Some(rest) = path.strip_prefix(PREFIX) else {
        return Route::Missing;
    };
    match rest {
        "" => Route::Redirect,
        "/" | "/index.html" => Route::Page("text/html; charset=utf-8", INDEX),
        "/app.js" => Route::Page("text/javascript; charset=utf-8", SCRIPT),
        "/style.css" => Route::Page("text/css; charset=utf-8", STYLE),
        "/api/sagas" => Route::List,
        _ => {
            if let Some(name) = rest.strip_prefix("/fonts/") {
                return FONTS
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map_or(Route::Missing, |(_, font)| Route::Font(font));
            }
            match rest.strip_prefix("/api/sagas/") {
                Some(id) if !id.is_empty() && !id.contains('/') => Route::One(id),
                _ => Route::Missing,
            }
        }
    }
}

fn answer(
    request: Request,
    sagas: &[Saga],
    state: &RwLock<State>,
    sources: &Sources,
    sessions: &Sessions,
) {
    let path = request.url().to_string();
    let route = route(&path);
    match route {
        Route::Redirect => {
            let response = Response::empty(301).with_header(header("Location", "/sagas/"));
            let _ = request.respond(response);
            return;
        }
        Route::Font(font) => {
            let response = Response::from_data(font)
                .with_header(header("Content-Type", "font/woff2"))
                .with_header(header("Cache-Control", "public, max-age=604800"))
                .with_header(header("X-Content-Type-Options", "nosniff"));
            let _ = request.respond(response);
            return;
        }
        Route::Page(kind, body) => return send(request, 200, kind, body.to_string()),
        Route::Missing => return send(request, 404, "text/plain", "Not found".into()),
        Route::List | Route::One(_) => {}
    }
    let allowed = token(&request).is_some_and(|token| sessions.allows(sources, &token));
    if !allowed {
        return send(
            request,
            401,
            "application/json",
            json!({"error": "sign in to Jellyfin"}).to_string(),
        );
    }
    let state = state.read().unwrap();
    let today = today();
    let body = match route {
        Route::List => Some(json!(
            sagas
                .iter()
                .map(|saga| saga::summary(saga, &state.library, &state.details, &today))
                .collect::<Vec<_>>()
        )),
        Route::One(id) => sagas
            .iter()
            .find(|saga| saga.id == id)
            .map(|saga| saga::resolve(saga, &state.library, &state.details, &today)),
        _ => None,
    };
    drop(state);
    match body {
        Some(body) => send(request, 200, "application/json", body.to_string()),
        None => send(
            request,
            404,
            "application/json",
            json!({"error": "no such Saga"}).to_string(),
        ),
    }
}

fn read(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        let ok = health::answers(PORT, &format!("{PREFIX}/"));
        process::exit(if ok { 0 } else { 1 });
    }
    let sagas = match saga::load() {
        Ok(sagas) => sagas,
        Err(error) => {
            eprintln!("A Saga is broken: {error}");
            process::exit(1);
        }
    };
    let (Some(domain), Some(key)) = (read("DOMAIN"), read("JELLYFIN_API_KEY")) else {
        eprintln!("Set DOMAIN and JELLYFIN_API_KEY in .env");
        process::exit(1);
    };
    let port = read("CADDY_HTTPS_PORT").unwrap_or_else(|| "443".into());
    let seerr = read("SEERR_API_KEY")
        .map(|key| Client::new(format!("https://seerr.{domain}:{port}"), ("X-Api-Key", key)));
    if seerr.is_none() {
        println!("No posters for the titles missing from the Library: set SEERR_API_KEY in .env");
    }
    let sources = Arc::new(Sources {
        jellyfin: Client::new(
            format!("https://jellyfin.{domain}:{port}"),
            ("Authorization", format!("MediaBrowser Token=\"{key}\"")),
        ),
        seerr,
        agent: http::agent(10),
    });
    let sagas = Arc::new(sagas);
    let state = Arc::new(RwLock::new(State::default()));
    {
        let (sources, sagas, state) = (sources.clone(), sagas.clone(), state.clone());
        thread::spawn(move || refresh(&sources, &sagas, &state));
    }
    let server = match Server::http(("0.0.0.0", PORT)) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("Cannot listen on {PORT}: {error}");
            process::exit(1);
        }
    };
    println!("Sagas: {} Sagas on port {PORT}", sagas.len());
    let sessions = Sessions {
        known: Mutex::new(HashMap::new()),
    };
    for request in server.incoming_requests() {
        answer(request, &sagas, &state, &sources, &sessions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_and_its_files_live_under_sagas() {
        assert!(matches!(route("/sagas"), Route::Redirect));
        assert!(matches!(
            route("/sagas/"),
            Route::Page("text/html; charset=utf-8", _)
        ));
        assert!(matches!(route("/sagas/app.js"), Route::Page(_, SCRIPT)));
        assert!(matches!(
            route("/sagas/style.css?v=2"),
            Route::Page(_, STYLE)
        ));
    }

    #[test]
    fn the_page_loads_only_fonts_the_service_holds() {
        for (name, font) in FONTS {
            let path = format!("/sagas/fonts/{name}");
            assert!(STYLE.contains(&path), "{name}");
            assert!(matches!(route(&path), Route::Font(found) if found == font));
        }
        assert_eq!(FONTS.len(), STYLE.matches("@font-face").count());
        assert!(matches!(route("/sagas/fonts/other.woff2"), Route::Missing));
        for text in [INDEX, STYLE, SCRIPT] {
            assert!(!text.contains("fonts.g"));
        }
    }

    #[test]
    fn the_api_names_a_saga_by_its_id() {
        assert!(matches!(route("/sagas/api/sagas"), Route::List));
        assert!(matches!(
            route("/sagas/api/sagas/marvel"),
            Route::One("marvel")
        ));
        assert!(matches!(route("/sagas/api/sagas/"), Route::Missing));
        assert!(matches!(route("/sagas/api/sagas/a/b"), Route::Missing));
    }

    #[test]
    fn nothing_outside_sagas_is_served() {
        assert!(matches!(route("/web/index.html"), Route::Missing));
        assert!(matches!(route("/sagasx"), Route::Missing));
    }
}
