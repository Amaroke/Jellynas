const BEHAVIOURS = ["force_upgrade", "clean_public"];
const NUMBERS = {
  weight: { step: "any", min: 0, max: 1000 },
};
const WORDS = {
  switches: {
    clean_public: "Clean Public torrents",
    force_upgrade: "Force upgrade",
  },
  numbers: {
    totals: "Account totals",
    weight: "Weight",
  },
  explainSwitches: {
    clean_public:
      "Removes a public torrent after 7 days of seeding or once it uploaded its own size, whether a private tracker copy exists or not. Its files stay while a private tracker copy seeds them.",
    force_upgrade:
      "Starts every Upgrade at once, without asking on Discord, those already waiting included.",
  },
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
    tag(
      "figcaption",
      {
        title:
          "Copy them from your profile on the site, 1 TB is 1024 GB. What qBittorrent transfers from then on is added.",
      },
      `${tracker.display_name} · ${WORDS.numbers.totals}`,
    ),
    form,
  );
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

function weights(board) {
  const credit = board.credit;
  if (!credit || !credit.accounts.length) return null;
  const saved = (board.controls || {}).weights || {};
  const lines = credit.accounts.map((line) => {
    const name = `weight:${line.account}`;
    const draft = `${name} value`;
    const stored = String(saved[line.account] ?? line.weight);
    const save = tag(
      "button",
      {
        type: "submit",
        class: "save",
        "aria-label": `Save the Weight of ${line.name}`,
        title: "Save",
      },
      "✓",
    );
    const form = numberForm(name, drafts.get(draft) ?? stored, save);
    const input = form.querySelector("input");
    input.setAttribute("aria-label", `Weight of ${line.name}`);
    input.dataset.focus = draft;
    const mark = () => form.classList.toggle("dirty", input.value !== stored);
    input.addEventListener("input", () => {
      drafts.set(draft, input.value);
      mark();
    });
    mark();
    return tag(
      "div",
      { class: "weight" },
      tag("span", { class: "who", title: line.name }, line.name),
      form,
    );
  });
  return tag(
    "figure",
    { class: "panel" },
    tag(
      "figcaption",
      {
        title: `A new Weight applies at the next pass, ${clock(Date.parse(credit.next_at) / 1000)}.`,
      },
      "Weights",
    ),
    tag("div", { class: "weights" }, ...lines),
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
    tag(
      "div",
      { class: "settings" },
      ...(board.trackers || []).map(totals),
      weights(board),
    ),
  );
}

function native(slug) {
  if (slug === "farm") return farmBlock(board.farm);
  if (slug === "night") return nightBlock(board.night);
  return null;
}
