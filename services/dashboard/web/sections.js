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
const TRACKER_TIERS = ["blocked", "even", "floor", "goal"];
const NUMBERS = {
  farm_size_gb: { step: "1", min: 1, max: 100000 },
  blocked: { step: "0.05", min: 0.1, max: 5 },
  even: { step: "0.05", min: 0.1, max: 5 },
  floor: { step: "0.05", min: 0.5, max: 5 },
  goal: { step: "0.05", min: 0.5, max: 20 },
  weight: { step: "any", min: 0, max: 1000 },
};
const WORDS = {
  switches: {
    clean_public: "Clean Public torrents",
    hold: "Hold Prowlarr under the floor",
  },
  numbers: {
    farm_size_gb: "Farm budget (GB)",
    blocked: "Blocked tier",
    even: "Even tier",
    floor: "Ratio floor",
    goal: "Goal tier",
    totals: "Account totals",
    weight: "Weight",
  },
  explainSwitches: {
    clean_public:
      "Removes a public torrent after 7 days of seeding or once it uploaded its own size, whether a private tracker copy exists or not. Its files stay while a private tracker copy seeds them.",
    hold: "Under the floor, pauses this tracker in Prowlarr so Radarr and Sonarr stop downloading there. Everything keeps seeding.",
  },
  explainNumbers: {
    farm_size_gb:
      "Disk the Farm is measured against. A private tracker torrent enters the Farm once the Library no longer holds its files, and nothing is removed.",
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
const drafts = new Map();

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
    if (ok) {
      unsaved.delete(name);
      for (const draft of [...drafts.keys()])
        if (draft.startsWith(`${name} `)) drafts.delete(draft);
    } else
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
      "aria-label": WORDS.switches[baseOf(name)],
      "data-focus": name,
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
  return tag(
    "div",
    { class: "kpis" },
    kpi("ratio", "Account ratio", number(account.ratio, 2)),
    kpi(
      "up",
      "Uploaded",
      size(account.uploaded_gb),
      day(today.uploaded_day_gb),
    ),
    kpi(
      "down",
      "Downloaded",
      size(account.downloaded_gb),
      day(today.downloaded_day_gb),
    ),
    kpi("seeds", "Seeds", number(board.seeds, 0)),
    kpi("priority", "Prowlarr priority", number(board.priority, 0)),
  );
}

function tierValue(tier) {
  const title = WORDS.numbers[tier.base];
  const value = Number(tier.ratio).toLocaleString("en-GB", {
    minimumFractionDigits: 1,
    maximumFractionDigits: 2,
  });
  const button = tag(
    "button",
    {
      type: "button",
      title,
      "aria-label": `${title} ${value}`,
      "data-focus": tier.name,
    },
    value,
  );
  const holder = tag("span", { class: "tier" }, button);
  button.onclick = () => {
    const form = numberForm(tier.name, tier.ratio, null);
    const input = form.querySelector("input");
    const close = () => {
      input.onblur = null;
      holder.replaceChildren(button);
    };
    input.title = title;
    input.onblur = () => {
      if (document.activeElement !== input) close();
    };
    input.onkeydown = (event) => {
      if (event.key !== "Escape") return;
      close();
      button.focus();
    };
    form.addEventListener("submit", () => {
      if (!input.disabled) return;
      input.onblur = null;
      input.blur();
    });
    holder.replaceChildren(form);
    input.focus();
    input.select();
  };
  return holder;
}

function gauge(controls, tracker) {
  const { switches = {}, numbers = {} } = controls || {};
  const own = (base) => `${base}:${tracker.name}`;
  const tiers = TRACKER_TIERS.filter((base) => own(base) in numbers)
    .map((base) => ({ base, name: own(base), ratio: numbers[own(base)] }))
    .sort((a, b) => a.ratio - b.ratio);
  if (!tiers.length) return null;
  const account = tracker.account || {};
  const ratio = account.ratio ?? null;
  const band = 100 / (tiers.length + 1);
  const at = (value) => {
    const passed = tiers.filter((tier) => tier.ratio <= value).length;
    const from = passed ? tiers[passed - 1].ratio : 0;
    const part =
      passed < tiers.length
        ? (value - from) / (tiers[passed].ratio - from)
        : 0.6 * (1 - from / value);
    return band * (passed + part);
  };
  const bands = [...tiers, null].map((_, index) =>
    tag("span", { style: `background:${TIERS[index]}` }),
  );
  const cursor =
    ratio === null
      ? null
      : tag(
          "span",
          {
            class: "cursor",
            style: `left:${at(ratio)}%`,
            title: "Account ratio",
          },
          tag("b", {}, number(ratio, 2)),
        );
  const marks = tiers.map((tier, index) => {
    const value = tierValue(tier);
    value.style.left = `${band * (index + 1)}%`;
    return value;
  });
  const hold = own("hold");
  return tag(
    "figure",
    { class: "panel" },
    tag(
      "figcaption",
      { class: "head" },
      "Ratio tiers",
      hold in switches
        ? tag(
            "span",
            { class: "hold", title: WORDS.explainSwitches.hold },
            "Hold",
            toggle(hold, switches[hold]),
          )
        : null,
    ),
    tag(
      "div",
      { class: "track" },
      cursor,
      tag("div", { class: "gauge" }, ...bands),
      tag("div", { class: "tiers" }, ...marks),
    ),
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
            label: "Uploaded",
            stroke: "#60a5fa",
            width: 2,
            fill: "#60a5fa22",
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

function numberForm(
  name,
  value,
  save = tag("button", { type: "submit", class: "save" }, "Save"),
) {
  const limits = NUMBERS[baseOf(name)];
  const input = tag("input", {
    type: "number",
    step: limits.step,
    min: String(limits.min),
    max: String(limits.max),
    required: "",
    value: String(value),
    "aria-label": WORDS.numbers[baseOf(name)],
  });
  const form = tag("form", { class: "number" }, input, save);
  input.oninput = () => input.setCustomValidity("");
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
    if (save) input.blur();
    farmControl(save || input, name, parsed);
  };
  return form;
}

function totals(tracker) {
  if (!tracker.by_hand) return null;
  const name = `totals:${tracker.name}`;
  const account = tracker.account || {};
  const input = (key, label) => {
    const draft = `${name} ${key}`;
    const field = tag("input", {
      type: "number",
      step: "any",
      min: "0",
      required: "",
      value: String(drafts.get(draft) ?? account[key] ?? ""),
      "data-focus": draft,
    });
    field.oninput = () => drafts.set(draft, field.value);
    return [field, tag("label", {}, label, field)];
  };
  const fields = {
    uploaded_gb: input("uploaded_gb", "Uploaded (GB)"),
    downloaded_gb: input("downloaded_gb", "Downloaded (GB)"),
  };
  const save = tag("button", { type: "submit", class: "save" }, "Save");
  const form = tag(
    "form",
    { class: "number totals" },
    ...Object.values(fields).map(([, label]) => label),
    save,
  );
  form.onsubmit = (event) => {
    event.preventDefault();
    const value = {};
    for (const [key, [field]] of Object.entries(fields)) {
      value[key] = Number(field.value);
      field.blur();
    }
    farmControl(save, name, value);
  };
  return tag(
    "figure",
    { class: "panel" },
    tag("figcaption", {}, WORDS.numbers.totals),
    tag(
      "div",
      { class: "hint" },
      "Copy them from your profile on the site, 1 TB is 1024 GB. What qBittorrent transfers from then on is added.",
    ),
    form,
  );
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

function donut(farm) {
  const budget = farm.budget_gb || 1;
  const used = farm.slices.reduce((sum, slice) => sum + slice.gb, 0);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "-50 -50 100 100");
  const radius = 42;
  const turn = 2 * Math.PI * radius;
  const circle = (stroke, part, offset) => {
    const node = document.createElementNS(
      "http://www.w3.org/2000/svg",
      "circle",
    );
    for (const [name, value] of Object.entries({
      r: String(radius),
      stroke,
      "stroke-dasharray": `${(turn * part) / 100} ${turn}`,
      "stroke-dashoffset": String((-turn * offset) / 100),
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

function credits(board) {
  const credit = board.credit;
  if (!credit) return null;
  const weights = (board.controls || {}).weights || {};
  const row = (...cells) =>
    tag("tr", {}, ...cells.map((cell) => tag("td", {}, cell)));
  const percent = (value) =>
    value === null ? "-" : `${number(100 * value, 0)} %`;
  const lines = credit.accounts.map((line) => {
    const name = `weight:${line.account}`;
    const draft = `${name} value`;
    const form = numberForm(
      name,
      drafts.get(draft) ?? weights[line.account] ?? line.weight,
    );
    const input = form.querySelector("input");
    input.setAttribute("aria-label", `Weight of ${line.name}`);
    input.dataset.focus = draft;
    input.addEventListener("input", () => drafts.set(draft, input.value));
    return row(
      line.name,
      form,
      percent(line.part),
      size(line.credit_gb),
      size(line.earned_day_gb),
      size(line.spent_day_gb),
    );
  });
  return tag(
    "figure",
    { class: "panel earned credits" },
    tag("figcaption", {}, "Credit"),
    tag(
      "div",
      { class: "hint" },
      `Ratio of every tracker ${number(credit.ratio, 2)}, ${size(credit.shared_day_gb)} shared in 24 h. A new Weight applies at the next pass, ${clock(Date.parse(credit.next_at) / 1000)}.`,
    ),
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
            ...[
              "Account",
              "Weight",
              "Part",
              "Credit",
              "Earned 24 h",
              "Spent 24 h",
            ].map((cell) => tag("th", {}, cell)),
          ),
        ),
        tag(
          "tbody",
          {},
          row(
            credit.admin.name,
            "-",
            percent(credit.admin_share),
            "-",
            size(credit.admin.earned_day_gb),
            "-",
          ),
          ...lines,
        ),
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
    credits(board),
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
      totals(tracker),
      gauge(board.controls, tracker),
    );
  }
  return tag(
    "div",
    { class: "native farm" },
    note(panel),
    ...failures(),
    kpis(tracker),
    tag(
      "div",
      { class: "pair" },
      tag(
        "div",
        { class: "stack" },
        gauge(board.controls, tracker),
        totals(tracker),
      ),
      trends(tracker, draws),
    ),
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
  if (slug === "health") node = healthBlock(board.health);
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
