use crate::api::Api;
use crate::hiding::{found, is_item_id, retag};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const TAG: &str = "jellynas-trash";
const PROPOSED: &str = "trash-";
const APPROVED: &str = "approved-";
const DECLINED: &str = "declined-";
const KINDS: &str = "Movie,Series";
const PAGE: usize = 500;
const DECLINED_REQUEST: u64 = 3;
pub const SCRIPT: &str = r##"(() => {
  const tag = "jellynas-trash";
  const proposed = "trash-";
  const approved = "approved-";
  const declined = "declined-";
  const address = () => `${ApiClient.serverAddress()}/DisplayPreferences/${tag}?userId=${ApiClient.getCurrentUserId()}&client=jellynas`;
  const headers = () => ({ Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`, "Content-Type": "application/json" });
  const read = async () => {
    const response = await fetch(address(), { headers: headers() });
    if (!response.ok) throw new Error(response.status);
    const prefs = await response.json();
    prefs.CustomPrefs = prefs.CustomPrefs || {};
    return prefs;
  };
  const keep = async (changes) => {
    const prefs = await read();
    for (const [key, name] of Object.entries(changes)) {
      if (name) prefs.CustomPrefs[key] = name;
      else delete prefs.CustomPrefs[key];
    }
    const response = await fetch(address(), { method: "POST", headers: headers(), body: JSON.stringify(prefs) });
    if (!response.ok) throw new Error(response.status);
  };
  const admins = {};
  const admin = async () => {
    const user = ApiClient.getCurrentUserId();
    if (!(user in admins)) admins[user] = !!((await ApiClient.getCurrentUser()).Policy || {}).IsAdministrator;
    return admins[user];
  };
  const text = (kind, content, className) => {
    const element = document.createElement(kind);
    element.textContent = content;
    if (className) element.className = className;
    return element;
  };
  const button = (label, action) => {
    const element = text("button", label, "emby-button raised");
    element.type = "button";
    element.addEventListener("click", async () => {
      element.disabled = true;
      try {
        await action();
      } catch {
        alert("Impossible pour l'instant, réessaie plus tard.");
      }
      element.disabled = false;
    });
    return element;
  };
  const row = (name, ...parts) => {
    const line = text("div", "", "hiddenItemsRow");
    line.append(text("span", name), ...parts);
    return line;
  };
  const open = async () => {
    let prefs;
    let waiting = [];
    let decider;
    try {
      prefs = (await read()).CustomPrefs;
      decider = await admin();
      if (decider) waiting = (await ApiClient.getItems(ApiClient.getCurrentUserId(), { recursive: true, tags: tag, includeItemTypes: "Movie,Series", sortBy: "SortName" })).Items || [];
    } catch {
      alert("Impossible de lire la corbeille, réessaie plus tard.");
      return;
    }
    const dialog = text("div", "", "hiddenItemsDialog");
    const box = text("div", "", "hiddenItemsBox");
    box.append(text("h2", "Corbeille"));
    if (decider) {
      box.append(text("h3", "À décider"));
      const list = text("div", "", "hiddenItemsList");
      if (!waiting.length) list.append(text("p", "Aucune proposition."));
      for (const item of waiting) {
        const state = text("span", prefs[approved + item.Id] ? "Approuvé" : "", "hiddenItemsNote");
        const approve = button("Approuver", async () => {
          await keep({ [approved + item.Id]: item.Name, [declined + item.Id]: "" });
          state.textContent = "Approuvé";
        });
        const decline = button("Refuser", async () => {
          await keep({ [declined + item.Id]: item.Name, [approved + item.Id]: "" });
          line.remove();
        });
        const line = row(item.Name, state, approve, decline);
        list.append(line);
      }
      box.append(list);
    }
    box.append(text("h3", "Mes propositions"));
    const mine = text("div", "", "hiddenItemsList");
    const entries = Object.entries(prefs).filter(([key, name]) => key.startsWith(proposed) && name);
    entries.sort((a, b) => a[1].localeCompare(b[1]));
    if (!entries.length) mine.append(text("p", "Aucune proposition."));
    for (const [key, name] of entries) {
      const withdraw = button("Retirer", async () => {
        await keep({ [key]: "" });
        line.remove();
      });
      const line = row(name, withdraw);
      mine.append(line);
    }
    const close = text("button", "Fermer", "emby-button raised button-submit");
    close.type = "button";
    close.addEventListener("click", () => dialog.remove());
    box.append(mine, text("p", "Seul un titre que tu as demandé dans Seerr peut être proposé, sinon la proposition disparaît. L'Admin approuve ou refuse, et un titre approuvé est supprimé dans la nuit du samedi au dimanche.", "hiddenItemsNote"), close);
    dialog.append(box);
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.remove(); });
    document.body.append(dialog);
  };
  const itemId = () => new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const mark = (trash, on) => {
    trash.dataset.on = on ? "1" : "";
    trash.title = on ? "Retirer de la corbeille" : "Proposer à la corbeille";
    trash.querySelector(".material-icons").className = `material-icons detailButton-icon ${on ? "restore_from_trash" : "delete"}`;
  };
  const detail = (page) => {
    const buttons = page.querySelector(".mainDetailButtons");
    const model = buttons && buttons.querySelector(".btnMoreCommands");
    if (!model) return;
    let trash = buttons.querySelector(".btnTrash");
    if (!trash) {
      trash = model.cloneNode(true);
      trash.classList.replace("btnMoreCommands", "btnTrash");
      mark(trash, false);
      trash.addEventListener("click", async () => {
        const on = !trash.dataset.on;
        if (on && !confirm(`Proposer à l'Admin de supprimer « ${trash.dataset.name} » ? Seul un titre que tu as demandé dans Seerr peut être proposé.`)) return;
        try {
          await keep({ [proposed + trash.dataset.id]: on ? trash.dataset.name : "" });
          mark(trash, on);
        } catch {
          alert("Impossible pour l'instant, réessaie plus tard.");
        }
      });
      buttons.append(trash);
    }
    const id = itemId() || "";
    if (trash.dataset.id === id) return;
    trash.dataset.id = id;
    trash.classList.add("hide");
    if (!id) return;
    Promise.all([ApiClient.getItem(ApiClient.getCurrentUserId(), id), read()]).then(([item, prefs]) => {
      if (trash.dataset.id !== item.Id || !["Movie", "Series"].includes(item.Type)) return;
      trash.dataset.name = item.Name;
      mark(trash, !!prefs.CustomPrefs[proposed + item.Id]);
      trash.classList.remove("hide");
    }).catch(() => { if (trash.dataset.id === id) trash.dataset.id = ""; });
  };
  const tags = () => {
    for (const link of document.querySelectorAll(".itemTags a")) {
      if (link.textContent !== tag) continue;
      const box = link.parentElement;
      const after = link.nextSibling;
      const before = link.previousSibling;
      if (after && after.nodeType === 3 && after.textContent.startsWith(", ")) after.textContent = after.textContent.slice(2);
      else if (before && before.nodeType === 3 && before.textContent.endsWith(", ")) before.textContent = before.textContent.slice(0, -2);
      link.remove();
      if (!box.querySelector("a")) box.classList.add("hide");
    }
  };
  const menu = () => {
    const home = document.querySelector(".lnkHomePreferences");
    if (!home || home.parentElement.querySelector(".lnkTrash")) return;
    const link = home.cloneNode(true);
    link.classList.replace("lnkHomePreferences", "lnkTrash");
    link.removeAttribute("href");
    link.style.cursor = "pointer";
    link.querySelector(".listItemIcon").className = "material-icons listItemIcon listItemIcon-transparent delete";
    link.querySelector(".listItemBodyText").textContent = "Corbeille";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      open();
    });
    home.after(link);
  };
  const watch = () => {
    for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)")) detail(page);
    tags();
    menu();
  };
  new MutationObserver(watch).observe(document.body, { childList: true, subtree: true });
  watch();
})();
"##;

