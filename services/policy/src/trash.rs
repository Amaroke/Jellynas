use crate::api::Api;
use crate::hiding::{found, is_item_id};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const BIN: &str = "Corbeille";
pub const PROPOSALS: &str = "Propositions";
const ANNOUNCED: &str = "announced-";
const KINDS: &str = "Movie,Series";
const PAGE: usize = 500;
const DECLINED_REQUEST: u64 = 3;

pub struct World<'a> {
    pub jellyfin: &'a dyn Api,
    pub seerr: &'a dyn Api,
    pub radarr: Option<&'a dyn Api>,
    pub sonarr: Option<&'a dyn Api>,
    pub discord: Option<&'a dyn Api>,
}

fn preferences(user: &str) -> String {
    format!("/DisplayPreferences/jellynas-trash?userId={user}&client=jellynas")
}

fn playlists(user: &str) -> String {
    format!("/Items?userId={user}&recursive=true&includeItemTypes=Playlist")
}

fn playlist_items(playlist: &str, user: &str) -> String {
    format!("/Playlists/{playlist}/Items?userId={user}")
}

fn added(playlist: &str, target: &str, user: &str) -> String {
    format!("/Playlists/{playlist}/Items?ids={target}&userId={user}")
}

fn removed(playlist: &str, entries: &[&str]) -> String {
    format!("/Playlists/{playlist}/Items?entryIds={}", entries.join(","))
}

fn items(ids: &[&str]) -> String {
    format!(
        "/Items?ids={}&recursive=true&includeItemTypes={KINDS}&fields=ProviderIds",
        ids.join(",")
    )
}

