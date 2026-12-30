const BEHAVIOURS = ["clean_public"];
const WORDS = {
  switches: {
    clean_public: "Clean Public torrents",
  },
  numbers: {
    totals: "Account totals",
  },
  explainSwitches: {
    clean_public:
      "Removes a public torrent after 7 days of seeding or once it uploaded its own size, whether a private tracker copy exists or not. Its files stay while a private tracker copy seeds them.",
  },
};
const unsaved = new Map();
const drafts = new Map();
const unfoldedTotals = new Set();

function tag(tagName, attributes, ...children) {
  return element(
    tagName,
    attributes,
    ...children.filter(
      (child) => child !== null && child !== undefined && child !== "",
    ),
  );
}

function note(panel, tagName = "p") {
  if (!panel || !panel.error) return [];
  return [
    panel.reading
      ? tag(
          tagName,
          { class: "note" },
          `Stale since ${clock(panel.updated)}: ${panel.error}`,
        )
      : tag(tagName, { class: "note failed" }, `No data: ${panel.error}`),
  ];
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
  const panel = tag(
    "details",
    { class: "panel" },
    tag(
      "summary",
      {
        "data-focus": `${name} fold`,
        title:
          "Copy them from your profile on the site, 1 TB is 1024 GB. What qBittorrent transfers from then on is added.",
      },
      `${tracker.display_name} · ${WORDS.numbers.totals}`,
    ),
    form,
  );
  panel.open = unfoldedTotals.has(name);
  panel.ontoggle = () => {
    if (panel.open) unfoldedTotals.add(name);
    else unfoldedTotals.delete(name);
  };
  return panel;
}

function farmSwitches(board) {
  const found = ((board && board.controls) || {}).switches || {};
  const toggles = BEHAVIOURS.filter((name) => name in found).map((name) =>
    tag(
      "label",
      { class: "switch", title: WORDS.explainSwitches[name] },
      WORDS.switches[name],
      toggle(name, found[name]),
    ),
  );
  return toggles.length ? tag("div", { class: "switches" }, ...toggles) : null;
}

function headerExtra(slug) {
  if (slug !== "downloads") return null;
  return farmSwitches(board.farm && board.farm.reading);
}

function failures() {
  return [...unsaved.values()].map((text) =>
    tag("p", { class: "note failed" }, text),
  );
}

function rowsExtra(slug) {
  if (slug !== "downloads") return [];
  const reading = board.farm && board.farm.reading;
  const forms = ((reading && reading.trackers) || []).map(totals);
  return [...failures(), ...forms.filter(Boolean)];
}

function native(slug) {
  if (slug === "night") return nightBlock(board.night);
  return null;
}
