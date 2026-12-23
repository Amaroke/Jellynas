use crate::accounts::Account;
use crate::api::{Api, report, rules, settle};
use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value, json};

pub struct Arr {
    pub name: &'static str,
    pub roots: &'static [&'static str],
    pub recycle_bin: &'static str,
    pub media: Map<String, Value>,
    pub rename: (&'static str, &'static str, &'static str),
    pub naming: Map<String, Value>,
    pub category: (&'static str, &'static str),
    pub missing: &'static str,
    pub daily: &'static [&'static str],
    pub anime: Anime,
}

pub enum Anime {
    SeriesType,
    Profile(&'static str),
}

const ANIME_TAG: &str = "anime";
const STOPPED: u8 = 2;
const REST: SignedDuration = SignedDuration::from_hours(24);

pub fn radarr() -> Arr {
    Arr {
        name: "Radarr",
        roots: &["/data/media/movies"],
        recycle_bin: "/data/media/movies/.recycle",
        media: rules(json!({"autoUnmonitorPreviouslyDownloadedMovies": true})),
        rename: ("/movie", "movieId", "movieFileId"),
        naming: rules(json!({
            "renameMovies": true,
            "standardMovieFormat": "{Movie Title} ({Release Year}) [tmdbid-{TmdbId}]",
            "movieFolderFormat": "{Movie Title} ({Release Year}) [tmdbid-{TmdbId}]",
        })),
        category: ("movieCategory", "movies"),
        missing: "MissingMoviesSearch",
        daily: &[
            "RefreshMovie",
            "RefreshCollections",
            "Housekeeping",
            "CleanUpRecycleBin",
        ],
        anime: Anime::Profile("Anime 1080p"),
    }
}

pub fn sonarr() -> Arr {
    Arr {
        name: "Sonarr",
        roots: &["/data/media/shows", "/data/media/anime"],
        recycle_bin: "/data/media/shows/.recycle",
        media: rules(json!({
            "autoUnmonitorPreviouslyDownloadedEpisodes": true,
            "episodeTitleRequired": "never",
        })),
        rename: ("/series", "seriesId", "episodeFileId"),
        naming: rules(json!({
            "renameEpisodes": true,
            "seriesFolderFormat": "{Series TitleYear} [tvdbid-{TvdbId}]",
        })),
        category: ("tvCategory", "shows"),
        missing: "MissingEpisodeSearch",
        daily: &["Housekeeping", "CleanUpRecycleBin"],
        anime: Anime::SeriesType,
    }
}

impl Arr {
    fn pages(&self) -> Vec<(&'static str, &'static str, Map<String, Value>)> {
        vec![
            (
                "general",
                "/config/host",
                rules(json!({
                    "authenticationMethod": "forms",
                    "authenticationRequired": "enabled",
                    "analyticsEnabled": false,
                    "logLevel": "info",
                })),
            ),
            ("media management", "/config/mediamanagement", {
                let mut page = rules(json!({
                    "copyUsingHardlinks": true,
                    "recycleBin": self.recycle_bin,
                    "recycleBinCleanupDays": 30,
                }));
                page.extend(self.media.clone());
                page
            }),
            ("naming", "/config/naming", self.naming.clone()),
        ]
    }

    fn client_fields(&self) -> Map<String, Value> {
        let (field, category) = self.category;
        rules(json!({
            "host": "gluetun",
            "port": 8080,
            field: category,
            "initialState": STOPPED,
        }))
    }
}

fn client_changes(client: &Value, wanted: &Map<String, Value>) -> (Map<String, Value>, Value) {
    let mut changes = Map::new();
    let mut whole = client.clone();
    for (key, value) in [
        ("removeCompletedDownloads", json!(true)),
        ("removeFailedDownloads", json!(true)),
    ] {
        if whole[key] != value {
            whole[key] = value.clone();
            changes.insert(key.into(), value);
        }
    }
    if let Some(fields) = whole["fields"].as_array_mut() {
        for field in fields {
            let Some(name) = field["name"].as_str().map(String::from) else {
                continue;
            };
            if let Some(value) = wanted.get(&name)
                && field["value"] != *value
            {
                field["value"] = value.clone();
                changes.insert(name, value.clone());
            }
        }
    }
    (changes, whole)
}

pub fn enforce(arr: &Arr, api: &impl Api, accounts: &[Account]) -> Result<usize, String> {
    let mut changed = 0;
    for (page, path, wanted) in arr.pages() {
        let current = api.get(path)?;
        let id = &current["id"];
        let changes = settle(api, "PUT", &format!("{path}/{id}"), &current, &wanted)?;
        changed += report(arr.name, page, &[&changes]);
    }
    let roots = api.get("/rootfolder")?;
    let known: Vec<&str> = roots
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|root| root["path"].as_str())
                .collect()
        })
        .unwrap_or_default();
    let private: Vec<String> = accounts
        .iter()
        .filter(|account| account.admin)
        .map(Account::videos)
        .collect();
    let wanted = arr
        .roots
        .iter()
        .copied()
        .chain(private.iter().map(String::as_str));
    let held = |root: &str| {
        known.iter().any(|path| {
            path.strip_prefix(root)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    };
    for root in wanted.filter(|root| !held(root)) {
        api.send("POST", "/rootfolder", &json!({"path": root}))?;
        println!("{} root folders: added {root}", arr.name);
        changed += 1;
    }
    let clients = api.get("/downloadclient")?;
    for client in clients.as_array().into_iter().flatten() {
        if client["implementation"] != json!("QBittorrent") {
            continue;
        }
        let (changes, whole) = client_changes(client, &arr.client_fields());
        if !changes.is_empty() {
            api.send(
                "PUT",
                &format!("/downloadclient/{}?forceSave=true", client["id"]),
                &whole,
            )?;
        }
        changed += report(arr.name, "download client", &[&changes]);
    }
    changed += rename(arr, api)?;
    changed += mark_anime(arr, api)?.1;
    changed += no_delay(arr, api)?;
    changed += anime_language(arr, api)?;
    Ok(changed)
}

fn anime_language(arr: &Arr, api: &impl Api) -> Result<usize, String> {
    let Anime::Profile(name) = arr.anime else {
        return Ok(0);
    };
    let wanted = rules(json!({"language": {"id": -1, "name": "Any"}}));
    let mut changed = 0;
    for profile in api.get("/qualityprofile")?.as_array().into_iter().flatten() {
        if profile["name"] != json!(name) {
            continue;
        }
        let path = format!("/qualityprofile/{}", profile["id"]);
        let changes = settle(api, "PUT", &path, profile, &wanted)?;
        changed += report(arr.name, &format!("{name} profile"), &[&changes]);
    }
    Ok(changed)
}

pub fn tag_id(tags: &Value, label: &str) -> Option<Value> {
    tags.as_array()
        .into_iter()
        .flatten()
        .find(|tag| tag["label"] == json!(label))
        .map(|tag| tag["id"].clone())
}

pub fn has(item: &Value, tag: &Value) -> bool {
    item["tags"]
        .as_array()
        .is_some_and(|tags| tags.contains(tag))
}

pub fn labelled(value: &Value) -> Option<Value> {
    let found = match value.as_array() {
        Some(tags) => tags.iter().find(|tag| tag["label"] == json!(ANIME_TAG)),
        None => Some(value).filter(|tag| tag["label"] == json!(ANIME_TAG)),
    };
    found.map(|tag| tag["id"].clone()).filter(Value::is_number)
}

fn anime_tag(arr: &Arr, api: &impl Api) -> Result<(Value, usize), String> {
    if let Some(id) = labelled(&api.get("/tag")?) {
        return Ok((id, 0));
    }
    let created = api.post("/tag", &json!({"label": ANIME_TAG}))?;
    let id = labelled(&created).ok_or(format!("{} tags: no id for {ANIME_TAG}", arr.name))?;
    println!("{} tags: added {ANIME_TAG}", arr.name);
    Ok((id, 1))
}

fn anime_profiles(arr: &Arr, api: &impl Api) -> Result<Vec<Value>, String> {
    let Anime::Profile(name) = arr.anime else {
        return Ok(vec![]);
    };
    Ok(api
        .get("/qualityprofile")?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|profile| profile["name"] == json!(name))
        .map(|profile| profile["id"].clone())
        .collect())
}

