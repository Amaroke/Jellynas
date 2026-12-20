(() => {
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
    const response = await fetch(
      `${ApiClient.serverAddress()}/Items?${query}`,
      {
        headers: {
          Authorization: `MediaBrowser Token="${ApiClient.accessToken()}"`,
        },
      },
    );
    if (!response.ok) throw new Error(response.status);
    return (await response.json()).Items || [];
  };
  const name = (item) => {
    if (item.Type !== "Episode") return item.Name;
    const number =
      item.ParentIndexNumber != null && item.IndexNumber != null
        ? `S${item.ParentIndexNumber}E${item.IndexNumber} · `
        : "";
    return `${item.SeriesName} · ${number}${item.Name}`;
  };
  const day = (item) => {
    const date = item.UserData && item.UserData.LastPlayedDate;
    return date
      ? new Date(date).toLocaleDateString("fr-FR", {
          day: "numeric",
          month: "long",
          year: "numeric",
        })
      : "";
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
      row.append(
        text("span", name(item)),
        text("span", day(item), "historyDate"),
      );
      list.append(row);
    }
    const close = text("button", "Fermer", "emby-button raised button-submit");
    close.type = "button";
    close.addEventListener("click", () => dialog.remove());
    box.append(
      list,
      text(
        "p",
        "Les films et épisodes vus, du plus récent au plus ancien.",
        "historyNote",
      ),
      close,
    );
    dialog.append(box);
    dialog.addEventListener("click", (event) => {
      if (event.target === dialog) dialog.remove();
    });
    document.body.append(dialog);
  };
  const menu = () => {
    const home = document.querySelector(".lnkHomePreferences");
    if (!home || home.parentElement.querySelector(".lnkHistory")) return;
    const link = home.cloneNode(true);
    link.classList.replace("lnkHomePreferences", "lnkHistory");
    link.removeAttribute("href");
    link.style.cursor = "pointer";
    link.querySelector(".listItemIcon").className =
      "material-icons listItemIcon listItemIcon-transparent history";
    link.querySelector(".listItemBodyText").textContent = "Historique";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      open();
    });
    home.after(link);
  };
  new MutationObserver(menu).observe(document.body, {
    childList: true,
    subtree: true,
  });
  menu();
})();