fn marked(prefs: &Value) -> BTreeSet<String> {
    prefs["CustomPrefs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, name)| name.as_str().is_some_and(|name| !name.is_empty()))
        .filter_map(|(key, _)| key.strip_prefix(ANNOUNCED))
        .filter(|id| is_item_id(id))
        .map(String::from)
        .collect()
}

struct Account {
    id: String,
    name: String,
    admin: bool,
}

struct Entry {
    entry: String,
    target: String,
    name: String,
}

fn entry(value: &Value) -> Option<Entry> {
    let (target, name) = match value["Type"].as_str()? {
        "Movie" | "Series" => (value["Id"].as_str()?, &value["Name"]),
        "Episode" | "Season" => (value["SeriesId"].as_str()?, &value["SeriesName"]),
        _ => return None,
    };
    Some(Entry {
        entry: value["PlaylistItemId"].as_str()?.to_string(),
        target: target.to_string(),
        name: name.as_str().unwrap_or("?").to_string(),
    })
}

struct Shelf {
    account: usize,
    id: String,
    fresh: bool,
    entries: Vec<Entry>,
}

impl Shelf {
    fn holds(&self, target: &str) -> bool {
        self.entries.iter().any(|entry| entry.target == target)
    }

    fn drop(&self, world: &World, targets: &BTreeSet<String>) -> Result<bool, String> {
        let entries: Vec<&str> = self
            .entries
            .iter()
            .filter(|entry| targets.contains(&entry.target))
            .map(|entry| entry.entry.as_str())
            .collect();
        if entries.is_empty() {
            return Ok(false);
        }
        world
            .jellyfin
            .send("DELETE", &removed(&self.id, &entries), &json!({}))?;
        Ok(true)
    }
}

fn shelf(world: &World, accounts: &[Account], account: usize, name: &str) -> Result<Shelf, String> {
    let user = &accounts[account].id;
    let listed = found(&world.jellyfin.get(&playlists(user))?);
    let kept = listed
        .iter()
        .find(|playlist| playlist["Name"].as_str() == Some(name))
        .and_then(|playlist| playlist["Id"].as_str());
    let (id, fresh) = match kept {
        Some(id) => (id.to_string(), false),
        None => {
            let made = world.jellyfin.post(
                "/Playlists",
                &json!({"Name": name, "UserId": user, "MediaType": "Video", "IsPublic": false}),
            )?;
            let id = made["Id"].as_str().ok_or(format!(
                "Jellyfin made no playlist {name} for {}",
                accounts[account].name
            ))?;
            println!(
                "Trash: made the playlist {name} of {}",
                accounts[account].name
            );
            (id.to_string(), true)
        }
    };
    let entries = if fresh {
        vec![]
    } else {
        found(&world.jellyfin.get(&playlist_items(&id, user))?)
            .iter()
            .filter_map(entry)
            .collect()
    };
    Ok(Shelf {
        account,
        id,
        fresh,
        entries,
    })
}

struct Keeper {
    proposals: Shelf,
    prefs: Value,
}

struct Board {
    accounts: Vec<Account>,
    bins: Vec<Shelf>,
    keeper: Keeper,
}

impl Board {
    fn keeper_id(&self) -> &str {
        &self.accounts[self.keeper.proposals.account].id
    }

    fn bins(&self, admin: bool) -> impl Iterator<Item = &Shelf> {
        self.bins
            .iter()
            .filter(move |bin| self.accounts[bin.account].admin == admin)
    }

    fn approved(&self) -> BTreeMap<String, String> {
        self.bins(true)
            .flat_map(|bin| &bin.entries)
            .map(|entry| (entry.target.clone(), entry.name.clone()))
            .collect()
    }

    fn proposed(&self) -> BTreeMap<String, (String, Vec<String>)> {
        let mut proposed: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
        for bin in self.bins(false) {
            let who = &self.accounts[bin.account].name;
            for entry in &bin.entries {
                let (_, names) = proposed
                    .entry(entry.target.clone())
                    .or_insert_with(|| (entry.name.clone(), vec![]));
                if !names.contains(who) {
                    names.push(who.clone());
                }
            }
        }
        proposed
    }

    fn fresh(&self) -> usize {
        self.bins
            .iter()
            .chain([&self.keeper.proposals])
            .filter(|shelf| shelf.fresh)
            .count()
    }
}

fn read(world: &World) -> Result<Board, String> {
    let users = world.jellyfin.get("/Users")?;
    let mut accounts = vec![];
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        accounts.push(Account {
            id: user["Id"]
                .as_str()
                .ok_or("a user of Jellyfin has no Id")?
                .to_string(),
            name: user["Name"].as_str().unwrap_or("?").to_string(),
            admin: user["Policy"]["IsAdministrator"] == json!(true),
        });
    }
    let keeper = accounts
        .iter()
        .position(|account| account.admin)
        .ok_or("Jellyfin has no Admin to decide on the proposals")?;
    let mut bins = vec![];
    for account in 0..accounts.len() {
        bins.push(shelf(world, &accounts, account, BIN)?);
    }
    let proposals = shelf(world, &accounts, keeper, PROPOSALS)?;
    let prefs = world.jellyfin.get(&preferences(&accounts[keeper].id))?;
    Ok(Board {
        accounts,
        bins,
        keeper: Keeper { proposals, prefs },
    })
}

fn remember(
    world: &World,
    board: &Board,
    changes: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut prefs = board.keeper.prefs.clone();
    if !prefs["CustomPrefs"].is_object() {
        prefs["CustomPrefs"] = json!({});
    }
    let custom = prefs["CustomPrefs"].as_object_mut().unwrap();
    for (target, name) in changes {
        let key = format!("{ANNOUNCED}{target}");
        match name {
            Some(name) => custom.insert(key, json!(name)),
            None => custom.remove(&key),
        };
    }
    world
        .jellyfin
        .send("POST", &preferences(board.keeper_id()), &prefs)
}

fn announce(world: &World, names: &[String], item: &str) -> Result<(), String> {
    let Some(discord) = world.discord else {
        return Ok(());
    };
    let message = json!({
        "username": "Corbeille",
        "allowed_mentions": {"parse": []},
        "content": format!(
            "{} propose de supprimer {item}. Pour approuver, ajoute-le à ta playlist {BIN} dans Jellyfin. Pour refuser, retire-le de ta playlist {PROPOSALS}.",
            names.join(", ")
        ),
    });
    discord.send("POST", "", &message)
}

