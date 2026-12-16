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
const BEHAVIOURS = ["clean_public"];
const NUMBERS = {
  farm_size_gb: { step: "1", min: 1, max: 100000 },
  weight: { step: "any", min: 0, max: 1000 },
};
const WORDS = {
  switches: {
    clean_public: "Clean Public torrents",
  },
  numbers: {
    farm_size_gb: "Farm budget (GB)",
    totals: "Account totals",
    weight: "Weight",
  },
  explainSwitches: {
    clean_public:
      "Removes a public torrent after 7 days of seeding or once it uploaded its own size, whether a private tracker copy exists or not. Its files stay while a private tracker copy seeds them.",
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
    tag("figcaption", {}, `${WORDS.numbers.totals} · ${tracker.display_name}`),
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
    ...(board.trackers || []).map(totals),
    credits(board),
    tag(
      "div",
      { class: "pair" },
      donut(board.farm),
      earned(board.origins || []),
    ),
  );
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

function native(slug) {
  if (slug === "farm") return farmBlock(board.farm);
  if (slug === "health") return healthBlock(board.health);
  if (slug === "night") return nightBlock(board.night);
  return null;
}
