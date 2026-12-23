use crate::api::Api;
use crate::hiding::found;
use crate::proposal::{self, Stage};
use common::discord::Posts;
use common::trash::{APPROVED, DECLINED, POSTED, is_item_id, preferences};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const BIN: &str = "Corbeille";
const OLD_PROPOSALS: &str = "Propositions";
const PROPOSED: &str = "trash-";
const ANNOUNCED: &str = "announced-";
const KINDS: &str = "Movie,Series";
const PAGE: usize = 500;
const DECLINED_REQUEST: u64 = 3;
pub const CHANNEL: &str = "/settings/notifications/discord";

pub struct World<'a> {
    pub jellyfin: &'a dyn Api,
    pub seerr: &'a dyn Api,
    pub radarr: Option<&'a dyn Api>,
    pub sonarr: Option<&'a dyn Api>,
    pub discord: Option<&'a dyn Api>,
    pub bot: Option<&'a dyn Posts>,
}

pub fn channel(seerr: &dyn Api) -> Result<Option<String>, String> {
    let settings = seerr
        .get(CHANNEL)
        .map_err(|error| format!("Seerr: {error}"))?;
    if settings["enabled"] != json!(true) {
        return Ok(None);
    }
    Ok(settings["options"]["webhookUrl"]
        .as_str()
        .map(str::trim)
        .filter(|url| url.starts_with("https://discord.com/api/webhooks/"))
        .map(String::from))
}

fn playlists(user: &str) -> String {
    format!("/Items?userId={user}&recursive=true&includeItemTypes=Playlist")
}

fn playlist_items(playlist: &str, user: &str) -> String {
    format!("/Playlists/{playlist}/Items?userId={user}")
}

fn added(playlist: &str, targets: &[&str], user: &str) -> String {
    format!(
        "/Playlists/{playlist}/Items?ids={}&userId={user}",
        targets.join(",")
    )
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

fn marked(prefs: &Value, prefix: &str) -> BTreeMap<String, String> {
    prefs["CustomPrefs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, name)| {
            let id = key.strip_prefix(prefix).filter(|id| is_item_id(id))?;
            let name = name.as_str().filter(|name| !name.is_empty())?;
            Some((id.to_string(), name.to_string()))
        })
        .collect()
}

struct Account {
    id: String,
    name: String,
    admin: bool,
    lists: Vec<Value>,
    prefs: Value,
}

impl Account {
    fn proposed(&self) -> BTreeMap<String, String> {
        marked(&self.prefs, PROPOSED)
    }

    fn sees(&self, playlist: &str) -> bool {
        self.lists
            .iter()
            .any(|list| list["Id"].as_str() == Some(playlist))
    }

    fn named(&self, name: &str) -> Vec<String> {
        self.lists
            .iter()
            .filter(|list| list["Name"].as_str() == Some(name))
            .filter_map(|list| list["Id"].as_str().map(String::from))
            .collect()
    }
}

struct Entry {
    entry: String,
    item: String,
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
        item: value["Id"].as_str()?.to_string(),
        target: target.to_string(),
        name: name.as_str().unwrap_or("?").to_string(),
    })
}

fn entries(world: &World, playlist: &str, user: &str) -> Result<Vec<Entry>, String> {
    Ok(found(&world.jellyfin.get(&playlist_items(playlist, user))?)
        .iter()
        .filter_map(entry)
        .collect())
}

fn seen_by_any<'a>(
    world: &World,
    playlist: &str,
    accounts: impl IntoIterator<Item = &'a Account>,
) -> Result<Vec<Entry>, String> {
    let mut known = BTreeSet::new();
    let mut every = vec![];
    for account in accounts {
        for entry in entries(world, playlist, &account.id)? {
            if known.insert(entry.entry.clone()) {
                every.push(entry);
            }
        }
    }
    Ok(every)
}

