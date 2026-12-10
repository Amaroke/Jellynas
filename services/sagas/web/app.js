(() => {
  const app = document.getElementById("app");
  const palette = [
    "#4f8cff",
    "#f5b83d",
    "#3fbf7f",
    "#b06cff",
    "#ff7ab6",
    "#43c6d9",
  ];
  const orderKey = "sagas-order";
  let redraw = null;

  const credentials = () => {
    try {
      const saved = JSON.parse(
        localStorage.getItem("jellyfin_credentials") || "{}",
      );
      const server = (saved.Servers || []).find(
        (one) => one.AccessToken && one.UserId,
      );
      return server ? { token: server.AccessToken, user: server.UserId } : null;
    } catch {
      return null;
    }
  };

  const element = (tag, className, text) => {
    const made = document.createElement(tag);
    if (className) made.className = className;
    if (text != null) made.textContent = text;
    return made;
  };

  const api = async (path, who) => {
    const response = await fetch(`/sagas/api/${path}`, {
      headers: { "X-Emby-Token": who.token },
    });
    if (response.status === 401) throw new Error("signin");
    if (!response.ok) throw new Error(`${response.status}`);
    return response.json();
  };

  const userData = async (ids, who) => {
    const found = new Map();
    const unique = [...new Set(ids)];
    for (let start = 0; start < unique.length; start += 60) {
      const query = new URLSearchParams({
        userId: who.user,
        ids: unique.slice(start, start + 60).join(","),
        fields: "UserData",
        enableImages: "false",
      });
      const response = await fetch(`/Items?${query}`, {
        headers: { Authorization: `MediaBrowser Token="${who.token}"` },
      });
      if (!response.ok) continue;
      for (const item of (await response.json()).Items || [])
        found.set(item.Id, item.UserData || {});
    }
    return found;
  };

  const progress = (item, episodes, data) => {
    if (!item || !data.has(item))
      return { owned: false, seen: false, watched: 0 };
    const user = data.get(item);
    if (episodes == null)
      return {
        owned: true,
        seen: !!user.Played,
        watched: user.Played ? 1 : 0,
        total: 1,
      };
    const unplayed = user.UnplayedItemCount ?? (user.Played ? 0 : episodes);
    const watched = Math.max(0, episodes - unplayed);
    return {
      owned: true,
      seen: !!user.Played || unplayed === 0,
      watched,
      total: episodes,
    };
  };

  const days = (date) => {
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    return Math.round((new Date(`${date}T00:00:00`) - today) / 86400000);
  };

  const longDate = (date) =>
    new Date(`${date}T00:00:00`).toLocaleDateString("fr-FR", {
      day: "numeric",
      month: "long",
      year: "numeric",
    });

  const meter = (done, total, tint) => {
    const bar = element("div", "meter");
    const fill = element("span");
    fill.style.width = `${total ? Math.round((done / total) * 100) : 0}%`;
    bar.append(fill);
    if (tint) bar.style.setProperty("--tint", tint);
    return bar;
  };

  const signIn = () => {
    app.replaceChildren();
    const box = element(
      "p",
      "warning",
      "Connecte-toi à Jellyfin pour voir les Sagas. ",
    );
    const link = element("a", "", "Se connecter");
    link.href = "/web/";
    box.append(link);
    app.append(box);
  };

  const fail = (error) => {
    if (error.message === "signin") return signIn();
    app.replaceChildren(
      element(
        "p",
        "warning",
        "Les Sagas ne répondent pas. Réessaie dans un instant.",
      ),
    );
  };

  const shelf = async (who) => {
    document.title = "Sagas";
    const sagas = await api("sagas", who);
    const data = await userData(
      sagas.flatMap((saga) => saga.items),
      who,
    );
    app.replaceChildren();
    const list = element("div", "shelf");
    for (const saga of sagas) {
      let done = 0;
      for (const item of saga.items)
        if (progress(item, saga.episodes[item] ?? null, data).seen) done += 1;
      const card = element("a", "saga");
      card.href = `#/${saga.id}`;
      card.style.setProperty("--tint", saga.accent);
      if (saga.poster) card.style.backgroundImage = `url("${saga.poster}")`;
      card.append(
        element("h2", "", saga.name),
        meter(done, saga.steps, saga.accent),
      );
      card.append(
        element(
          "div",
          "count",
          `${done} / ${saga.steps} vus · ${saga.items.length} dans la bibliothèque`,
        ),
      );
      if (saga.next)
        card.append(
          element(
            "div",
            "count",
            `Prochaine sortie : ${saga.next.title}, ${longDate(saga.next.date)}`,
          ),
        );
      list.append(card);
    }
    app.append(list);
  };

  const character = (person) => {
    if (person.photo) {
      const photo = element("img");
      photo.src = person.photo;
      photo.alt = person.name;
      photo.loading = "lazy";
      photo.dataset.who = `${person.name} · ${person.actor}`;
      return photo;
    }
    const initials = element(
      "span",
      "",
      person.name
        .split(/[\s/]+/)
        .filter(Boolean)
        .slice(0, 2)
        .map((word) => word[0])
        .join(""),
    );
    initials.dataset.who = `${person.name} · ${person.actor}`;
    return initials;
  };

  const card = (step, state, lane, color, isNext) => {
    const tag = state.owned ? "a" : "div";
    const box = element(tag, "step");
    if (state.owned) box.href = `/web/#/details?id=${step.item}`;
    box.classList.add(state.seen ? "seen" : "unseen");
    if (!state.owned || !step.out) box.classList.add("missing");
    if (isNext) box.classList.add("next");
    box.style.gridColumn = `${lane + 1}`;
    box.style.setProperty("--lane", color);
    box.dataset.key = step.key;
    const poster = element("img", "poster");
    poster.alt = "";
    poster.loading = "lazy";
    if (step.poster) poster.src = step.poster;
    poster.addEventListener("error", () => {
      if (step.fallback && poster.src !== step.fallback)
        poster.src = step.fallback;
    });
    const body = element("div", "body");
    body.append(element("div", "title", step.title));
    body.append(
      element(
        "div",
        "meta",
        step.out ? longDate(step.date) : `Sortie le ${longDate(step.date)}`,
      ),
    );
    body.append(element("span", "chip", step.group));
    let label = "";
    if (!step.out) label = "Pas encore sorti";
    else if (!state.owned) label = "Pas dans la bibliothèque";
    else if (state.seen) label = "✓ Vu";
    else if (isNext) label = "▶ À voir ensuite";
    else if (state.total > 1 && state.watched > 0)
      label = `${state.watched} / ${state.total} épisodes`;
    else if (state.total > 1) label = `${state.total} épisodes`;
    if (isNext && state.total > 1 && state.watched > 0)
      label = `▶ À voir ensuite · ${state.watched} / ${state.total}`;
    if (label) body.append(element("div", "state", label));
    if (step.characters.length) {
      const cast = element("div", "cast");
      for (const person of step.characters) cast.append(character(person));
      body.append(cast);
    }
    box.append(poster, body);
    return box;
  };

  const wire = (road, keys) => {
    const svg = road.querySelector(".wires");
    svg.replaceChildren();
    if (getComputedStyle(svg).display === "none") return;
    const origin = road.getBoundingClientRect();
    const boxes = keys.map((key) =>
      road.querySelector(`[data-key="${CSS.escape(key)}"]`),
    );
    for (let index = 1; index < boxes.length; index += 1) {
      const from = boxes[index - 1].getBoundingClientRect();
      const to = boxes[index].getBoundingClientRect();
      const x1 = from.left - origin.left + 37;
      const y1 = from.bottom - origin.top;
      const x2 = to.left - origin.left + 37;
      const y2 = to.top - origin.top;
      const middle = (y1 + y2) / 2;
      const path = document.createElementNS(
        "http://www.w3.org/2000/svg",
        "path",
      );
      path.setAttribute(
        "d",
        `M ${x1} ${y1} C ${x1} ${middle}, ${x2} ${middle}, ${x2} ${y2}`,
      );
      path.setAttribute(
        "stroke",
        getComputedStyle(boxes[index]).getPropertyValue("--lane"),
      );
      svg.append(path);
    }
  };

  const map = async (id, who) => {
    const saga = await api(`sagas/${encodeURIComponent(id)}`, who);
    const steps = Object.values(saga.steps);
    const data = await userData(
      steps.map((step) => step.item).filter(Boolean),
      who,
    );
    const states = new Map(
      steps.map((step) => [step.key, progress(step.item, step.episodes, data)]),
    );
    const colors = new Map(
      saga.branches.map((branch, index) => [
        branch.id,
        index === 0 ? saga.accent : palette[(index - 1) % palette.length],
      ]),
    );
    const lanes = new Map(
      saga.branches.map((branch, index) => [branch.id, index]),
    );
    let order =
      localStorage.getItem(orderKey) === "story" ? "story" : "release";
    document.title = `${saga.name} · Sagas`;
    document.documentElement.style.setProperty("--accent", saga.accent);

    const draw = () => {
      const keys = saga.orders[order];
      const next = keys.find(
        (key) =>
          saga.steps[key].out && states.get(key).owned && !states.get(key).seen,
      );
      const done = keys.filter((key) => states.get(key).seen).length;
      app.replaceChildren();
      const head = element("div", "head");
      head.append(element("h1", "", saga.name));
      const count = element("div");
      count.append(
        meter(done, keys.length),
        element("div", "count", `${done} / ${keys.length} vus`),
      );
      head.append(count);
      const orders = element("div", "orders");
      for (const [value, name] of [
        ["release", "Ordre de sortie"],
        ["story", "Ordre de l'histoire"],
      ]) {
        const button = element("button", "", name);
        button.type = "button";
        button.setAttribute("aria-pressed", String(order === value));
        button.addEventListener("click", () => {
          order = value;
          localStorage.setItem(orderKey, value);
          draw();
        });
        orders.append(button);
      }
      head.append(orders);
      app.append(head);
      if (saga.next) {
        const left = days(saga.next.date);
        const banner = element("div", "countdown");
        banner.append(
          element(
            "strong",
            "",
            left <= 0
              ? `${saga.next.title} sort aujourd'hui`
              : `${saga.next.title} dans ${left} jour${left > 1 ? "s" : ""}`,
          ),
        );
        banner.append(
          element("div", "meta", `Sortie le ${longDate(saga.next.date)}`),
        );
        app.append(banner);
      }
      const legend = element("div", "legend");
      for (const branch of saga.branches) {
        const tag = element("span", "", branch.name);
        tag.style.setProperty("--lane", colors.get(branch.id));
        legend.append(tag);
      }
      app.append(legend);
      const road = element("div", "road");
      road.style.setProperty("--lanes", saga.branches.length);
      const guides = element("div", "lanes");
      for (let index = 0; index < saga.branches.length; index += 1)
        guides.append(element("div"));
      road.append(guides);
      road.append(
        document.createElementNS("http://www.w3.org/2000/svg", "svg"),
      );
      road.lastChild.setAttribute("class", "wires");
      for (const key of keys) {
        const step = saga.steps[key];
        road.append(
          card(
            step,
            states.get(key),
            lanes.get(step.branch) ?? 0,
            colors.get(step.branch),
            key === next,
          ),
        );
      }
      app.append(road);
      redraw = () => wire(road, keys);
      requestAnimationFrame(redraw);
      const target =
        next && road.querySelector(`[data-key="${CSS.escape(next)}"]`);
      if (target) target.scrollIntoView({ block: "center" });
    };
    draw();
  };

  const tip = element("div", "who");
  tip.hidden = true;
  document.body.append(tip);
  document.addEventListener("pointerover", (event) => {
    const who = event.target.dataset && event.target.dataset.who;
    tip.hidden = !who;
    if (who) tip.textContent = who;
  });
  document.addEventListener("pointermove", (event) => {
    tip.style.left = `${event.clientX + 12}px`;
    tip.style.top = `${event.clientY + 12}px`;
  });
  window.addEventListener("resize", () => redraw && redraw());
  window.addEventListener("load", () => redraw && redraw());

  const show = () => {
    redraw = null;
    document.documentElement.style.removeProperty("--accent");
    const who = credentials();
    if (!who) return signIn();
    const id = location.hash.replace(/^#\/?/, "");
    (id ? map(id, who) : shelf(who)).catch(fail);
  };
  window.addEventListener("hashchange", show);
  show();
})();
