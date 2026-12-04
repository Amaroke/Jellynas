use crate::http;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const SERVICE_ACCOUNT: &str = "ratio";
const ADMINS: &str = "jellynas_admins";
const MEMBERS: &str =
    "{ users(filters: {memberOf: \"jellynas_users\"}) { id displayName groups { displayName } } }";
const PAGE: usize = 100;
const DECLINED: i64 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub admin: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grab {
    pub requester: Option<String>,
    pub free: bool,
}

pub trait Accounts {
    fn members(&self) -> Result<Vec<Member>, String>;
}

pub trait Requesters {
    fn grabs(&self, torrents: &[(String, String)]) -> Result<BTreeMap<String, Grab>, String>;
}

struct Api {
    name: &'static str,
    url: String,
    header: (&'static str, String),
    agent: ureq::Agent,
}

impl Api {
    fn new(name: &'static str, url: &str, header: (&'static str, String)) -> Result<Api, String> {
        Ok(Api {
            name,
            url: url.trim_end_matches('/').into(),
            header,
            agent: http::agent(None, 60)?,
        })
    }

    fn call(&self, path: &str, body: Option<Value>) -> Result<Value, String> {
        let method = if body.is_some() { "POST" } else { "GET" };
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
        serde_json::from_slice(&reply.body).map_err(|error| format!("{}: {error}", self.name))
    }
}

pub struct Lldap {
    url: String,
    password: String,
}

impl Lldap {
    pub fn new(url: &str, password: &str) -> Lldap {
        Lldap {
            url: url.into(),
            password: password.into(),
        }
    }
}

impl Accounts for Lldap {
    fn members(&self) -> Result<Vec<Member>, String> {
        let api = |token: &str| {
            let header = ("authorization", format!("Bearer {token}"));
            Api::new("lldap", &self.url, header)
        };
        let login = json!({"username": SERVICE_ACCOUNT, "password": self.password});
        let reply = api("")?.call("/auth/simple/login", Some(login))?;
        let token = reply["token"].as_str().ok_or("lldap sent no token")?;
        members_of(&api(token)?.call("/api/graphql", Some(json!({"query": MEMBERS})))?)
    }
}

fn members_of(reply: &Value) -> Result<Vec<Member>, String> {
    let users = reply["data"]["users"]
        .as_array()
        .ok_or("lldap sent no list of users")?;
    Ok(users
        .iter()
        .filter_map(|user| {
            let id = user["id"].as_str()?.to_lowercase();
            let name = user["displayName"].as_str().unwrap_or_default().trim();
            let groups = user["groups"].as_array();
            Some(Member {
                name: if name.is_empty() { &id } else { name }.into(),
                admin: groups
                    .into_iter()
                    .flatten()
                    .any(|group| group["displayName"] == ADMINS),
                id,
            })
        })
        .collect())
}

pub struct Library {
    radarr: Api,
    sonarr: Api,
    seerr: Api,
}

impl Library {
    pub fn new(
        radarr: (&str, &str),
        sonarr: (&str, &str),
        seerr: (&str, &str),
    ) -> Result<Library, String> {
        let api = |name, (url, key): (&str, &str)| Api::new(name, url, ("x-api-key", key.into()));
        Ok(Library {
            radarr: api("Radarr", radarr)?,
            sonarr: api("Sonarr", sonarr)?,
            seerr: api("Seerr", seerr)?,
        })
    }

    fn requests(&self) -> Result<Vec<Value>, String> {
        let mut found = vec![];
        loop {
            let skip = found.len();
            let path = format!("/api/v1/request?take={PAGE}&skip={skip}&filter=all&sort=added");
            let reply = self.seerr.call(&path, None)?;
            let page = reply["results"]
                .as_array()
                .ok_or("Seerr sent no list of Requests")?;
            found.extend(page.iter().cloned());
            if page.len() < PAGE {
                return Ok(found);
            }
        }
    }
}

impl Requesters for Library {
    fn grabs(&self, torrents: &[(String, String)]) -> Result<BTreeMap<String, Grab>, String> {
        let first = first_requests(&self.requests()?);
        torrents
            .iter()
            .map(|(hash, origin)| {
                let (app, included) = if origin == "radarr" {
                    (&self.radarr, "includeMovie")
                } else {
                    (&self.sonarr, "includeSeries")
                };
                let path = format!(
                    "/api/v3/history?page=1&pageSize=100&sortKey=date&sortDirection=descending&{included}=true&downloadId={}",
                    hash.to_uppercase()
                );
                Ok((hash.clone(), grab_of(&app.call(&path, None)?, &first)))
            })
            .collect()
    }
}