fn accounts(world: &World) -> Result<Vec<Account>, String> {
    let users = world.jellyfin.get("/Users")?;
    let mut accounts = vec![];
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        let id = user["Id"]
            .as_str()
            .ok_or("a user of Jellyfin has no Id")?
            .to_string();
        accounts.push(Account {
            lists: found(&world.jellyfin.get(&playlists(&id))?),
            prefs: world.jellyfin.get(&preferences(&id))?,
            name: user["Name"].as_str().unwrap_or("?").to_string(),
            admin: user["Policy"]["IsAdministrator"] == json!(true),
            id,
        });
    }
    Ok(accounts)
}

fn make_bin(
    world: &World,
    keeper: &Account,
    others: &[&Account],
    items: &[&str],
) -> Result<String, String> {
    let users: Vec<Value> = others
        .iter()
        .map(|account| json!({"UserId": account.id, "CanEdit": true}))
        .collect();
    let made = world.jellyfin.post(
        "/Playlists",
        &json!({"Name": BIN, "UserId": keeper.id, "MediaType": "Video", "IsPublic": false, "Ids": items, "Users": users}),
    )?;
    let id = made["Id"]
        .as_str()
        .ok_or("Jellyfin made no playlist Corbeille")?;
    println!("Trash: made the playlist {BIN}, shared with every Account");
    Ok(id.to_string())
}

fn delete_playlist(world: &World, id: &str) -> Result<(), String> {
    world
        .jellyfin
        .send("DELETE", &format!("/Items/{id}"), &Value::Null)
}

fn shared_bin(
    world: &World,
    accounts: &[Account],
    keeper: usize,
) -> Result<(String, usize), String> {
    let owner = &accounts[keeper];
    let others: Vec<&Account> = accounts
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != keeper)
        .map(|(_, account)| account)
        .collect();
    let mut changed = 0;
    let kept = owner.named(BIN).into_iter().next();
    let bin = match kept {
        Some(bin) if others.iter().all(|account| account.sees(&bin)) => bin,
        Some(old) => {
            let viewers = accounts.iter().filter(|account| account.sees(&old));
            let items: Vec<String> = seen_by_any(world, &old, viewers)?
                .into_iter()
                .map(|entry| entry.item)
                .collect();
            let items: Vec<&str> = items.iter().map(String::as_str).collect();
            let bin = make_bin(world, owner, &others, &items)?;
            delete_playlist(world, &old)?;
            changed += 1;
            bin
        }
        None => {
            changed += 1;
            make_bin(world, owner, &others, &[])?
        }
    };
    for old in owner.named(OLD_PROPOSALS) {
        delete_playlist(world, &old)?;
        changed += 1;
    }
    Ok((bin, changed))
}

fn keep_prefs(
    world: &World,
    account: &Account,
    changes: &BTreeMap<String, Option<String>>,
) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut prefs = world.jellyfin.get(&preferences(&account.id))?;
    if !prefs["CustomPrefs"].is_object() {
        prefs["CustomPrefs"] = json!({});
    }
    let custom = prefs["CustomPrefs"].as_object_mut().unwrap();
    for (key, name) in changes {
        match name {
            Some(name) => custom.insert(key.clone(), json!(name)),
            None => custom.remove(key),
        };
    }
    world
        .jellyfin
        .send("POST", &preferences(&account.id), &prefs)
}

fn migrate(
    world: &World,
    accounts: &[Account],
    bin: &str,
    keeper: &Account,
) -> Result<usize, String> {
    let mut changed = 0;
    for account in accounts.iter().filter(|account| account.id != keeper.id) {
        for old in account.named(BIN).into_iter().filter(|old| old != bin) {
            let moved = entries(world, &old, &account.id)?;
            let targets: BTreeSet<&str> = moved.iter().map(|entry| entry.target.as_str()).collect();
            let targets: Vec<&str> = targets.into_iter().collect();
            if !targets.is_empty() {
                world
                    .jellyfin
                    .send("POST", &added(bin, &targets, &keeper.id), &json!({}))?;
                let marks: BTreeMap<String, Option<String>> = moved
                    .iter()
                    .map(|entry| {
                        (
                            format!("{PROPOSED}{}", entry.target),
                            Some(entry.name.clone()),
                        )
                    })
                    .collect();
                keep_prefs(world, account, &marks)?;
            }
            delete_playlist(world, &old)?;
            println!(
                "Trash: moved the playlist {BIN} of {} into the shared one",
                account.name
            );
            changed += 1;
        }
    }
    Ok(changed)
}

