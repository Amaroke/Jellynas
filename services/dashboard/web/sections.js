const DAYS = 30;
const FADE = { nyaa: "99", other: "55" };
const colorOf = (item) =>
  (ORIGINS[item.origin] || ORIGINS.unknown) + (FADE[item.tracker] ?? "");
const nameOf = (item) =>
  item.tracker ? `${item.origin} · ${item.tracker}` : item.origin;
const ORIGINS = {
  radarr: "#fbbf24",
  sonarr: "#38bdf8",
  lazylibrarian: "#a78bfa",
  farm: "#34d399",
  "cross-seed": "#f472b6",
  manual: "#cbd5e1",
  unknown: "#94a3b8",
};
const TIERS = ["#fb7185", "#fbbf24", "#facc15", "#34d399", "#a78bfa"];
const BEHAVIOURS = ["clean_public"];
const TRACKER_BEHAVIOURS = ["hold"];
const NUMBERS = {
  farm_size_gb: { step: "1", min: 1, max: 100000 },
  blocked: { step: "0.05", min: 0.1, max: 5 },
  floor: { step: "0.05", min: 0.5, max: 5 },
  goal: { step: "0.05", min: 0.5, max: 20 },
};
const WORDS = {
  tierNames: { blocked: "blocked", even: "even", floor: "floor", goal: "goal" },
  switches: {
    clean_public: "Clean Public torrents",
    hold: "Hold Prowlarr under the floor",
  },
  numbers: {
    farm_size_gb: "Farm budget (GB)",
    blocked: "Blocked tier",
    floor: "Ratio floor",
    goal: "Goal tier",
  },
  explainSwitches: {
    clean_public:
      "Removes a public torrent after 7 days of seeding or once it uploaded its own size, whether a private tracker copy exists or not. Its files stay while a private tracker copy seeds them.",
    hold: "Under the floor, pauses this tracker in Prowlarr so Radarr and Sonarr stop downloading there. Everything keeps seeding.",
  },
  explainNumbers: {
    farm_size_gb:
      "Disk the Farm is measured against. A private tracker torrent enters the Farm once the Library no longer holds its files, and nothing is removed.",
    blocked:
      "Account ratio under which this tracker blocks downloads, drawn as the lowest tier.",
    floor:
      "Account ratio under which no paid download happens on this tracker, not even for the Library, and Prowlarr holds it while Hold is on.",
    goal: "Account ratio to aim for, drawn as the highest tier.",
  },
  explainOrigins: {
    radarr: "Movie of the Library",
    sonarr: "Show of the Library",
    lazylibrarian: "Book of the Library",
    farm: "In the Farm, not a cross-seed",
    "cross-seed": "Added by cross-seed",
    manual: "Added by hand in qBittorrent",
    unknown: "Origin not recorded",
  },
};
const MERGE = {
  CLEAN: ["ready to merge", "ok"],
  HAS_HOOKS: ["ready to merge", "ok"],
  UNSTABLE: ["ready, optional checks pending", "ok"],
  BEHIND: ["behind the base", "wait"],
  BLOCKED: ["blocked by the rules", "wait"],
  DIRTY: ["conflicts", "bad"],
  DRAFT: ["draft", "muted"],
};
const REVIEW = {
  APPROVED: "approved",
  CHANGES_REQUESTED: "changes requested",
  REVIEW_REQUIRED: "review required",
};
const CI = {
  SUCCESS: ["green", "ok"],
  FAILURE: ["failing", "bad"],
  ERROR: ["failing", "bad"],
  PENDING: ["running", "wait"],
  EXPECTED: ["waiting", "wait"],
};

const unsaved = new Map();