fn japanese_animation(item: &Value) -> bool {
    item["originalLanguage"]["name"] == json!("Japanese")
        && item["genres"]
            .as_array()
            .is_some_and(|genres| genres.contains(&json!("Animation")))
}

fn assign_anime_profile(
    arr: &Arr,
    api: &impl Api,
    profiles: &[Value],
    items: &[Value],
) -> Result<usize, String> {
    let (Anime::Profile(name), Some(profile)) = (&arr.anime, profiles.first()) else {
        return Ok(0);
    };
    let ids: Vec<Value> = items
        .iter()
        .filter(|item| japanese_animation(item) && !profiles.contains(&item["qualityProfileId"]))
        .map(|item| item["id"].clone())
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let (list, param, _) = arr.rename;
    let body = json!({format!("{param}s"): ids, "qualityProfileId": profile});
    api.send("PUT", &format!("{list}/editor"), &body)?;
    println!("{} anime: gave {name} to {} items", arr.name, ids.len());
    Ok(1)
}

fn tag_anime(arr: &Arr, api: &impl Api, tag: &Value) -> Result<usize, String> {
    let profiles = anime_profiles(arr, api)?;
    let is_anime = |item: &Value| match arr.anime {
        Anime::SeriesType => item["seriesType"] == json!("anime"),
        Anime::Profile(_) => {
            profiles.contains(&item["qualityProfileId"])
                || (!profiles.is_empty() && japanese_animation(item))
        }
    };
    let (list, _, _) = arr.rename;
    let items = api.get(list)?.as_array().cloned().unwrap_or_default();
    let mut changed = assign_anime_profile(arr, api, &profiles, &items)?;
    let mut add = vec![];
    let mut remove = vec![];
    for item in &items {
        match (is_anime(item), has(item, tag)) {
            (true, false) => add.push(item["id"].clone()),
            (false, true) => remove.push(item["id"].clone()),
            _ => {}
        }
    }
    changed += retag(arr, api, ANIME_TAG, tag, add, remove)?;
    Ok(changed)
}

pub fn retag(
    arr: &Arr,
    api: &impl Api,
    label: &str,
    tag: &Value,
    add: Vec<Value>,
    remove: Vec<Value>,
) -> Result<usize, String> {
    let (list, param, _) = arr.rename;
    let mut changed = 0;
    for (ids, apply, verb) in [(add, "add", "tagged"), (remove, "remove", "untagged")] {
        if ids.is_empty() {
            continue;
        }
        let body = json!({format!("{param}s"): ids, "tags": [tag], "applyTags": apply});
        api.send("PUT", &format!("{list}/editor"), &body)?;
        println!("{} {label}: {verb} {} items", arr.name, ids.len());
        changed += 1;
    }
    Ok(changed)
}

pub fn mark_anime(arr: &Arr, api: &impl Api) -> Result<(Value, usize), String> {
    let (tag, changed) = anime_tag(arr, api)?;
    let tagged = tag_anime(arr, api, &tag)?;
    Ok((tag, changed + tagged))
}

fn no_delay(arr: &Arr, api: &impl Api) -> Result<usize, String> {
    let mut changed = 0;
    for profile in api.get("/delayprofile")?.as_array().into_iter().flatten() {
        let path = format!("/delayprofile/{}", profile["id"]);
        if profile["tags"].as_array().is_none_or(Vec::is_empty) {
            let wanted = rules(json!({"torrentDelay": 0}));
            let changes = settle(api, "PUT", &path, profile, &wanted)?;
            changed += report(arr.name, "default delay profile", &[&changes]);
        } else if profile["torrentDelay"]
            .as_u64()
            .is_some_and(|delay| delay > 0)
        {
            api.send("DELETE", &path, &json!({}))?;
            println!("{} delay profile {}: removed", arr.name, profile["id"]);
            changed += 1;
        }
    }
    Ok(changed)
}