fn outcome(changed: usize, errors: Vec<String>) -> Result<usize, String> {
    if errors.is_empty() {
        Ok(changed)
    } else {
        Err(errors.join(", "))
    }
}

pub fn sync(world: &World) -> Result<usize, String> {
    let board = read(world)?;
    let proposed = board.proposed();
    let approved = board.approved();
    let proposals = &board.keeper.proposals;
    let stored = marked(&board.keeper.prefs);
    let announced: BTreeSet<&String> = if proposals.fresh {
        BTreeSet::new()
    } else {
        stored.iter().collect()
    };
    let mut changed = board.fresh();
    let mut errors = vec![];
    let mut changes: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (target, (name, names)) in &proposed {
        if !announced.contains(target) {
            if !proposals.holds(target) {
                let path = added(&proposals.id, target, board.keeper_id());
                if let Err(error) = world.jellyfin.send("POST", &path, &json!({})) {
                    errors.push(error);
                    continue;
                }
            }
            changes.insert(target.clone(), Some(name.clone()));
            changed += 1;
            if let Err(error) = announce(world, names, name) {
                errors.push(error);
            }
        } else if !proposals.holds(target) && !approved.contains_key(target) {
            let declined = BTreeSet::from([target.clone()]);
            for bin in board.bins(false) {
                if let Err(error) = bin.drop(world, &declined) {
                    errors.push(error);
                }
            }
            println!("Trash: the Admin declined {name}");
            changes.insert(target.clone(), None);
            changed += 1;
        }
    }
    let withdrawn: BTreeSet<String> = stored
        .iter()
        .filter(|target| !proposed.contains_key(*target))
        .cloned()
        .collect();
    if !withdrawn.is_empty() {
        if let Err(error) = proposals.drop(world, &withdrawn) {
            errors.push(error);
        }
        for target in withdrawn {
            changes.insert(target, None);
            changed += 1;
        }
    }
    if let Err(error) = remember(world, &board, &changes) {
        errors.push(error);
    }
    outcome(changed, errors)
}

struct Request {
    id: u64,
    media: Option<u64>,
    movie: bool,
    tmdb: Option<String>,
    tvdb: Option<String>,
}

struct Item {
    name: String,
    movie: bool,
    tmdb: Option<String>,
    tvdb: Option<String>,
}

impl Request {
    fn of(&self, item: &Item) -> bool {
        self.movie == item.movie
            && ((self.tmdb.is_some() && self.tmdb == item.tmdb)
                || (!self.movie && self.tvdb.is_some() && self.tvdb == item.tvdb))
    }
}

fn number(value: &Value) -> Option<String> {
    value.as_u64().map(|number| number.to_string()).or_else(|| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(String::from)
    })
}

fn requests(page: &Value) -> Result<Vec<Request>, String> {
    Ok(page["results"]
        .as_array()
        .ok_or("Seerr sent no list of requests")?
        .iter()
        .filter(|request| request["status"].as_u64() != Some(DECLINED_REQUEST))
        .filter_map(|request| {
            let media = &request["media"];
            Some(Request {
                id: request["id"].as_u64()?,
                media: media["id"].as_u64(),
                movie: request["type"].as_str()? == "movie",
                tmdb: number(&media["tmdbId"]),
                tvdb: number(&media["tvdbId"]),
            })
        })
        .collect())
}

fn item(value: &Value) -> Option<(String, Item)> {
    let ids = &value["ProviderIds"];
    Some((
        value["Id"].as_str()?.to_string(),
        Item {
            name: value["Name"].as_str().unwrap_or("?").to_string(),
            movie: match value["Type"].as_str()? {
                "Movie" => true,
                "Series" => false,
                _ => return None,
            },
            tmdb: number(&ids["Tmdb"]),
            tvdb: number(&ids["Tvdb"]),
        },
    ))
}

fn page_of_requests(skip: usize) -> String {
    format!("/request?take={PAGE}&skip={skip}&filter=all")
}