fn say(world: &World, content: String) -> Result<(), String> {
    let Some(discord) = world.discord else {
        return Ok(());
    };
    discord.send(
        "POST",
        "",
        &json!({"username": BIN, "allowed_mentions": {"parse": []}, "content": content}),
    )
}

fn outcome(changed: usize, errors: Vec<String>) -> Result<usize, String> {
    if errors.is_empty() {
        Ok(changed)
    } else {
        Err(errors.join(", "))
    }
}

fn proposers(accounts: &[Account], target: &str) -> Vec<String> {
    accounts
        .iter()
        .filter(|account| account.proposed().contains_key(target))
        .map(|account| account.name.clone())
        .collect()
}

fn sentence(names: &[String], item: &str) -> String {
    if names.is_empty() {
        format!("Suppression demandée : {item}.")
    } else {
        format!("{} demande la suppression de {item}.", names.join(", "))
    }
}

fn announce(
    world: &World,
    names: &[String],
    target: &str,
    item: &str,
) -> Result<Option<String>, String> {
    if let Some(bot) = world.bot {
        match bot.post(&proposal::body(target, item, names, Stage::Waiting)) {
            Ok(message) => return Ok(Some(message)),
            Err(error) => eprintln!("The bot cannot post a trash proposal: {error}"),
        }
    }
    say(world, sentence(names, item)).map(|()| None)
}

fn conclude(
    world: &World,
    message: Option<&String>,
    names: &[String],
    target: &str,
    item: &str,
    stage: Stage,
) -> Result<(), String> {
    match (world.bot, message) {
        (Some(bot), Some(message)) => {
            bot.edit(message, &proposal::body(target, item, names, stage))
        }
        _ if stage == Stage::Approved => say(
            world,
            format!("Suppression acceptée : {item}. Il quitte Jellyfin."),
        ),
        _ => Ok(()),
    }
}

fn take_out(
    world: &World,
    bin: &str,
    held: &[Entry],
    targets: &BTreeSet<String>,
) -> Result<(), String> {
    let entries: Vec<&str> = held
        .iter()
        .filter(|entry| targets.contains(&entry.target))
        .map(|entry| entry.entry.as_str())
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    world
        .jellyfin
        .send("DELETE", &removed(bin, &entries), &json!({}))
}