pub fn search_missing(arr: &Arr, api: &impl Api) -> Result<(), String> {
    api.send(
        "POST",
        "/command",
        &json!({"name": arr.missing, "monitored": true}),
    )?;
    println!("{} search: every monitored item without a file", arr.name);
    Ok(())
}

fn below_cutoff(file: &Value, score: i64) -> bool {
    file["qualityCutoffNotMet"] == json!(true)
        || file["customFormatScore"]
            .as_i64()
            .is_some_and(|found| found < score)
}

pub const UPGRADES_WAITING: usize = 5;
const QUEUE_PAGE: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waiting(pub usize);

fn untouched(record: &Value) -> bool {
    record["status"] == json!("paused")
        && record["size"].as_f64().is_some_and(|size| size > 0.0)
        && record["size"] == record["sizeleft"]
}

pub fn waiting(api: &impl Api) -> Result<Waiting, String> {
    let mut count = 0;
    let mut read = 0;
    for page in 1.. {
        let found = api.get(&format!("/queue?page={page}&pageSize={QUEUE_PAGE}"))?;
        let records = found["records"].as_array().cloned().unwrap_or_default();
        read += records.len();
        count += records.iter().filter(|record| untouched(record)).count();
        let total = found["totalRecords"].as_u64().unwrap_or_default() as usize;
        if records.is_empty() || read >= total {
            break;
        }
    }
    Ok(Waiting(count))
}

struct Upgrade {
    order: (i64, i64, i64),
    key: String,
    name: String,
    search: Value,
}

fn monitored(value: &Value) -> bool {
    value["monitored"] == json!(true)
}

fn episodes_below(api: &impl Api, item: &Value, score: i64) -> Result<Vec<Upgrade>, String> {
    let title = item["title"].as_str().unwrap_or_default();
    let id = item["id"].as_i64().unwrap_or_default();
    let files = api.get(&format!("/episodefile?seriesId={id}"))?;
    let below: Vec<&Value> = files
        .as_array()
        .into_iter()
        .flatten()
        .filter(|file| below_cutoff(file, score))
        .map(|file| &file["id"])
        .collect();
    if below.is_empty() {
        return Ok(vec![]);
    }
    Ok(api
        .get(&format!("/episode?seriesId={id}"))?
        .as_array()
        .into_iter()
        .flatten()
        .filter(|episode| monitored(episode) && below.contains(&&episode["episodeFileId"]))
        .map(|episode| {
            let season = episode["seasonNumber"].as_i64().unwrap_or_default();
            let number = episode["episodeNumber"].as_i64().unwrap_or_default();
            Upgrade {
                order: (id, season, number),
                key: format!("episode {}", episode["id"]),
                name: format!("{title} S{season:02}E{number:02}"),
                search: json!({"name": "EpisodeSearch", "episodeIds": [episode["id"]]}),
            }
        })
        .collect())
}

fn movie_below(api: &impl Api, item: &Value, score: i64) -> Result<Vec<Upgrade>, String> {
    if item["hasFile"] != json!(true) {
        return Ok(vec![]);
    }
    let id = item["id"].as_i64().unwrap_or_default();
    let files = api.get(&format!("/moviefile?movieId={id}"))?;
    let below = files
        .as_array()
        .into_iter()
        .flatten()
        .any(|file| below_cutoff(file, score));
    if !below {
        return Ok(vec![]);
    }
    let title = item["title"].as_str().unwrap_or_default();
    Ok(vec![Upgrade {
        order: (id, 0, 0),
        key: format!("movie {id}"),
        name: format!("{title} ({})", item["year"]),
        search: json!({"name": "MoviesSearch", "movieIds": [id]}),
    }])
}

fn below_the_cutoff(arr: &Arr, api: &impl Api) -> Result<Vec<Upgrade>, String> {
    let profiles = api.get("/qualityprofile")?;
    let cutoff = |id: &Value| {
        profiles
            .as_array()
            .into_iter()
            .flatten()
            .find(|profile| profile["id"] == *id && profile["upgradeAllowed"] == json!(true))
            .map(|profile| profile["cutoffFormatScore"].as_i64().unwrap_or_default())
    };
    let (list, _, _) = arr.rename;
    let mut below = vec![];
    for item in api.get(list)?.as_array().into_iter().flatten() {
        let Some(score) = cutoff(&item["qualityProfileId"]).filter(|_| monitored(item)) else {
            continue;
        };
        if list == "/movie" {
            below.extend(movie_below(api, item, score)?);
        } else {
            below.extend(episodes_below(api, item, score)?);
        }
    }
    below.sort_by_key(|upgrade| upgrade.order);
    Ok(below)
}

fn section<'a>(book: &'a mut Map<String, Value>, name: &str) -> &'a mut Map<String, Value> {
    let entry = book.entry(name).or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    entry.as_object_mut().expect("an object")
}

fn rested(entry: &Value, now: &str) -> bool {
    let time = |text: &str| text.parse::<Timestamp>().ok();
    match (entry["at"].as_str().and_then(time), time(now)) {
        (Some(last), Some(now)) => now.duration_since(last) >= REST,
        _ => true,
    }
}

