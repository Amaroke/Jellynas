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

  const progress = (item, episodes, data, parts = []) => {
    if (!item || !data.has(item))
      return { owned: false, seen: false, watched: 0 };
    if (parts.length > 1) {
      const left = parts.filter((part) => !data.get(part)?.Played);
      return {
        owned: true,
        seen: left.length === 0,
        watched: parts.length - left.length,
        total: parts.length,
        open: left[0],
      };
    }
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

  const svg = (tag, attributes) => {
    const made = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [name, value] of Object.entries(attributes))
      made.setAttribute(name, value);
    return made;
  };

  const share = (done, total) => (total ? Math.round((done / total) * 100) : 0);

  const figures = (done, owned, total, filmography) => {
    const row = element("div", "figures");
    for (const [value, name] of [
      [share(done, owned), "Sur Jellyfin"],
      [
        share(done, total),
        filmography ? "Toute la filmographie" : "Toute la saga",
      ],
    ]) {
      const figure = element("div", "figure", String(value));
      figure.append(element("small", "", "%"), element("span", "", name));
      row.append(figure);
    }
    return row;
  };

  const shelf = async (who) => {
    document.title = "Sagas";
    const sagas = await api("sagas", who);
    const data = await userData(
      sagas.flatMap((saga) => [
        ...saga.items,
        ...Object.values(saga.parts).flat(),
      ]),
      who,
    );
    app.replaceChildren();
    const intro = element("header", "intro");
    intro.append(
      element("h1", "", "Sagas"),
      element(
        "p",
        "",
        "Chaque saga dans l'ordre, et le chemin qu'il te reste.",
      ),
    );
    app.append(intro);
    const shelves = [
      [null, sagas.filter((saga) => !saga.filmography)],
      ["Filmographies", sagas.filter((saga) => saga.filmography)],
    ];
    for (const [name, group] of shelves) {
      if (!group.length) continue;
      if (name) app.append(element("h2", "shelf-name", name));
      const list = element("div", "shelf");
      for (const saga of group) {
        let done = 0;
        for (const item of saga.items)
          if (
            progress(item, saga.episodes[item] ?? null, data, saga.parts[item])
              .seen
          )
            done += 1;
        const card = element("a", "saga");
        card.href = `#/${saga.id}`;
        card.style.setProperty("--accent", saga.accent);
        const posters = saga.posters || [];
        if (posters[0]) {
          const back = element("img", "backdrop");
          back.src = posters[0];
          back.alt = "";
          card.append(back);
        }
        const fan = element("div", "fan");
        fan.style.setProperty("--c", (posters.length - 1) / 2);
        posters.forEach((source, index) => {
          const poster = element("img");
          poster.src = source;
          poster.alt = "";
          poster.loading = "lazy";
          poster.style.setProperty("--i", index);
          fan.append(poster);
        });
        const text = element("div", "text");
        text.append(
          element("h2", "", saga.name),
          figures(done, saga.items.length, saga.steps, saga.filmography),
          element(
            "div",
            "facts",
            `${done} vus sur ${saga.steps} · ${saga.items.length} dans la bibliothèque`,
          ),
        );
        const left = saga.next ? days(saga.next.date) : 0;
        text.append(
          element(
            "div",
            saga.next ? "tag" : "tag none",
            !saga.next
              ? "·"
              : left <= 0
                ? `${saga.next.title} · aujourd'hui`
                : `${saga.next.title} · J-${left}`,
          ),
        );
        card.append(fan, text);
        list.append(card);
      }
      app.append(list);
    }
  };

  const character = (person, met) => {
    const face = element("div", met ? "face met" : "face");
    face.dataset.who = `${person.name} · ${person.actor}`;
    if (person.photo) {
      const photo = element("img");
      photo.src = person.photo;
      photo.alt = person.name;
      photo.loading = "lazy";
      photo.dataset.who = face.dataset.who;
      face.append(photo);
    } else {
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
      initials.dataset.who = face.dataset.who;
      face.append(initials);
    }
    return face;
  };

  const status = (step, state, isNext) => {
    if (!step.out) return ["later", `Sortie le ${longDate(step.date)}`];
    if (!state.owned) return ["missing", "Pas dans la bibliothèque"];
    if (state.seen) return ["seen", "Vu"];
    if (state.total > 1 && state.watched > 0)
      return [
        isNext ? "partial next" : "partial",
        `${state.watched} / ${state.total} épisodes`,
      ];
    if (isNext) return ["ready next", "À voir ensuite"];
    return [
      "ready",
      state.total > 1 ? `${state.total} épisodes` : "Dans la bibliothèque",
    ];
  };

  const stop = (step, state, isNext, branch, color) => {
    const [kind, label] = status(step, state, isNext);
    const box = element("div", `stop ${kind}`);
    box.dataset.key = step.key;
    box.style.setProperty("--lane", color);
    const frame = element("a", "frame");
    frame.href = state.owned
      ? `/web/#/details?id=${state.open ?? step.item}`
      : step.seerr;
    frame.setAttribute(
      "aria-label",
      state.owned ? step.title : `${step.title} · Demander dans Seerr`,
    );
    if (!state.owned) frame.title = "Demander dans Seerr";
    const poster = element("img");
    poster.alt = "";
    poster.loading = "lazy";
    if (step.poster) poster.src = step.poster;
    poster.addEventListener("error", () => {
      if (step.fallback && poster.src !== step.fallback)
        poster.src = step.fallback;
    });
    frame.append(poster);
    if (state.seen) frame.append(element("span", "seal", "✓"));
    if (!state.owned || !step.out) frame.append(element("span", "lock"));
    if (state.total > 1 && state.watched > 0 && !state.seen) {
      const bar = element("span", "track");
      const fill = element("span");
      fill.style.width = `${Math.round((state.watched / state.total) * 100)}%`;
      bar.append(fill);
      frame.append(bar);
    }
    if (isNext)
      frame.append(
        element(
          "span",
          "ribbon",
          state.watched > 0 ? "Reprendre" : "À voir ensuite",
        ),
      );
    const text = element("div", "label");
    text.append(element("div", "name", step.title));
    const meta = element("div", "meta");
    meta.append(
      element("i"),
      document.createTextNode(
        `${step.date.slice(0, 4)} · ${branch} · ${label}`,
      ),
    );
    text.append(meta);
    if (step.characters.length) {
      const cast = element("div", "cast");
      for (const person of step.characters)
        cast.append(character(person, state.seen));
      text.append(cast);
    }
    box.append(frame, text);
    return box;
  };

  const spline = (points) => {
    const parts = [];
    for (let index = 0; index < points.length - 1; index += 1) {
      const before = points[Math.max(0, index - 1)];
      const from = points[index];
      const to = points[index + 1];
      const after = points[Math.min(points.length - 1, index + 2)];
      const c1 = [
        from[0] + (to[0] - before[0]) / 6,
        from[1] + (to[1] - before[1]) / 6,
      ];
      const c2 = [
        to[0] - (after[0] - from[0]) / 6,
        to[1] - (after[1] - from[1]) / 6,
      ];
      parts.push(`C ${c1} ${c2} ${to}`);
    }
    return parts;
  };

  const lay = (road, stops, lit) => {
    const width = road.clientWidth;
    const narrow = width < 640;
    const step = narrow ? 172 : 214;
    const top = narrow ? 110 : 130;
    const wide = narrow ? 76 : 112;
    const sway = narrow ? width * 0.2 : Math.min(width * 0.26, 270);
    const middle = width / 2;
    const points = stops.map((_, index) => [
      Math.round(middle + sway * Math.sin(index * 0.78)),
      top + index * step,
    ]);
    const height = top + (stops.length - 1) * step + top;
    road.style.height = `${height}px`;
    const route = [[points[0][0], 0], ...points, [points.at(-1)[0], height]];
    const parts = spline(route);
    const whole = `M ${route[0]} ${parts.join(" ")}`;
    const walked =
      lit >= 0 ? `M ${route[0]} ${parts.slice(0, lit + 1).join(" ")}` : "";
    const drawing = road.querySelector("svg");
    drawing.setAttribute("viewBox", `0 0 ${width} ${height}`);
    drawing.replaceChildren(
      svg("path", { d: whole, class: "edge" }),
      svg("path", { d: whole, class: "asphalt" }),
      svg("path", { d: whole, class: "dash" }),
    );
    if (walked)
      drawing.append(
        svg("path", { d: walked, class: "glow" }),
        svg("path", { d: walked, class: "walked", pathLength: "1" }),
      );
    stops.forEach((box, index) => {
      const [x, y] = points[index];
      const right = x > middle + 4;
      box.classList.toggle("flip", right);
      box.style.left = `${x}px`;
      box.style.top = `${y}px`;
      box.style.setProperty("--tilt", `${index % 2 ? -1 : 1}`);
      const room = right ? x - wide / 2 - 22 : width - x - wide / 2 - 22;
      box.style.setProperty(
        "--room",
        `${Math.max(120, Math.min(300, room))}px`,
      );
    });
  };

  const roadPaths = (drawing, route, lit, tint) => {
    const parts = spline(route);
    const whole = `M ${route[0]} ${parts.join(" ")}`;
    drawing.append(
      svg("path", { d: whole, class: "edge" }),
      svg("path", { d: whole, class: "asphalt" }),
      svg("path", { d: whole, class: "dash" }),
    );
    if (lit < 0) return;
    const walked = `M ${route[0]} ${parts.slice(0, lit + 1).join(" ")}`;
    const glow = svg("path", { d: walked, class: "glow" });
    const line = svg("path", { d: walked, class: "walked", pathLength: "1" });
    if (tint) {
      glow.style.stroke = `color-mix(in srgb, ${tint} 35%, transparent)`;
      line.style.stroke = tint;
    }
    drawing.append(glow, line);
  };

  const layLanes = (road, entries, lanes, steps) => {
    const width = road.clientWidth;
    const wide = 92;
    const gap = 200;
    const top = 170;
    const column = width / lanes.length;
    const xs = lanes.map((_, index) =>
      Math.round(column * index + wide / 2 + 24),
    );
    const bottoms = lanes.map(() => -Infinity);
    const placed = new Map();
    let last = top;
    for (const entry of entries) {
      const y = Math.max(last, bottoms[entry.lane] + gap);
      bottoms[entry.lane] = y;
      last = y;
      placed.set(entry.key, [xs[entry.lane], y]);
    }
    const height = last + top;
    road.style.height = `${height}px`;
    const drawing = road.querySelector("svg");
    drawing.setAttribute("viewBox", `0 0 ${width} ${height}`);
    drawing.replaceChildren();
    const radius = 36;
    for (const entry of entries) {
      for (const target of steps[entry.key].joins || []) {
        const to = placed.get(target);
        if (!to) continue;
        const [x1, y1] = placed.get(entry.key);
        const x2 = to[0];
        const y2 = to[1] - 58;
        const across = Math.sign(x2 - x1) || 1;
        const down = Math.sign(y2 - y1) || 1;
        const path = svg("path", {
          d: `M ${x1} ${y1} V ${y2 - radius * down} Q ${x1} ${y2} ${x1 + radius * across} ${y2} H ${x2}`,
          class: "cross",
        });
        path.style.stroke = lanes[entry.lane].color;
        drawing.append(path);
      }
    }
    lanes.forEach((lane, index) => {
      const points = entries
        .filter((entry) => entry.lane === index)
        .map((entry) => placed.get(entry.key));
      if (!points.length) return;
      const start = index === 0 ? 0 : points[0][1] - 90;
      const end = index === 0 ? height : points.at(-1)[1] + 90;
      roadPaths(
        drawing,
        [[xs[index], start], ...points, [xs[index], end]],
        lane.lit,
        index === 0 ? null : lane.color,
      );
      lane.head.style.left = `${xs[index] - wide / 2}px`;
      lane.head.style.width = `${column - 24}px`;
    });
    for (const entry of entries) {
      const [x, y] = placed.get(entry.key);
      entry.box.classList.remove("flip");
      entry.box.style.left = `${x}px`;
      entry.box.style.top = `${y}px`;
      entry.box.style.setProperty("--tilt", `${entry.order % 2 ? -1 : 1}`);
      entry.box.style.setProperty(
        "--room",
        `${Math.max(110, Math.min(300, column - wide - 46))}px`,
      );
    }
  };

  const wideScreen = window.matchMedia("(min-width: 1100px)");
  let rebuild = null;
  wideScreen.addEventListener("change", () => rebuild && rebuild());

  let ticking = null;

  const ticker = (saga) => {
    const panel = element("section", "finale");
    const step = saga.steps[saga.next.key];
    const text = element("div");
    text.append(
      element("div", "kicker", "Prochain arrêt"),
      element("h2", "", saga.next.title),
      element(
        "p",
        "",
        `${step && step.kind === "season" ? "Diffusion" : "Sortie"} le ${longDate(saga.next.date)}`,
      ),
    );
    const clock = element("div", "clock");
    const units = [
      ["Jours", 86400],
      ["Heures", 3600],
      ["Minutes", 60],
      ["Secondes", 1],
    ].map(([name, size]) => {
      const tile = element("div", "tile");
      const digits = element("strong", "", "00");
      tile.append(digits, element("span", "", name));
      clock.append(tile);
      return [digits, size];
    });
    const target = new Date(`${saga.next.date}T00:00:00`);
    const tick = () => {
      let left = Math.max(0, Math.floor((target - new Date()) / 1000));
      for (const [digits, size] of units) {
        const value = String(Math.floor(left / size)).padStart(2, "0");
        if (digits.textContent !== value) digits.textContent = value;
        left %= size;
      }
    };
    tick();
    clearInterval(ticking);
    ticking = setInterval(tick, 1000);
    panel.append(text, clock);
    return panel;
  };

  const map = async (id, who) => {
    const saga = await api(`sagas/${encodeURIComponent(id)}`, who);
    const steps = Object.values(saga.steps);
    const data = await userData(
      steps.flatMap((step) => [step.item, ...step.parts]).filter(Boolean),
      who,
    );
    const states = new Map(
      steps.map((step) => [
        step.key,
        progress(step.item, step.episodes, data, step.parts),
      ]),
    );
    const colors = new Map(
      saga.branches.map((branch, index) => [
        branch.id,
        index === 0 ? saga.accent : palette[(index - 1) % palette.length],
      ]),
    );
    const names = new Map(
      saga.branches.map((branch) => [branch.id, branch.name]),
    );
    const aside = new Set(
      saga.branches
        .filter((branch) => branch.parallel)
        .map((branch) => branch.id),
    );
    let order =
      !saga.filmography && localStorage.getItem(orderKey) === "story"
        ? "story"
        : "release";
    document.title = `${saga.name} · Sagas`;
    document.documentElement.style.setProperty("--accent", saga.accent);

    const draw = () => {
      const keys = saga.orders[order];
      const main = keys.filter((key) => !aside.has(saga.steps[key].branch));
      const ready = (key) =>
        saga.steps[key].out && states.get(key).owned && !states.get(key).seen;
      const next = main.find(ready) || keys.find(ready);
      const done = keys.filter((key) => states.get(key).seen).length;
      const owned = keys.filter((key) => states.get(key).owned).length;
      const focus =
        saga.steps[
          next ||
            main.find((key) => !states.get(key).seen) ||
            keys.find((key) => !states.get(key).seen) ||
            main[0]
        ];
      const focusState = states.get(focus.key);
      app.replaceChildren();

      const hero = element("section", "hero");
      if (focus.poster) {
        const back = element("img", "backdrop");
        back.src = focus.poster;
        back.alt = "";
        hero.append(back);
      }
      const lead = element("div", "lead");
      const crumb = element(
        "div",
        "crumb",
        saga.filmography ? "Filmographies " : "Sagas ",
      );
      crumb.append(
        element("b", "", "/"),
        document.createTextNode(` ${saga.name}`),
      );
      lead.append(crumb);
      lead.append(
        element(
          "span",
          next ? "flag" : "flag done",
          next
            ? focusState.watched > 0
              ? "Reprendre"
              : "À voir ensuite"
            : done === keys.length
              ? "Tout est vu"
              : "À jour",
        ),
      );
      lead.append(element("h1", "", focus.title));
      lead.append(
        element(
          "div",
          "line",
          `${focus.date.slice(0, 4)} · ${names.get(focus.branch)} · ${focus.group}`,
        ),
      );
      if (next && focusState.total > 1) {
        const episodes = element("div", "episodes");
        episodes.append(
          meter(focusState.watched, focusState.total),
          element(
            "span",
            "",
            `${focusState.watched} sur ${focusState.total} épisodes`,
          ),
        );
        lead.append(episodes);
      }
      if (next) {
        const play = element("a", "button primary", "▶ Regarder");
        play.href = `/web/#/details?id=${focusState.open ?? focus.item}`;
        lead.append(play);
      }
      const poster = element("img", "cover");
      poster.src = focus.poster || "";
      poster.alt = "";
      const stats = element("div", "stats");
      const big = figures(done, owned, keys.length, saga.filmography);
      big.classList.add("big");
      const segments = element("div", "segments");
      for (const key of keys) {
        const state = states.get(key);
        const piece = element("span");
        if (state.seen) piece.className = "seen";
        else if (key === next) piece.className = "next";
        else if (state.watched > 0) piece.className = "partial";
        else if (state.owned) piece.className = "owned";
        segments.append(piece);
      }
      const facts = element("div", "facts");
      facts.append(
        element("b", "", String(done)),
        document.createTextNode(` vus sur ${keys.length} · `),
        element("b", "", String(owned)),
        document.createTextNode(" dans la bibliothèque"),
      );
      stats.append(big, facts, segments);
      hero.append(lead, poster, stats);
      app.append(hero);

      const tabs = element("nav", "tabs");
      const choices = saga.filmography
        ? []
        : [
            ["release", "Ordre de sortie"],
            ["story", "Ordre de l'histoire"],
          ];
      if (choices.length) tabs.setAttribute("role", "tablist");
      for (const [value, name] of choices) {
        const button = element("button", "", name);
        button.type = "button";
        button.setAttribute("role", "tab");
        button.setAttribute("aria-selected", String(order === value));
        button.append(element("small", "", String(saga.orders[value].length)));
        button.addEventListener("click", () => {
          order = value;
          localStorage.setItem(orderKey, value);
          draw();
        });
        tabs.append(button);
      }
      const legend = element("div", "legend");
      for (const branch of saga.branches) {
        const tag = element(
          "span",
          branch.parallel ? "parallel" : "",
          branch.parallel ? `${branch.name} · parallèle` : branch.name,
        );
        tag.style.setProperty("--lane", colors.get(branch.id));
        legend.append(tag);
      }
      tabs.append(legend);
      app.append(tabs);

      const roads = [];
      const split =
        wideScreen.matches &&
        keys.some((key) => aside.has(saga.steps[key].branch));
      const lineLit = (line) => {
        let lit = -1;
        line.forEach((key, index) => {
          if (states.get(key).seen) lit = index;
        });
        if (line.includes(next)) lit = Math.max(lit, line.indexOf(next) - 1);
        return lit;
      };
      const trace = (line) => {
        const road = element("div", "road");
        road.append(svg("svg", { "aria-hidden": "true" }));
        const stops = line.map((key) => {
          const step = saga.steps[key];
          const box = stop(
            step,
            states.get(key),
            key === next,
            names.get(step.branch),
            colors.get(step.branch),
          );
          road.append(box);
          return box;
        });
        roads.push([road, stops, lineLit(line)]);
        return road;
      };
      if (split) {
        const road = element("div", "road lanes");
        road.append(svg("svg", { "aria-hidden": "true" }));
        const side = saga.branches.filter(
          (branch) =>
            aside.has(branch.id) &&
            keys.some((key) => saga.steps[key].branch === branch.id),
        );
        const lanes = [
          { id: null, name: "La suite", kicker: saga.name, color: saga.accent },
          ...side.map((branch) => ({
            id: branch.id,
            name: branch.name,
            kicker: "Parallèle",
            color: colors.get(branch.id),
          })),
        ];
        const laneOf = (key) =>
          Math.max(
            0,
            lanes.findIndex((lane) => lane.id === saga.steps[key].branch),
          );
        lanes.forEach((lane, index) => {
          lane.head = element("div", "lane-head");
          lane.head.style.setProperty("--lane", lane.color);
          lane.head.append(
            element("div", "kicker", lane.kicker),
            element("div", "name", lane.name),
          );
          road.append(lane.head);
          lane.lit = lineLit(keys.filter((key) => laneOf(key) === index));
        });
        const entries = keys.map((key, order) => {
          const step = saga.steps[key];
          const box = stop(
            step,
            states.get(key),
            key === next,
            names.get(step.branch),
            colors.get(step.branch),
          );
          road.append(box);
          return { key, order, box, lane: laneOf(key) };
        });
        app.append(road);
        if (saga.next) app.append(ticker(saga));
        redraw = () => layLanes(road, entries, lanes, saga.steps);
        redraw();
        return;
      }
      app.append(trace(main));
      for (const branch of saga.branches.filter((one) => aside.has(one.id))) {
        const line = keys.filter((key) => saga.steps[key].branch === branch.id);
        if (!line.length) continue;
        const fork = element("section", "fork");
        fork.style.setProperty("--lane", colors.get(branch.id));
        const head = element("header");
        head.append(
          element("div", "kicker", "Branche parallèle"),
          element("h2", "", branch.name),
          element(
            "p",
            "",
            "Une autre version, hors de la suite. À voir quand tu veux.",
          ),
        );
        fork.append(head, trace(line));
        app.append(fork);
      }
      if (saga.next) app.append(ticker(saga));
      redraw = () => {
        for (const [road, stops, lit] of roads) lay(road, stops, lit);
      };
      redraw();
    };
    rebuild = draw;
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
    rebuild = null;
    clearInterval(ticking);
    document.documentElement.style.removeProperty("--accent");
    const who = credentials();
    if (!who) return signIn();
    const id = location.hash.replace(/^#\/?/, "");
    (id ? map(id, who) : shelf(who)).catch(fail);
  };
  window.addEventListener("hashchange", show);
  show();
})();
