use crate::accounts::{Account, PRIVATE_ROOT, owner};
use crate::api::{Api, drift, encode, keys, merged, report, rules, settle};
use serde_json::{Map, Value, json};

pub const TEST_ACCOUNT: &str = "test";
const LDAP_PLUGIN: &str = "/Plugins/958aad6637844d2ab89aa7b6fab6e25c/Configuration";
const INJECTOR_PLUGIN: &str = "/Plugins/f5a34f7b2e8a4e6aa7223a216a81b374/Configuration";
const BACK_TO_SHOW: &str = r##"new MutationObserver(() => {
  for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)")) {
    const buttons = page.querySelector(".mainDetailButtons");
    const model = buttons && buttons.querySelector(".btnShuffle");
    if (!model) continue;
    let back = buttons.querySelector(".btnBackToShow");
    if (!back) {
      back = model.cloneNode(true);
      back.classList.replace("btnShuffle", "btnBackToShow");
      back.title = "Retour à la série";
      const content = back.querySelector(".detailButton-content");
      content.querySelector(".material-icons").className = "material-icons detailButton-icon arrow_back";
      const label = document.createElement("span");
      label.className = "backToShowLabel";
      label.textContent = "Retour à la série";
      content.append(label);
      back.addEventListener("click", () => {
        const show = page.querySelector(".nameContainer a[data-type='Series']");
        if (show) location.hash = `#/details?id=${show.dataset.id}&serverId=${show.dataset.serverid}`;
      });
      buttons.prepend(back);
    }
    back.classList.toggle("hide", !page.querySelector(".nameContainer a[data-type='Series']"));
  }
}).observe(document.body, { childList: true, subtree: true });
"##;
const HIDE: &str = r##"(() => {
  const prefix = "hidden-";
  const empty = "Rien n'est masqué.";
  const address = () => `${ApiClient.serverAddress()}/DisplayPreferences/jellynas-hidden?userId=${ApiClient.getCurrentUserId()}&client=jellynas`;
  const headers = () => ({ Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`, "Content-Type": "application/json" });
  const read = async () => {
    const response = await fetch(address(), { headers: headers() });
    if (!response.ok) throw new Error(response.status);
    return response.json();
  };
  const keep = async (id, name) => {
    const prefs = await read();
    prefs.CustomPrefs = prefs.CustomPrefs || {};
    if (name) prefs.CustomPrefs[prefix + id] = name;
    else delete prefs.CustomPrefs[prefix + id];
    const response = await fetch(address(), { method: "POST", headers: headers(), body: JSON.stringify(prefs) });
    if (!response.ok) throw new Error(response.status);
  };
  const text = (tag, content, className) => {
    const element = document.createElement(tag);
    element.textContent = content;
    if (className) element.className = className;
    return element;
  };
  const open = async () => {
    let entries;
    try {
      entries = Object.entries((await read()).CustomPrefs || {}).filter(([key, name]) => key.startsWith(prefix) && name);
    } catch {
      alert("Impossible de lire les éléments masqués, réessaie plus tard.");
      return;
    }
    entries.sort((a, b) => a[1].localeCompare(b[1]));
    const dialog = text("div", "", "hiddenItemsDialog");
    const box = text("div", "", "hiddenItemsBox");
    box.append(text("h2", "Masqués"));
    const list = text("div", "", "hiddenItemsList");
    if (!entries.length) list.append(text("p", empty));
    for (const [key, name] of entries) {
      const row = text("div", "", "hiddenItemsRow");
      const show = text("button", "Réafficher", "emby-button raised");
      show.type = "button";
      show.addEventListener("click", async () => {
        show.disabled = true;
        try {
          await keep(key.slice(prefix.length));
          row.remove();
          if (!list.children.length) list.append(text("p", empty));
        } catch {
          show.disabled = false;
          alert("Impossible de réafficher, réessaie plus tard.");
        }
      });
      row.append(text("span", name), show);
      list.append(row);
    }
    const close = text("button", "Fermer", "emby-button raised button-submit");
    close.type = "button";
    close.addEventListener("click", () => dialog.remove());
    box.append(list, text("p", "Un élément réaffiché revient partout d'ici une minute.", "hiddenItemsNote"), close);
    dialog.append(box);
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.remove(); });
    document.body.append(dialog);
  };
  const ask = async (id, name) => {
    try {
      await keep(id, name);
      return true;
    } catch {
      alert("Impossible de masquer, réessaie plus tard.");
      return false;
    }
  };
  const cards = () => {
    for (const card of document.querySelectorAll(".card[data-id]")) {
      if (!["Movie", "Series"].includes(card.dataset.type)) continue;
      const row = card.querySelector(".cardOverlayButton-br");
      const played = row && row.querySelector("button[data-action='none']");
      if (!played || row.querySelector(".btnCardHide")) continue;
      const hide = document.createElement("button");
      hide.type = "button";
      hide.className = `${played.className} btnCardHide`;
      hide.title = "Masquer";
      hide.dataset.action = "none";
      hide.innerHTML = '<span class="material-icons cardOverlayButtonIcon cardOverlayButtonIcon-hover visibility_off" aria-hidden="true"></span>';
      hide.addEventListener("click", async (event) => {
        event.preventDefault();
        event.stopPropagation();
        const id = card.dataset.id;
        try {
          const item = await ApiClient.getItem(ApiClient.getCurrentUserId(), id);
          if (await ask(id, item.Name)) for (const other of document.querySelectorAll(`.card[data-id="${id}"]`)) other.style.setProperty("display", "none", "important");
        } catch {
          alert("Impossible de masquer, réessaie plus tard.");
        }
      });
      played.after(hide);
    }
  };
  const itemId = () => new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const detail = (page) => {
    const buttons = page.querySelector(".mainDetailButtons");
    const model = buttons && buttons.querySelector(".btnMoreCommands");
    if (!model) return;
    let hide = buttons.querySelector(".btnHide");
    if (!hide) {
      hide = model.cloneNode(true);
      hide.classList.replace("btnMoreCommands", "btnHide");
      hide.title = "Masquer";
      hide.querySelector(".material-icons").className = "material-icons detailButton-icon visibility_off";
      hide.addEventListener("click", async () => {
        if (await ask(hide.dataset.id, hide.dataset.name)) location.hash = "#/home";
      });
      buttons.append(hide);
    }
    const id = itemId() || "";
    if (hide.dataset.id === id) return;
    hide.dataset.id = id;
    hide.classList.add("hide");
    if (!id) return;
    ApiClient.getItem(ApiClient.getCurrentUserId(), id).then((item) => {
      if (hide.dataset.id !== item.Id || !["Movie", "Series"].includes(item.Type)) return;
      hide.dataset.name = item.Name;
      hide.classList.remove("hide");
    }).catch(() => {});
  };
  const tags = () => {
    for (const link of document.querySelectorAll(".itemTags a")) {
      if (!link.textContent.startsWith(prefix)) continue;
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
    if (!home || home.parentElement.querySelector(".lnkHiddenItems")) return;
    const link = home.cloneNode(true);
    link.classList.replace("lnkHomePreferences", "lnkHiddenItems");
    link.removeAttribute("href");
    link.style.cursor = "pointer";
    link.querySelector(".listItemIcon").className = "material-icons listItemIcon listItemIcon-transparent visibility_off";
    link.querySelector(".listItemBodyText").textContent = "Masqués";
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
    cards();
  };
  new MutationObserver(watch).observe(document.body, { childList: true, subtree: true });
  watch();
})();
"##;
const TRASH: &str = r##"(() => {
  const bin = "Corbeille";
  const headers = () => ({ Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`, "Content-Type": "application/json" });
  const call = async (method, path, body) => {
    const response = await fetch(`${ApiClient.serverAddress()}${path}`, { method, headers: headers(), body: body && JSON.stringify(body) });
    if (!response.ok) throw new Error(response.status);
    return method === "GET" ? response.json() : null;
  };
  const sign = async (id, name) => {
    const path = `/DisplayPreferences/jellynas-trash?userId=${ApiClient.getCurrentUserId()}&client=jellynas`;
    const prefs = await call("GET", path);
    prefs.CustomPrefs = prefs.CustomPrefs || {};
    if (name) prefs.CustomPrefs[`trash-${id}`] = name;
    else delete prefs.CustomPrefs[`trash-${id}`];
    await call("POST", path, prefs);
  };
  const playlist = async () => {
    const user = ApiClient.getCurrentUserId();
    const found = (await ApiClient.getItems(user, { recursive: true, includeItemTypes: "Playlist" })).Items || [];
    const own = found.find((item) => item.Name === bin);
    if (!own) throw new Error("no bin");
    return own.Id;
  };
  const entries = async (id) => {
    const list = await playlist();
    const page = await call("GET", `/Playlists/${list}/Items?userId=${ApiClient.getCurrentUserId()}`);
    return { list, entries: (page.Items || []).filter((item) => item.Id === id || item.SeriesId === id).map((item) => item.PlaylistItemId) };
  };
  const itemId = () => new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const mark = (trash, on) => {
    trash.dataset.on = on ? "1" : "";
    trash.title = on ? "Retirer de la corbeille" : "Demander la suppression";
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
        trash.disabled = true;
        try {
          const found = await entries(trash.dataset.id);
          if (on) {
            await sign(trash.dataset.id, trash.dataset.name);
            await call("POST", `/Playlists/${found.list}/Items?ids=${trash.dataset.id}&userId=${ApiClient.getCurrentUserId()}`);
          } else {
            if (found.entries.length) await call("DELETE", `/Playlists/${found.list}/Items?entryIds=${found.entries.join(",")}`);
            await sign(trash.dataset.id, "");
          }
          mark(trash, on);
        } catch {
          alert("Impossible pour l'instant, réessaie plus tard.");
        }
        trash.disabled = false;
      });
      buttons.append(trash);
    }
    const id = itemId() || "";
    if (trash.dataset.id === id) return;
    trash.dataset.id = id;
    trash.classList.add("hide");
    if (!id) return;
    ApiClient.getItem(ApiClient.getCurrentUserId(), id).then(async (item) => {
      if (trash.dataset.id !== item.Id || !["Movie", "Series"].includes(item.Type)) return;
      trash.dataset.name = item.Name;
      mark(trash, (await entries(item.Id)).entries.length > 0);
      trash.classList.remove("hide");
    }).catch(() => { if (trash.dataset.id === id) trash.dataset.id = ""; });
  };
  const watch = () => {
    for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)")) detail(page);
  };
  new MutationObserver(watch).observe(document.body, { childList: true, subtree: true });
  watch();
})();
"##;
const HISTORY: &str = r##"(() => {
  const text = (tag, content, className) => {
    const element = document.createElement(tag);
    element.textContent = content;
    if (className) element.className = className;
    return element;
  };
  const read = async () => {
    const query = new URLSearchParams({
      userId: ApiClient.getCurrentUserId(),
      recursive: "true",
      includeItemTypes: "Movie,Episode",
      filters: "IsPlayed",
      sortBy: "DatePlayed",
      sortOrder: "Descending",
      limit: "200",
      enableUserData: "true",
      enableImages: "false",
      enableTotalRecordCount: "false",
    });
    const response = await fetch(`${ApiClient.serverAddress()}/Items?${query}`, { headers: { Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"` } });
    if (!response.ok) throw new Error(response.status);
    return (await response.json()).Items || [];
  };
  const name = (item) => {
    if (item.Type !== "Episode") return item.Name;
    const number = item.ParentIndexNumber != null && item.IndexNumber != null ? `S${item.ParentIndexNumber}E${item.IndexNumber} · ` : "";
    return `${item.SeriesName} · ${number}${item.Name}`;
  };
  const day = (item) => {
    const date = item.UserData && item.UserData.LastPlayedDate;
    return date ? new Date(date).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" }) : "";
  };
  const open = async () => {
    let items;
    try {
      items = await read();
    } catch {
      alert("Impossible de lire l'historique, réessaie plus tard.");
      return;
    }
    const dialog = text("div", "", "historyDialog");
    const box = text("div", "", "historyBox");
    box.append(text("h2", "Historique"));
    const list = text("div", "", "historyList");
    if (!items.length) list.append(text("p", "Rien n'a encore été vu."));
    for (const item of items) {
      const row = text("a", "", "historyRow");
      row.href = `#/details?id=${item.Id}&serverId=${ApiClient.serverId()}`;
      row.addEventListener("click", () => dialog.remove());
      row.append(text("span", name(item)), text("span", day(item), "historyDate"));
      list.append(row);
    }
    const close = text("button", "Fermer", "emby-button raised button-submit");
    close.type = "button";
    close.addEventListener("click", () => dialog.remove());
    box.append(list, text("p", "Les films et épisodes vus, du plus récent au plus ancien.", "historyNote"), close);
    dialog.append(box);
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.remove(); });
    document.body.append(dialog);
  };
  const menu = () => {
    const home = document.querySelector(".lnkHomePreferences");
    if (!home || home.parentElement.querySelector(".lnkHistory")) return;
    const link = home.cloneNode(true);
    link.classList.replace("lnkHomePreferences", "lnkHistory");
    link.removeAttribute("href");
    link.style.cursor = "pointer";
    link.querySelector(".listItemIcon").className = "material-icons listItemIcon listItemIcon-transparent history";
    link.querySelector(".listItemBodyText").textContent = "Historique";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      open();
    });
    home.after(link);
  };
  new MutationObserver(menu).observe(document.body, { childList: true, subtree: true });
  menu();
})();
"##;
const SAGAS: &str = r##"(() => {
  const address = "/sagas/";
  const go = (event) => {
    event.preventDefault();
    event.stopPropagation();
    location.href = address;
  };
  const label = (button) => {
    const ripple = button.querySelector(".MuiTouchRipple-root");
    const inner = button.querySelector(".emby-button-foreground");
    if (inner) inner.textContent = "Sagas";
    else button.replaceChildren(document.createTextNode("Sagas"), ...(ripple ? [ripple] : []));
  };
  const tab = () => {
    const home = /^#\/home(\?|$)/.test(location.hash) || location.hash === "";
    for (const placed of document.querySelectorAll(".sagasTab"))
      if (!home || !placed.isConnected) placed.remove();
    if (!home) return;
    const rows = [
      ...document.querySelectorAll(".headerTabs .emby-tabs-slider"),
      ...document.querySelectorAll('[role="tablist"]'),
    ];
    for (const row of rows) {
      if (row.querySelector(".sagasTab")) continue;
      const tabs = row.querySelectorAll('.emby-tab-button, [role="tab"]');
      const model = tabs[tabs.length - 1];
      if (!model || tabs.length > 3) continue;
      const button = model.cloneNode(true);
      button.classList.add("sagasTab");
      button.classList.remove("emby-tab-button-active", "Mui-selected");
      button.removeAttribute("data-index");
      button.setAttribute("aria-selected", "false");
      button.setAttribute("tabindex", "-1");
      if (button.hasAttribute("href")) button.setAttribute("href", address);
      label(button);
      button.addEventListener("click", go, true);
      model.after(button);
    }
  };
  const watch = () => tab();
  new MutationObserver(watch).observe(document.body, { childList: true, subtree: true });
  window.addEventListener("hashchange", watch);
  watch();
})();
"##;
const SESSIONS_PLUGIN: &str = "/Plugins/ec9e2a7413114a14b302158e3d95fd1d/Configuration";
const SKIPPER_PLUGIN: &str = "/Plugins/c83d86bba1e04c35a113e2101cf4ee6b/Configuration";
const SKIPPER_TASK: &str = "IntroSkipperDetectSegmentsTask";
const THEME: &str = "@import url(\"https://cdn.jsdelivr.net/gh/lscambo13/ElegantFin@v26.09.05/Theme/ElegantFin-theme-v26.09.05.css\");\n:root { --extraCardButtonsVisibility: block; --itemOriginalTitleVisibility: none; }\n.MuiToolbar-root > .MuiStack-root > a[target=\"_blank\"] { order: 1; }\n.MuiToolbar-root > .MuiStack-root > button { order: 2; }\n#itemDetailPage .detailSection:has(> .nextUpSection:not(.hide)) { grid-template-columns: auto 1fr 1fr 1fr; }\n#itemDetailPage .nextUpItems > .card { --sidePadding: 3.3vw; }\n.detailLogo:not(.hide) ~ .detailPageWrapperContainer .nameContainer > h3.itemName:not(:has(a[data-type=\"Season\"])) { display: none; }\n.btnBackToShow { width: auto !important; border-radius: 2em !important; }\n.btnBackToShow .detailButton-content { display: flex !important; flex-direction: row !important; align-items: center !important; gap: 0.4em; padding: 0 0.8em; white-space: nowrap; }\n.btnBackToShow .detailButton-icon { margin: 0 !important; }\n.layout-mobile .btnBackToShow .detailButton-content { padding: 0; }\n.layout-mobile .backToShowLabel { display: none; }\n@media (max-width: 50em) { .btnBackToShow .detailButton-content { padding: 0; } .backToShowLabel { display: none; } }\n@media (orientation: portrait) { .layout-mobile .mainDetailButtons > .btnPlay { order: -1; } }\n.hiddenItemsDialog, .historyDialog { position: fixed; inset: 0; z-index: 9999; display: flex; align-items: center; justify-content: center; background: rgba(0, 0, 0, 0.6); }\n.hiddenItemsBox, .historyBox { width: min(32em, 90vw); max-height: 80vh; overflow-y: auto; padding: 1.5em; border-radius: 1em; background: #1c1c1e; }\n.hiddenItemsBox h2, .historyBox h2 { margin-top: 0; }\n.hiddenItemsRow, .historyRow { display: flex; align-items: center; justify-content: space-between; gap: 1em; padding: 0.5em 0; border-bottom: 1px solid rgba(255, 255, 255, 0.1); }\n.hiddenItemsNote, .historyNote, .historyDate { opacity: 0.7; font-size: 90%; }\n.historyRow { color: inherit; text-decoration: none; }\n.historyDate { white-space: nowrap; }\n";