fn choose(
    book: &mut Map<String, Value>,
    below: &[Upgrade],
    now: &str,
    roll: usize,
) -> Option<usize> {
    let current: Vec<&str> = below.iter().map(|upgrade| upgrade.key.as_str()).collect();
    let mut gone: Vec<(String, Value)> = vec![];
    for name in ["todo", "failed"] {
        section(book, name).retain(|key, entry| {
            let kept = current.contains(&key.as_str());
            if !kept {
                let named = entry.get("name").cloned().unwrap_or(entry.clone());
                gone.push((key.clone(), named));
            }
            kept
        });
    }
    let upgraded = section(book, "upgraded");
    upgraded.retain(|key, _| !current.contains(&key.as_str()));
    for (key, name) in gone {
        upgraded.insert(key, json!({"name": name, "at": now}));
    }
    let failed = section(book, "failed").clone();
    let todo = section(book, "todo");
    todo.clear();
    for upgrade in below
        .iter()
        .filter(|upgrade| !failed.contains_key(&upgrade.key))
    {
        todo.insert(upgrade.key.clone(), json!(upgrade.name));
    }
    let tries = |upgrade: &&Upgrade| failed[&upgrade.key]["tries"].as_u64().unwrap_or(0);
    let every: Vec<usize> = (0..below.len()).collect();
    let mut candidates: Vec<usize> = every
        .iter()
        .copied()
        .filter(|index| todo.contains_key(&below[*index].key))
        .collect();
    if candidates.is_empty() {
        let rested: Vec<usize> = every
            .into_iter()
            .filter(|index| rested(&failed[&below[*index].key], now))
            .collect();
        let fewest = rested.iter().map(|index| tries(&&below[*index])).min()?;
        candidates = rested
            .into_iter()
            .filter(|index| tries(&&below[*index]) == fewest)
            .collect();
    }
    let picked = *candidates.get(roll % candidates.len().max(1))?;
    let upgrade = &below[picked];
    section(book, "todo").remove(&upgrade.key);
    let tries = failed
        .get(&upgrade.key)
        .and_then(|entry| entry["tries"].as_u64())
        .unwrap_or(0);
    section(book, "failed").insert(
        upgrade.key.clone(),
        json!({"name": upgrade.name, "at": now, "tries": tries + 1}),
    );
    Some(picked)
}

pub fn search_upgrade(
    arr: &Arr,
    api: &impl Api,
    book: &mut Map<String, Value>,
    now: &str,
    roll: usize,
    waiting: Waiting,
) -> Result<(), String> {
    if waiting.0 >= UPGRADES_WAITING {
        println!(
            "{} upgrade: {} upgrades wait for the Admin, no search",
            arr.name, waiting.0
        );
        return Ok(());
    }
    let below = below_the_cutoff(arr, api)?;
    let Some(picked) = choose(book, &below, now, roll) else {
        return Ok(());
    };
    let picked = &below[picked];
    api.send("POST", "/command", &picked.search)?;
    let count = |name: &str| {
        book.get(name)
            .and_then(Value::as_object)
            .map_or(0, Map::len)
    };
    println!(
        "{} upgrade: searched {}, {} to search, {} upgraded, {} searched without upgrade",
        arr.name,
        picked.name,
        count("todo"),
        count("upgraded"),
        count("failed")
    );
    Ok(())
}

pub const PROWLARR_DAILY: [&str; 3] = ["CleanUpHistory", "Housekeeping", "IndexerDefinitionUpdate"];

pub fn housekeep(name: &str, api: &impl Api, tasks: &[&str]) -> Result<(), String> {
    for task in tasks {
        api.send("POST", "/command", &json!({"name": task}))?;
    }
    println!("{name} housekeeping: started {}", tasks.join(", "));
    Ok(())
}