pub struct World<'a> {
    pub jellyfin: &'a dyn Api,
    pub seerr: &'a dyn Api,
    pub radarr: Option<&'a dyn Api>,
    pub sonarr: Option<&'a dyn Api>,
    pub discord: Option<&'a dyn Api>,
}

fn preferences(user: &str) -> String {
    format!("/DisplayPreferences/{TAG}?userId={user}&client=jellynas")
}

fn tagged() -> String {
    format!("/Items?recursive=true&tags={TAG}&includeItemTypes={KINDS}")
}

fn items(ids: &[&str]) -> String {
    format!(
        "/Items?ids={}&recursive=true&includeItemTypes={KINDS}&fields=ProviderIds",
        ids.join(",")
    )
}

fn plain(id: &str) -> String {
    id.replace('-', "").to_lowercase()
}

fn marked(prefs: &Value, prefix: &str) -> Vec<String> {
    prefs["CustomPrefs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, name)| name.as_str().is_some_and(|name| !name.is_empty()))
        .filter_map(|(key, _)| key.strip_prefix(prefix))
        .filter(|id| is_item_id(id))
        .map(String::from)
        .collect()
}

struct Account {
    id: String,
    name: String,
    admin: bool,
    prefs: Value,
}

struct Request {
    id: u64,
    media: Option<u64>,
    movie: bool,
    tmdb: Option<String>,
    tvdb: Option<String>,
    by: String,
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
                by: plain(request["requestedBy"]["jellyfinUserId"].as_str()?),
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

struct Board {
    accounts: Vec<Account>,
    requests: Vec<Request>,
    items: BTreeMap<String, Item>,
    tagged: BTreeSet<String>,
}

fn read(world: &World) -> Result<Board, String> {
    let users = world.jellyfin.get("/Users")?;
    let mut accounts = vec![];
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
        accounts.push(Account {
            id: id.to_string(),
            name: user["Name"].as_str().unwrap_or("?").to_string(),
            admin: user["Policy"]["IsAdministrator"] == json!(true),
            prefs: world.jellyfin.get(&preferences(id))?,
        });
    }
    let wanted: BTreeSet<String> = accounts
        .iter()
        .flat_map(|account| marked(&account.prefs, PROPOSED))
        .collect();
    let tagged = found(&world.jellyfin.get(&tagged())?)
        .iter()
        .filter_map(|item| item["Id"].as_str().map(String::from))
        .collect();
    if wanted.is_empty() {
        return Ok(Board {
            accounts,
            requests: vec![],
            items: BTreeMap::new(),
            tagged,
        });
    }
    let ids: Vec<&str> = wanted.iter().map(String::as_str).collect();
    let items = found(&world.jellyfin.get(&items(&ids))?)
        .iter()
        .filter_map(item)
        .collect();
    Ok(Board {
        accounts,
        requests: every_request(world.seerr)?,
        items,
        tagged,
    })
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

struct Plan {
    proposals: BTreeMap<String, Vec<String>>,
    unknown: BTreeSet<String>,
    approved: Vec<String>,
    unmark: BTreeMap<usize, Vec<String>>,
}

fn plan(board: &Board) -> Plan {
    let admins = || board.accounts.iter().filter(|account| account.admin);
    let declined: BTreeSet<String> = admins()
        .flat_map(|account| marked(&account.prefs, DECLINED))
        .collect();
    let mut proposals: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unknown = BTreeSet::new();
    let mut unmark: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (index, account) in board.accounts.iter().enumerate() {
        let by = plain(&account.id);
        for id in marked(&account.prefs, PROPOSED) {
            let Some(item) = board.items.get(&id) else {
                unknown.insert(id);
                continue;
            };
            let requested = board
                .requests
                .iter()
                .any(|request| request.by == by && request.of(item));
            if requested && !declined.contains(&id) {
                proposals.entry(id).or_default().push(account.name.clone());
            } else {
                unmark
                    .entry(index)
                    .or_default()
                    .push(format!("{PROPOSED}{id}"));
            }
        }
    }
    let mut approved = vec![];
    for (index, account) in board.accounts.iter().enumerate() {
        if !account.admin {
            continue;
        }
        for id in marked(&account.prefs, DECLINED) {
            unmark
                .entry(index)
                .or_default()
                .push(format!("{DECLINED}{id}"));
        }
        for id in marked(&account.prefs, APPROVED) {
            if proposals.contains_key(&id) {
                if !approved.contains(&id) {
                    approved.push(id);
                }
            } else if !unknown.contains(&id) {
                unmark
                    .entry(index)
                    .or_default()
                    .push(format!("{APPROVED}{id}"));
            }
        }
    }
    Plan {
        proposals,
        unknown,
        approved,
        unmark,
    }
}

fn unmark(world: &World, account: &Account, keys: &[String]) -> Result<(), String> {
    let mut prefs = world.jellyfin.get(&preferences(&account.id))?;
    if let Some(custom) = prefs["CustomPrefs"].as_object_mut() {
        for key in keys {
            custom.remove(key);
        }
    }
    world
        .jellyfin
        .send("POST", &preferences(&account.id), &prefs)
}

fn announce(world: &World, names: &[String], item: &str) -> Result<(), String> {
    let Some(discord) = world.discord else {
        return Ok(());
    };
    let message = json!({
        "username": "Corbeille",
        "allowed_mentions": {"parse": []},
        "content": format!(
            "{} propose de supprimer {item}. Approuve ou refuse dans Jellyfin, icône utilisateur > Paramètres > Corbeille.",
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
    let plan = plan(&board);
    let mut changed = 0;
    let mut errors = vec![];
    for (index, keys) in &plan.unmark {
        match unmark(world, &board.accounts[*index], keys) {
            Ok(()) => changed += 1,
            Err(error) => errors.push(error),
        }
    }
    for (id, names) in &plan.proposals {
        if board.tagged.contains(id) {
            continue;
        }
        let name = board.items.get(id).map_or("?", |item| &item.name);
        match announce(world, names, name).and_then(|()| retag(world.jellyfin, id, TAG, true)) {
            Ok(()) => changed += 1,
            Err(error) => errors.push(error),
        }
    }
    for id in &board.tagged {
        if plan.proposals.contains_key(id) || plan.unknown.contains(id) {
            continue;
        }
        match retag(world.jellyfin, id, TAG, false) {
            Ok(()) => changed += 1,
            Err(error) => errors.push(error),
        }
    }
    outcome(changed, errors)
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

fn clear_requests(world: &World, board: &Board, item: &Item) -> Result<(), String> {
    let mut media = BTreeSet::new();
    for request in board.requests.iter().filter(|request| request.of(item)) {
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
    let plan = plan(&board);
    let mut removed = 0;
    let mut errors = vec![];
    let mut done: Vec<String> = vec![];
    for id in &plan.approved {
        let Some(item) = board.items.get(id) else {
            continue;
        };
        match remove_from_arr(world, item).and_then(|()| clear_requests(world, &board, item)) {
            Ok(()) => {
                println!("Trash: removed {}", item.name);
                removed += 1;
                done.push(id.clone());
            }
            Err(error) => errors.push(error),
        }
    }
    for account in &board.accounts {
        let keys: Vec<String> = done
            .iter()
            .flat_map(|id| [format!("{PROPOSED}{id}"), format!("{APPROVED}{id}")])
            .filter(|key| account.prefs["CustomPrefs"].get(key).is_some())
            .collect();
        if !keys.is_empty()
            && let Err(error) = unmark(world, account, &keys)
        {
            errors.push(error);
        }
    }
    outcome(removed, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use crate::hiding::whole_item;
    use std::collections::BTreeMap;

    const MOVIE: &str = "0123456789abcdef0123456789abcdef";
    const SHOW: &str = "fedcba9876543210fedcba9876543210";
    const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const LENA: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const RENEE: &str = "dddddddddddddddddddddddddddddddd";

    fn user(id: &str, name: &str, admin: bool) -> Value {
        json!({"Id": id, "Name": name, "Policy": {"IsAdministrator": admin}})
    }

    fn prefs(marks: &[String]) -> Value {
        let mut custom = json!({"chromecastVersion": "stable"});
        for key in marks {
            custom[key] = json!("Heat");
        }
        json!({"Id": "x", "CustomPrefs": custom})
    }

    fn movie() -> Value {
        json!({"Id": MOVIE, "Name": "Heat", "Type": "Movie", "ProviderIds": {"Tmdb": "949", "Imdb": "tt0113277"}})
    }

    fn show() -> Value {
        json!({"Id": SHOW, "Name": "Dark", "Type": "Series", "ProviderIds": {"Tmdb": "70523", "Tvdb": "334824"}})
    }

    fn request(id: u64, kind: &str, media: Value, by: &str) -> Value {
        json!({"id": id, "status": 2, "type": kind, "media": media, "requestedBy": {"id": 7, "jellyfinUserId": by}})
    }

    fn heat_by(by: &str) -> Value {
        request(
            11,
            "movie",
            json!({"id": 101, "tmdbId": 949, "mediaType": "movie"}),
            by,
        )
    }

    fn dark_by(by: &str) -> Value {
        request(
            12,
            "tv",
            json!({"id": 102, "tmdbId": 70523, "tvdbId": 334824, "mediaType": "tv"}),
            by,
        )
    }

    struct Setup {
        users: Vec<(Value, Value)>,
        listed: Vec<Value>,
        requests: Vec<Value>,
        tagged: Vec<&'static str>,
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
        let users: Vec<Value> = setup.users.iter().map(|(user, _)| user.clone()).collect();
        pages.insert("/Users".to_string(), json!(users));
        let mut wanted = BTreeSet::new();
        for (user, found) in &setup.users {
            pages.insert(preferences(user["Id"].as_str().unwrap()), found.clone());
            wanted.extend(marked(found, PROPOSED));
        }
        let ids: Vec<&str> = wanted.iter().map(String::as_str).collect();
        let listed: Vec<Value> = setup
            .listed
            .iter()
            .filter(|item| ids.contains(&item["Id"].as_str().unwrap()))
            .cloned()
            .collect();
        pages.insert(items(&ids), json!({"Items": listed}));
        let tagged: Vec<Value> = setup.tagged.iter().map(|id| json!({"Id": id})).collect();
        pages.insert(tagged_path(), json!({"Items": tagged}));
        for item in &setup.listed {
            let id = item["Id"].as_str().unwrap();
            let mut whole = item.clone();
            whole["Tags"] = json!(["kept"]);
            whole["Overview"] = json!("kept");
            pages.insert(whole_item(id), json!({"Items": [whole]}));
        }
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

    fn tagged_path() -> String {
        tagged()
    }

    fn admin(marks: &[String]) -> (Value, Value) {
        (user(ADMIN, "admin", true), prefs(marks))
    }

    fn lena(marks: &[String]) -> (Value, Value) {
        (user(LENA, "Lena", false), prefs(marks))
    }

    fn renee(marks: &[String]) -> (Value, Value) {
        (user(RENEE, "Renee", false), prefs(marks))
    }

    fn key(prefix: &str, id: &str) -> String {
        format!("{prefix}{id}")
    }

    #[test]
    fn a_proposal_of_an_item_the_friend_requested_is_tagged_and_told_to_the_admin() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec![format!("POST /Items/{MOVIE}")], apps.jellyfin.paths());
        assert_eq!(json!(["kept", TAG]), apps.jellyfin.body(0)["Tags"]);
        assert_eq!(json!("kept"), apps.jellyfin.body(0)["Overview"]);
        assert_eq!(vec!["POST "], apps.discord.paths());
        let told = apps.discord.body(0)["content"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(told.contains("Lena") && told.contains("Heat"), "{told}");
    }

    #[test]
    fn a_mark_on_an_item_the_friend_did_not_request_leads_to_no_proposal() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![heat_by(RENEE)],
            tagged: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec![format!("POST {}", preferences(LENA))],
            apps.jellyfin.paths()
        );
        assert_eq!(
            None,
            apps.jellyfin.body(0)["CustomPrefs"].get(key(PROPOSED, MOVIE))
        );
        assert_eq!(
            json!("stable"),
            apps.jellyfin.body(0)["CustomPrefs"]["chromecastVersion"]
        );
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_mark_on_an_item_requested_by_nobody_leads_to_no_proposal() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![],
            tagged: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert!(
            !apps
                .jellyfin
                .paths()
                .iter()
                .any(|path| path.contains("/Items/"))
        );
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_declined_request_does_not_count_as_requested() {
        let mut declined = heat_by(LENA);
        declined["status"] = json!(3);
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![declined],
            tagged: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_show_is_matched_by_its_tvdb_id_too() {
        let mut dark = dark_by(&LENA.to_uppercase());
        dark["media"]["tmdbId"] = Value::Null;
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, SHOW)])],
            listed: vec![show()],
            requests: vec![dark],
            tagged: vec![],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec![format!("POST /Items/{SHOW}")], apps.jellyfin.paths());
    }

    #[test]
    fn a_proposal_already_tagged_needs_nothing() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.jellyfin.paths().is_empty());
        assert!(apps.discord.paths().is_empty());
    }

    #[test]
    fn a_withdrawn_proposal_loses_its_tag() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[])],
            listed: vec![movie()],
            requests: vec![],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec![format!("POST /Items/{MOVIE}")], apps.jellyfin.paths());
        assert_eq!(json!(["kept"]), apps.jellyfin.body(0)["Tags"]);
    }

    #[test]
    fn a_declined_proposal_is_unmarked() {
        let apps = apps(Setup {
            users: vec![
                admin(&[key(DECLINED, MOVIE)]),
                lena(&[key(PROPOSED, MOVIE)]),
            ],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(3), sync(&apps.world()));
        assert_eq!(
            vec![
                format!("POST {}", preferences(ADMIN)),
                format!("POST {}", preferences(LENA)),
                format!("POST /Items/{MOVIE}"),
            ],
            apps.jellyfin.paths()
        );
        assert_eq!(
            None,
            apps.jellyfin.body(0)["CustomPrefs"].get(key(DECLINED, MOVIE))
        );
        assert_eq!(
            None,
            apps.jellyfin.body(1)["CustomPrefs"].get(key(PROPOSED, MOVIE))
        );
        assert_eq!(json!(["kept"]), apps.jellyfin.body(2)["Tags"]);
    }

    #[test]
    fn an_unapproved_proposal_is_never_deleted() {
        let apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(0), empty(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
        assert!(apps.seerr.paths().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn an_approval_by_a_friend_deletes_nothing() {
        let apps = apps(Setup {
            users: vec![
                admin(&[]),
                lena(&[key(PROPOSED, MOVIE), key(APPROVED, MOVIE)]),
            ],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(0), empty(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
        assert!(apps.seerr.paths().is_empty());
    }

    #[test]
    fn an_approval_without_a_proposal_deletes_nothing_and_is_dropped() {
        let apps = apps(Setup {
            users: vec![admin(&[key(APPROVED, MOVIE)]), lena(&[])],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![],
        });
        assert_eq!(Ok(0), empty(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(
            vec![format!("POST {}", preferences(ADMIN))],
            apps.jellyfin.paths()
        );
    }

    #[test]
    fn an_approved_movie_leaves_radarr_with_its_files_and_its_request_is_cleared() {
        let apps = apps(Setup {
            users: vec![
                admin(&[key(APPROVED, MOVIE)]),
                lena(&[key(PROPOSED, MOVIE)]),
            ],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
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
                format!("POST {}", preferences(ADMIN)),
                format!("POST {}", preferences(LENA)),
            ],
            apps.jellyfin.paths()
        );
        assert_eq!(
            None,
            apps.jellyfin.body(0)["CustomPrefs"].get(key(APPROVED, MOVIE))
        );
        assert_eq!(
            None,
            apps.jellyfin.body(1)["CustomPrefs"].get(key(PROPOSED, MOVIE))
        );
    }

    #[test]
    fn an_approved_show_leaves_sonarr_with_its_files_and_its_request_is_cleared() {
        let apps = apps(Setup {
            users: vec![admin(&[key(APPROVED, SHOW)]), renee(&[key(PROPOSED, SHOW)])],
            listed: vec![show()],
            requests: vec![dark_by(RENEE)],
            tagged: vec![SHOW],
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
    fn a_movie_radarr_cannot_remove_keeps_its_request() {
        let mut apps = apps(Setup {
            users: vec![
                admin(&[key(APPROVED, MOVIE)]),
                lena(&[key(PROPOSED, MOVIE)]),
            ],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        apps.radarr = Fake::new(BTreeMap::new());
        assert!(empty(&apps.world()).is_err());
        assert!(apps.seerr.paths().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn a_movie_radarr_answers_without_a_list_keeps_its_request() {
        let mut apps = apps(Setup {
            users: vec![
                admin(&[key(APPROVED, MOVIE)]),
                lena(&[key(PROPOSED, MOVIE)]),
            ],
            listed: vec![movie()],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        apps.radarr = Fake::new(BTreeMap::from([(
            "/movie?tmdbId=949".to_string(),
            json!({"message": "NotFound"}),
        )]));
        assert!(empty(&apps.world()).is_err());
        assert!(apps.seerr.paths().is_empty());
        assert!(apps.jellyfin.paths().is_empty());
    }

    #[test]
    fn a_proposal_whose_item_jellyfin_did_not_send_is_kept_untouched() {
        let apps = apps(Setup {
            users: vec![
                admin(&[key(APPROVED, MOVIE)]),
                lena(&[key(PROPOSED, MOVIE)]),
            ],
            listed: vec![],
            requests: vec![heat_by(LENA)],
            tagged: vec![MOVIE],
        });
        assert_eq!(Ok(0), sync(&apps.world()));
        assert!(apps.jellyfin.paths().is_empty());
        assert_eq!(Ok(0), empty(&apps.world()));
        assert!(apps.radarr.paths().is_empty());
    }

    #[test]
    fn a_request_past_the_first_page_of_seerr_counts() {
        let mut apps = apps(Setup {
            users: vec![admin(&[]), lena(&[key(PROPOSED, MOVIE)])],
            listed: vec![movie()],
            requests: vec![],
            tagged: vec![],
        });
        let first: Vec<Value> = (0..PAGE as u64)
            .map(|id| request(1000 + id, "movie", json!({"id": id, "tmdbId": id}), RENEE))
            .collect();
        apps.seerr = Fake::new(BTreeMap::from([
            (page_of_requests(0), json!({"results": first})),
            (page_of_requests(PAGE), json!({"results": [heat_by(LENA)]})),
        ]));
        assert_eq!(Ok(1), sync(&apps.world()));
        assert_eq!(vec![format!("POST /Items/{MOVIE}")], apps.jellyfin.paths());
    }
}