fn every_request(seerr: &dyn Api) -> Result<Vec<Request>, String> {
    let mut found = vec![];
    let mut skip = 0;
    loop {
        let page = seerr.get(&page_of_requests(skip))?;
        let count = page["results"].as_array().map_or(0, Vec::len);
        found.extend(requests(&page)?);
        if count < PAGE {
            return Ok(found);
        }
        skip += PAGE;
    }
}

fn remove_from_arr(world: &World, item: &Item) -> Result<(), String> {
    let (api, name, id, lookup, path, exclusion) = if item.movie {
        (
            world.radarr,
            "Radarr",
            &item.tmdb,
            "/movie?tmdbId=",
            "/movie",
            "addImportExclusion",
        )
    } else {
        (
            world.sonarr,
            "Sonarr",
            &item.tvdb,
            "/series?tvdbId=",
            "/series",
            "addImportListExclusion",
        )
    };
    let api = api.ok_or(format!("no API key for {name}, {} stays", item.name))?;
    let id = id
        .as_ref()
        .ok_or(format!("{} has no id {name} can look up", item.name))?;
    let listed = api.get(&format!("{lookup}{id}"))?;
    let listed = listed
        .as_array()
        .ok_or(format!("{name} sent no list for {}", item.name))?;
    for found in listed {
        let number = found["id"]
            .as_u64()
            .ok_or(format!("{name} sent {} without an id", item.name))?;
        api.send(
            "DELETE",
            &format!("{path}/{number}?deleteFiles=true&{exclusion}=false"),
            &Value::Null,
        )?;
    }
    Ok(())
}

fn clear_requests(world: &World, requests: &[Request], item: &Item) -> Result<(), String> {
    let mut media = BTreeSet::new();
    for request in requests.iter().filter(|request| request.of(item)) {
        world
            .seerr
            .send("DELETE", &format!("/request/{}", request.id), &json!({}))?;
        media.extend(request.media);
    }
    for id in media {
        world
            .seerr
            .send("DELETE", &format!("/media/{id}"), &json!({}))?;
    }
    Ok(())
}