fn rename(arr: &Arr, api: &impl Api) -> Result<usize, String> {
    let (list, param, file) = arr.rename;
    let mut changed = 0;
    for item in api.get(list)?.as_array().into_iter().flatten() {
        let id = &item["id"];
        let files: Vec<Value> = api
            .get(&format!("/rename?{param}={id}"))?
            .as_array()
            .into_iter()
            .flatten()
            .map(|entry| entry[file].clone())
            .filter(|file| !file.is_null())
            .collect();
        if files.is_empty() {
            continue;
        }
        let command = json!({"name": "RenameFiles", param: id, "files": files});
        api.send("POST", "/command", &command)?;
        let title = item["title"].as_str().unwrap_or_default();
        println!("{} rename: {} files of {title}", arr.name, files.len());
        changed += 1;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    fn client(category: &str, enable: bool) -> Value {
        json!({
            "id": 1,
            "enable": enable,
            "implementation": "QBittorrent",
            "removeCompletedDownloads": true,
            "removeFailedDownloads": true,
            "fields": [
                {"name": "host", "value": "gluetun"},
                {"name": "port", "value": 8080},
                {"name": "password", "value": "********"},
                {"name": "movieCategory", "value": category},
                {"name": "initialState", "value": 2},
            ],
        })
    }

    fn in_line(arr: &Arr) -> BTreeMap<String, Value> {
        let mut pages: BTreeMap<String, Value> = arr
            .pages()
            .into_iter()
            .map(|(_, path, wanted)| {
                let mut page = wanted;
                page.insert("id".into(), json!(1));
                page.insert("untouched".into(), json!("kept"));
                (path.to_string(), Value::Object(page))
            })
            .collect();
        let roots: Vec<Value> = arr.roots.iter().map(|path| json!({"path": path})).collect();
        pages.insert("/rootfolder".into(), json!(roots));
        pages.insert("/downloadclient".into(), json!([client("movies", true)]));
        let (list, param, _) = arr.rename;
        pages.insert(list.into(), json!([{"id": 7, "title": "Kept"}]));
        pages.insert(format!("/rename?{param}=7"), json!([]));
        pages.insert("/tag".into(), json!([{"id": 4, "label": "anime"}]));
        pages.insert(
            "/qualityprofile".into(),
            json!([
                {"id": 1, "name": "MULTi 1080p"},
                {"id": 2, "name": "Anime 1080p", "language": {"id": -1, "name": "Any"}},
            ]),
        );
        pages.insert(
            "/delayprofile".into(),
            json!([{"id": 1, "torrentDelay": 0, "tags": []}]),
        );
        pages
    }

    #[test]
    fn the_anime_profile_of_radarr_takes_any_language() {
        let mut pages = in_line(&radarr());
        pages.get_mut("/qualityprofile").unwrap()[1]["language"] =
            json!({"id": -2, "name": "Original"});
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["PUT /qualityprofile/2"], fake.paths());
        assert_eq!(json!({"id": -1, "name": "Any"}), fake.body(0)["language"]);
        assert_eq!(json!("Anime 1080p"), fake.body(0)["name"]);
    }

    #[test]
    fn an_anime_gets_the_anime_tag() {
        for (arr, item) in [
            (
                sonarr(),
                json!({"id": 7, "title": "Frieren", "seriesType": "anime", "tags": []}),
            ),
            (
                radarr(),
                json!({"id": 7, "title": "Suzume", "qualityProfileId": 2, "tags": [1]}),
            ),
        ] {
            let mut pages = in_line(&arr);
            pages.insert("/downloadclient".into(), json!([]));
            let (list, param, _) = arr.rename;
            pages.insert(list.into(), json!([item]));
            let fake = Fake::new(pages);
            assert_eq!(Ok(1), enforce(&arr, &fake, &[]));
            assert_eq!(vec![format!("PUT {list}/editor")], fake.paths());
            assert_eq!(
                json!({format!("{param}s"): [7], "tags": [4], "applyTags": "add"}),
                fake.body(0)
            );
        }
    }

    #[test]
    fn a_japanese_animated_movie_gets_the_anime_profile_and_tag() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/movie".into(),
            json!([{
                "id": 7,
                "title": "Suzume",
                "qualityProfileId": 1,
                "originalLanguage": {"id": 8, "name": "Japanese"},
                "genres": ["Animation", "Adventure"],
                "tags": [],
            }]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(2), enforce(&radarr(), &fake, &[]));
        assert_eq!(
            json!({"movieIds": [7], "qualityProfileId": 2}),
            fake.body(0)
        );
        assert_eq!(
            json!({"movieIds": [7], "tags": [4], "applyTags": "add"}),
            fake.body(1)
        );
    }

    #[test]
    fn a_japanese_live_action_movie_keeps_its_profile() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/movie".into(),
            json!([{
                "id": 7,
                "title": "Shoplifters",
                "qualityProfileId": 1,
                "originalLanguage": {"id": 8, "name": "Japanese"},
                "genres": ["Drama"],
                "tags": [],
            }]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), enforce(&radarr(), &fake, &[]));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_former_anime_loses_the_anime_tag() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/movie".into(),
            json!([{"id": 7, "title": "Dune", "qualityProfileId": 1, "tags": [4]}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(
            json!({"movieIds": [7], "tags": [4], "applyTags": "remove"}),
            fake.body(0)
        );
    }

    #[test]
    fn an_anime_waits_for_no_release() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/delayprofile".into(),
            json!([
                {"id": 1, "torrentDelay": 0, "tags": []},
                {"id": 2, "torrentDelay": 1440, "tags": [4]},
                {"id": 3, "torrentDelay": 0, "tags": [5]},
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["DELETE /delayprofile/2"], fake.paths());
    }

    #[test]
    fn a_tag_missing_from_the_app_is_posted() {
        let mut pages = in_line(&sonarr());
        pages.insert("/tag".into(), json!([{"id": 1, "label": "vpn"}]));
        pages.insert("/downloadclient".into(), json!([]));
        let fake = Fake::new(pages);
        assert_eq!(
            Err("Sonarr tags: no id for anime".into()),
            enforce(&sonarr(), &fake, &[])
        );
        assert_eq!(vec!["POST /tag"], fake.paths());
        assert_eq!(json!({"label": "anime"}), fake.body(0));
    }

    #[test]
    fn the_created_tag_gives_its_id() {
        assert_eq!(
            Some(json!(9)),
            labelled(&json!({"id": 9, "label": "anime"}))
        );
        assert_eq!(None, labelled(&json!({"id": 9, "label": "vpn"})));
    }

    #[test]
    fn a_delay_on_the_default_profile_is_removed() {
        let mut pages = in_line(&radarr());
        pages.get_mut("/delayprofile").unwrap()[0]["torrentDelay"] = json!(60);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["PUT /delayprofile/1"], fake.paths());
        assert_eq!(json!(0), fake.body(0)["torrentDelay"]);
    }

    #[test]
    fn each_app_searches_its_missing_items() {
        for (arr, command) in [
            (radarr(), "MissingMoviesSearch"),
            (sonarr(), "MissingEpisodeSearch"),
        ] {
            let fake = Fake::new(BTreeMap::new());
            assert_eq!(Ok(()), search_missing(&arr, &fake));
            assert_eq!(vec!["POST /command"], fake.paths());
            assert_eq!(json!({"name": command, "monitored": true}), fake.body(0));
        }
    }

    fn upgradable() -> BTreeMap<String, Value> {
        let mut pages = BTreeMap::new();
        pages.insert("/tag".into(), json!([{"id": 4, "label": "anime"}]));
        pages.insert(
            "/qualityprofile".into(),
            json!([
                {"id": 1, "name": "MULTi 1080p", "upgradeAllowed": false, "cutoffFormatScore": 100000},
                {"id": 2, "name": "Anime 1080p", "upgradeAllowed": true, "cutoffFormatScore": 10000},
            ]),
        );
        pages
    }

    fn series(ids: &[i64]) -> BTreeMap<String, Value> {
        let mut pages = upgradable();
        let list: Vec<Value> = ids
            .iter()
            .map(|id| json!({"id": id, "title": format!("Anime {id}"), "qualityProfileId": 2, "monitored": true, "tags": [4]}))
            .collect();
        pages.insert("/series".into(), json!(list));
        for id in ids {
            pages.insert(
                format!("/episodefile?seriesId={id}"),
                json!([{"id": id * 10, "qualityCutoffNotMet": true, "customFormatScore": -10000}]),
            );
            pages.insert(
                format!("/episode?seriesId={id}"),
                json!([
                    {"id": id * 100 + 2, "seasonNumber": 1, "episodeNumber": 2, "episodeFileId": 0, "monitored": true},
                    {"id": id * 100 + 1, "seasonNumber": 1, "episodeNumber": 1, "episodeFileId": id * 10, "monitored": true},
                ]),
            );
        }
        pages
    }

    fn searched(fake: &Fake) -> Vec<Value> {
        (0..fake.paths().len())
            .map(|sent| fake.body(sent)["episodeIds"][0].clone())
            .collect()
    }

    const NOW: &str = "2026-12-10T16:00:00Z";

    fn turn(
        pages: &BTreeMap<String, Value>,
        book: &mut Map<String, Value>,
        roll: usize,
    ) -> Vec<Value> {
        turn_at(pages, book, roll, NOW)
    }

    fn turn_at(
        pages: &BTreeMap<String, Value>,
        book: &mut Map<String, Value>,
        roll: usize,
        now: &str,
    ) -> Vec<Value> {
        let fake = Fake::new(pages.clone());
        assert_eq!(
            Ok(()),
            search_upgrade(&sonarr(), &fake, book, now, roll, Waiting(0))
        );
        searched(&fake)
    }

    #[test]
    fn one_anime_episode_below_the_cutoff_is_searched_each_turn() {
        let fake = Fake::new(series(&[5, 1, 3]));
        let mut book = Map::new();
        assert_eq!(
            Ok(()),
            search_upgrade(&sonarr(), &fake, &mut book, NOW, 0, Waiting(0))
        );
        assert_eq!(vec!["POST /command"], fake.paths());
        assert_eq!(
            json!({"name": "EpisodeSearch", "episodeIds": [101]}),
            fake.body(0)
        );
        assert_eq!(
            json!({"episode 301": "Anime 3 S01E01", "episode 501": "Anime 5 S01E01"}),
            book["todo"]
        );
        assert_eq!(
            json!({"episode 101": {"name": "Anime 1 S01E01", "at": NOW, "tries": 1}}),
            book["failed"]
        );
    }

    #[test]
    fn the_roll_picks_among_the_files_left_to_search() {
        let pages = series(&[1, 3, 5]);
        let mut book = Map::new();
        assert_eq!(vec![json!(301)], turn(&pages, &mut book, 1));
        assert_eq!(vec![json!(501)], turn(&pages, &mut book, 1));
        assert_eq!(vec![json!(101)], turn(&pages, &mut book, 1));
        assert!(book["todo"].as_object().unwrap().is_empty());
    }

    #[test]
    fn once_every_file_was_searched_the_least_tried_goes_again() {
        let pages = series(&[1, 3]);
        let mut book = Map::new();
        turn(&pages, &mut book, 0);
        turn(&pages, &mut book, 0);
        let later = "2026-12-11T16:00:00Z";
        assert_eq!(vec![json!(101)], turn_at(&pages, &mut book, 0, later));
        assert_eq!(vec![json!(301)], turn_at(&pages, &mut book, 0, later));
        assert_eq!(json!(2), book["failed"]["episode 301"]["tries"]);
    }

    #[test]
    fn a_file_searched_less_than_a_day_ago_rests() {
        let pages = series(&[1]);
        let mut book = Map::new();
        assert_eq!(vec![json!(101)], turn(&pages, &mut book, 0));
        let soon = "2026-12-11T15:59:59Z";
        assert!(turn_at(&pages, &mut book, 0, soon).is_empty());
        assert_eq!(json!(1), book["failed"]["episode 101"]["tries"]);
    }

    #[test]
    fn a_show_open_to_the_private_trackers_is_searched_too() {
        let mut pages = series(&[1]);
        pages.insert(
            "/tag".into(),
            json!([{"id": 4, "label": "anime"}, {"id": 8, "label": "private"}]),
        );
        pages.get_mut("/series").unwrap()[0]["tags"] = json!([8]);
        assert_eq!(vec![json!(101)], turn(&pages, &mut Map::new(), 0));
    }

    #[test]
    fn an_unmonitored_show_or_episode_is_left_alone() {
        let mut pages = series(&[1, 2]);
        pages.get_mut("/series").unwrap()[0]["monitored"] = json!(false);
        pages.get_mut("/episode?seriesId=2").unwrap()[1]["monitored"] = json!(false);
        assert!(turn(&pages, &mut Map::new(), 0).is_empty());
    }

    #[test]
    fn no_search_while_enough_upgrades_wait_for_the_admin() {
        let fake = Fake::new(series(&[1]));
        let mut book = Map::new();
        let full = Waiting(UPGRADES_WAITING);
        assert_eq!(
            Ok(()),
            search_upgrade(&sonarr(), &fake, &mut book, NOW, 0, full)
        );
        assert!(fake.paths().is_empty());
        let open = Waiting(UPGRADES_WAITING - 1);
        assert_eq!(
            Ok(()),
            search_upgrade(&sonarr(), &fake, &mut book, NOW, 0, open)
        );
        assert_eq!(vec!["POST /command"], fake.paths());
    }

    fn record(status: &str, size: f64, left: f64) -> Value {
        json!({"status": status, "size": size, "sizeleft": left})
    }

    #[test]
    fn a_stopped_torrent_with_nothing_downloaded_waits() {
        let mut pages = BTreeMap::new();
        pages.insert(
            "/queue?page=1&pageSize=200".into(),
            json!({"totalRecords": 3, "records": [
                record("paused", 10.0, 10.0),
                record("paused", 10.0, 4.0),
                record("downloading", 10.0, 10.0),
            ]}),
        );
        assert_eq!(Ok(Waiting(1)), waiting(&Fake::new(pages)));
    }

    #[test]
    fn every_page_of_the_queue_is_read() {
        let mut pages = BTreeMap::new();
        let full: Vec<Value> = (0..200).map(|_| record("paused", 1.0, 1.0)).collect();
        pages.insert(
            "/queue?page=1&pageSize=200".into(),
            json!({"totalRecords": 201, "records": full}),
        );
        pages.insert(
            "/queue?page=2&pageSize=200".into(),
            json!({"totalRecords": 201, "records": [record("paused", 1.0, 1.0)]}),
        );
        assert_eq!(Ok(Waiting(201)), waiting(&Fake::new(pages)));
    }

    #[test]
    fn a_file_that_reached_the_cutoff_is_upgraded() {
        let mut pages = series(&[1, 2]);
        let mut book = Map::new();
        turn(&pages, &mut book, 1);
        pages.insert(
            "/episodefile?seriesId=2".into(),
            json!([{"id": 20, "qualityCutoffNotMet": false, "customFormatScore": 16000}]),
        );
        assert_eq!(vec![json!(101)], turn(&pages, &mut book, 0));
        assert_eq!(
            json!({"episode 201": {"name": "Anime 2 S01E01", "at": NOW}}),
            book["upgraded"]
        );
        assert!(book["failed"].get("episode 201").is_none());
    }

    #[test]
    fn each_episode_of_a_show_takes_its_own_turn() {
        let mut pages = series(&[1]);
        pages.insert(
            "/episodefile?seriesId=1".into(),
            json!([
                {"id": 10, "qualityCutoffNotMet": true, "customFormatScore": -10000},
                {"id": 11, "qualityCutoffNotMet": true, "customFormatScore": -10000},
            ]),
        );
        pages.insert(
            "/episode?seriesId=1".into(),
            json!([
                {"id": 7, "seasonNumber": 2, "episodeNumber": 1, "episodeFileId": 11, "monitored": true},
                {"id": 9, "seasonNumber": 1, "episodeNumber": 3, "episodeFileId": 10, "monitored": true},
            ]),
        );
        let mut book = Map::new();
        assert_eq!(vec![json!(9)], turn(&pages, &mut book, 0));
        assert_eq!(vec![json!(7)], turn(&pages, &mut book, 0));
    }

    #[test]
    fn a_score_under_the_cutoff_is_upgraded_even_in_1080p() {
        let mut pages = series(&[1]);
        pages.insert(
            "/episodefile?seriesId=1".into(),
            json!([{"id": 10, "qualityCutoffNotMet": false, "customFormatScore": 4020}]),
        );
        assert_eq!(vec![json!(101)], turn(&pages, &mut Map::new(), 0));
    }

    #[test]
    fn a_show_whose_profile_allows_no_upgrade_is_left_alone() {
        let mut pages = series(&[1, 2]);
        pages.insert(
            "/series".into(),
            json!([
                {"id": 1, "title": "Dark", "qualityProfileId": 1, "monitored": true, "tags": []},
                {"id": 2, "title": "Naruto", "qualityProfileId": 1, "monitored": true, "tags": [4]},
            ]),
        );
        assert!(turn(&pages, &mut Map::new(), 0).is_empty());
    }

    fn movies() -> BTreeMap<String, Value> {
        let mut pages = upgradable();
        pages.insert(
            "/movie".into(),
            json!([
                {"id": 7, "title": "Suzume", "year": 2022, "qualityProfileId": 2,
                 "monitored": true, "tags": [4], "hasFile": true,
                 "movieFile": {"qualityCutoffNotMet": false}},
                {"id": 8, "title": "Dune", "year": 2021, "qualityProfileId": 2,
                 "monitored": true, "tags": [], "hasFile": false},
                {"id": 9, "title": "Heat", "year": 1995, "qualityProfileId": 2,
                 "monitored": false, "tags": [], "hasFile": true,
                 "movieFile": {"qualityCutoffNotMet": true, "customFormatScore": 0}},
            ]),
        );
        pages.insert(
            "/moviefile?movieId=7".into(),
            json!([{"id": 70, "qualityCutoffNotMet": false, "customFormatScore": 1100}]),
        );
        pages
    }

    #[test]
    fn radarr_leaves_a_movie_whose_file_reached_the_cutoff() {
        let mut pages = movies();
        pages.insert(
            "/moviefile?movieId=7".into(),
            json!([{"id": 70, "qualityCutoffNotMet": false, "customFormatScore": 101160}]),
        );
        let fake = Fake::new(pages);
        let open = Waiting(0);
        assert_eq!(
            Ok(()),
            search_upgrade(&radarr(), &fake, &mut Map::new(), NOW, 3, open)
        );
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn radarr_searches_one_monitored_movie_below_the_cutoff() {
        let fake = Fake::new(movies());
        let mut book = Map::new();
        let open = Waiting(0);
        assert_eq!(
            Ok(()),
            search_upgrade(&radarr(), &fake, &mut book, NOW, 3, open)
        );
        assert_eq!(vec!["POST /command"], fake.paths());
        assert_eq!(
            json!({"name": "MoviesSearch", "movieIds": [7]}),
            fake.body(0)
        );
        assert_eq!(
            json!({"movie 7": {"name": "Suzume (2022)", "at": NOW, "tries": 1}}),
            book["failed"]
        );
    }

    #[test]
    fn each_app_starts_its_daily_tasks() {
        for (arr, tasks) in [
            (
                radarr(),
                vec![
                    "RefreshMovie",
                    "RefreshCollections",
                    "Housekeeping",
                    "CleanUpRecycleBin",
                ],
            ),
            (sonarr(), vec!["Housekeeping", "CleanUpRecycleBin"]),
        ] {
            let fake = Fake::new(BTreeMap::new());
            assert_eq!(Ok(()), housekeep(arr.name, &fake, arr.daily));
            assert_eq!(vec!["POST /command"; tasks.len()], fake.paths());
            for (sent, task) in tasks.iter().enumerate() {
                assert_eq!(json!({"name": task}), fake.body(sent));
            }
        }
    }

    #[test]
    fn a_radarr_in_line_needs_nothing() {
        let fake = Fake::new(in_line(&radarr()));
        assert_eq!(Ok(0), enforce(&radarr(), &fake, &[]));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn the_qbittorrent_client_adds_every_torrent_stopped() {
        let mut pages = in_line(&radarr());
        let mut started = client("movies", true);
        started["fields"][4] = json!({"name": "initialState", "value": 0});
        pages.insert("/downloadclient".into(), json!([started]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["PUT /downloadclient/1?forceSave=true"], fake.paths());
        assert_eq!(
            json!({"name": "initialState", "value": 2}),
            fake.body(0)["fields"][4]
        );
    }

    #[test]
    fn a_page_changed_by_hand_comes_back_with_its_id() {
        let mut pages = in_line(&radarr());
        pages.get_mut("/config/host").unwrap()["analyticsEnabled"] = json!(true);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["PUT /config/host/1"], fake.paths());
        assert_eq!(json!(false), fake.body(0)["analyticsEnabled"]);
        assert_eq!(json!("kept"), fake.body(0)["untouched"]);
    }

    #[test]
    fn an_import_by_copy_turns_back_into_a_hardlink() {
        for arr in [radarr(), sonarr()] {
            let mut pages = in_line(&arr);
            pages.get_mut("/config/mediamanagement").unwrap()["copyUsingHardlinks"] = json!(false);
            let fake = Fake::new(pages);
            assert_eq!(Ok(1), enforce(&arr, &fake, &[]));
            assert_eq!(vec!["PUT /config/mediamanagement/1"], fake.paths());
            assert_eq!(json!(true), fake.body(0)["copyUsingHardlinks"]);
        }
    }

    #[test]
    fn a_missing_root_folder_is_added() {
        let mut pages = in_line(&sonarr());
        pages.insert("/rootfolder".into(), json!([{"path": "/data/media/shows"}]));
        let mut tv = client("shows", true);
        tv["fields"][3] = json!({"name": "tvCategory", "value": "shows"});
        pages.insert("/downloadclient".into(), json!([tv]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&sonarr(), &fake, &[]));
        assert_eq!(vec!["POST /rootfolder"], fake.paths());
        assert_eq!(json!({"path": "/data/media/anime"}), fake.body(0));
    }

    fn account(id: &str, admin: bool) -> Account {
        Account {
            id: id.into(),
            name: id.into(),
            admin,
            ..Default::default()
        }
    }

    #[test]
    fn the_videos_folder_of_each_admin_becomes_a_root_folder() {
        for arr in [radarr(), sonarr()] {
            let mut pages = in_line(&arr);
            let mut roots: Vec<Value> =
                arr.roots.iter().map(|path| json!({"path": path})).collect();
            roots.push(json!({"path": "/data/media/private/lena_t/videos"}));
            pages.insert("/rootfolder".into(), json!(roots));
            let accounts = [account("lena_t", true), account("amaroke", true)];
            let fake = Fake::new(pages);
            enforce(&arr, &fake, &accounts).unwrap();
            assert_eq!(vec!["POST /rootfolder"], fake.paths()[..1].to_vec());
            assert_eq!(
                json!({"path": "/data/media/private/amaroke/videos"}),
                fake.body(0)
            );
        }
    }

    #[test]
    fn a_friend_gets_no_root_folder() {
        for arr in [radarr(), sonarr()] {
            let fake = Fake::new(in_line(&arr));
            assert_eq!(Ok(0), enforce(&arr, &fake, &[account("renee", false)]));
            assert!(fake.paths().is_empty());
        }
    }

    #[test]
    fn a_root_folder_on_the_whole_private_folder_does_not_stand_for_its_videos() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/rootfolder".into(),
            json!([{"path": "/data/media/movies"}, {"path": "/data/media/private/lena_t"}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[account("lena_t", true)]));
        assert_eq!(
            json!({"path": "/data/media/private/lena_t/videos"}),
            fake.body(0)
        );
    }

    #[test]
    fn the_client_is_fixed_but_its_pause_password_and_initial_state_are_kept() {
        let mut paused = client("films", false);
        paused["removeCompletedDownloads"] = json!(false);
        let mut pages = in_line(&radarr());
        pages.insert("/downloadclient".into(), json!([paused]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(vec!["PUT /downloadclient/1?forceSave=true"], fake.paths());
        let saved = fake.body(0);
        assert_eq!(json!(false), saved["enable"]);
        assert_eq!(json!(true), saved["removeCompletedDownloads"]);
        assert_eq!(json!("movies"), saved["fields"][3]["value"]);
        assert_eq!(json!("********"), saved["fields"][2]["value"]);
        assert_eq!(json!(2), saved["fields"][4]["value"]);
    }

    #[test]
    fn another_kind_of_client_is_left_alone() {
        let mut pages = in_line(&radarr());
        pages.insert(
            "/downloadclient".into(),
            json!([{"id": 2, "implementation": "Transmission", "removeCompletedDownloads": false, "fields": []}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), enforce(&radarr(), &fake, &[]));
    }

    #[test]
    fn sonarr_imports_an_episode_without_its_title() {
        let mut pages = in_line(&sonarr());
        pages.get_mut("/config/mediamanagement").unwrap()["episodeTitleRequired"] = json!("always");
        let mut tv = client("shows", true);
        tv["fields"][3] = json!({"name": "tvCategory", "value": "shows"});
        pages.insert("/downloadclient".into(), json!([tv]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&sonarr(), &fake, &[]));
        assert_eq!(json!("never"), fake.body(0)["episodeTitleRequired"]);
    }

    #[test]
    fn a_file_whose_name_no_longer_fits_is_renamed() {
        let mut pages = in_line(&sonarr());
        let mut tv = client("shows", true);
        tv["fields"][3] = json!({"name": "tvCategory", "value": "shows"});
        pages.insert("/downloadclient".into(), json!([tv]));
        pages.insert(
            "/rename?seriesId=7".into(),
            json!([{"episodeFileId": 3, "existingPath": "a TBA.mkv"}, {"episodeFileId": 4}]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&sonarr(), &fake, &[]));
        assert_eq!(vec!["POST /command"], fake.paths());
        assert_eq!(
            json!({"name": "RenameFiles", "seriesId": 7, "files": [3, 4]}),
            fake.body(0)
        );
    }

    #[test]
    fn radarr_renames_by_movie() {
        let mut pages = in_line(&radarr());
        pages.insert("/rename?movieId=7".into(), json!([{"movieFileId": 5}]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), enforce(&radarr(), &fake, &[]));
        assert_eq!(
            json!({"name": "RenameFiles", "movieId": 7, "files": [5]}),
            fake.body(0)
        );
    }
}
