(() => {
  const masked = new Set();
  const toggle = document.createElement("input");
  toggle.type = "checkbox";
  const text = document.createElement("span");
  const label = document.createElement("label");
  label.className = "filter-checkbox";
  label.append(toggle, text);

  const hidden = (game) => {
    const key = game.toLowerCase();
    const listed = state.settings.games_to_watch || [];
    return (
      !toggle.checked &&
      masked.has(key) &&
      !listed.some((name) => name.toLowerCase() === key)
    );
  };

  const trim =
    (original) =>
    (...args) => {
      const all = availableGames;
      availableGames = new Set([...all].filter((game) => !hidden(game)));
      try {
        return original(...args);
      } finally {
        availableGames = all;
      }
    };

  const matches = campaignMatchesFilters;
  const dropdown = getAvailableGamesForDropdown;
  const render = renderGamesToWatch;
  const all = selectAllGames;
  const linked = selectLinkedGames;
  campaignMatchesFilters = (campaign, filters) =>
    !hidden(campaign.game_name) && matches(campaign, filters);
  getAvailableGamesForDropdown = () =>
    dropdown().filter((game) => !hidden(game));
  renderGamesToWatch = trim(render);
  selectAllGames = trim(all);
  selectLinkedGames = trim(linked);

  const draw = () => {
    text.textContent = `Show masked games (${masked.size})`;
    renderGamesToWatch();
    renderInventory();
  };

  const load = async () => {
    const response = await fetch("/static/masked.json", { cache: "no-store" });
    if (!response.ok) return;
    const games = await response.json();
    if (games.length === masked.size && games.every((game) => masked.has(game)))
      return;
    masked.clear();
    games.forEach((game) => masked.add(game));
    draw();
  };

  const refresh = () => load().catch(console.error);
  toggle.addEventListener("change", draw);
  document.querySelector("#settings-panel-games .filter-actions").append(label);
  text.textContent = "Show masked games (0)";
  refresh();
  setInterval(refresh, 60000);
})();