pub fn empty(world: &World) -> Result<usize, String> {
    let board = read(world)?;
    let approved = board.approved();
    if approved.is_empty() {
        return Ok(0);
    }
    let ids: Vec<&str> = approved.keys().map(String::as_str).collect();
    let listed: BTreeMap<String, Item> = found(&world.jellyfin.get(&items(&ids))?)
        .iter()
        .filter_map(item)
        .collect();
    let requests = every_request(world.seerr)?;
    let mut done = BTreeSet::new();
    let mut errors = vec![];
    for (id, item) in &listed {
        match remove_from_arr(world, item).and_then(|()| clear_requests(world, &requests, item)) {
            Ok(()) => {
                println!("Trash: removed {}", item.name);
                done.insert(id.clone());
            }
            Err(error) => errors.push(error),
        }
    }
    if done.is_empty() {
        return outcome(0, errors);
    }
    for shelf in board.bins.iter().chain([&board.keeper.proposals]) {
        if let Err(error) = shelf.drop(world, &done) {
            errors.push(error);
        }
    }
    let stored = marked(&board.keeper.prefs);
    let forgotten: BTreeMap<String, Option<String>> = done
        .iter()
        .filter(|id| stored.contains(*id))
        .map(|id| (id.clone(), None))
        .collect();
    if let Err(error) = remember(world, &board, &forgotten) {
        errors.push(error);
    }
    outcome(done.len(), errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;

    const MOVIE: &str = "0123456789abcdef0123456789abcdef";
    const SHOW: &str = "fedcba9876543210fedcba9876543210";
    const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const LENA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const RENEE: &str = "dddddddddddddddddddddddddddddddd";

    fn bin_of(user: &str) -> String {
        format!("bin-{}", &user[..4])
    }

    const PROPOSED: &str = "proposals";

    fn movie_entry(entry: &str) -> Value {
        json!({"Id": MOVIE, "Name": "Heat", "Type": "Movie", "PlaylistItemId": entry})
    }

    fn episode_entry(entry: &str, episode: &str) -> Value {
        json!({"Id": episode, "Name": "Secrets", "Type": "Episode", "SeriesId": SHOW, "SeriesName": "Dark", "PlaylistItemId": entry})
    }

    struct Setup {
        bins: Vec<(&'static str, &'static str, bool, Vec<Value>)>,
        proposals: Option<Vec<Value>>,
        announced: Vec<&'static str>,
        requests: Vec<Value>,
    }

    struct Apps {
        jellyfin: Fake,
        seerr: Fake,
        radarr: Fake,
        sonarr: Fake,
        discord: Fake,
    }

    impl Apps {
        fn world(&self) -> World<'_> {
            World {
                jellyfin: &self.jellyfin,
                seerr: &self.seerr,
                radarr: Some(&self.radarr),
                sonarr: Some(&self.sonarr),
                discord: Some(&self.discord),
            }
        }
    }

    fn apps(setup: Setup) -> Apps {
        let mut pages = BTreeMap::new();
        let users: Vec<Value> = setup
            .bins
            .iter()
            .map(|(id, name, admin, _)| json!({"Id": id, "Name": name, "Policy": {"IsAdministrator": admin}}))
            .collect();
        pages.insert("/Users".to_string(), json!(users));
        for (id, _, admin, entries) in &setup.bins {
            let mut lists = vec![json!({"Id": bin_of(id), "Name": BIN})];
            if *admin && let Some(proposals) = &setup.proposals {
                lists.push(json!({"Id": PROPOSED, "Name": PROPOSALS}));
                pages.insert(playlist_items(PROPOSED, id), json!({"Items": proposals}));
            }
            pages.insert(playlists(id), json!({"Items": lists}));
            pages.insert(playlist_items(&bin_of(id), id), json!({"Items": entries}));
        }
        pages.insert("/Playlists".to_string(), json!({"Id": "made"}));
        let mut custom = json!({"chromecastVersion": "stable"});
        for id in &setup.announced {
            custom[format!("{ANNOUNCED}{id}")] = json!("Heat");
        }
        pages.insert(
            preferences(ADMIN),
            json!({"Id": "x", "CustomPrefs": custom}),
        );
        pages.insert(
            items(&[MOVIE]),
            json!({"Items": [{"Id": MOVIE, "Name": "Heat", "Type": "Movie", "ProviderIds": {"Tmdb": "949"}}]}),
        );
        pages.insert(
            items(&[SHOW]),
            json!({"Items": [{"Id": SHOW, "Name": "Dark", "Type": "Series", "ProviderIds": {"Tmdb": "70523", "Tvdb": "334824"}}]}),
        );
        Apps {
            jellyfin: Fake::new(pages),
            seerr: Fake::new(BTreeMap::from([(
                page_of_requests(0),
                json!({"pageInfo": {}, "results": setup.requests}),
            )])),
            radarr: Fake::new(BTreeMap::from([(
                "/movie?tmdbId=949".to_string(),
                json!([{"id": 31, "tmdbId": 949}]),
            )])),
            sonarr: Fake::new(BTreeMap::from([(
                "/series?tvdbId=334824".to_string(),
                json!([{"id": 41, "tvdbId": 334824}]),
            )])),
            discord: Fake::new(BTreeMap::new()),
        }
    }

    fn heat() -> Value {
        json!({"id": 11, "status": 2, "type": "movie", "media": {"id": 101, "tmdbId": 949}})
    }

    fn dark() -> Value {
        json!({"id": 12, "status": 2, "type": "tv", "media": {"id": 102, "tmdbId": 70523, "tvdbId": 334824}})
    }

    fn admin(entries: Vec<Value>) -> (&'static str, &'static str, bool, Vec<Value>) {
        (ADMIN, "admin", true, entries)
    }

    fn lena(entries: Vec<Value>) -> (&'static str, &'static str, bool, Vec<Value>) {
        (LENA, "Lena", false, entries)
    }

    fn renee(entries: Vec<Value>) -> (&'static str, &'static str, bool, Vec<Value>) {
        (RENEE, "Renee", false, entries)
    }

    fn announced(apps: &Apps, index: usize) -> Value {
        apps.jellyfin.body(index)["CustomPrefs"].clone()
    }

    #[test]
    fn a_proposal_lands_in_the_proposals_of_the_admin_and_is_told_once() {
        let apps = apps(Setup {
            bins: vec![
                admin(vec![]),
                lena(vec![movie_entry("e1")]),
                renee(vec![movie_entry("t1")]),
            ],
            proposals: Some(vec![]),
            announced: vec![],
            requests: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec![
                format!("POST {}", added(PROPOSED, MOVIE, ADMIN)),
                format!("POST {}", preferences(ADMIN)),
            ],
            apps.jellyfin.paths()
        );
        assert_eq!(
            json!("Heat"),
            announced(&apps, 1)[format!("{ANNOUNCED}{MOVIE}")]
        );
        assert_eq!(json!("stable"), announced(&apps, 1)["chromecastVersion"]);
        let told = apps.discord.body(0)["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            told.contains("Lena, Renee") && told.contains("Heat"),
            "{told}"
        );
    }

    #[test]
    fn an_episode_proposes_its_whole_show() {
        let apps = apps(Setup {
            bins: vec![
                admin(vec![]),
                lena(vec![
                    episode_entry("e1", "1111"),
                    episode_entry("e2", "2222"),
                ]),
            ],
            proposals: Some(vec![]),
            announced: vec![],
            requests: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            format!("POST {}", added(PROPOSED, SHOW, ADMIN)),
            apps.jellyfin.paths()[0]
        );
        let told = apps.discord.body(0)["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(told.contains("Dark"), "{told}");
    }

    #[test]
    fn a_proposal_already_told_needs_nothing() {
        let apps = apps(Setup {
            bins: vec![admin(vec![]), lena(vec![movie_entry("e1")])],
            proposals: Some(vec![movie_entry("p1")]),
            announced: vec![MOVIE],
            requests: vec![],
        });
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.jellyfin.paths().is_empty());
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_proposal_the_admin_removed_from_the_proposals_is_declined() {
        let apps = apps(Setup {
            bins: vec![
                admin(vec![]),
                lena(vec![movie_entry("e1")]),
                renee(vec![movie_entry("t1")]),
            ],
            proposals: Some(vec![]),
            announced: vec![MOVIE],
            requests: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec![
                format!("DELETE {}", removed(&bin_of(LENA), &["e1"])),
                format!("DELETE {}", removed(&bin_of(RENEE), &["t1"])),
                format!("POST {}", preferences(ADMIN)),
            ],
            apps.jellyfin.paths()
        );
        assert_eq!(None, announced(&apps, 2).get(format!("{ANNOUNCED}{MOVIE}")));
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_proposal_the_admin_approved_is_not_declined_when_it_leaves_the_proposals() {
        let apps = apps(Setup {
            bins: vec![
                admin(vec![movie_entry("a1")]),
                lena(vec![movie_entry("e1")]),
            ],
            proposals: Some(vec![]),
            announced: vec![MOVIE],
            requests: vec![],
        });
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn a_withdrawn_proposal_leaves_the_proposals() {
        let apps = apps(Setup {
            bins: vec![admin(vec![]), lena(vec![])],
            proposals: Some(vec![movie_entry("p1")]),
            announced: vec![MOVIE],
            requests: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec![
                format!("DELETE {}", removed(PROPOSED, &["p1"])),
                format!("POST {}", preferences(ADMIN)),
            ],
            apps.jellyfin.paths()
        );
    }

    #[test]
    fn a_missing_playlist_is_made_and_a_new_proposals_list_tells_again() {
        let apps = apps(Setup {
            bins: vec![admin(vec![]), lena(vec![movie_entry("e1")])],
            proposals: None,
            announced: vec![MOVIE],
            requests: vec![],
        });
        assert_eq!(Ok(2), sync(&apps.world()));
        let paths = apps.jellyfin.paths();
        assert_eq!("POST /Playlists", paths[0]);
        assert_eq!(json!(PROPOSALS), apps.jellyfin.body(0)["Name"]);
        assert_eq!(json!(ADMIN), apps.jellyfin.body(0)["UserId"]);
        assert_eq!(json!(false), apps.jellyfin.body(0)["IsPublic"]);
        assert_eq!(format!("POST {}", added("made", MOVIE, ADMIN)), paths[1]);
        assert_eq!(1, apps.discord.paths().len());
    }

    #[test]
    fn nothing_is_deleted_without_the_admin() {
        let apps = apps(Setup {
            bins: vec![admin(vec![]), lena(vec![movie_entry("e1")])],
            proposals: Some(vec![movie_entry("p1")]),
            announced: vec![MOVIE],
            requests: vec![heat()],
        });
        assert_eq!(Ok(0), empty(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
        assert!(apps.seerr.paths().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn an_approved_movie_leaves_radarr_seerr_and_every_playlist() {
        let apps = apps(Setup {
            bins: vec![
                admin(vec![movie_entry("a1")]),
                lena(vec![movie_entry("e1")]),
            ],
            proposals: Some(vec![movie_entry("p1")]),
            announced: vec![MOVIE],
            requests: vec![heat()],
        });
        assert_eq!(Ok(1), empty(&apps.world()));
        assert_eq!(
            vec!["DELETE /movie/31?deleteFiles=true&addImportExclusion=false"],
            apps.radarr.paths()
        );
        assert_eq!(
            vec!["DELETE /request/11", "DELETE /media/101"],
            apps.seerr.paths()
        );
        assert_eq!(
            vec![
                format!("DELETE {}", removed(&bin_of(ADMIN), &["a1"])),
                format!("DELETE {}", removed(&bin_of(LENA), &["e1"])),
                format!("DELETE {}", removed(PROPOSED, &["p1"])),
                format!("POST {}", preferences(ADMIN)),
            ],
            apps.jellyfin.paths()
        );
    }

    #[test]
    fn an_approved_show_leaves_sonarr_with_its_files() {
        let apps = apps(Setup {
            bins: vec![admin(vec![episode_entry("a1", "1111")]), renee(vec![])],
            proposals: Some(vec![]),
            announced: vec![],
            requests: vec![dark()],
        });
        assert_eq!(Ok(1), empty(&apps.world()));
        assert_eq!(
            vec!["DELETE /series/41?deleteFiles=true&addImportListExclusion=false"],
            apps.sonarr.paths()
        );
        assert!(apps.radarr.paths().is_empty());
        assert_eq!(
            vec!["DELETE /request/12", "DELETE /media/102"],
            apps.seerr.paths()
        );
    }

    #[test]
    fn a_movie_radarr_cannot_remove_stays_everywhere() {
        let mut apps = apps(Setup {
            bins: vec![admin(vec![movie_entry("a1")]), lena(vec![])],
            proposals: Some(vec![]),
            announced: vec![],
            requests: vec![heat()],
        });
        apps.radarr = Fake::new(BTreeMap::new());
        assert!(empty(&apps.world()).is_err());
        assert!(apps.seerr.paths().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn a_request_past_the_first_page_of_seerr_is_cleared() {
        let mut apps = apps(Setup {
            bins: vec![admin(vec![movie_entry("a1")])],
            proposals: Some(vec![]),
            announced: vec![],
            requests: vec![],
        });
        let first: Vec<Value> = (0..PAGE as u64)
            .map(|id| json!({"id": 1000 + id, "status": 2, "type": "movie", "media": {"id": id, "tmdbId": id + 5000}}))
            .collect();
        apps.seerr = Fake::new(BTreeMap::from([
            (page_of_requests(0), json!({"results": first})),
            (page_of_requests(PAGE), json!({"results": [heat()]})),
        ]));
        assert_eq!(Ok(1), empty(&apps.world()));
        assert_eq!(
            vec!["DELETE /request/11", "DELETE /media/101"],
            apps.seerr.paths()
        );
    }
}