pub fn sync(world: &World) -> Result<usize, String> {
    let accounts = accounts(world)?;
    let keeper = accounts
        .iter()
        .position(|account| account.admin)
        .ok_or("Jellyfin has no Admin to decide on the trash")?;
    let (bin, mut changed) = shared_bin(world, &accounts, keeper)?;
    let owner = &accounts[keeper];
    changed += migrate(world, &accounts, &bin, owner)?;
    let held = seen_by_any(world, &bin, &accounts)?;
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for entry in &held {
        targets
            .entry(entry.target.clone())
            .or_insert_with(|| entry.name.clone());
    }
    let announced = marked(&owner.prefs, ANNOUNCED);
    let approved = marked(&owner.prefs, APPROVED);
    let declined = marked(&owner.prefs, DECLINED);
    let posted = marked(&owner.prefs, POSTED);
    let mut keeper_changes: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut gone: BTreeSet<String> = BTreeSet::new();
    let mut errors = vec![];
    for (target, name) in &targets {
        if !announced.contains_key(target) {
            match announce(world, &proposers(&accounts, target), target, name) {
                Ok(message) => {
                    keeper_changes.insert(format!("{ANNOUNCED}{target}"), Some(name.clone()));
                    if let Some(message) = message {
                        keeper_changes.insert(format!("{POSTED}{target}"), Some(message));
                    }
                    changed += 1;
                }
                Err(error) => errors.push(error),
            }
        }
    }
    for (target, name) in &targets {
        let answered = approved.contains_key(target) || declined.contains_key(target);
        if let Some(bot) = world.bot
            && announced.contains_key(target)
            && !posted.contains_key(target)
            && !answered
            && let Ok(message) = bot.post(&proposal::body(
                target,
                name,
                &proposers(&accounts, target),
                Stage::Waiting,
            ))
        {
            keeper_changes.insert(format!("{POSTED}{target}"), Some(message));
            changed += 1;
        }
    }
    let mut concluded: Vec<(String, String, Stage)> = vec![];
    let refused: BTreeSet<String> = targets
        .keys()
        .filter(|target| declined.contains_key(*target))
        .cloned()
        .collect();
    if !refused.is_empty() {
        match take_out(world, &bin, &held, &refused) {
            Ok(()) => {
                for target in &refused {
                    let name = &targets[target];
                    println!("Trash: declined {name}");
                    concluded.push((target.clone(), name.clone(), Stage::Declined));
                    changed += 1;
                }
            }
            Err(error) => errors.push(error),
        }
    }
    let ready: Vec<&str> = targets
        .keys()
        .filter(|target| approved.contains_key(*target) && !declined.contains_key(*target))
        .map(String::as_str)
        .collect();
    if !ready.is_empty() {
        match remove(world, &ready) {
            Ok(done) => {
                if let Err(error) = take_out(world, &bin, &held, &done) {
                    errors.push(error);
                }
                for target in &done {
                    concluded.push((target.clone(), targets[target].clone(), Stage::Approved));
                    changed += 1;
                }
            }
            Err(error) => errors.push(error),
        }
    }
    for (target, name) in &announced {
        if !targets.contains_key(target) {
            concluded.push((target.clone(), name.clone(), Stage::Withdrawn));
        }
    }
    for (target, name, stage) in concluded {
        let names = proposers(&accounts, &target);
        if let Err(error) = conclude(world, posted.get(&target), &names, &target, &name, stage) {
            errors.push(error);
        }
        gone.insert(target);
    }
    for target in approved.keys().chain(declined.keys()).chain(posted.keys()) {
        if !targets.contains_key(target) {
            gone.insert(target.clone());
        }
    }
    for target in &gone {
        for prefix in [ANNOUNCED, APPROVED, DECLINED, POSTED] {
            keeper_changes.insert(format!("{prefix}{target}"), None);
        }
    }
    keeper_changes.retain(|key, name| {
        let stored = owner.prefs["CustomPrefs"][key.as_str()].as_str();
        stored != name.as_deref()
    });
    for (index, account) in accounts.iter().enumerate() {
        let proposed = account.proposed();
        let mut changes: BTreeMap<String, Option<String>> = gone
            .iter()
            .filter(|target| proposed.contains_key(*target))
            .map(|target| (format!("{PROPOSED}{target}"), None))
            .collect();
        if index == keeper {
            changes.append(&mut keeper_changes.clone());
        }
        if let Err(error) = keep_prefs(world, account, &changes) {
            errors.push(error);
        }
    }
    outcome(changed, errors)
}