#[derive(Debug, Default, PartialEq)]
pub struct Shelves {
    pub public: Vec<String>,
    pub private: Vec<(String, String)>,
}

impl Shelves {
    pub fn read(folders: &Value) -> Self {
        let mut shelves = Shelves::default();
        for folder in folders.as_array().into_iter().flatten() {
            let Some(id) = folder["ItemId"].as_str() else {
                continue;
            };
            if folder["CollectionType"].as_str() == Some("boxsets") {
                continue;
            }
            let locations: Vec<&str> = folder["Locations"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !locations.iter().any(|path| path.starts_with(PRIVATE_ROOT)) {
                shelves.public.push(id.to_string());
                continue;
            }
            for owner in locations.iter().filter_map(|path| owner(path)) {
                shelves.private.push((owner.to_string(), id.to_string()));
            }
        }
        shelves.public.sort_unstable();
        shelves
    }

    pub fn keep_admins(&mut self, accounts: &[Account]) {
        self.private.retain(|(owner, _)| {
            accounts
                .iter()
                .any(|account| account.admin && account.id == *owner)
        });
    }

    pub fn of(&self, user: &str) -> Vec<String> {
        let user = user.to_lowercase();
        let mut ids: Vec<String> = self.public.clone();
        ids.extend(
            self.private
                .iter()
                .filter(|(owner, _)| *owner == user)
                .map(|(_, id)| id.clone()),
        );
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

fn kept_order(current: &Value, wanted: &[String]) -> Value {
    let mut have: Vec<&str> = current
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    have.sort_unstable();
    if have == wanted {
        current.clone()
    } else {
        json!(wanted)
    }
}

fn access(current: &Value, wanted: &[String]) -> Map<String, Value> {
    rules(json!({
        "EnableAllFolders": false,
        "EnabledFolders": kept_order(&current["EnabledFolders"], wanted),
    }))
}

fn library_name(account: &Account, folders: &Value) -> String {
    let taken = folders
        .as_array()
        .into_iter()
        .flatten()
        .filter(|folder| !at(folder, &account.videos()))
        .any(|folder| folder["Name"].as_str() == Some(account.name.as_str()));
    if taken {
        format!("{} ({})", account.name, account.id)
    } else {
        account.name.clone()
    }
}

fn at(folder: &Value, path: &str) -> bool {
    folder["Locations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .any(|location| location.trim_end_matches('/') == path)
}

fn shelve(api: &impl Api, accounts: &[Account]) -> Result<usize, String> {
    let folders = api.get("/Library/VirtualFolders")?;
    let mut changed = 0;
    for account in accounts.iter().filter(|account| account.admin) {
        let name = library_name(account, &folders);
        let current = folders
            .as_array()
            .into_iter()
            .flatten()
            .find(|folder| at(folder, &account.videos()));
        match current.map(|folder| folder["Name"].as_str().unwrap_or_default()) {
            Some(old) if old == name => continue,
            Some(old) => {
                api.send(
                    "POST",
                    &format!(
                        "/Library/VirtualFolders/Name?name={}&newName={}&refreshLibrary=false",
                        encode(old),
                        encode(&name)
                    ),
                    &Value::Null,
                )?;
                println!(
                    "Jellyfin libraries: renamed {old} to {name} for {}",
                    account.id
                );
            }
            None => {
                let options = json!({"LibraryOptions": {
                    "PathInfos": [{"Path": account.videos()}],
                    "PreferredMetadataLanguage": "fr",
                    "MetadataCountryCode": "FR",
                    "EnableRealtimeMonitor": true,
                }});
                api.send(
                    "POST",
                    &format!(
                        "/Library/VirtualFolders?name={}&collectionType=mixed&refreshLibrary=true",
                        encode(&name)
                    ),
                    &options,
                )?;
                println!("Jellyfin libraries: added {name} for {}", account.id);
            }
        }
        changed += 1;
    }
    Ok(changed)
}

const TVDB: &str = "TheTVDB";
const TMDB: &str = "TheMovieDb";
const OMDB: &str = "The Open Movie Database";
const FANART: &str = "Fanart";
const EMBEDDED: &str = "Embedded Image Extractor";
const GRABBER: &str = "Screen Grabber";

fn fetchers(kind: &str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    match kind {
        "Series" => Some((vec![TVDB, TMDB, OMDB], vec![TVDB, FANART, TMDB])),
        "Season" => Some((vec![TVDB, TMDB], vec![TVDB, FANART, TMDB])),
        "Episode" => Some((
            vec![TVDB, TMDB, OMDB],
            vec![TVDB, TMDB, OMDB, EMBEDDED, GRABBER],
        )),
        "Movie" => Some((
            vec![TMDB, OMDB, TVDB],
            vec![TMDB, FANART, TVDB, OMDB, EMBEDDED, GRABBER],
        )),
        _ => None,
    }
}

fn kinds(collection: &str) -> &'static [&'static str] {
    match collection {
        "movies" => &["Movie"],
        "tvshows" => &["Series", "Season", "Episode"],
        "boxsets" | "music" | "books" | "photos" | "musicvideos" | "playlists" => &[],
        _ => &["Series", "Season", "Episode", "Movie"],
    }
}

pub fn type_options(current: &Value, collection: &str) -> Value {
    let mut options: Vec<Value> = current.as_array().cloned().unwrap_or_default();
    for kind in kinds(collection) {
        let Some((metadata, images)) = fetchers(kind) else {
            continue;
        };
        let wanted = json!({
            "MetadataFetchers": metadata,
            "MetadataFetcherOrder": metadata,
            "ImageFetchers": images,
            "ImageFetcherOrder": images,
        });
        match options
            .iter_mut()
            .find(|option| option["Type"] == json!(kind))
        {
            Some(option) => *option = merged(option, &rules(wanted)),
            None => {
                let mut option = rules(json!({"Type": kind, "ImageOptions": []}));
                option.extend(rules(wanted));
                options.push(Value::Object(option));
            }
        }
    }
    json!(options)
}

fn fetch(api: &impl Api, folders: &Value) -> Result<usize, String> {
    let mut changed = 0;
    for folder in folders.as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (folder["ItemId"].as_str(), folder["Name"].as_str()) else {
            continue;
        };
        let collection = folder["CollectionType"].as_str().unwrap_or("mixed");
        let options = &folder["LibraryOptions"];
        let wanted = type_options(&options["TypeOptions"], collection);
        let fetched = options["TypeOptions"] == wanted;
        let collected = options["AutomaticallyAddToCollection"] == json!(true);
        if fetched && !collected {
            continue;
        }
        let whole = merged(
            options,
            &rules(json!({"TypeOptions": wanted, "AutomaticallyAddToCollection": false})),
        );
        api.send(
            "POST",
            "/Library/VirtualFolders/LibraryOptions",
            &json!({"Id": id, "LibraryOptions": whole}),
        )?;
        changed += 1;
        if fetched {
            println!("Jellyfin libraries: stopped {name} from making collections");
            continue;
        }
        api.send(
            "POST",
            &format!(
                "/Items/{id}/Refresh?Recursive=true&MetadataRefreshMode=FullRefresh&ImageRefreshMode=FullRefresh&ReplaceAllMetadata=true&ReplaceAllImages=false"
            ),
            &Value::Null,
        )?;
        println!("Jellyfin libraries: set the metadata of {name} and refreshed it");
    }
    Ok(changed)
}

const BOXSETS: &str = "/Items?IncludeItemTypes=BoxSet&Recursive=true";

fn unbox(api: &impl Api) -> Result<usize, String> {
    let found = api.get(BOXSETS)?;
    let mut deleted = 0;
    for item in found["Items"].as_array().into_iter().flatten() {
        let Some(id) = item["Id"].as_str() else {
            continue;
        };
        api.send("DELETE", &format!("/Items/{id}"), &Value::Null)?;
        let name = item["Name"].as_str().unwrap_or("?");
        println!("Jellyfin collections: deleted {name}, the Sagas take its place");
        deleted += 1;
    }
    Ok(deleted)
}

pub fn server() -> Vec<(&'static str, &'static str, Map<String, Value>)> {
    vec![
        (
            "general",
            "/System/Configuration",
            rules(json!({
                "ServerName": "Jellynas",
                "UICulture": "fr",
                "PreferredMetadataLanguage": "fr",
                "MetadataCountryCode": "FR",
                "QuickConnectAvailable": true,
                "AllowClientLogUpload": true,
                "EnableMetrics": false,
                "LogFileRetentionDays": 3,
                "ActivityLogRetentionDays": 30,
                "RemoteClientBitrateLimit": 0,
            })),
        ),
        (
            "playback",
            "/System/Configuration/encoding",
            rules(json!({
                "HardwareAccelerationType": "qsv",
                "QsvDevice": "/dev/dri/renderD128",
                "HardwareDecodingCodecs": [
                    "h264", "hevc", "mpeg2video", "vc1", "vp8", "vp9", "av1",
                ],
                "EnableDecodingColorDepth10Hevc": true,
                "EnableDecodingColorDepth10Vp9": true,
                "EnableHardwareEncoding": true,
                "EnableThrottling": true,
                "EnableSegmentDeletion": true,
                "EnableTonemapping": false,
            })),
        ),
        (
            "networking",
            "/System/Configuration/network",
            rules(json!({
                "KnownProxies": ["caddy"],
                "EnableRemoteAccess": true,
                "EnableUPnP": false,
            })),
        ),
        (
            "branding",
            "/System/Configuration/branding",
            rules(json!({
                "CustomCss": THEME,
            })),
        ),
        ("sessions", SESSIONS_PLUGIN, rules(json!({"Days": 30}))),
        (
            "scripts",
            INJECTOR_PLUGIN,
            rules(json!({
                "CustomJavaScripts": [{
                    "Name": "Back to show",
                    "Script": BACK_TO_SHOW,
                    "Src": "",
                    "Module": false,
                    "Enabled": true,
                    "RequiresAuthentication": true,
                }, {
                    "Name": "Hide",
                    "Script": HIDE,
                    "Src": "",
                    "Module": false,
                    "Enabled": true,
                    "RequiresAuthentication": true,
                }, {
                    "Name": "Trash",
                    "Script": TRASH,
                    "Src": "",
                    "Module": false,
                    "Enabled": true,
                    "RequiresAuthentication": true,
                }, {
                    "Name": "History",
                    "Script": HISTORY,
                    "Src": "",
                    "Module": false,
                    "Enabled": true,
                    "RequiresAuthentication": true,
                }, {
                    "Name": "Sagas",
                    "Script": SAGAS,
                    "Src": "",
                    "Module": false,
                    "Enabled": true,
                    "RequiresAuthentication": true,
                }],
            })),
        ),
    ]
}

fn pace() -> Map<String, Value> {
    rules(json!({
        "AutoDetectIntros": false,
        "MaxParallelism": 1,
        "ProcessThreads": 2,
    }))
}

pub fn skipper() -> Map<String, Value> {
    let mut wanted = rules(json!({
        "UpdateMediaSegments": true,
        "ScanIntroduction": true,
        "ScanCredits": true,
        "ScanRecap": true,
        "ScanPreview": true,
        "ScanCommercial": true,
        "AnalyzeSeasonZero": true,
        "EnableSubtitleRecapDetection": true,
        "EnableSubtitlePreviewDetection": true,
    }));
    wanted.extend(pace());
    wanted
}

fn skip(api: &impl Api) -> Result<usize, String> {
    let changes = settle(
        api,
        "POST",
        SKIPPER_PLUGIN,
        &api.get(SKIPPER_PLUGIN)?,
        &skipper(),
    )?;
    let pace = pace();
    if changes.keys().all(|key| pace.contains_key(key)) {
        return Ok(report("Jellyfin", "intro skipper", &[&changes]));
    }
    let tasks = api.get("/ScheduledTasks")?;
    let id = tasks
        .as_array()
        .into_iter()
        .flatten()
        .find(|task| task["Key"] == json!(SKIPPER_TASK))
        .and_then(|task| task["Id"].as_str())
        .ok_or("Jellyfin has no task to analyse the media segments")?;
    api.send(
        "POST",
        &format!("/ScheduledTasks/Running/{id}"),
        &Value::Null,
    )?;
    println!(
        "Jellyfin intro skipper: set {} and started the analysis",
        keys(&[&changes])
    );
    Ok(1)
}

const MINUTE: i64 = 600_000_000;
const NIGHTLY: [(&str, i64); 18] = [
    ("LdapProfileImageSync", 60 + 30),
    ("AudioNormalization", 60 + 30),
    ("DownloadLyrics", 60 + 30),
    ("DownloadSubtitles", 60 + 30),
    ("PluginUpdates", 60 + 30),
    ("DeleteTranscodeFiles", 60 + 30),
    ("SmartListsBackup", 3 * 60 + 20),
    ("RefreshLibrary", 4 * 60 + 5),
    ("CheckForMetadataUpdatesTask", 4 * 60 + 10),
    (SKIPPER_TASK, 4 * 60 + 15),
    ("TaskExtractMediaSegments", 4 * 60 + 25),
    ("RefreshChapterImages", 4 * 60 + 30),
    ("DeleteCacheFiles", 5 * 60 + 20),
    ("CleanLogFiles", 5 * 60 + 20),
    ("CleanActivityLog", 5 * 60 + 20),
    ("CleanOldSessions", 5 * 60 + 20),
    ("OptimizeDatabaseTask", 5 * 60 + 25),
    ("RefreshTrickplayImages", 5 * 60 + 30),
];
const WEEKLY: [(&str, &str, i64); 3] = [
    ("TmdbRefreshUpcomingEpisodes", "Monday", 60 + 30),
    (PEOPLE_TASK, "Monday", 60 + 50),
    ("SmartListsCleanup", "Sunday", 5 * 60 + 30),
];
const PEOPLE_TASK: &str = "RefreshPeople";

fn daily(minute: i64) -> Map<String, Value> {
    rules(json!({"Type": "DailyTrigger", "TimeOfDayTicks": minute * MINUTE}))
}

fn weekly(day: &str, minute: i64) -> Map<String, Value> {
    rules(json!({
        "Type": "WeeklyTrigger",
        "DayOfWeek": day,
        "TimeOfDayTicks": minute * MINUTE,
    }))
}

fn trigger(key: &str) -> Option<Map<String, Value>> {
    WEEKLY
        .iter()
        .find(|(task, ..)| *task == key)
        .map(|(_, day, minute)| weekly(day, *minute))
        .or_else(|| {
            NIGHTLY
                .iter()
                .find(|(task, _)| *task == key)
                .map(|(_, minute)| daily(*minute))
        })
}

fn schedule(api: &impl Api) -> Result<usize, String> {
    let mut changed = 0;
    for task in api.get("/ScheduledTasks")?.as_array().into_iter().flatten() {
        let key = task["Key"].as_str().unwrap_or_default();
        let Some(wanted) = trigger(key) else {
            continue;
        };
        if let Some([trigger]) = task["Triggers"].as_array().map(Vec::as_slice)
            && drift(trigger, &wanted).is_empty()
        {
            continue;
        }
        let id = task["Id"].as_str().ok_or("a task of Jellyfin has no Id")?;
        api.send(
            "POST",
            &format!("/ScheduledTasks/{id}/Triggers"),
            &json!([wanted]),
        )?;
        println!("Jellyfin tasks: set the time of {key}");
        changed += 1;
    }
    Ok(changed)
}

pub fn policy() -> Map<String, Value> {
    rules(json!({
        "EnableLiveTvAccess": false,
        "EnableLiveTvManagement": false,
        "EnablePublicSharing": false,
        "EnableMediaConversion": false,
        "EnableContentDownloading": true,
        "EnableRemoteControlOfOtherUsers": false,
        "MaxActiveSessions": 3,
        "LoginAttemptsBeforeLockout": 3,
        "SyncPlayAccess": "CreateAndJoinGroups",
    }))
}

pub fn configuration() -> Map<String, Value> {
    rules(json!({
        "EnableNextEpisodeAutoPlay": true,
        "DisplayCollectionsView": false,
    }))
}

pub fn hidden_views(views: &Value, current: &Value) -> Map<String, Value> {
    let mut hidden: Vec<Value> = current["MyMediaExcludes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for view in views["Items"].as_array().into_iter().flatten() {
        if view["CollectionType"] == "playlists" && !hidden.contains(&view["Id"]) {
            hidden.push(view["Id"].clone());
        }
    }
    rules(json!({"MyMediaExcludes": hidden}))
}

fn excluded(current: &Value, ids: &[String]) -> Value {
    let mut list = current.as_array().cloned().unwrap_or_default();
    for id in ids {
        if !list.contains(&json!(id)) {
            list.push(json!(id));
        }
    }
    Value::Array(list)
}

pub fn tuck(api: &impl Api, accounts: &[Account]) -> Result<usize, String> {
    let mut shelves = Shelves::read(&api.get("/Library/VirtualFolders")?);
    shelves.keep_admins(accounts);
    let mut changed = 0;
    let users = api.get("/Users")?;
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        let name = user["Name"].as_str().unwrap_or_default().to_lowercase();
        let own: Vec<String> = shelves
            .private
            .iter()
            .filter(|(owner, _)| *owner == name)
            .map(|(_, id)| id.clone())
            .collect();
        if own.is_empty() {
            continue;
        }
        let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
        let current = &user["Configuration"];
        let wanted = rules(json!({
            "MyMediaExcludes": excluded(&current["MyMediaExcludes"], &own),
            "LatestItemsExcludes": excluded(&current["LatestItemsExcludes"], &own),
        }));
        let changes = settle(
            api,
            "POST",
            &format!("/Users/Configuration?userId={id}"),
            current,
            &wanted,
        )?;
        changed += report("Jellyfin", &format!("{name} home"), &[&changes]);
    }
    Ok(changed)
}

pub fn wanted_policy(user: &Value, disabled: bool, shelves: &Shelves) -> Map<String, Value> {
    let mut wanted = policy();
    let name = user["Name"].as_str().unwrap_or_default();
    wanted.extend(access(&user["Policy"], &shelves.of(name)));
    if user["Policy"]["IsAdministrator"] != json!(true) {
        wanted.insert("EnableContentDeletion".into(), json!(false));
        if disabled || name.eq_ignore_ascii_case(TEST_ACCOUNT) {
            wanted.insert("IsDisabled".into(), json!(true));
        }
    }
    wanted
}

fn preview(api: &impl Api) -> Result<usize, String> {
    let path = "/System/Configuration";
    let current = api.get(path)?;
    let options = merged(
        &current["TrickplayOptions"],
        &rules(json!({"EnableHwAcceleration": true, "EnableHwEncoding": true})),
    );
    let wanted = rules(json!({"TrickplayOptions": options}));
    let changes = settle(api, "POST", path, &current, &wanted)?;
    Ok(report("Jellyfin", "trickplay", &[&changes]))
}

pub fn enforce(api: &impl Api, accounts: &[Account]) -> Result<usize, String> {
    pass(api, accounts)
}

fn pass(api: &impl Api, accounts: &[Account]) -> Result<usize, String> {
    let mut changed = 0;
    for (page, path, wanted) in server() {
        let changes = settle(api, "POST", path, &api.get(path)?, &wanted)?;
        changed += report("Jellyfin", page, &[&changes]);
    }
    changed += preview(api)?;
    changed += skip(api)?;
    changed += schedule(api)?;
    changed += shelve(api, accounts)?;
    let folders = api.get("/Library/VirtualFolders")?;
    changed += fetch(api, &folders)?;
    changed += unbox(api)?;
    let mut shelves = Shelves::read(&folders);
    shelves.keep_admins(accounts);
    let plugin = api.get(LDAP_PLUGIN)?;
    let defaults = settle(
        api,
        "POST",
        LDAP_PLUGIN,
        &plugin,
        &access(&plugin, &shelves.public),
    )?;
    changed += report("Jellyfin", "new Accounts", &[&defaults]);
    let users = api.get("/Users")?;
    for user in users.as_array().ok_or("Jellyfin sent no list of users")? {
        let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
        let policy = settle(
            api,
            "POST",
            &format!("/Users/{id}/Policy"),
            &user["Policy"],
            &wanted_policy(
                user,
                accounts.iter().any(|account| {
                    account.disabled
                        && user["Name"]
                            .as_str()
                            .is_some_and(|name| name.eq_ignore_ascii_case(&account.id))
                }),
                &shelves,
            ),
        )?;
        let mut wanted = configuration();
        wanted.extend(hidden_views(
            &api.get(&format!("/UserViews?userId={id}"))?,
            &user["Configuration"],
        ));
        let configuration = settle(
            api,
            "POST",
            &format!("/Users/Configuration?userId={id}"),
            &user["Configuration"],
            &wanted,
        )?;
        let name = user["Name"].as_str().unwrap_or("?");
        changed += report("Jellyfin", name, &[&policy, &configuration]);
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::fake::Fake;
    use std::collections::BTreeMap;

    const MOVIES: &str = "aa";
    const LENA: &str = "ee";
    const PLAYLISTS: &str = "pl";
    const OSCAR: &str = "vv";

    fn library(id: &str, name: &str, path: &str) -> Value {
        json!({"ItemId": id, "Name": name, "Locations": [path], "CollectionType": "mixed", "LibraryOptions": {"TypeOptions": type_options(&Value::Null, "mixed")}})
    }

    fn libraries() -> Value {
        json!([
            library(MOVIES, "Films", "/data/media/movies"),
            library(LENA, "Léna", "/data/media/private/lena_t/videos"),
            library(OSCAR, "Oscar", "/data/media/private/moss/videos/"),
        ])
    }

    fn user(name: &str, admin: bool, overrides: Value) -> Value {
        let mut policy = policy();
        policy.insert("IsAdministrator".into(), json!(admin));
        policy.insert("EnableContentDeletion".into(), json!(admin));
        policy.extend(access(&json!({}), &Shelves::read(&libraries()).of(name)));
        policy.extend(rules(overrides));
        let mut configuration = configuration();
        configuration.insert("SubtitleMode".into(), json!("Smart"));
        configuration.insert("MyMediaExcludes".into(), json!([PLAYLISTS]));
        json!({"Id": format!("id-{name}"), "Name": name, "LastActivityDate": "2026-11-20T21:14:03.1234567Z", "Policy": policy, "Configuration": configuration})
    }

    fn account(id: &str, name: &str) -> Account {
        Account {
            id: id.into(),
            name: name.into(),
            admin: true,
            ..Default::default()
        }
    }

    fn admins() -> Vec<Account> {
        vec![account("lena_t", "Léna"), account("moss", "Oscar")]
    }

    fn friend_account(id: &str, name: &str) -> Account {
        Account {
            admin: false,
            ..account(id, name)
        }
    }

    fn friend() -> Value {
        json!({"Policy": {"IsAdministrator": false}})
    }

    fn in_line() -> BTreeMap<String, Value> {
        let mut pages: BTreeMap<String, Value> = server()
            .into_iter()
            .map(|(_, path, wanted)| {
                let mut page = wanted;
                page.insert("Untouched".into(), json!("kept"));
                (path.to_string(), Value::Object(page))
            })
            .collect();
        pages.get_mut("/System/Configuration").unwrap()["TrickplayOptions"] =
            json!({"EnableHwAcceleration": true, "EnableHwEncoding": true, "Interval": 10000});
        let mut skipper = skipper();
        skipper.insert("Untouched".into(), json!("kept"));
        pages.insert(SKIPPER_PLUGIN.into(), Value::Object(skipper));
        pages.insert(
            "/ScheduledTasks".into(),
            json!([
                {"Id": "scan", "Key": "RefreshLibrary", "Triggers": [trigger("RefreshLibrary")]},
                {"Id": "segments", "Key": SKIPPER_TASK, "Triggers": [trigger(SKIPPER_TASK)]},
            ]),
        );
        pages.insert("/Library/VirtualFolders".into(), libraries());
        pages.insert(BOXSETS.into(), json!({"Items": []}));
        for name in ["renee", "lena_t", "amaroke", "nora"] {
            pages.insert(
                format!("/UserViews?userId=id-{name}"),
                json!({"Items": [
                    {"Id": MOVIES, "CollectionType": "movies"},
                    {"Id": PLAYLISTS, "CollectionType": "playlists"}
                ]}),
            );
        }
        pages.insert(
            LDAP_PLUGIN.into(),
            json!({"EnableAllFolders": false, "EnabledFolders": [MOVIES], "LdapServer": "lldap"}),
        );
        pages.insert(
            "/Users".into(),
            json!([
                user("renee", false, json!({})),
                user("lena_t", false, json!({})),
                user("amaroke", true, json!({}))
            ]),
        );
        pages
    }

    #[test]
    fn the_playlists_are_hidden_from_every_account() {
        let mut pages = in_line();
        let mut renee = user("renee", false, json!({}));
        renee["Configuration"]["MyMediaExcludes"] = json!(["old"]);
        pages.insert("/Users".into(), json!([renee]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(
            vec!["POST /Users/Configuration?userId=id-renee"],
            fake.paths()
        );
        assert_eq!(json!(["old", PLAYLISTS]), fake.body(0)["MyMediaExcludes"]);
    }

    #[test]
    fn the_private_library_of_an_admin_leaves_their_home() {
        let mut pages = in_line();
        pages.insert(
            "/Users".into(),
            json!([
                user("lena_t", true, json!({})),
                user("renee", false, json!({}))
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), tuck(&fake, &admins()));
        assert_eq!(
            vec!["POST /Users/Configuration?userId=id-lena_t"],
            fake.paths()
        );
        assert_eq!(json!([PLAYLISTS, LENA]), fake.body(0)["MyMediaExcludes"]);
        assert_eq!(json!([LENA]), fake.body(0)["LatestItemsExcludes"]);
        assert_eq!(json!("Smart"), fake.body(0)["SubtitleMode"]);
    }

    #[test]
    fn a_private_library_already_out_of_the_home_is_left_alone() {
        let mut pages = in_line();
        let mut lena = user("lena_t", true, json!({}));
        lena["Configuration"]["MyMediaExcludes"] = json!([LENA, PLAYLISTS]);
        lena["Configuration"]["LatestItemsExcludes"] = json!([LENA]);
        pages.insert("/Users".into(), json!([lena]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), tuck(&fake, &admins()));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn the_home_of_a_friend_is_left_alone_at_night() {
        let mut pages = in_line();
        pages.insert("/Users".into(), json!([user("lena_t", false, json!({}))]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), tuck(&fake, &[friend_account("lena_t", "Léna")]));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_friend_may_not_delete_content() {
        let wanted = wanted_policy(&friend(), false, &Shelves::default());
        assert_eq!(Some(&json!(false)), wanted.get("EnableContentDeletion"));
    }

    #[test]
    fn the_admin_keeps_the_right_to_delete() {
        let admin = json!({"Policy": {"IsAdministrator": true}});
        let wanted = wanted_policy(&admin, false, &Shelves::default());
        assert!(!wanted.contains_key("EnableContentDeletion"));
    }

    #[test]
    fn every_account_gets_three_sessions_and_three_attempts() {
        for admin in [true, false] {
            let user = json!({"Policy": {"IsAdministrator": admin}});
            let wanted = wanted_policy(&user, false, &Shelves::default());
            assert_eq!(Some(&json!(3)), wanted.get("MaxActiveSessions"));
            assert_eq!(Some(&json!(3)), wanted.get("LoginAttemptsBeforeLockout"));
        }
    }

    #[test]
    fn a_friend_disabled_in_lldap_is_disabled() {
        let wanted = wanted_policy(&friend(), true, &Shelves::default());
        assert_eq!(Some(&json!(true)), wanted.get("IsDisabled"));
    }

    #[test]
    fn a_friend_left_in_jellynas_users_is_left_alone() {
        let user = json!({"LastActivityDate": "2020-01-01T00:00:00Z", "Policy": {"IsAdministrator": false}});
        let wanted = wanted_policy(&user, false, &Shelves::default());
        assert!(!wanted.contains_key("IsDisabled"));
    }

    #[test]
    fn the_test_account_is_disabled_at_every_pass() {
        let user = json!({"Name": "test", "LastActivityDate": "2026-11-23T03:00:00Z", "Policy": {"IsAdministrator": false}});
        let wanted = wanted_policy(&user, false, &Shelves::default());
        assert_eq!(Some(&json!(true)), wanted.get("IsDisabled"));
    }

    #[test]
    fn the_admin_is_never_disabled() {
        let admin = json!({"Policy": {"IsAdministrator": true}});
        let wanted = wanted_policy(&admin, true, &Shelves::default());
        assert!(!wanted.contains_key("IsDisabled"));
    }

    #[test]
    fn a_private_library_belongs_to_the_account_named_by_its_folder() {
        let shelves = Shelves::read(&libraries());
        assert_eq!(vec![MOVIES.to_string()], shelves.public);
        assert_eq!(vec![MOVIES, LENA], shelves.of("lena_t"));
        assert_eq!(vec![MOVIES, OSCAR], shelves.of("Moss"));
        assert_eq!(vec![MOVIES], shelves.of("renee"));
    }

    #[test]
    fn a_library_on_a_private_subfolder_belongs_to_the_account_of_that_folder() {
        let shelves = Shelves::read(&json!([
            library("aa", "Films", "/data/media/movies"),
            library("bb", "Livres", "/data/media/private/lena_t/books/"),
        ]));
        assert_eq!(vec!["aa", "bb"], shelves.of("lena_t"));
        assert_eq!(vec!["aa"], shelves.of("renee"));
    }

    #[test]
    fn a_books_library_does_not_stand_for_the_videos_library() {
        let mut pages = in_line();
        pages.insert(
            "/Library/VirtualFolders".into(),
            json!([library("bb", "Livres", "/data/media/private/renee/books")]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), shelve(&fake, &[account("renee", "Renée")]));
        assert_eq!(
            json!("/data/media/private/renee/videos"),
            fake.body(0)["LibraryOptions"]["PathInfos"][0]["Path"]
        );
    }

    #[test]
    fn a_library_on_the_whole_private_folder_does_not_stand_for_the_videos_library() {
        let mut pages = in_line();
        pages.insert(
            "/Library/VirtualFolders".into(),
            json!([library("tt", "Renée", "/data/media/private/renee")]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), shelve(&fake, &[account("renee", "Renée")]));
        assert_eq!(
            vec![
                "POST /Library/VirtualFolders?name=Ren%C3%A9e%20%28renee%29&collectionType=mixed&refreshLibrary=true"
            ],
            fake.paths()
        );
    }

    #[test]
    fn a_library_at_the_private_root_itself_belongs_to_nobody() {
        let shelves = Shelves::read(&json!([library("zz", "All", "/data/media/private")]));
        assert!(shelves.public.is_empty());
        assert!(shelves.private.is_empty());
    }

    #[test]
    fn the_admin_sees_only_their_own_private_library_too() {
        let mut pages = in_line();
        let mut admin = user("amaroke", true, json!({}));
        admin["Policy"]["EnableAllFolders"] = json!(true);
        pages.insert("/Users".into(), json!([admin]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(json!(false), fake.body(0)["EnableAllFolders"]);
        assert_eq!(json!([MOVIES]), fake.body(0)["EnabledFolders"]);
    }

    #[test]
    fn a_friend_granted_another_private_library_loses_it() {
        let mut pages = in_line();
        let renee = user("renee", false, json!({"EnabledFolders": [MOVIES, LENA]}));
        pages.insert("/Users".into(), json!([renee]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(json!([MOVIES]), fake.body(0)["EnabledFolders"]);
    }

    #[test]
    fn a_friend_loses_their_own_private_library() {
        let mut pages = in_line();
        pages.insert("/Users".into(), json!([user("lena_t", false, json!({}))]));
        let fake = Fake::new(pages);
        let accounts = [friend_account("lena_t", "Léna")];
        assert_eq!(Ok(1), pass(&fake, &accounts));
        assert_eq!(json!([MOVIES]), fake.body(0)["EnabledFolders"]);
    }

    #[test]
    fn the_order_of_the_libraries_of_an_account_is_kept() {
        let mut pages = in_line();
        let lena = user("lena_t", false, json!({"EnabledFolders": [LENA, MOVIES]}));
        pages.insert("/Users".into(), json!([lena]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(0), pass(&fake, &admins()));
    }

    #[test]
    fn a_new_account_gets_the_public_libraries_only() {
        let mut pages = in_line();
        pages.insert(
            LDAP_PLUGIN.into(),
            json!({"EnableAllFolders": true, "EnabledFolders": [LENA], "LdapServer": "lldap"}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec![format!("POST {LDAP_PLUGIN}")], fake.paths());
        assert_eq!(
            json!({"EnableAllFolders": false, "EnabledFolders": [MOVIES], "LdapServer": "lldap"}),
            fake.body(0)
        );
    }

    #[test]
    fn a_private_library_follows_the_display_name_of_its_account() {
        let fake = Fake::new(in_line());
        assert_eq!(Ok(1), shelve(&fake, &[account("lena_t", "Léna M")]));
        assert_eq!(
            vec![
                "POST /Library/VirtualFolders/Name?name=L%C3%A9na&newName=L%C3%A9na%20M&refreshLibrary=false"
            ],
            fake.paths()
        );
    }

    #[test]
    fn a_private_library_already_named_after_its_account_stays() {
        let fake = Fake::new(in_line());
        assert_eq!(
            Ok(0),
            shelve(
                &fake,
                &[account("lena_t", "Léna"), account("moss", "Oscar")]
            )
        );
    }

    #[test]
    fn an_admin_without_a_private_library_gets_one() {
        let accounts = [
            account("lena_t", "Léna"),
            account("renee", "Renée B"),
            account("otto", "Films"),
        ];
        let fake = Fake::new(in_line());
        assert_eq!(Ok(2), pass(&fake, &accounts));
        assert_eq!(
            vec![
                "POST /Library/VirtualFolders?name=Ren%C3%A9e%20B&collectionType=mixed&refreshLibrary=true",
                "POST /Library/VirtualFolders?name=Films%20%28otto%29&collectionType=mixed&refreshLibrary=true",
            ],
            fake.paths()
        );
        assert_eq!(
            json!("/data/media/private/renee/videos"),
            fake.body(0)["LibraryOptions"]["PathInfos"][0]["Path"]
        );
    }

    #[test]
    fn a_friend_gets_no_private_library() {
        let accounts = [account("lena_t", "Léna"), friend_account("renee", "Renée")];
        let fake = Fake::new(in_line());
        assert_eq!(Ok(0), pass(&fake, &accounts));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_friend_disabled_in_lldap_is_disabled_at_the_pass() {
        let mut pages = in_line();
        pages.insert("/Users".into(), json!([user("renee", false, json!({}))]));
        let fake = Fake::new(pages);
        let mut accounts = admins();
        accounts.push(Account {
            disabled: true,
            ..friend_account("renee", "Renee")
        });
        assert_eq!(Ok(1), pass(&fake, &accounts));
        assert_eq!(vec!["POST /Users/id-renee/Policy"], fake.paths());
        assert_eq!(json!(true), fake.body(0)["IsDisabled"]);
        assert_eq!(json!(false), fake.body(0)["EnableAllFolders"]);
    }

    #[test]
    fn a_server_in_line_needs_nothing() {
        let fake = Fake::new(in_line());
        assert_eq!(Ok(0), pass(&fake, &[account("lena_t", "Léna")]));
        assert!(fake.paths().is_empty());
    }

    #[test]
    fn a_new_account_is_brought_in_line() {
        let mut pages = in_line();
        let mut fresh = user(
            "nora",
            false,
            json!({"EnableLiveTvAccess": true, "MaxActiveSessions": 0, "LoginAttemptsBeforeLockout": -1, "EnableContentDeletion": true, "EnableAllFolders": true}),
        );
        fresh["Configuration"]["EnableNextEpisodeAutoPlay"] = json!(false);
        pages.insert("/Users".into(), json!([fresh]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(
            vec![
                "POST /Users/id-nora/Policy",
                "POST /Users/Configuration?userId=id-nora"
            ],
            fake.paths()
        );
        let saved = fake.body(0);
        assert_eq!(json!(3), saved["MaxActiveSessions"]);
        assert_eq!(json!(false), saved["EnableContentDeletion"]);
        assert_eq!(json!(false), saved["EnableAllFolders"]);
    }

    #[test]
    fn a_server_setting_changed_by_hand_comes_back() {
        let mut pages = in_line();
        pages.get_mut("/System/Configuration/encoding").unwrap()["EnableThrottling"] = json!(false);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec!["POST /System/Configuration/encoding"], fake.paths());
        assert_eq!(json!(true), fake.body(0)["EnableThrottling"]);
        assert_eq!(json!("kept"), fake.body(0)["Untouched"]);
    }

    #[test]
    fn transcoding_moves_from_the_cpu_to_the_gpu() {
        let mut pages = in_line();
        let encoding = pages.get_mut("/System/Configuration/encoding").unwrap();
        encoding["HardwareAccelerationType"] = json!("none");
        encoding["HardwareDecodingCodecs"] = json!(["h264", "vc1"]);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec!["POST /System/Configuration/encoding"], fake.paths());
        assert_eq!(json!("qsv"), fake.body(0)["HardwareAccelerationType"]);
        let codecs = fake.body(0)["HardwareDecodingCodecs"].clone();
        for codec in ["h264", "hevc", "av1"] {
            assert!(codecs.as_array().unwrap().contains(&json!(codec)));
        }
    }

    #[test]
    fn trickplay_moves_to_the_gpu_and_keeps_its_other_options() {
        let mut pages = in_line();
        pages.get_mut("/System/Configuration").unwrap()["TrickplayOptions"] =
            json!({"EnableHwAcceleration": false, "EnableHwEncoding": false, "Interval": 10000});
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec!["POST /System/Configuration"], fake.paths());
        assert_eq!(
            json!({"EnableHwAcceleration": true, "EnableHwEncoding": true, "Interval": 10000}),
            fake.body(0)["TrickplayOptions"]
        );
        assert_eq!(json!("kept"), fake.body(0)["Untouched"]);
    }

    #[test]
    fn a_theme_removed_by_hand_comes_back() {
        let mut pages = in_line();
        pages.get_mut("/System/Configuration/branding").unwrap()["CustomCss"] = json!("");
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec!["POST /System/Configuration/branding"], fake.paths());
        assert_eq!(json!(THEME), fake.body(0)["CustomCss"]);
    }

    #[test]
    fn a_script_added_by_hand_goes_away() {
        let mut pages = in_line();
        let scripts = pages.get_mut(INJECTOR_PLUGIN).unwrap()["CustomJavaScripts"].clone();
        let mut added = scripts.as_array().unwrap().clone();
        added.push(json!({"Name": "Request button"}));
        pages.get_mut(INJECTOR_PLUGIN).unwrap()["CustomJavaScripts"] = json!(added);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec![format!("POST {INJECTOR_PLUGIN}")], fake.paths());
        assert_eq!(scripts, fake.body(0)["CustomJavaScripts"]);
        assert_eq!(json!(BACK_TO_SHOW), scripts[0]["Script"]);
    }

    #[test]
    fn the_history_removed_by_hand_comes_back() {
        let mut pages = in_line();
        let scripts = pages.get_mut(INJECTOR_PLUGIN).unwrap()["CustomJavaScripts"].clone();
        let kept: Vec<Value> = scripts
            .as_array()
            .unwrap()
            .iter()
            .filter(|script| script["Name"] != json!("History"))
            .cloned()
            .collect();
        pages.get_mut(INJECTOR_PLUGIN).unwrap()["CustomJavaScripts"] = json!(kept);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec![format!("POST {INJECTOR_PLUGIN}")], fake.paths());
        let history = fake.body(0)["CustomJavaScripts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|script| script["Name"] == json!("History"))
            .cloned();
        assert_eq!(
            Some(json!(HISTORY)),
            history.map(|script| script["Script"].clone())
        );
    }

    #[test]
    fn a_library_without_thetvdb_gets_it_and_is_refreshed() {
        let mut pages = in_line();
        pages.insert(
            "/Library/VirtualFolders".into(),
            json!([{"ItemId": MOVIES, "Name": "Séries", "Locations": ["/data/media/shows"], "CollectionType": "tvshows", "LibraryOptions": {"EnableRealtimeMonitor": true, "TypeOptions": [{"Type": "Series", "MetadataFetchers": [TMDB], "ImageOptions": [{"Type": "Primary"}]}]}}]),
        );
        pages.insert("/Users".into(), json!([]));
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &[]));
        assert_eq!(
            vec![
                "POST /Library/VirtualFolders/LibraryOptions",
                "POST /Items/aa/Refresh?Recursive=true&MetadataRefreshMode=FullRefresh&ImageRefreshMode=FullRefresh&ReplaceAllMetadata=true&ReplaceAllImages=false",
            ],
            fake.paths()
        );
        let saved = fake.body(0);
        assert_eq!(json!(MOVIES), saved["Id"]);
        assert_eq!(
            json!(true),
            saved["LibraryOptions"]["EnableRealtimeMonitor"]
        );
        let options = saved["LibraryOptions"]["TypeOptions"].as_array().unwrap();
        let types: Vec<&str> = options.iter().filter_map(|o| o["Type"].as_str()).collect();
        assert_eq!(vec!["Series", "Season", "Episode"], types);
        assert_eq!(
            json!([TVDB, TMDB, OMDB]),
            options[0]["MetadataFetcherOrder"]
        );
        assert_eq!(json!([{"Type": "Primary"}]), options[0]["ImageOptions"]);
    }

    #[test]
    fn a_movies_library_keeps_themoviedb_first() {
        let options = type_options(&Value::Null, "movies");
        assert_eq!(json!([TMDB, OMDB, TVDB]), options[0]["MetadataFetchers"]);
        assert_eq!(1, options.as_array().unwrap().len());
    }

    #[test]
    fn the_collections_library_is_left_alone() {
        assert_eq!(json!([]), type_options(&Value::Null, "boxsets"));
    }

    #[test]
    fn every_collection_is_deleted() {
        let mut pages = in_line();
        pages.insert(
            BOXSETS.into(),
            json!({"Items": [{"Id": "c1", "Name": "Iron Man - Saga"}, {"Id": "c2", "Name": "Shrek - Saga"}]}),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(2), pass(&fake, &admins()));
        assert_eq!(vec!["DELETE /Items/c1", "DELETE /Items/c2"], fake.paths());
    }

    #[test]
    fn a_library_that_makes_collections_stops_without_a_refresh() {
        let mut pages = in_line();
        pages.get_mut("/Library/VirtualFolders").unwrap()[0]["LibraryOptions"]["AutomaticallyAddToCollection"] =
            json!(true);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(
            vec!["POST /Library/VirtualFolders/LibraryOptions"],
            fake.paths()
        );
        let saved = fake.body(0);
        assert_eq!(json!(MOVIES), saved["Id"]);
        assert_eq!(
            json!(false),
            saved["LibraryOptions"]["AutomaticallyAddToCollection"]
        );
        assert_eq!(
            type_options(&Value::Null, "mixed"),
            saved["LibraryOptions"]["TypeOptions"]
        );
    }

    #[test]
    fn the_collections_library_is_shared_with_nobody() {
        let mut folders = libraries();
        folders.as_array_mut().unwrap().push(json!({"ItemId": "cc", "Name": "Collections", "Locations": ["/config/data/collections"], "CollectionType": "boxsets"}));
        assert_eq!(vec![MOVIES.to_string()], Shelves::read(&folders).public);
    }

    #[test]
    fn nobody_sees_the_collections_view() {
        assert_eq!(
            Some(&json!(false)),
            configuration().get("DisplayCollectionsView")
        );
    }

    #[test]
    fn the_sagas_script_adds_the_sagas_to_the_home_tabs() {
        let scripts = &server()
            .into_iter()
            .find(|(page, _, _)| *page == "scripts")
            .unwrap()
            .2["CustomJavaScripts"];
        let sagas = scripts
            .as_array()
            .unwrap()
            .iter()
            .find(|script| script["Name"] == json!("Sagas"))
            .unwrap();
        let text = sagas["Script"].as_str().unwrap();
        assert!(text.contains("\"/sagas/\""));
        assert!(text.contains(".headerTabs .emby-tabs-slider"));
        assert!(text.contains(r#"[role="tablist"]"#));
        assert_eq!(json!(true), sagas["RequiresAuthentication"]);
    }

    #[test]
    fn intro_skipper_set_back_to_analyse_everything_starts_the_analysis() {
        let mut pages = in_line();
        pages.get_mut(SKIPPER_PLUGIN).unwrap()["AnalyzeSeasonZero"] = json!(false);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(
            vec![
                format!("POST {SKIPPER_PLUGIN}"),
                "POST /ScheduledTasks/Running/segments".to_string(),
            ],
            fake.paths()
        );
        assert_eq!(json!(true), fake.body(0)["AnalyzeSeasonZero"]);
        assert_eq!(json!("kept"), fake.body(0)["Untouched"]);
    }

    #[test]
    fn intro_skipper_slowed_down_again_does_not_start_the_analysis() {
        let mut pages = in_line();
        let plugin = pages.get_mut(SKIPPER_PLUGIN).unwrap();
        plugin["AutoDetectIntros"] = json!(true);
        plugin["MaxParallelism"] = json!(2);
        plugin["ProcessThreads"] = json!(0);
        let fake = Fake::new(pages);
        assert_eq!(Ok(1), pass(&fake, &admins()));
        assert_eq!(vec![format!("POST {SKIPPER_PLUGIN}")], fake.paths());
        assert_eq!(json!(false), fake.body(0)["AutoDetectIntros"]);
        assert_eq!(json!(1), fake.body(0)["MaxParallelism"]);
        assert_eq!(json!(2), fake.body(0)["ProcessThreads"]);
    }

    #[test]
    fn a_task_counted_from_the_start_of_jellyfin_moves_to_the_night() {
        let mut pages = in_line();
        pages.insert(
            "/ScheduledTasks".into(),
            json!([
                {"Id": "scan", "Key": "RefreshLibrary", "Triggers": [{"Type": "IntervalTrigger", "IntervalTicks": 432_000_000_000_i64}]},
                {"Id": "log", "Key": "CleanActivityLog", "Triggers": []},
                {"Id": "people", "Key": PEOPLE_TASK, "Triggers": []},
                {"Id": "lyrics", "Key": "DownloadLyrics", "Triggers": []},
            ]),
        );
        let fake = Fake::new(pages);
        assert_eq!(Ok(4), pass(&fake, &admins()));
        assert_eq!(
            vec![
                "POST /ScheduledTasks/scan/Triggers",
                "POST /ScheduledTasks/log/Triggers",
                "POST /ScheduledTasks/people/Triggers",
                "POST /ScheduledTasks/lyrics/Triggers",
            ],
            fake.paths()
        );
        assert_eq!(
            json!([{"Type": "DailyTrigger", "TimeOfDayTicks": 147_000_000_000_i64}]),
            fake.body(0)
        );
        assert_eq!(
            json!([{"Type": "WeeklyTrigger", "DayOfWeek": "Monday", "TimeOfDayTicks": 66_000_000_000_i64}]),
            fake.body(2)
        );
        assert_eq!(
            json!([{"Type": "DailyTrigger", "TimeOfDayTicks": 54_000_000_000_i64}]),
            fake.body(3)
        );
    }

    fn time_of(key: &str) -> String {
        let wanted = trigger(key).unwrap_or_else(|| panic!("no time for {key}"));
        let minutes = wanted["TimeOfDayTicks"].as_i64().unwrap() / MINUTE;
        let clock = format!("{}:{:02}", minutes / 60, minutes % 60);
        match wanted.get("DayOfWeek").and_then(Value::as_str) {
            Some(day) => format!("{day} {clock}"),
            None => clock,
        }
    }

    #[test]
    fn the_tasks_of_the_night_follow_each_other_without_overlap() {
        let expected = [
            ("LdapProfileImageSync", "1:30"),
            ("AudioNormalization", "1:30"),
            ("DownloadLyrics", "1:30"),
            ("DownloadSubtitles", "1:30"),
            ("PluginUpdates", "1:30"),
            ("DeleteTranscodeFiles", "1:30"),
            ("TmdbRefreshUpcomingEpisodes", "Monday 1:30"),
            ("RefreshPeople", "Monday 1:50"),
            ("SmartListsBackup", "3:20"),
            ("RefreshLibrary", "4:05"),
            ("CheckForMetadataUpdatesTask", "4:10"),
            ("IntroSkipperDetectSegmentsTask", "4:15"),
            ("TaskExtractMediaSegments", "4:25"),
            ("RefreshChapterImages", "4:30"),
            ("DeleteCacheFiles", "5:20"),
            ("CleanLogFiles", "5:20"),
            ("CleanActivityLog", "5:20"),
            ("CleanOldSessions", "5:20"),
            ("OptimizeDatabaseTask", "5:25"),
            ("RefreshTrickplayImages", "5:30"),
            ("SmartListsCleanup", "Sunday 5:30"),
        ];
        for (key, time) in expected {
            assert_eq!(time, time_of(key), "{key}");
        }
    }

    #[test]
    fn intro_skipper_without_its_task_is_an_error() {
        let mut pages = in_line();
        pages.get_mut(SKIPPER_PLUGIN).unwrap()["ScanRecap"] = json!(false);
        pages.insert("/ScheduledTasks".into(), json!([]));
        let fake = Fake::new(pages);
        assert!(pass(&fake, &admins()).is_err());
    }
}
