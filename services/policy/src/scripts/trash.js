(() => {
  const bin = "Corbeille";
  const headers = () => ({
    Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`,
    "Content-Type": "application/json",
  });
  const call = async (method, path, body) => {
    const response = await fetch(`${ApiClient.serverAddress()}${path}`, {
      method,
      headers: headers(),
      body: body && JSON.stringify(body),
    });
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
    const found =
      (
        await ApiClient.getItems(user, {
          recursive: true,
          includeItemTypes: "Playlist",
        })
      ).Items || [];
    const own = found.find((item) => item.Name === bin);
    if (!own) throw new Error("no bin");
    return own.Id;
  };
  const entries = async (id) => {
    const list = await playlist();
    const page = await call(
      "GET",
      `/Playlists/${list}/Items?userId=${ApiClient.getCurrentUserId()}`,
    );
    return {
      list,
      entries: (page.Items || [])
        .filter((item) => item.Id === id || item.SeriesId === id)
        .map((item) => item.PlaylistItemId),
    };
  };
  const itemId = () =>
    new URLSearchParams(location.hash.split("?")[1] || "").get("id");
  const mark = (trash, on) => {
    trash.dataset.on = on ? "1" : "";
    trash.title = on ? "Retirer de la corbeille" : "Demander la suppression";
    trash.querySelector(".material-icons").className =
      `material-icons detailButton-icon ${on ? "restore_from_trash" : "delete"}`;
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
            await call(
              "POST",
              `/Playlists/${found.list}/Items?ids=${trash.dataset.id}&userId=${ApiClient.getCurrentUserId()}`,
            );
          } else {
            if (found.entries.length)
              await call(
                "DELETE",
                `/Playlists/${found.list}/Items?entryIds=${found.entries.join(",")}`,
              );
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
    ApiClient.getItem(ApiClient.getCurrentUserId(), id)
      .then(async (item) => {
        if (
          trash.dataset.id !== item.Id ||
          !["Movie", "Series"].includes(item.Type)
        )
          return;
        trash.dataset.name = item.Name;
        mark(trash, (await entries(item.Id)).entries.length > 0);
        trash.classList.remove("hide");
      })
      .catch(() => {
        if (trash.dataset.id === id) trash.dataset.id = "";
      });
  };
  const watch = () => {
    for (const page of document.querySelectorAll("#itemDetailPage:not(.hide)"))
      detail(page);
  };
  new MutationObserver(watch).observe(document.body, {
    childList: true,
    subtree: true,
  });
  watch();
})();