fn remove(world: &World, targets: &[&str]) -> Result<BTreeSet<String>, String> {
    let listed: BTreeMap<String, Item> = found(&world.jellyfin.get(&items(targets))?)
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
    if done.is_empty() && !errors.is_empty() {
        return Err(errors.join(", "));
    }
    for error in errors {
        eprintln!("Cannot empty the trash: {error}");
    }
    Ok(done)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use common::trash::Answer;
    use std::cell::RefCell;

    const MOVIE: &str = "0123456789abcdef0123456789abcdef";
    const SHOW: &str = "fedcba9876543210fedcba9876543210";
    const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const LENA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const RENEE: &str = "dddddddddddddddddddddddddddddddd";
    const SHARED: &str = "shared";

    fn movie_entry(entry: &str) -> Value {
        json!({"Id": MOVIE, "Name": "Heat", "Type": "Movie", "PlaylistItemId": entry})
    }

    fn episode_entry(entry: &str, episode: &str) -> Value {
        json!({"Id": episode, "Name": "Secrets", "Type": "Episode", "SeriesId": SHOW, "SeriesName": "Dark", "PlaylistItemId": entry})
    }

    struct Person {
        id: &'static str,
        name: &'static str,
        admin: bool,
        lists: Vec<(&'static str, &'static str)>,
        prefs: Vec<(String, &'static str)>,
    }

    fn person(id: &'static str, name: &'static str, admin: bool) -> Person {
        Person {
            id,
            name,
            admin,
            lists: vec![(SHARED, BIN)],
            prefs: vec![],
        }
    }

    struct Apps {
        jellyfin: Fake,
        seerr: Fake,
        radarr: Fake,
        sonarr: Fake,
        discord: Fake,
        bot: Option<Bot>,
    }

    #[derive(Default)]
    struct Bot {
        broken: bool,
        posts: RefCell<Vec<Value>>,
        edits: RefCell<Vec<(String, Value)>>,
    }

    impl Posts for Bot {
        fn post(&self, body: &Value) -> Result<String, String> {
            if self.broken {
                return Err("HTTP 403 from Discord".into());
            }
            self.posts.borrow_mut().push(body.clone());
            Ok("77".into())
        }

        fn edit(&self, message: &str, body: &Value) -> Result<(), String> {
            self.edits
                .borrow_mut()
                .push((message.to_string(), body.clone()));
            Ok(())
        }
    }

    impl Apps {
        fn world(&self) -> World<'_> {
            World {
                jellyfin: &self.jellyfin,
                seerr: &self.seerr,
                radarr: Some(&self.radarr),
                sonarr: Some(&self.sonarr),
                discord: Some(&self.discord),
                bot: self.bot.as_ref().map(|bot| bot as &dyn Posts),
            }
        }

        fn told(&self) -> Vec<String> {
            (0..self.discord.paths().len())
                .map(|index| {
                    self.discord.body(index)["content"]
                        .as_str()
                        .unwrap()
                        .to_string()
                })
                .collect()
        }

        fn prefs_of(&self, user: &str) -> Option<Value> {
            let path = format!("POST {}", preferences(user));
            let index = self
                .jellyfin
                .paths()
                .iter()
                .position(|sent| *sent == path)?;
            Some(self.jellyfin.body(index)["CustomPrefs"].clone())
        }
    }

    fn apps(people: Vec<Person>, held: Vec<Value>, extra: Vec<(String, Value)>) -> Apps {
        let mut pages = BTreeMap::new();
        let users: Vec<Value> = people
            .iter()
            .map(|person| json!({"Id": person.id, "Name": person.name, "Policy": {"IsAdministrator": person.admin}}))
            .collect();
        pages.insert("/Users".to_string(), json!(users));
        for person in &people {
            let lists: Vec<Value> = person
                .lists
                .iter()
                .map(|(id, name)| json!({"Id": id, "Name": name}))
                .collect();
            pages.insert(playlists(person.id), json!({"Items": lists}));
            let mut custom = json!({"chromecastVersion": "stable"});
            for (key, name) in &person.prefs {
                custom[key] = json!(name);
            }
            pages.insert(
                preferences(person.id),
                json!({"Id": "x", "CustomPrefs": custom}),
            );
        }
        for person in &people {
            pages.insert(playlist_items(SHARED, person.id), json!({"Items": held}));
        }
        pages.insert("/Playlists".to_string(), json!({"Id": "made"}));
        pages.insert(
            items(&[MOVIE]),
            json!({"Items": [{"Id": MOVIE, "Name": "Heat", "Type": "Movie", "ProviderIds": {"Tmdb": "949"}}]}),
        );
        pages.insert(
            items(&[SHOW]),
            json!({"Items": [{"Id": SHOW, "Name": "Dark", "Type": "Series", "ProviderIds": {"Tmdb": "70523", "Tvdb": "334824"}}]}),
        );
        for (path, page) in extra {
            pages.insert(path, page);
        }
        Apps {
            jellyfin: Fake::new(pages),
            seerr: Fake::new(BTreeMap::from([(
                page_of_requests(0),
                json!({"pageInfo": {}, "results": [
                    {"id": 11, "status": 2, "type": "movie", "media": {"id": 101, "tmdbId": 949}}
                ]}),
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
            bot: None,
        }
    }

    fn key(prefix: &str, id: &str) -> String {
        format!("{prefix}{id}")
    }

    #[test]
    fn a_proposal_is_told_once_with_who_proposed_it() {
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let mut renee = person(RENEE, "Renee", false);
        renee.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let apps = apps(
            vec![person(ADMIN, "admin", true), lena, renee],
            vec![movie_entry("e1")],
            vec![],
        );
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec!["Lena, Renee demande la suppression de Heat."],
            apps.told()
        );
        let kept = apps.prefs_of(ADMIN).unwrap();
        assert_eq!(json!("Heat"), kept[key(ANNOUNCED, MOVIE)]);
        assert_eq!(json!("stable"), kept["chromecastVersion"]);
        assert!(apps.radarr.paths().is_empty());
    }

    #[test]
    fn a_proposal_told_before_is_not_told_again() {
        let mut admin = person(ADMIN, "admin", true);
        admin.prefs.push((key(ANNOUNCED, MOVIE), "Heat"));
        let apps = apps(
            vec![admin, person(LENA, "Lena", false)],
            vec![movie_entry("e1")],
            vec![],
        );
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.told().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn an_episode_proposes_its_whole_show_without_a_name() {
        let apps = apps(
            vec![person(ADMIN, "admin", true), person(LENA, "Lena", false)],
            vec![episode_entry("e1", "1111"), episode_entry("e2", "2222")],
            vec![],
        );
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec!["Suppression demandée : Dark."], apps.told());
    }

    #[test]
    fn a_title_the_admin_hides_is_proposed_all_the_same() {
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, SHOW), "Dark"));
        let apps = apps(
            vec![person(ADMIN, "admin", true), lena],
            vec![episode_entry("e1", "1111")],
            vec![(playlist_items(SHARED, ADMIN), json!({"Items": []}))],
        );
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec!["Lena demande la suppression de Dark."], apps.told());
    }

    #[test]
    fn an_approved_title_leaves_radarr_seerr_and_the_trash_at_once() {
        let mut admin = person(ADMIN, "admin", true);
        admin.prefs.push((key(ANNOUNCED, MOVIE), "Heat"));
        admin.prefs.push((key(APPROVED, MOVIE), "Heat"));
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let apps = apps(vec![admin, lena], vec![movie_entry("e1")], vec![]);
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec!["DELETE /movie/31?deleteFiles=true&addImportExclusion=false"],
            apps.radarr.paths()
        );
        assert_eq!(
            vec!["DELETE /request/11", "DELETE /media/101"],
            apps.seerr.paths()
        );
        assert_eq!(
            format!("DELETE {}", removed(SHARED, &["e1"])),
            apps.jellyfin.paths()[0]
        );
        assert_eq!(
            vec!["Suppression acceptée : Heat. Il quitte Jellyfin."],
            apps.told()
        );
        let kept = apps.prefs_of(ADMIN).unwrap();
        assert!(kept.get(key(ANNOUNCED, MOVIE)).is_none());
        assert!(kept.get(key(APPROVED, MOVIE)).is_none());
        assert!(
            apps.prefs_of(LENA)
                .unwrap()
                .get(key(PROPOSED, MOVIE))
                .is_none()
        );
    }

    #[test]
    fn a_declined_title_forgets_its_marks() {
        let mut admin = person(ADMIN, "admin", true);
        admin.prefs.push((key(ANNOUNCED, MOVIE), "Heat"));
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let apps = apps(vec![admin, lena], vec![], vec![]);
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.told().is_empty());
        assert!(apps.radarr.paths().is_empty());
        assert!(
            apps.prefs_of(ADMIN)
                .unwrap()
                .get(key(ANNOUNCED, MOVIE))
                .is_none()
        );
        assert!(
            apps.prefs_of(LENA)
                .unwrap()
                .get(key(PROPOSED, MOVIE))
                .is_none()
        );
    }

    #[test]
    fn a_new_account_gets_the_trash_made_again_with_its_titles() {
        let mut admin = person(ADMIN, "admin", true);
        admin.prefs.push((key(ANNOUNCED, MOVIE), "Heat"));
        let mut renee = person(RENEE, "Renee", false);
        renee.lists = vec![];
        let apps = apps(
            vec![admin, person(LENA, "Lena", false), renee],
            vec![movie_entry("e1")],
            vec![(
                playlist_items("made", ADMIN),
                json!({"Items": [movie_entry("m1")]}),
            )],
        );
        let _ = sync(&apps.world());
        assert_eq!("POST /Playlists", apps.jellyfin.paths()[0]);
        let made = apps.jellyfin.body(0);
        assert_eq!(json!([MOVIE]), made["Ids"]);
        assert_eq!(
            json!([{"UserId": LENA, "CanEdit": true}, {"UserId": RENEE, "CanEdit": true}]),
            made["Users"]
        );
        assert_eq!(json!(ADMIN), made["UserId"]);
        assert_eq!(format!("DELETE /Items/{SHARED}"), apps.jellyfin.paths()[1]);
    }

    #[test]
    fn the_old_trash_of_a_friend_moves_into_the_shared_one() {
        let mut admin = person(ADMIN, "admin", true);
        admin.lists.push(("proposals", OLD_PROPOSALS));
        let mut lena = person(LENA, "Lena", false);
        lena.lists.push(("old", BIN));
        let apps = apps(
            vec![admin, lena],
            vec![],
            vec![(
                playlist_items("old", LENA),
                json!({"Items": [episode_entry("o1", "1111"), episode_entry("o2", "2222")]}),
            )],
        );
        let _ = sync(&apps.world());
        let paths = apps.jellyfin.paths();
        assert_eq!("DELETE /Items/proposals", paths[0]);
        assert_eq!(format!("POST {}", added(SHARED, &[SHOW], ADMIN)), paths[1]);
        assert_eq!(
            json!("Dark"),
            apps.prefs_of(LENA).unwrap()[key(PROPOSED, SHOW)]
        );
        assert!(paths.contains(&"DELETE /Items/old".to_string()));
    }

    fn with_bot(mut apps: Apps) -> Apps {
        apps.bot = Some(Bot::default());
        apps
    }

    fn marked_admin(marks: &[(&str, &'static str)]) -> Person {
        let mut admin = person(ADMIN, "admin", true);
        for (prefix, value) in marks {
            admin.prefs.push((key(prefix, MOVIE), value));
        }
        admin
    }

    fn buttons(body: &Value) -> Vec<String> {
        body["components"][0]["components"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|button| button["custom_id"].as_str().unwrap().to_string())
            .collect()
    }

    fn only_edit(apps: &Apps) -> (String, Value) {
        let edits = apps.bot.as_ref().unwrap().edits.borrow();
        assert_eq!(1, edits.len());
        edits[0].clone()
    }

    #[test]
    fn the_bot_posts_a_proposal_with_its_two_buttons() {
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let apps = with_bot(apps(
            vec![person(ADMIN, "admin", true), lena],
            vec![movie_entry("e1")],
            vec![],
        ));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert!(apps.told().is_empty());
        let posts = apps.bot.as_ref().unwrap().posts.borrow();
        assert_eq!(1, posts.len());
        assert_eq!(
            vec![Answer::Approve.button(MOVIE), Answer::Decline.button(MOVIE)],
            buttons(&posts[0])
        );
        let text = posts[0].to_string();
        assert!(text.contains("Heat") && text.contains("Lena"), "{text}");
        assert_eq!(json!([]), posts[0]["allowed_mentions"]["parse"]);
        assert_eq!(
            json!("77"),
            apps.prefs_of(ADMIN).unwrap()[key(POSTED, MOVIE)]
        );
    }

    #[test]
    fn the_webhook_tells_what_the_bot_cannot_post() {
        let mut apps = apps(
            vec![person(ADMIN, "admin", true)],
            vec![movie_entry("e1")],
            vec![],
        );
        apps.bot = Some(Bot {
            broken: true,
            ..Bot::default()
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec!["Suppression demandée : Heat."], apps.told());
        assert!(
            apps.prefs_of(ADMIN)
                .unwrap()
                .get(key(POSTED, MOVIE))
                .is_none()
        );
    }

    #[test]
    fn a_title_declined_on_discord_leaves_the_trash_but_stays_in_radarr() {
        let admin = marked_admin(&[(ANNOUNCED, "Heat"), (POSTED, "77"), (DECLINED, "Heat")]);
        let mut lena = person(LENA, "Lena", false);
        lena.prefs.push((key(PROPOSED, MOVIE), "Heat"));
        let apps = with_bot(apps(vec![admin, lena], vec![movie_entry("e1")], vec![]));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            format!("DELETE {}", removed(SHARED, &["e1"])),
            apps.jellyfin.paths()[0]
        );
        assert!(apps.radarr.paths().is_empty());
        assert!(apps.seerr.paths().is_empty());
        let (message, body) = only_edit(&apps);
        assert_eq!("77", message);
        assert!(buttons(&body).is_empty());
        assert!(body.to_string().contains("Refusée"));
        let kept = apps.prefs_of(ADMIN).unwrap();
        for prefix in [ANNOUNCED, POSTED, DECLINED] {
            assert!(kept.get(key(prefix, MOVIE)).is_none(), "{prefix}");
        }
        assert!(
            apps.prefs_of(LENA)
                .unwrap()
                .get(key(PROPOSED, MOVIE))
                .is_none()
        );
    }

    #[test]
    fn a_title_both_approved_and_declined_is_kept() {
        let admin = marked_admin(&[
            (ANNOUNCED, "Heat"),
            (POSTED, "77"),
            (APPROVED, "Heat"),
            (DECLINED, "Heat"),
        ]);
        let apps = with_bot(apps(vec![admin], vec![movie_entry("e1")], vec![]));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
    }

    #[test]
    fn an_approved_title_edits_its_message_instead_of_a_new_one() {
        let admin = marked_admin(&[(ANNOUNCED, "Heat"), (POSTED, "77"), (APPROVED, "Heat")]);
        let apps = with_bot(apps(vec![admin], vec![movie_entry("e1")], vec![]));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(1, apps.radarr.paths().len());
        assert!(apps.told().is_empty());
        let (message, body) = only_edit(&apps);
        assert_eq!("77", message);
        assert!(buttons(&body).is_empty());
        assert!(body.to_string().contains("Acceptée"));
    }

    #[test]
    fn a_title_taken_out_of_the_trash_loses_its_buttons() {
        let admin = marked_admin(&[(ANNOUNCED, "Heat"), (POSTED, "77")]);
        let apps = with_bot(apps(vec![admin], vec![], vec![]));
        assert_eq!(Ok(0), sync(&apps.world()));
        let (message, body) = only_edit(&apps);
        assert_eq!("77", message);
        assert!(buttons(&body).is_empty());
        assert!(body.to_string().contains("Heat"));
    }

    #[test]
    fn a_proposal_told_without_buttons_gets_them_from_the_bot() {
        let admin = marked_admin(&[(ANNOUNCED, "Heat")]);
        let apps = with_bot(apps(vec![admin], vec![movie_entry("e1")], vec![]));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(1, apps.bot.as_ref().unwrap().posts.borrow().len());
        assert!(apps.told().is_empty());
        assert_eq!(
            json!("77"),
            apps.prefs_of(ADMIN).unwrap()[key(POSTED, MOVIE)]
        );
    }

    #[test]
    fn an_unreachable_seerr_is_an_error_and_not_a_missing_channel() {
        assert!(channel(&Fake::new(BTreeMap::new())).is_err());
    }

    #[test]
    fn the_channel_is_the_discord_webhook_of_seerr() {
        let on = Fake::new(BTreeMap::from([(
            CHANNEL.to_string(),
            json!({"enabled": true, "options": {"webhookUrl": "https://discord.com/api/webhooks/1/t"}}),
        )]));
        assert_eq!(
            Ok(Some("https://discord.com/api/webhooks/1/t".to_string())),
            channel(&on)
        );
        let off = Fake::new(BTreeMap::from([(
            CHANNEL.to_string(),
            json!({"enabled": false, "options": {"webhookUrl": "https://discord.com/api/webhooks/1/t"}}),
        )]));
        assert_eq!(Ok(None), channel(&off));
        let elsewhere = Fake::new(BTreeMap::from([(
            CHANNEL.to_string(),
            json!({"enabled": true, "options": {"webhookUrl": "http://evil/1"}}),
        )]));
        assert_eq!(Ok(None), channel(&elsewhere));
    }
}
