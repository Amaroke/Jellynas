(() => {
  const prefix = "hidden-";
  const empty = "Rien n'est masqué.";
  const address = () =>
    `${ApiClient.serverAddress()}/DisplayPreferences/jellynas-hidden?userId=${ApiClient.getCurrentUserId()}&client=jellynas`;
  const headers = () => ({
    Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`,
    "Content-Type": "application/json",
  });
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
    const response = await fetch(address(), {
      method: "POST",
      headers: headers(),
      body: JSON.stringify(prefs),
    });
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
      entries = Object.entries((await read()).CustomPrefs || {}).filter(
        ([key, name]) => key.startsWith(prefix) && name,
      );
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
    box.append(
      list,
      text(
        "p",
        "Un élément réaffiché revient partout d'ici une minute.",
        "hiddenItemsNote",
      ),
      close,
    );
    dialog.append(box);
    dialog.addEventListener("click", (event) => {
      if (event.target === dialog) dialog.remove();
    });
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
      hide.innerHTML =
        '<span class="material-icons cardOverlayButtonIcon cardOverlayButtonIcon-hover visibility_off" aria-hidden="true"></span>';
      hide.addEventListener("click", async (event) => {
        event.preventDefault();
        event.stopPropagation();
        const id = card.dataset.id;
        try {
          const item = await ApiClient.getItem(
            ApiClient.getCurrentUserId(),
            id,
          );
          if (await ask(id, item.Name))
            for (const other of document.querySelectorAll(
              `.card[data-id="${id}"]`,
            ))
              other.style.setProperty("display", "none", "important");
        } catch {
          alert("Impossible de masquer, réessaie plus tard.");
        }
      });
      played.after(hide);
    }
  };
  const itemId = () =>
    new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const detail = (page) => {
    const buttons = page.querySelector(".mainDetailButtons");
    const model = buttons && buttons.querySelector(".btnMoreCommands");
    if (!model) return;
    let hide = buttons.querySelector(".btnHide");
    if (!hide) {
      hide = model.cloneNode(true);
      hide.classList.replace("btnMoreCommands", "btnHide");
      hide.title = "Masquer";
      hide.querySelector(".material-icons").className =
        "material-icons detailButton-icon visibility_off";
      hide.addEventListener("click", async () => {
        if (await ask(hide.dataset.id, hide.dataset.name))
          location.hash = "#/home";
      });
      buttons.append(hide);
    }
    const id = itemId() || "";
    if (hide.dataset.id === id) return;
    hide.dataset.id = id;
    hide.classList.add("hide");
    if (!id) return;
    ApiClient.getItem(ApiClient.getCurrentUserId(), id)
      .then((item) => {
        if (
          hide.dataset.id !== item.Id ||
          !["Movie", "Series"].includes(item.Type)
        )
          return;
        hide.dataset.name = item.Name;
        hide.classList.remove("hide");
      })
      .catch(() => {});
  };
  const tags = () => {
    for (const link of document.querySelectorAll(".itemTags a")) {
      if (!link.textContent.startsWith(prefix)) continue;
      const box = link.parentElement;
      const after = link.nextSibling;
      const before = link.previousSibling;
      if (after && after.nodeType === 3 && after.textContent.startsWith(", "))
        after.textContent = after.textContent.slice(2);
      else if (
        before &&
        before.nodeType === 3 &&
        before.textContent.endsWith(", ")
      )
        before.textContent = before.textContent.slice(0, -2);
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
    link.querySelector(".listItemIcon").className =
      "material-icons listItemIcon listItemIcon-transparent visibility_off";
    link.querySelector(".listItemBodyText").textContent = "Masqués";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      open();
    });
    home.after(link);
  };
  const watch = () => {
    for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)"))
      detail(page);
    tags();
    menu();
    cards();
  };
  new MutationObserver(watch).observe(document.body, {
    childList: true,
    subtree: true,
  });
  watch();
})();