type Media = (&'static str, i64);

fn first_requests(requests: &[Value]) -> BTreeMap<Media, String> {
    let mut first: BTreeMap<Media, (i64, String)> = BTreeMap::new();
    for request in requests {
        if request["status"].as_i64() == Some(DECLINED) {
            continue;
        }
        let media = if request["type"] == "movie" {
            request["media"]["tmdbId"].as_i64().map(|id| ("movie", id))
        } else {
            request["media"]["tvdbId"].as_i64().map(|id| ("tv", id))
        };
        let (Some(media), Some(id)) = (media, request["id"].as_i64()) else {
            continue;
        };
        let requester = request["requestedBy"]["jellyfinUsername"]
            .as_str()
            .unwrap_or_default()
            .to_lowercase();
        if first.get(&media).is_none_or(|(known, _)| id < *known) {
            first.insert(media, (id, requester));
        }
    }
    first
        .into_iter()
        .map(|(media, (_, requester))| (media, requester))
        .collect()
}

fn grab_of(history: &Value, first: &BTreeMap<Media, String>) -> Grab {
    let records = || history["records"].as_array().into_iter().flatten();
    let media = records().find_map(|record| {
        let movie = record["movie"]["tmdbId"].as_i64().map(|id| ("movie", id));
        movie.or_else(|| record["series"]["tvdbId"].as_i64().map(|id| ("tv", id)))
    });
    Grab {
        requester: media.and_then(|media| first.get(&media).cloned()),
        free: records()
            .filter_map(|record| record["data"]["indexerFlags"].as_str())
            .flat_map(|flags| flags.split(','))
            .any(|flag| flag.trim().trim_start_matches("G_") == "Freeleech"),
    }
}

#[cfg(test)]
pub mod fakes {
    use super::*;
    use std::cell::RefCell;

    pub struct FakeAccounts(pub RefCell<Option<Vec<Member>>>);

    impl FakeAccounts {
        pub fn new(ids: &[&str]) -> FakeAccounts {
            let found = FakeAccounts(RefCell::new(None));
            found.set(ids);
            found
        }

        pub fn set(&self, ids: &[&str]) {
            let members = ids.iter().map(|id| Member {
                id: id.to_string(),
                name: id.to_uppercase(),
                admin: *id == "boss",
            });
            *self.0.borrow_mut() = Some(members.collect());
        }
    }

    impl Accounts for FakeAccounts {
        fn members(&self) -> Result<Vec<Member>, String> {
            self.0.borrow().clone().ok_or("lldap is down".into())
        }
    }

    #[derive(Default)]
    pub struct FakeRequesters {
        pub grabs: BTreeMap<String, Grab>,
        pub down: std::cell::Cell<bool>,
    }

    impl Requesters for FakeRequesters {
        fn grabs(&self, torrents: &[(String, String)]) -> Result<BTreeMap<String, Grab>, String> {
            if self.down.get() {
                return Err("Seerr is down".into());
            }
            Ok(torrents
                .iter()
                .filter_map(|(hash, _)| Some((hash.clone(), self.grabs.get(hash)?.clone())))
                .collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_members_of_lldap_tell_the_admin_apart() {
        let reply = json!({"data": {"users": [
            {"id": "amaroke", "displayName": "Amaroke", "groups": [{"displayName": "jellynas_admins"}]},
            {"id": "renee", "displayName": " ", "groups": [{"displayName": "jellynas_users"}]},
        ]}});
        let members = members_of(&reply).unwrap();
        assert!(members[0].admin);
        assert_eq!("Amaroke", members[0].name);
        assert!(!members[1].admin);
        assert_eq!("renee", members[1].name);
        assert!(members_of(&json!({"errors": []})).is_err());
    }

    #[test]
    fn the_first_request_not_declined_names_the_requester_of_a_grab() {
        let request = |id: i64, kind: &str, status: i64, by: &str| {
            json!({"id": id, "type": kind, "status": status,
                "media": {"tmdbId": 7, "tvdbId": if kind == "tv" { json!(7) } else { Value::Null }},
                "requestedBy": {"jellyfinUsername": by}})
        };
        let first = first_requests(&[
            request(9, "movie", 2, "late"),
            request(5, "movie", 5, "Renee"),
            request(2, "movie", 3, "declined"),
            request(6, "tv", 2, "otto"),
        ]);
        let grab = |record: Value| grab_of(&json!({"records": [record]}), &first);
        let movie = grab(json!({"movie": {"tmdbId": 7}, "data": {"indexerFlags": "0"}}));
        assert_eq!(Some("renee".to_string()), movie.requester);
        assert!(!movie.free);
        let show = grab(json!({"series": {"tvdbId": 7, "tmdbId": 1}, "data": {}}));
        assert_eq!(Some("otto".to_string()), show.requester);
        assert_eq!(None, grab(json!({"movie": {"tmdbId": 8}})).requester);
        assert_eq!(Grab::default(), grab_of(&json!({"records": []}), &first));
    }

    #[test]
    fn only_a_full_freeleech_is_free() {
        let free = |flags: &str| {
            let history = json!({"records": [{"data": {"indexerFlags": flags}}]});
            grab_of(&history, &BTreeMap::new()).free
        };
        assert!(free("G_Freeleech"));
        assert!(free("G_Internal, G_Freeleech"));
        assert!(free("Freeleech"));
        assert!(!free("G_Halfleech"));
        assert!(!free("G_Freeleech75"));
        assert!(!free("0"));
        let imported = json!({"records": [
            {"eventType": "downloadFolderImported", "data": {}},
            {"eventType": "grabbed", "data": {"indexerFlags": "Freeleech"}},
        ]});
        assert!(grab_of(&imported, &BTreeMap::new()).free);
    }
}
