(() => {
  const { text, headers, dialog, menuEntry } = jellynas;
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
      { headers: headers() },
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
    const { list, close } = dialog(
      "history",
      "Historique",
      "Les films et épisodes vus, du plus récent au plus ancien.",
    );
    if (!items.length) list.append(text("p", "Rien n'a encore été vu."));
    for (const item of items) {
      const row = text("a", "", "historyRow");
      row.href = `#/details?id=${item.Id}&serverId=${ApiClient.serverId()}`;
      row.addEventListener("click", close);
      row.append(
        text("span", name(item)),
        text("span", day(item), "historyDate"),
      );
      list.append(row);
    }
  };
  const menu = () => menuEntry("lnkHistory", "history", "Historique", open);
  new MutationObserver(menu).observe(document.body, {
    childList: true,
    subtree: true,
  });
  menu();
})();
