use super::format::{count, date};
use super::parse;
use super::{Reading, Uptime};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const LIMIT: u64 = 64 * 1024 * 1024;
const BADGE: u64 = 64 * 1024;
const SLOW: Duration = Duration::from_secs(120);
const LATEST: &str = "/Items?SortBy=DateCreated&SortOrder=Descending&IncludeItemTypes=Movie,Episode&Recursive=true&Limit=300";
const WEEKS: Duration = Duration::from_secs(600);
const TITLES: usize = 500;
const PENDING: &str = "/api/v1/request?take=8&filter=pending&sort=added";
const SYSTEMS: Duration = Duration::from_secs(10);
const HEALTH: Duration = Duration::from_secs(300);
const RETRY: Duration = Duration::from_secs(30);

pub struct Client {
    agent: ureq::Agent,
    probe: ureq::Agent,
    slow: ureq::Agent,
    env: HashMap<String, String>,
    systems: Mutex<Option<(Instant, Value)>>,
    health: Mutex<Option<(Instant, Records)>>,
    titles: Mutex<HashMap<String, Value>>,
    weeks: Mutex<Option<(Instant, HashMap<u64, f64>)>>,
}

type Headers = Vec<(&'static str, String)>;
type Records = Result<(Value, Value), String>;

fn deliver(
    mut request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    headers: &Headers,
    body: &Value,
) -> Result<(), String> {
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    request
        .send_json(body)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

const STARR: [&str; 3] = [
    "/api/v3/indexer",
    "/api/v3/downloadclient",
    "/api/v3/health",
];

fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn week() -> (String, String) {
    let now = seconds();
    (date(now), date(now + 7 * 86400))
}

impl Client {
    pub fn new(env: HashMap<String, String>) -> Self {
        Client {
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(10)))
                .build()
                .into(),
            probe: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(10)))
                .max_redirects(0)
                .http_status_as_error(false)
                .build()
                .into(),
            slow: ureq::Agent::config_builder()
                .timeout_global(Some(SLOW))
                .build()
                .into(),
            env,
            systems: Mutex::new(None),
            health: Mutex::new(None),
            titles: Mutex::new(HashMap::new()),
            weeks: Mutex::new(None),
        }
    }

    pub fn trackers(&self) -> Vec<super::Tracker> {
        super::trackers(&self.env)
    }

    fn var(&self, name: &str) -> Result<&str, String> {
        self.env
            .get(name)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("{name} is not set"))
    }

    fn url(&self, prefix: &str, path: &str) -> Result<String, String> {
        let base = self.var(&format!("{prefix}_URL"))?;
        Ok(format!("{}{path}", base.trim_end_matches('/')))
    }

    fn key(&self, prefix: &str, header: &'static str) -> Result<Headers, String> {
        let key = self.var(&format!("{prefix}_API_KEY"))?;
        Ok(vec![(header, key.to_string())])
    }

    fn get(&self, url: &str, headers: &Headers) -> Result<Value, String> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        request
            .call()
            .and_then(|mut response| response.body_mut().with_config().limit(LIMIT).read_json())
            .map_err(|error| error.to_string())
    }

    fn post(&self, url: &str, headers: &Headers, body: &Value) -> Result<Value, String> {
        let mut request = self.agent.post(url);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        request
            .send_json(body)
            .and_then(|mut response| response.body_mut().with_config().limit(LIMIT).read_json())
            .map_err(|error| error.to_string())
    }

    fn fetch(&self, prefix: &str, path: &str, headers: &Headers) -> Result<Value, String> {
        self.get(&self.url(prefix, path)?, headers)
    }

    pub fn feed(&self, prefix: &str, path: &str) -> Result<Value, String> {
        self.slow
            .get(self.url(prefix, path)?)
            .call()
            .and_then(|mut response| response.body_mut().with_config().limit(LIMIT).read_json())
            .map_err(|error| error.to_string())
    }

    pub fn send(&self, prefix: &str, path: &str, body: &Value) -> Result<(), String> {
        let request = self
            .slow
            .post(self.url(prefix, path)?)
            .header("Accept", "application/json");
        let sent = if body.is_null() {
            request.send_empty()
        } else {
            request.send_json(body)
        };
        sent.map(|_| ()).map_err(|error| error.to_string())
    }

    fn connect<const N: usize>(
        &self,
        found: &mut Reading,
        prefix: &str,
        paths: [&str; N],
        parse: impl FnOnce([Value; N]) -> parse::Linked,
    ) -> Result<(), String> {
        let auth = self.key(prefix, "X-Api-Key")?;
        let read: Vec<Result<Value, String>> = thread::scope(|scope| {
            let pending: Vec<_> = paths
                .iter()
                .map(|path| scope.spawn(|| self.fetch(prefix, path, &auth)))
                .collect();
            pending
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .unwrap_or_else(|_| Err("the reading crashed".into()))
                })
                .collect()
        });
        let values: Vec<Value> = read
            .into_iter()
            .collect::<Result<_, _>>()
            .map_err(|error| format!("cannot read the indexers and download clients: {error}"))?;
        let values: [Value; N] = values
            .try_into()
            .map_err(|_| "cannot read the indexers and download clients".to_string())?;
        let (links, health) = parse(values)?;
        found.links = links;
        found.health = health;
        Ok(())
    }

    pub fn widget(&self, kind: &str) -> parse::Parsed {
        let arr = |prefix| self.key(prefix, "X-Api-Key");
        match kind {
            "jellyfin" => {
                let token = self.var("JELLYFIN_API_KEY")?;
                let auth = vec![("Authorization", format!("MediaBrowser Token=\"{token}\""))];
                parse::jellyfin(
                    &self.fetch("JELLYFIN", "/Items/Counts", &auth)?,
                    &self.fetch("JELLYFIN", "/Sessions?activeWithinSeconds=60", &auth)?,
                    &self
                        .fetch("JELLYFIN", LATEST, &auth)
                        .unwrap_or_else(|_| json!({"Items": []})),
                    &self.url("JELLYFIN", "")?,
                )
            }
            "ups" => parse::ups(&self.fetch("UPS", "/status", &vec![])?),
            "music-bot" => parse::music_bot(
                &self.fetch("MUSIC_BOT", "/status", &vec![])?,
                &self.url("JELLYFIN", "")?,
            ),
            "aurral" => {
                let auth = self.key("AURRAL", "X-Api-Key")?;
                let total = |kind: &str| {
                    self.fetch(
                        "AURRAL",
                        &format!("/api/library?kind={kind}&pageSize=1&compact=true"),
                        &auth,
                    )
                };
                parse::aurral(
                    [&total("artists")?, &total("albums")?, &total("tracks")?],
                    &self.fetch("AURRAL", "/api/playlists/worker/settings", &auth)?,
                    &self.fetch("AURRAL", "/api/library/downloads/active", &auth)?,
                )
            }
            "seerr" => {
                let mut found = parse::seerr(
                    &self.fetch("SEERR", "/api/v1/request/count", &arr("SEERR")?)?,
                    &self.fetch("SEERR", "/api/v1/issue/count", &arr("SEERR")?)?,
                    &self.pending().unwrap_or_else(|_| json!({"results": []})),
                )?;
                if let (Ok(shelves), Ok(images)) = (self.shelves(), self.url("JELLYFIN", "")) {
                    found.trash = parse::trash(&shelves, &images);
                }
                Ok(found)
            }
            "qbittorrent" => {
                let key = self.var("QBITTORRENT_API_KEY")?;
                let auth = vec![("Authorization", format!("Bearer {key}"))];
                parse::qbittorrent(
                    &self.fetch("QBITTORRENT", "/api/v2/torrents/info", &auth)?,
                    &self.trackers(),
                )
            }
            "gluetun" => parse::gluetun(&self.fetch(
                "GLUETUN",
                "/v1/publicip/ip",
                &self.key("GLUETUN", "X-API-Key").unwrap_or_default(),
            )?),
            "slskd" => {
                let auth = self.key("SLSKD", "X-API-Key")?;
                parse::slskd(
                    &self.fetch("SLSKD", "/api/v0/application", &auth)?,
                    &self.fetch("SLSKD", "/api/v0/transfers/downloads", &auth)?,
                    &self.fetch("SLSKD", "/api/v0/transfers/uploads", &auth)?,
                )
            }
            "prowlarr" => {
                let mut found = parse::prowlarr(&self.fetch(
                    "PROWLARR",
                    "/api/v1/indexerstats",
                    &arr("PROWLARR")?,
                )?)?;
                self.connect(
                    &mut found,
                    "PROWLARR",
                    [
                        "/api/v1/indexer",
                        "/api/v1/indexerstatus",
                        "/api/v1/appprofile",
                        "/api/v1/indexerproxy",
                        "/api/v1/health",
                    ],
                    |[indexers, statuses, profiles, proxies, health]| {
                        parse::prowlarr_links(
                            &indexers,
                            &statuses,
                            &profiles,
                            &proxies,
                            &health,
                            seconds(),
                        )
                    },
                )?;
                Ok(found)
            }
            "radarr" => {
                let (today, end) = week();
                let mut found = parse::radarr(
                    &self.fetch("RADARR", "/api/v3/movie", &arr("RADARR")?)?,
                    &self.fetch("RADARR", "/api/v3/queue/status", &arr("RADARR")?)?,
                    &self.fetch("RADARR", "/api/v3/queue/details", &arr("RADARR")?)?,
                    &self
                        .fetch(
                            "RADARR",
                            &format!("/api/v3/calendar?start={today}&end={end}"),
                            &arr("RADARR")?,
                        )
                        .unwrap_or_else(|_| json!([])),
                    &today,
                )?;
                self.connect(
                    &mut found,
                    "RADARR",
                    STARR,
                    |[indexers, clients, health]| parse::starr_links(&indexers, &clients, &health),
                )?;
                Ok(found)
            }
            "sonarr" => {
                let (today, end) = week();
                let mut found = parse::sonarr(
                    &self.fetch("SONARR", "/api/v3/series", &arr("SONARR")?)?,
                    &self.fetch("SONARR", "/api/v3/queue", &arr("SONARR")?)?,
                    &self.fetch("SONARR", "/api/v3/wanted/missing", &arr("SONARR")?)?,
                    &self.fetch(
                        "SONARR",
                        "/api/v3/queue/details?includeEpisode=true",
                        &arr("SONARR")?,
                    )?,
                    &self
                        .fetch(
                            "SONARR",
                            &format!("/api/v3/calendar?start={today}&end={end}&includeSeries=true"),
                            &arr("SONARR")?,
                        )
                        .unwrap_or_else(|_| json!([])),
                )?;
                self.connect(
                    &mut found,
                    "SONARR",
                    STARR,
                    |[indexers, clients, health]| parse::starr_links(&indexers, &clients, &health),
                )?;
                Ok(found)
            }
            "bazarr" => {
                let auth = self.key("BAZARR", "X-API-KEY")?;
                parse::bazarr(
                    &self.fetch("BAZARR", "/api/movies/wanted?start=0&length=8", &auth)?,
                    &self.fetch("BAZARR", "/api/episodes/wanted?start=0&length=8", &auth)?,
                )
            }
            "tdarr" => {
                let body = json!({"data": {"collection": "StatisticsJSONDB", "mode": "getById", "docID": "statistics"}});
                let auth = self.key("TDARR", "x-api-key")?;
                parse::tdarr(
                    &self.post(&self.url("TDARR", "/api/v2/cruddb")?, &auth, &body)?,
                    &self
                        .fetch("TDARR", "/api/v2/get-nodes", &auth)
                        .unwrap_or_else(|_| json!({})),
                )
            }
            "beszel" => parse::beszel(&self.systems()?, self.var("BESZEL_SYSTEM")?),
            "uptime-kuma" => {
                let slug = self.var("UPTIME_KUMA_SLUG")?;
                parse::uptime_kuma(
                    &self.fetch("UPTIME_KUMA", &format!("/api/status-page/{slug}"), &vec![])?,
                    &self.fetch(
                        "UPTIME_KUMA",
                        &format!("/api/status-page/heartbeat/{slug}"),
                        &vec![],
                    )?,
                )
            }
            _ => Err(format!("unknown widget {kind}")),
        }
    }

    fn pending(&self) -> Result<Value, String> {
        let auth = self.key("SEERR", "X-Api-Key")?;
        let mut pending = self.fetch("SEERR", PENDING, &auth)?;
        for request in pending["results"].as_array_mut().into_iter().flatten() {
            let kind = if request["type"].as_str() == Some("tv") {
                "tv"
            } else {
                "movie"
            };
            let Some(tmdb) = request["media"]["tmdbId"].as_u64() else {
                continue;
            };
            let key = format!("{kind}/{tmdb}");
            let known = self
                .titles
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&key)
                .cloned();
            let details = match known {
                Some(details) => details,
                None => match self.fetch("SEERR", &format!("/api/v1/{key}"), &auth) {
                    Ok(details) => {
                        self.remember(key, details.clone());
                        details
                    }
                    Err(_) => {
                        self.remember(key, json!({}));
                        continue;
                    }
                },
            };
            request["details"] = details;
        }
        Ok(pending)
    }

    fn remember(&self, key: String, details: Value) {
        let mut titles = self
            .titles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if titles.len() >= TITLES {
            titles.clear();
        }
        titles.insert(key, details);
    }

    pub fn switch_link(
        &self,
        widget: &str,
        kind: &str,
        id: u64,
        action: &str,
    ) -> Result<(), String> {
        if widget == "aurral" {
            let auth = self.key("AURRAL", "X-Api-Key")?;
            let request = self
                .agent
                .put(self.url("AURRAL", "/api/playlists/worker/settings")?);
            return match (kind, action) {
                ("worker", "on" | "off") => {
                    deliver(request, &auth, &json!({"paused": action == "off"}))
                }
                _ => Err(format!("aurral cannot {action} its {kind}")),
            };
        }
        let (prefix, version) = match widget {
            "prowlarr" => ("PROWLARR", "v1"),
            "radarr" => ("RADARR", "v3"),
            "sonarr" => ("SONARR", "v3"),
            _ => return Err(format!("{widget} has no connections")),
        };
        let resource = match kind {
            "indexer" => "indexer",
            "client" => "downloadclient",
            "proxy" => "indexerproxy",
            _ => return Err(format!("unknown connection {kind}")),
        };
        let auth = self.key(prefix, "X-Api-Key")?;
        let item = self.fetch(prefix, &format!("/api/{version}/{resource}/{id}"), &auth)?;
        let sent = match action {
            "retry" => deliver(
                self.slow
                    .post(self.url(prefix, &format!("/api/{version}/{resource}/test"))?),
                &auth,
                &item,
            ),
            "on" | "off" => deliver(
                self.slow.put(self.url(
                    prefix,
                    &format!("/api/{version}/{resource}/{id}?forceSave=true"),
                )?),
                &auth,
                &parse::switched(widget, kind, &item, action == "on"),
            ),
            _ => Err(format!("unknown action {action}")),
        };
        if let Err(error) = self.check_health(prefix, version, &auth) {
            eprintln!("Cannot check the health of {widget}: {error}");
        }
        sent
    }

    fn check_health(&self, prefix: &str, version: &str, auth: &Headers) -> Result<(), String> {
        let command = self.post(
            &self.url(prefix, &format!("/api/{version}/command"))?,
            auth,
            &json!({"name": "CheckHealth"}),
        )?;
        let id = command["id"].as_u64().ok_or("the command has no id")?;
        for _ in 0..20 {
            let status = self.fetch(prefix, &format!("/api/{version}/command/{id}"), auth)?;
            if matches!(
                status["status"].as_str(),
                Some("completed" | "failed" | "aborted")
            ) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(250));
        }
        Err("the health check did not finish in time".into())
    }

    pub fn answer_request(&self, id: u64, action: &str) -> Result<(), String> {
        let mut request = self
            .agent
            .post(self.url("SEERR", &format!("/api/v1/request/{id}/{action}"))?);
        for (name, value) in self.key("SEERR", "X-Api-Key")? {
            request = request.header(name, value);
        }
        request
            .send_empty()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn jellyfin_auth(&self) -> Result<Headers, String> {
        let token = self.var("JELLYFIN_API_KEY")?;
        Ok(vec![(
            "Authorization",
            format!("MediaBrowser Token=\"{token}\""),
        )])
    }

    fn trash_prefs(user: &str) -> String {
        format!("/DisplayPreferences/jellynas-trash?userId={user}&client=jellynas")
    }

    pub fn shelves(&self) -> Result<Value, String> {
        let auth = self.jellyfin_auth()?;
        let users = self.fetch("JELLYFIN", "/Users", &auth)?;
        let mut accounts = vec![];
        let mut bin = Value::Null;
        for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
            let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
            let admin = user["Policy"]["IsAdministrator"] == json!(true);
            if admin && bin.is_null() {
                let lists = self.fetch(
                    "JELLYFIN",
                    &format!("/Items?userId={id}&recursive=true&includeItemTypes=Playlist"),
                    &auth,
                )?;
                if let Some(list) = lists["Items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|list| list["Name"].as_str() == Some(parse::BIN))
                    .and_then(|list| list["Id"].as_str())
                {
                    let items = self.fetch(
                        "JELLYFIN",
                        &format!("/Playlists/{list}/Items?userId={id}"),
                        &auth,
                    )?;
                    bin = json!({"id": list, "owner": id, "items": items["Items"]});
                }
            }
            let prefs = self.fetch("JELLYFIN", &Self::trash_prefs(id), &auth)?;
            accounts.push(json!({
                "id": id,
                "name": user["Name"],
                "admin": admin,
                "prefs": prefs["CustomPrefs"],
            }));
        }
        Ok(json!({"bin": bin, "accounts": accounts}))
    }

    pub fn answer_trash(&self, target: &str, action: &str) -> Result<(), String> {
        let auth = self.jellyfin_auth()?;
        let shelves = self.shelves()?;
        let bin = &shelves["bin"];
        let owner = bin["owner"].as_str().ok_or("the Admin has no Corbeille")?;
        if action == "approve" {
            let path = Self::trash_prefs(owner);
            let mut prefs = self.fetch("JELLYFIN", &path, &auth)?;
            if !prefs["CustomPrefs"].is_object() {
                prefs["CustomPrefs"] = json!({});
            }
            let name = parse::trash(&shelves, "")
                .into_iter()
                .find(|proposal| proposal.target == target)
                .map_or_else(|| target.to_string(), |proposal| proposal.name);
            prefs["CustomPrefs"][format!("approved-{target}")] = json!(name);
            return deliver(self.agent.post(self.url("JELLYFIN", &path)?), &auth, &prefs);
        }
        let list = bin["id"].as_str().ok_or("the Admin has no Corbeille")?;
        let entries: Vec<&str> = bin["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| parse::target(item) == Some(target))
            .filter_map(|item| item["PlaylistItemId"].as_str())
            .collect();
        if entries.is_empty() {
            return Ok(());
        }
        let mut request = self.agent.delete(self.url(
            "JELLYFIN",
            &format!("/Playlists/{list}/Items?entryIds={}", entries.join(",")),
        )?);
        for (name, value) in &auth {
            request = request.header(*name, value);
        }
        request
            .call()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub fn uptime(&self) -> Result<BTreeMap<String, Uptime>, String> {
        let slug = self.var("UPTIME_KUMA_SLUG")?;
        let page = self.fetch("UPTIME_KUMA", &format!("/api/status-page/{slug}"), &vec![])?;
        let heartbeat = self.fetch(
            "UPTIME_KUMA",
            &format!("/api/status-page/heartbeat/{slug}"),
            &vec![],
        )?;
        let (fresh, mut weeks) = {
            let cached = self
                .weeks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match cached.as_ref() {
                Some((read, weeks)) => (read.elapsed() < WEEKS, weeks.clone()),
                None => (false, HashMap::new()),
            }
        };
        if !fresh {
            let ids: Vec<u64> = page["publicGroupList"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|group| group["monitorList"].as_array())
                .flatten()
                .filter_map(|monitor| monitor["id"].as_u64())
                .collect();
            let read: Vec<(u64, Option<f64>)> = thread::scope(|scope| {
                let pending: Vec<_> = ids
                    .iter()
                    .map(|id| (*id, scope.spawn(move || self.badge(*id))))
                    .collect();
                pending
                    .into_iter()
                    .map(|(id, handle)| (id, handle.join().ok().flatten()))
                    .collect()
            });
            for (id, percent) in read {
                if let Some(percent) = percent {
                    weeks.insert(id, percent);
                }
            }
            weeks.retain(|id, _| ids.contains(id));
            *self
                .weeks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) =
                Some((Instant::now(), weeks.clone()));
        }
        parse::uptimes(&page, &heartbeat, &weeks)
    }

    fn badge(&self, id: u64) -> Option<f64> {
        let url = self
            .url("UPTIME_KUMA", &format!("/api/badge/{id}/uptime/168"))
            .ok()?;
        let svg = self
            .agent
            .get(url)
            .call()
            .and_then(|mut response| {
                response
                    .body_mut()
                    .with_config()
                    .limit(BADGE)
                    .read_to_string()
            })
            .ok()?;
        parse::badge(&svg)
    }

    fn systems(&self) -> Result<Value, String> {
        let mut cached = self
            .systems
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((read, systems)) = cached.as_ref()
            && read.elapsed() < SYSTEMS
        {
            return Ok(systems.clone());
        }
        let systems = self.login_and_list()?;
        *cached = Some((Instant::now(), systems.clone()));
        Ok(systems)
    }

    fn beszel_login(&self) -> Result<Headers, String> {
        let login = self.post(
            &self.url("BESZEL", "/api/collections/_superusers/auth-with-password")?,
            &vec![],
            &json!({"identity": self.var("BESZEL_EMAIL")?, "password": self.var("BESZEL_PASSWORD")?}),
        )?;
        let token = login["token"]
            .as_str()
            .ok_or("Beszel gave no token")?
            .to_string();
        Ok(vec![("Authorization", format!("Bearer {token}"))])
    }

    fn login_and_list(&self) -> Result<Value, String> {
        let headers = self.beszel_login()?;
        let systems = self.fetch(
            "BESZEL",
            "/api/collections/systems/records?page=1&perPage=500",
            &headers,
        )?;
        let stats = self.fetch(
            "BESZEL",
            "/api/collections/system_stats/records?page=1&perPage=50&sort=-created&filter=type%3D%271m%27",
            &headers,
        )?;
        Ok(parse::with_stats(systems, &stats))
    }

    fn history(&self) -> Records {
        let id = parse::system_id(&self.systems()?, self.var("BESZEL_SYSTEM")?)?;
        let headers = self.beszel_login()?;
        let records = |window: &crate::health::Window| {
            self.fetch(
                "BESZEL",
                &format!(
                    "/api/collections/system_stats/records?page=1&perPage=100&sort=-created&filter=system%3D%27{id}%27%20%26%26%20type%3D%27{}%27",
                    window.kind
                ),
                &headers,
            )
        };
        Ok((
            records(&crate::health::DAY)?,
            records(&crate::health::WEEK)?,
        ))
    }

    pub fn health(&self, now: u64) -> Result<crate::health::View, String> {
        let mut cached = self
            .health
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let fresh = cached.as_ref().is_some_and(|(read, found)| {
            read.elapsed() < if found.is_ok() { HEALTH } else { RETRY }
        });
        if !fresh {
            *cached = Some((Instant::now(), self.history()));
        }
        let (day, week) = match cached.as_ref() {
            Some((_, Ok(found))) => found,
            Some((_, Err(error))) => return Err(error.clone()),
            None => return Err("Beszel gave no history".into()),
        };
        crate::health::view(day, week, now)
    }

    pub fn arr_tasks(&self, prefix: &str) -> Result<Value, String> {
        let version = if prefix == "PROWLARR" { "v1" } else { "v3" };
        let auth = self.key(prefix, "X-Api-Key")?;
        self.fetch(prefix, &format!("/api/{version}/system/task"), &auth)
    }

    pub fn jellyfin_tasks(&self) -> Result<Value, String> {
        let token = self.var("JELLYFIN_API_KEY")?;
        let auth = vec![("Authorization", format!("MediaBrowser Token=\"{token}\""))];
        self.fetch("JELLYFIN", "/ScheduledTasks", &auth)
    }

    fn recyclarr(&self, path: &str) -> Result<Value, String> {
        let key = self.var("RECYCLARR_API_KEY")?;
        let auth = vec![("Authorization", format!("Bearer {key}"))];
        self.fetch("RECYCLARR", path, &auth)
    }

    pub fn recyclarr_jobs(&self) -> Result<Value, String> {
        self.recyclarr("/api/v1/sync/jobs")
    }

    pub fn recyclarr_results(&self, id: &str) -> Result<Value, String> {
        self.recyclarr(&format!("/api/v1/sync/jobs/{id}/results"))
    }

    pub fn truenas_night(&self) -> Result<Value, String> {
        self.feed("UPS", "/night")
    }

    pub fn host(&self) -> parse::Parsed {
        parse::host(&self.systems()?, self.var("BESZEL_SYSTEM")?)
    }

    pub fn monitor(&self, url: &str) -> parse::Parsed {
        let started = Instant::now();
        let response = self
            .probe
            .get(url)
            .call()
            .map_err(|error| error.to_string())?;
        let elapsed = started.elapsed().as_millis() as u64;
        let status = response.status().as_u16();
        if status >= 400 {
            return Err(format!("http status: {status}"));
        }
        Ok(Reading {
            figures: vec![
                super::Figure {
                    label: "Status".into(),
                    value: status.to_string(),
                },
                super::Figure {
                    label: "Latency".into(),
                    value: format!("{} ms", count(elapsed)),
                },
            ],
            rows: vec![],
            posters: vec![],
            shelf: None,
            idle: None,
            links: vec![],
            health: vec![],
            metrics: vec![],
            uploads: vec![],
            trash: vec![],
        })
    }
}