function number(value, digits) {
  if (value === null || value === undefined) return "-";
  return Number(value).toLocaleString("en-GB", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

function size(value, digits = 1) {
  return `${number(value, digits)} GB`;
}

function tag(tagName, attributes, ...children) {
  return element(
    tagName,
    attributes,
    ...children.filter(
      (child) => child !== null && child !== undefined && child !== "",
    ),
  );
}

function note(panel) {
  if (!panel || !panel.error) return null;
  return panel.reading
    ? tag(
        "p",
        { class: "note" },
        `Stale since ${clock(panel.updated)}: ${panel.error}`,
      )
    : tag("p", { class: "note failed" }, `No data: ${panel.error}`);
}

async function send(url, body) {
  const response = await fetch(url, {
    method: "POST",
    headers: {
      "X-Dashboard": "1",
      ...(body ? { "Content-Type": "application/json" } : {}),
    },
    body: body ? JSON.stringify(body) : undefined,
  }).catch(() => null);
  return Boolean(response && response.ok);
}

function baseOf(name) {
  return name.split(":")[0];
}

function farmControl(button, name, value) {
  button.disabled = true;
  send("/farm/controls", { name, value }).then((ok) => {
    if (ok) unsaved.delete(name);
    else
      unsaved.set(
        name,
        `${WORDS.switches[baseOf(name)] || WORDS.numbers[baseOf(name)] || name} was not saved`,
      );
    refresh();
  });
}

function toggle(name, on) {
  const button = tag(
    "button",
    {
      type: "button",
      class: `pill${on ? " on" : ""}`,
      "aria-pressed": String(on),
    },
    on ? "on" : "off",
  );
  button.onclick = () => farmControl(button, name, !on);
  return button;
}

function kpi(css, label, value, sub) {
  return tag(
    "div",
    { class: `kpi ${css}` },
    tag("span", { class: "label" }, label),
    tag("span", { class: "value" }, value),
    tag("span", { class: "sub" }, sub || ""),
  );
}

function kpis(board) {
  const account = board.account || {};
  const today = (board.history || []).at(-1) || {};
  const known = (value) => value !== undefined && value !== null;
  const day = (value) => (known(value) ? `${size(value)} in 24 h` : "");
  const withoutCredit = known(account.actual_ratio)
    ? `${number(account.actual_ratio, 2)} without credit`
    : "";
  return tag(
    "div",
    { class: "kpis" },
    kpi("ratio", "Account ratio", number(account.ratio, 2), withoutCredit),
    kpi(
      "up",
      "Uploaded",
      size(account.actual_gb ?? account.uploaded_gb),
      day(today.uploaded_day_gb),
    ),
    kpi(
      "down",
      "Downloaded",
      size(account.downloaded_gb),
      day(today.downloaded_day_gb),
    ),
    kpi("seeds", "Seeds", number(board.seeds, 0)),
    kpi(
      "priority",
      "Prowlarr priority",
      number(board.priority, 0),
      known(board.priority) ? "Nyaa at 1, last at 50" : "",
    ),
  );
}

function gauges(board) {
  const account = board.account || {};
  const tiers = board.tiers || [];
  if (!tiers.length) return null;
  return gauge(tiers, account.ratio, account.actual_ratio);
}

function gauge(tiers, withCredit, withoutCredit) {
  const known = (value) => value !== undefined && value !== null;
  const ratios = [withCredit, withoutCredit].filter(known);
  const low = Math.min(0.6, Math.min(1, ...ratios) * 0.9);
  const top = Math.max(
    2.2,
    tiers.at(-1).ratio * 1.1,
    Math.max(0, ...ratios) * 1.05,
  );
  const at = (value) =>
    Math.min(Math.max((100 * (value - low)) / (top - low), 0), 100);
  const edges = [low, ...tiers.map((tier) => tier.ratio), top];
  const bands = edges.slice(1).map((high, index) =>
    tag("span", {
      style: `width:${at(high) - at(edges[index])}%;background:${TIERS[index % TIERS.length]}`,
    }),
  );
  const ticks = tiers.map((tier) =>
    tag(
      "span",
      { class: "tick", style: `left:${at(tier.ratio)}%` },
      number(tier.ratio, 1),
    ),
  );
  const cursor = (ratio, css, label) =>
    known(ratio)
      ? tag(
          "span",
          {
            class: `cursor ${css}`,
            style: `left:${at(ratio)}%;--at:${at(ratio)}`,
          },
          `${number(ratio, 2)} ${label}`,
        )
      : null;
  const gapText = (gap) =>
    !known(gap)
      ? ""
      : gap > 0
        ? `${size(Math.abs(gap))} to upload`
        : `${size(Math.abs(gap))} of margin`;
  const head = tag(
    "li",
    { class: "head" },
    tag("span", {}),
    tag("span", {}),
    tag("span", { class: "with" }, "with credit"),
    tag("span", { class: "without" }, "without credit"),
  );
  const rows = tiers
    .map((tier, index) =>
      tag(
        "li",
        { class: (tier.gap_gb ?? tier.actual_gap_gb) > 0 ? "ahead" : "behind" },
        tag("span", {
          class: "swatch",
          style: `background:${TIERS[(index + 1) % TIERS.length]}`,
        }),
        tag(
          "span",
          { class: "name" },
          `${number(tier.ratio, 1)} ${WORDS.tierNames[tier.name] || tier.name}`,
        ),
        tag("span", { class: "amount" }, gapText(tier.gap_gb)),
        tag("span", { class: "amount" }, gapText(tier.actual_gap_gb)),
      ),
    )
    .reverse();
  return tag(
    "figure",
    { class: "panel" },
    tag("figcaption", {}, "Ratio tiers"),
    tag(
      "div",
      { class: "track two" },
      cursor(withCredit, "with", "with credit"),
      tag("div", { class: "gauge" }, ...bands),
      ...ticks,
      cursor(withoutCredit, "without", "without credit"),
    ),
    tag("ul", { class: "tierlist two" }, head, ...rows),
  );
}

function windowOf(history) {
  const end = Date.parse(`${history.at(-1).day}T00:00:00Z`) / 1000;
  const start = end - (DAYS - 1) * 86400;
  return history.filter(
    (entry) => Date.parse(`${entry.day}T00:00:00Z`) / 1000 >= start,
  );
}

function chartBox(caption) {
  const box = tag("div", { class: "plot" });
  return [
    tag(
      "figure",
      { class: "panel chart" },
      tag("figcaption", {}, caption),
      box,
    ),
    box,
  ];
}

function color(name) {
  return getComputedStyle(document.documentElement)
    .getPropertyValue(name)
    .trim();
}

function trends(board, draws) {
  const entries = windowOf(board.history);
  const days = entries.map(
    (entry) => Date.parse(`${entry.day}T00:00:00Z`) / 1000,
  );
  const [transfer, transferBox] = chartBox("Upload and download");
  draws.push((keep) => {
    if (typeof uPlot === "undefined") {
      transferBox.textContent = "Charts need uPlot, which did not load.";
      return;
    }
    const muted = color("--muted");
    const line = color("--line");
    const day = (u, values) =>
      values.map((value) =>
        new Date(value * 1000).toLocaleDateString("en-GB", {
          day: "2-digit",
          month: "2-digit",
        }),
      );
    const axis = (extra) => ({
      stroke: muted,
      grid: { stroke: line, width: 1 },
      ticks: { stroke: line, width: 1 },
      font: "11px system-ui",
      ...extra,
    });
    const make = (box, options, data) => {
      const plot = new uPlot(
        { width: box.clientWidth || 300, height: 200, ...options },
        data,
        box,
      );
      const observer = new ResizeObserver(() =>
        plot.setSize({ width: box.clientWidth, height: 200 }),
      );
      observer.observe(box);
      keep.push({ plot, observer });
    };
    const shown = (unit, digits) => (u, value) =>
      value === null || value === undefined
        ? "-"
        : `${number(value, digits)}${unit}`;
    make(
      transferBox,
      {
        scales: { x: { time: false } },
        axes: [
          axis({ values: day }),
          axis({
            size: 64,
            values: (u, values) => values.map((value) => `${value} GB`),
          }),
        ],
        series: [
          { value: (u, value) => (value === null ? "" : day(u, [value])[0]) },
          {
            label: "Uploaded with credit",
            stroke: "#60a5fa",
            width: 2,
            fill: "#60a5fa22",
            points: { show: false },
            value: shown(" GB", 1),
          },
          {
            label: "Uploaded without credit",
            stroke: "#22d3ee",
            width: 2,
            dash: [6, 4],
            points: { show: false },
            value: shown(" GB", 1),
          },
          {
            label: "Downloaded",
            stroke: "#fb7185",
            width: 2,
            fill: "#fb718522",
            points: { show: false },
            value: shown(" GB", 1),
          },
        ],
      },
      [
        days,
        entries.map((entry) => entry.uploaded_gb ?? null),
        entries.map((entry) => entry.actual_gb ?? null),
        entries.map((entry) => entry.downloaded_gb ?? null),
      ],
    );
  });
  return transfer;
}

function setting(title, hint, control) {
  return tag(
    "div",
    { class: "setting" },
    tag(
      "div",
      {},
      tag("div", { class: "title" }, title),
      tag("div", { class: "hint" }, hint),
    ),
    control,
  );
}

function numberForm(name, value) {
  const limits = NUMBERS[baseOf(name)];
  const input = tag("input", {
    type: "number",
    step: limits.step,
    min: String(limits.min),
    max: String(limits.max),
    value: String(value),
    "aria-label": WORDS.numbers[baseOf(name)],
  });
  const save = tag("button", { type: "submit", class: "save" }, "Save");
  const form = tag("form", { class: "number" }, input, save);
  form.onsubmit = (event) => {
    event.preventDefault();
    const parsed = Number(input.value);
    if (
      !Number.isFinite(parsed) ||
      parsed < limits.min ||
      parsed > limits.max
    ) {
      input.setCustomValidity(`Between ${limits.min} and ${limits.max}`);
      input.reportValidity();
      return;
    }
    farmControl(save, name, parsed);
  };
  return form;
}

function settings(board) {
  const controls = board.controls || {};
  const switches = controls.switches || {};
  const toggles = BEHAVIOURS.filter((name) => name in switches).map((name) =>
    setting(
      WORDS.switches[name],
      WORDS.explainSwitches[name],
      toggle(name, switches[name]),
    ),
  );
  const numbers = Object.entries(controls.numbers || {})
    .filter(([name]) => name in NUMBERS && !name.includes(":"))
    .map(([name, value]) =>
      setting(
        WORDS.numbers[name],
        WORDS.explainNumbers[name],
        numberForm(name, value),
      ),
    );
  return tag(
    "div",
    { class: "pair" },
    tag(
      "figure",
      { class: "panel" },
      tag("figcaption", {}, "Farm switches"),
      ...toggles,
    ),
    tag(
      "figure",
      { class: "panel" },
      tag("figcaption", {}, "Farm settings"),
      ...numbers,
    ),
  );
}

function trackerSettings(controls, tracker) {
  const switches = (controls || {}).switches || {};
  const numbers = (controls || {}).numbers || {};
  const own = (base) => `${base}:${tracker.name}`;
  const toggles = TRACKER_BEHAVIOURS.filter(
    (base) => own(base) in switches,
  ).map((base) =>
    setting(
      WORDS.switches[base],
      WORDS.explainSwitches[base],
      toggle(own(base), switches[own(base)]),
    ),
  );
  const forms = ["blocked", "floor", "goal"]
    .filter((base) => own(base) in numbers)
    .map((base) =>
      setting(
        WORDS.numbers[base],
        WORDS.explainNumbers[base],
        numberForm(own(base), numbers[own(base)]),
      ),
    );
  return tag(
    "figure",
    { class: "panel" },
    tag("figcaption", {}, `${tracker.display_name} settings`),
    ...toggles,
    ...forms,
  );
}

function donut(farm) {
  const budget = farm.budget_gb || 1;
  const used = farm.slices.reduce((sum, slice) => sum + slice.gb, 0);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "-1 -1 2 2");
  const circle = (stroke, part, offset) => {
    const node = document.createElementNS(
      "http://www.w3.org/2000/svg",
      "circle",
    );
    for (const [name, value] of Object.entries({
      r: "0.84",
      pathLength: "100",
      stroke,
      "stroke-dasharray": `${part} ${100 - part}`,
      "stroke-dashoffset": String(-offset),
    }))
      node.setAttribute(name, value);
    return node;
  };
  svg.append(circle("var(--line)", 100, 0));
  const legend = [];
  let start = 0;
  for (const slice of farm.slices) {
    const part = (100 * slice.gb) / Math.max(budget, used);
    const swatch = colorOf(slice);
    svg.append(circle(swatch, part, start));
    legend.push(
      tag(
        "li",
        {},
        tag("span", { class: "swatch", style: `background:${swatch}` }),
        tag("span", { class: "name" }, nameOf(slice)),
        tag("span", { class: "amount" }, size(slice.gb)),
        tag(
          "span",
          { class: "meta" },
          WORDS.explainOrigins[slice.origin] || "",
        ),
      ),
    );
    start += part;
  }
  legend.push(
    tag(
      "li",
      {},
      tag("span", { class: "swatch", style: "background:var(--line)" }),
      tag("span", { class: "name" }, "Free"),
      tag("span", { class: "amount" }, size(Math.max(budget - used, 0))),
    ),
  );
  return tag(
    "figure",
    { class: "panel" },
    tag("figcaption", {}, "Farm disk"),
    tag(
      "div",
      { class: "disk" },
      tag(
        "div",
        { class: "donut" },
        svg,
        tag(
          "div",
          { class: "center" },
          tag("b", {}, `${number((100 * used) / budget, 0)} %`),
          `of ${number(budget, 0)} GB`,
        ),
      ),
      tag("ul", { class: "legend" }, ...legend),
    ),
  );
}

function ratioOf(up, down) {
  return down ? Math.round((100 * up) / down) / 100 : null;
}

function earned(origins) {
  const rows = (name, swatch, origin) => [
    tag(
      "tr",
      {},
      tag("td", {}, swatch, name),
      ...[
        String(origin.torrents),
        size(origin.downloaded_gb),
        size(origin.uploaded_gb),
        number(origin.ratio, 2),
      ].map((cell) => tag("td", {}, cell)),
    ),
  ];
  const body = origins.flatMap((origin) =>
    rows(
      nameOf(origin),
      tag("span", { class: "swatch", style: `background:${colorOf(origin)}` }),
      origin,
    ),
  );
  const keys = ["torrents", "downloaded_gb", "uploaded_gb"];
  const total = Object.fromEntries(
    keys.map((key) => [
      key,
      origins.reduce((sum, origin) => sum + origin[key], 0),
    ]),
  );
  total.ratio = ratioOf(total.uploaded_gb, total.downloaded_gb);
  const foot = origins.length ? rows("Total", null, total) : [];
  return tag(
    "figure",
    { class: "panel earned" },
    tag("figcaption", {}, "Earned by origin"),
    tag(
      "div",
      { class: "scroll" },
      tag(
        "table",
        {},
        tag(
          "thead",
          {},
          tag(
            "tr",
            {},
            ...["Origin", "Torrents", "Down", "Up", "Ratio"].map((cell) =>
              tag("th", {}, cell),
            ),
          ),
        ),
        tag("tbody", {}, ...body),
        tag("tfoot", {}, ...foot),
      ),
    ),
  );
}

function failures() {
  return [...unsaved.values()].map((text) =>
    tag("p", { class: "note failed" }, text),
  );
}

function farmBlock(panel) {
  const board = panel && panel.reading;
  if (!board)
    return tag(
      "div",
      { class: "native" },
      note(panel) || tag("p", { class: "empty" }, "Waiting for the Farm board"),
    );
  const none = (board.trackers || []).length
    ? null
    : tag("p", { class: "empty" }, "No private tracker is set in .env.");
  return tag(
    "div",
    { class: "native farm" },
    note(panel),
    ...failures(),
    none,
    settings(board),
    tag(
      "div",
      { class: "pair" },
      donut(board.farm),
      earned(board.origins || []),
    ),
  );
}

function trackerBlock(panel, name, draws) {
  const board = panel && panel.reading;
  const tracker =
    board && (board.trackers || []).find((found) => found.name === name);
  if (!tracker)
    return tag(
      "div",
      { class: "native" },
      note(panel) || tag("p", { class: "empty" }, "Waiting for the Farm board"),
    );
  if (!(tracker.history || []).length) {
    return tag(
      "div",
      { class: "native farm" },
      note(panel),
      ...failures(),
      tag(
        "p",
        { class: "empty" },
        "No history yet, ratio records its first day after its first run.",
      ),
      trackerSettings(board.controls, tracker),
    );
  }
  return tag(
    "div",
    { class: "native farm" },
    note(panel),
    ...failures(),
    kpis(tracker),
    gauges(tracker),
    trends(tracker, draws),
    trackerSettings(board.controls, tracker),
  );
}

function trackerSections(panel) {
  const board = panel && panel.reading;
  return ((board && board.trackers) || []).map((tracker) => ({
    slug: `tracker:${tracker.name}`,
    title: `Farm · ${tracker.display_name}`,
  }));
}

function age(created) {
  const seconds = (Date.now() - Date.parse(created)) / 1000;
  if (!Number.isFinite(seconds)) return "";
  for (const [unit, length] of [
    ["d", 86400],
    ["h", 3600],
    ["min", 60],
  ]) {
    if (seconds >= length) return `${Math.floor(seconds / length)} ${unit}`;
  }
  return "just now";
}

function pullsBlock(panel) {
  const pulls = ((panel && panel.reading) || {}).pulls || [];
  const tones = pulls.map((pull) => pull.tone);
  const count = (name) => tones.filter((tone) => tone === name).length;
  const head = tag(
    "div",
    { class: "summary" },
    tag("b", {}, `${pulls.length} open`),
    tag(
      "span",
      {},
      `${count("ok")} ready · ${count("wait")} waiting · ${count("bad")} to fix`,
    ),
  );
  const rows = pulls.map((pull) => {
    const ci = CI[pull.ci] || ["none", ""];
    const chips = [
      tag("span", { class: "chip" }, pull.repo),
      tag("span", { class: "chip" }, pull.author),
      tag("span", { class: `chip ${ci[1]}` }, `CI ${ci[0]}`),
    ];
    if (MERGE[pull.merge])
      chips.push(
        tag(
          "span",
          { class: `chip ${MERGE[pull.merge][1]}` },
          MERGE[pull.merge][0],
        ),
      );
    if (REVIEW[pull.review])
      chips.push(tag("span", { class: "chip" }, REVIEW[pull.review]));
    for (const label of pull.labels || [])
      chips.push(tag("span", { class: "chip" }, label));
    chips.push(
      tag(
        "span",
        { class: "size" },
        tag("span", { class: "add" }, `+${pull.additions || 0}`),
        " ",
        tag("span", { class: "del" }, `−${pull.deletions || 0}`),
        ` · ${pull.files || 0} file(s)`,
      ),
    );
    const when = age(pull.created);
    if (when) chips.push(tag("span", {}, when));
    const link = (text, suffix) =>
      tag(
        "a",
        { href: `${pull.url}${suffix}`, target: "_blank", rel: "noopener" },
        text,
      );
    return tag(
      "article",
      { class: `pull ${pull.tone}` },
      tag(
        "div",
        { class: "what" },
        tag(
          "a",
          { class: "title", href: pull.url, target: "_blank", rel: "noopener" },
          tag("span", {}, `#${pull.number}`),
          ` ${pull.title}`,
        ),
        tag("div", { class: "meta" }, ...chips),
      ),
      tag(
        "nav",
        {},
        link("Files", "/files"),
        link("Checks", "/checks"),
        link("Merge", "#partial-pull-merging"),
      ),
    );
  });
  const empty = tag("p", { class: "empty" }, "No open pull request");
  return tag(
    "div",
    { class: "native pulls" },
    note(panel),
    head,
    ...(rows.length ? rows : [empty]),
  );
}

function native(slug) {
  const draws = [];
  let node = null;
  if (slug === "farm") node = farmBlock(board.farm);
  if (slug.startsWith("tracker:"))
    node = trackerBlock(board.farm, slug.slice(8), draws);
  if (slug === "pull-requests") node = pullsBlock(board.pulls);
  if (node) node.draws = draws;
  return node;
}

function mount(block) {
  block.charts = [];
  for (const draw of block.draws || []) draw(block.charts);
}

function unmount(block) {
  for (const chart of block.charts || []) {
    chart.observer.disconnect();
    chart.plot.destroy();
  }
  block.charts = [];
}
