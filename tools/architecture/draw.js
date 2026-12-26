const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFileSync } = require("child_process");
const { pathToFileURL } = require("url");
const ELK = require("elkjs");

function browser() {
  const found = [
    process.env.BROWSER,
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/usr/bin/google-chrome",
    "/usr/bin/microsoft-edge",
  ].find((p) => p && fs.existsSync(p));
  if (!found)
    throw new Error("No Chromium browser found: set BROWSER to its path");
  return found;
}

const C = {
  bg: "#12161c",
  card: "#1a1f27",
  line: "#2b323d",
  text: "#e6e9ef",
  muted: "#8a93a3",
};
const Z = {
  exposure: "#2dd4bf",
  accounts: "#7fb0ff",
  watch: "#e879f9",
  automation: "#fbbf24",
  vpn: "#22d3ee",
  farm: "#a78bfa",
  observation: "#34d399",
  deploy: "#94a3b8",
  storage: "#94a3b8",
};
const K = {
  access: "#2dd4bf",
  identity: "#7fb0ff",
  media: "#fbbf24",
  internet: "#22d3ee",
  care: "#34d399",
  deploy: "#c0c7d2",
};
const KN = {
  access: "people reach the apps",
  identity: "sign-in and Accounts",
  media: "Requests, downloads, imports",
  internet: "out to the internet",
  care: "watch over, settings, alerts",
  deploy: "deploy, back up, post",
};

const N = {
  friends: ["person", "Friends"],
  admin: ["person", "Admin"],
  ovh: ["outside", "OVH DNS"],
  trackers: ["outside", "Trackers and peers"],
  soulseek: ["outside", "Soulseek"],
  discord: ["outside", "Discord"],
  github: ["outside", "GitHub"],
  twitch: ["outside", "Twitch"],
  truenas: ["outside", "TrueNAS host"],
  docker: ["outside", "Docker engine"],
  caddy: ["card", "Caddy", "HTTPS, public and lan names"],
  authelia: ["card", "Authelia", "OpenID Connect"],
  lldap: ["card", "lldap", "Accounts and groups"],
  jellyfin: ["card", "Jellyfin", "movies, shows, music"],
  seerr: ["card", "Seerr", "Requests of the Friends"],
  aurral: ["card", "Aurral", "music discovery, playlists"],
  "aurral-guard": ["card", "Aurral guard", "playlist changes, owner only"],
  sagas: ["card", "Sagas", "watch orders of each Saga"],
  kavita: ["card", "Kavita", "books and manga"],
  "music-bot": ["card", "Music bot", "plays Aurral in a voice channel"],
  prowlarr: ["card", "Prowlarr", "indexers"],
  flaresolverr: ["card", "FlareSolverr", "Cloudflare challenges"],
  radarr: ["card", "Radarr", "movies"],
  sonarr: ["card", "Sonarr", "shows and anime"],
  recyclarr: ["card", "Recyclarr", "quality profiles, nightly"],
  lazylibrarian: ["card", "LazyLibrarian", "books and manga"],
  qbittorrent: ["card", "qBittorrent", "torrents"],
  slskd: ["card", "slskd", "Soulseek"],
  "cross-seed": ["card", "cross-seed", "matches torrents"],
  ratio: ["card", "ratio", "Seeding goals and Credit"],
  dashboard: ["card", "Dashboard", "status, buttons, Last night"],
  policy: ["card", "policy", "keeps every setting"],
  "uptime-kuma": ["card", "Uptime Kuma", "checks, set by AutoKuma"],
  beszel: ["card", "Beszel", "CPU, memory, disks"],
  dozzle: ["card", "Dozzle", "logs, read-only"],
  "admin-bot": ["card", "Admin bot", "grabs and deletions to approve"],
  ups: ["card", "UPS", "power, snapshots, scrubs"],
  "doco-cd": ["card", "doco-cd", "deploys main"],
  backup: ["card", "Backup", "appdata, every night"],
  "discord-posts": ["card", "discord-posts", "tutos, Patch notes, Arrivals"],
  "twitch-drops-miner": ["card", "Twitch Drops Miner", "earns the drops"],
  "twitch-drops-bot": ["card", "Twitch drops bot", "games to add to the miner"],
  torrents: ["store", "Torrents", "downloads and seeds"],
  library: ["store", "Library", "movies, shows, music, books"],
  appdata: ["store", "Appdata", "settings of the apps"],
  backups: ["store", "Backups", "30 nightly archives"],
  tools: [
    "chip",
    "Every other tool",
    "lan names, local network only",
    "observation",
  ],
  readers: ["chip", "policy and ratio", "read the Accounts", "observation"],
  cwatch: [
    "chip",
    "Watch and request",
    "Jellyfin, Seerr, Aurral, Kavita",
    "watch",
  ],
  cauto: [
    "chip",
    "Automation",
    "Prowlarr, Radarr, Sonarr, LazyLibrarian",
    "automation",
  ],
  cvpn: ["chip", "Gluetun VPN", "qBittorrent, slskd", "vpn"],
  cfarm: ["chip", "Farm", "cross-seed, ratio", "farm"],
  cevery: ["chip", "Every service", "apps, VPN, Farm", "observation"],
  capps: [
    "chip",
    "The apps",
    "Jellyfin, Seerr, Aurral, Kavita, the Arrs",
    "watch",
  ],
  cqbit: ["chip", "qBittorrent", "behind the VPN", "vpn"],
  cprowlarr: ["chip", "Prowlarr", "indexers", "automation"],
  cseerr: ["chip", "Seerr", "who asked for what", "watch"],
  clldap: ["chip", "lldap", "Accounts", "accounts"],
};

const G = {
  exposure: "Exposure",
  accounts: "Accounts",
  watch: "Watch and request",
  request: "Request",
  read: "Watch and read",
  automation: "Automation",
  vpn: "Gluetun VPN, kill switch",
  farm: "Farm",
  observation: "Watch over",
  deploy: "Deploy, back up and post",
  storage: "Storage",
};
const GC = { request: Z.watch, read: Z.watch };

const P = [
  {
    title: "1. Reach the apps and sign in",
    sub: "Caddy is the only door. The public apps sign the Friends in with Authelia or lldap.",
    groups: {
      exposure: ["caddy"],
      watch: ["jellyfin", "sagas", "seerr", "aurral-guard", "aurral", "kavita"],
      accounts: ["authelia", "lldap"],
    },
    nodes: ["friends", "admin", "ovh", "tools", "readers"],
    edges: [
      ["friends", "caddy", "HTTPS, public names", "access"],
      ["admin", "caddy", "lan names", "access"],
      ["caddy", "ovh", "DNS challenge, public IP", "internet"],
      ["caddy", "jellyfin", "", "access"],
      ["caddy", "sagas", "/sagas", "access"],
      ["sagas", "jellyfin", "Library", "access"],
      ["sagas", "seerr", "posters", "access"],
      ["caddy", "seerr", "", "access"],
      ["caddy", "aurral-guard", "playlist changes", "access"],
      ["aurral-guard", "aurral", "owner only", "access"],
      ["caddy", "aurral", "", "access"],
      ["caddy", "kavita", "", "access"],
      ["caddy", "authelia", "sign-in", "access"],
      ["caddy", "tools", "lan only", "access"],
      ["seerr", "jellyfin", "Jellyfin sign-in", "identity"],
      ["aurral", "authelia", "OpenID", "identity"],
      ["kavita", "authelia", "OpenID", "identity"],
      ["authelia", "lldap", "LDAP", "identity"],
      ["jellyfin", "lldap", "LDAP", "identity"],
      ["readers", "lldap", "API", "identity"],
    ],
  },
  {
    title: "2. From a Request to the Library",
    sub: "Every download leaves through the VPN. The apps import into the Library, which Jellyfin and Kavita only read.",
    groups: {
      request: ["seerr", "aurral", "music-bot"],
      automation: [
        "prowlarr",
        "flaresolverr",
        "radarr",
        "sonarr",
        "recyclarr",
        "lazylibrarian",
      ],
      vpn: ["qbittorrent", "slskd"],
      storage: ["torrents", "library"],
      read: ["jellyfin", "kavita"],
    },
    nodes: ["trackers", "soulseek"],
    edges: [
      ["seerr", "radarr", "Requests", "media"],
      ["seerr", "sonarr", "", "media"],
      ["music-bot", "aurral", "plays", "media"],
      ["prowlarr", "flaresolverr", "", "media"],
      ["prowlarr", "radarr", "indexers", "media"],
      ["prowlarr", "sonarr", "", "media"],
      ["prowlarr", "lazylibrarian", "", "media"],
      ["recyclarr", "radarr", "profiles", "media"],
      ["recyclarr", "sonarr", "", "media"],
      ["prowlarr", "trackers", "search", "internet"],
      ["radarr", "qbittorrent", "grab", "media"],
      ["sonarr", "qbittorrent", "", "media"],
      ["lazylibrarian", "qbittorrent", "", "media"],
      ["aurral", "slskd", "FLAC", "media"],
      ["qbittorrent", "trackers", "tunnel only", "internet"],
      ["slskd", "soulseek", "tunnel only", "internet"],
      ["qbittorrent", "torrents", "downloads", "media"],
      ["slskd", "torrents", "", "media"],
      ["radarr", "library", "import", "media"],
      ["sonarr", "library", "", "media"],
      ["lazylibrarian", "library", "", "media"],
      ["aurral", "library", "", "media"],
      ["library", "jellyfin", "read-only", "media"],
      ["library", "kavita", "", "media"],
    ],
  },
  {
    title: "3. Watch over",
    sub: "The Admin hears of any trouble on Discord.",
    groups: {
      observation: [
        "dashboard",
        "uptime-kuma",
        "policy",
        "beszel",
        "dozzle",
        "ups",
        "admin-bot",
      ],
    },
    nodes: [
      "cevery",
      "capps",
      "docker",
      "truenas",
      "library",
      "discord",
      "admin",
    ],
    edges: [
      ["dashboard", "cevery", "status, buttons", "care"],
      ["uptime-kuma", "cevery", "checks", "care"],
      ["policy", "capps", "settings", "care"],
      ["policy", "library", "shelves books", "care"],
      ["admin-bot", "capps", "approvals", "care"],
      ["dashboard", "docker", "socket proxy", "care"],
      ["uptime-kuma", "docker", "", "care"],
      ["dozzle", "docker", "logs", "care"],
      ["beszel", "truenas", "resources", "care"],
      ["ups", "truenas", "shutdown", "care"],
      ["dashboard", "discord", "alerts", "care"],
      ["uptime-kuma", "discord", "", "care"],
      ["policy", "discord", "", "care"],
      ["ups", "discord", "", "care"],
      ["admin-bot", "discord", "", "care"],
      ["discord", "admin", "push", "care"],
    ],
  },
  {
    title: "4. Farm",
    sub: "Keeps the torrents seeding and the Credit of each Friend.",
    groups: { farm: ["cross-seed", "ratio"] },
    nodes: ["cqbit", "cprowlarr", "cseerr", "clldap", "torrents", "trackers"],
    edges: [
      ["cross-seed", "cprowlarr", "searches", "media"],
      ["cross-seed", "cqbit", "adds matches", "media"],
      ["cross-seed", "torrents", "reads", "media"],
      ["ratio", "cqbit", "move, clean", "media"],
      ["ratio", "cseerr", "who asked", "media"],
      ["ratio", "clldap", "Accounts", "identity"],
      ["ratio", "torrents", "", "media"],
      ["ratio", "trackers", "via the VPN", "internet"],
    ],
  },
  {
    title: "5. Deploy, back up and post",
    sub: "The NAS runs what main says.",
    groups: {
      deploy: [
        "doco-cd",
        "backup",
        "discord-posts",
        "music-bot",
        "twitch-drops-bot",
        "twitch-drops-miner",
      ],
    },
    nodes: [
      "admin",
      "github",
      "docker",
      "appdata",
      "backups",
      "discord",
      "twitch",
    ],
    edges: [
      ["admin", "github", "merges", "deploy"],
      ["doco-cd", "github", "pulls main", "deploy"],
      ["doco-cd", "docker", "deploys", "deploy"],
      ["backup", "appdata", "reads", "deploy"],
      ["backup", "backups", "archives", "deploy"],
      ["backup", "discord", "alerts", "deploy"],
      ["discord-posts", "discord", "posts", "deploy"],
      ["music-bot", "discord", "voice", "deploy"],
      ["twitch-drops-bot", "discord", "", "deploy"],
      ["twitch-drops-bot", "twitch-drops-miner", "games", "deploy"],
      ["twitch-drops-miner", "twitch", "drops", "deploy"],
    ],
  },
];

const size = (k) =>
  ({
    person: [120, 140],
    outside: [210, 56],
    card: [250, 62],
    store: [250, 66],
    chip: [290, 62],
  })[k];
const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;");

function graphOf(p) {
  const byTarget = {};
  p.edges.forEach(([, t, label, kind], i) => {
    if (!label) return;
    (byTarget[t] = byTarget[t] || []).push([i, label, kind]);
  });
  p.text = p.edges.map(() => "");
  p.mixed = p.edges.map(() => false);
  for (const list of Object.values(byTarget)) {
    const texts = [...new Set(list.map(([, l]) => l))];
    p.text[list[0][0]] = texts.join(", ");
    p.mixed[list[0][0]] = new Set(list.map(([, , k]) => k)).size > 1;
  }
  const inG = {};
  for (const [g, ids] of Object.entries(p.groups))
    for (const id of ids) inG[id] = g;
  const leaf = (id) => {
    const [w, h] = size(N[id][0]);
    return { id, width: w, height: h };
  };
  return {
    inG,
    g: {
      id: "root",
      layoutOptions: {
        "elk.algorithm": "layered",
        "elk.direction": "RIGHT",
        "elk.hierarchyHandling": "INCLUDE_CHILDREN",
        "elk.edgeRouting": "ORTHOGONAL",
        "elk.layered.spacing.nodeNodeBetweenLayers": "110",
        "elk.spacing.nodeNode": "34",
        "elk.spacing.edgeEdge": "16",
        "elk.spacing.edgeNode": "26",
        "elk.layered.spacing.edgeEdgeBetweenLayers": "16",
        "elk.layered.spacing.edgeNodeBetweenLayers": "26",
        "elk.edgeLabels.inline": "true",
        "elk.layered.nodePlacement.strategy": "NETWORK_SIMPLEX",
        "elk.layered.thoroughness": "60",
        "elk.layered.mergeEdges": "true",
        "elk.layered.mergeHierarchyEdges": "true",
        "elk.padding": "[top=0,left=0,bottom=0,right=0]",
      },
      children: [
        ...p.nodes.map(leaf),
        ...Object.entries(p.groups).map(([g, ids]) => ({
          id: g,
          layoutOptions: {
            "elk.padding": "[top=56,left=24,bottom=24,right=24]",
            "elk.spacing.nodeNode": "22",
          },
          children: ids.map(leaf),
        })),
      ],
      edges: p.edges.map(([s, t], i, _a, label = p.text[i]) => ({
        id: `e${i}`,
        sources: [s],
        targets: [t],
        labels: label
          ? [
              {
                layoutOptions: { "elk.edgeLabels.placement": "HEAD" },
                text: label,
                width: Math.round(label.length * 7.4 + 24),
                height: 24,
              },
            ]
          : [],
      })),
    },
  };
}

function rounded(pts) {
  const r = 12;
  let d = `M${pts[0][0]},${pts[0][1]}`;
  for (let i = 1; i < pts.length - 1; i++) {
    const [px, py] = pts[i - 1];
    const [x, y] = pts[i];
    const [nx, ny] = pts[i + 1];
    const l1 = Math.hypot(x - px, y - py) || 1;
    const l2 = Math.hypot(nx - x, ny - y) || 1;
    const q = Math.min(r, l1 / 2, l2 / 2);
    d += ` L${x - ((x - px) / l1) * q},${y - ((y - py) / l1) * q} Q${x},${y} ${x + ((nx - x) / l2) * q},${y + ((ny - y) / l2) * q}`;
  }
  const l = pts[pts.length - 1];
  return `${d} L${l[0]},${l[1]}`;
}

function draw(p, laid, inG) {
  const abs = { root: [0, 0] };
  const pos = {};
  const walk = (n, ox, oy) => {
    for (const c of n.children || []) {
      const x = ox + c.x;
      const y = oy + c.y;
      abs[c.id] = [x, y];
      pos[c.id] = { x, y, w: c.width, h: c.height };
      walk(c, x, y);
    }
  };
  walk(laid, 0, 0);
  const zs = [];
  const ns = [];
  const ls = [];
  const ps = [];
  for (const [g] of Object.entries(p.groups)) {
    const q = pos[g];
    const col = GC[g] || Z[g];
    zs.push(
      `<rect x="${q.x}" y="${q.y}" width="${q.w}" height="${q.h}" rx="18" fill="${col}" fill-opacity="0.055" stroke="${col}" stroke-opacity="0.5" stroke-width="1.5"/>`,
      `<text x="${q.x + 24}" y="${q.y + 34}" fill="${col}" font-size="14" font-weight="600" letter-spacing="1.8">${esc(G[g].toUpperCase())}</text>`,
    );
  }
  for (const id of [...p.nodes, ...Object.values(p.groups).flat()]) {
    const q = pos[id];
    const [kind, title, sub, own] = N[id];
    const col = Z[own] || GC[inG[id]] || Z[inG[id]];
    if (kind === "card" || kind === "chip") {
      const fill = kind === "chip" ? col : null;
      ns.push(
        `<rect x="${q.x}" y="${q.y}" width="${q.w}" height="${q.h}" rx="10" fill="${C.card}" stroke="${fill || C.line}" ${fill ? `stroke-opacity="0.7" stroke-dasharray="6 4"` : ""} filter="url(#lift)"/>`,
        `<rect x="${q.x}" y="${q.y + 14}" width="4" height="${q.h - 28}" rx="2" fill="${col}"/>`,
        `<text x="${q.x + 20}" y="${q.y + 27}" fill="${C.text}" font-size="17" font-weight="600">${esc(title)}</text>`,
        `<text x="${q.x + 20}" y="${q.y + 48}" fill="${C.muted}" font-size="13">${esc(sub)}</text>`,
      );
    } else if (kind === "store") {
      const ry = 9;
      ns.push(
        `<path d="M${q.x},${q.y + ry} v${q.h - ry * 2} a${q.w / 2},${ry} 0 0 0 ${q.w},0 v-${q.h - ry * 2}" fill="${C.card}" stroke="${Z.storage}" stroke-opacity="0.55"/>`,
        `<ellipse cx="${q.x + q.w / 2}" cy="${q.y + ry}" rx="${q.w / 2}" ry="${ry}" fill="#232a35" stroke="${Z.storage}" stroke-opacity="0.8"/>`,
        `<text x="${q.x + 18}" y="${q.y + 40}" fill="${C.text}" font-size="16" font-weight="600">${esc(title)}</text>`,
        `<text x="${q.x + 18}" y="${q.y + 58}" fill="${C.muted}" font-size="12.5">${esc(sub)}</text>`,
      );
    } else if (kind === "outside") {
      const k = 16;
      const cy = q.y + q.h / 2;
      ns.push(
        `<polygon points="${q.x + k},${q.y} ${q.x + q.w - k},${q.y} ${q.x + q.w},${cy} ${q.x + q.w - k},${q.y + q.h} ${q.x + k},${q.y + q.h} ${q.x},${cy}" fill="${C.bg}" stroke="#94a3b8" stroke-width="1.5" stroke-dasharray="5 4"/>`,
        `<text x="${q.x + q.w / 2}" y="${cy + 6}" fill="${C.text}" font-size="16" font-weight="600" text-anchor="middle">${esc(title)}</text>`,
      );
    } else {
      const cx = q.x + q.w / 2;
      const cy = q.y + 54;
      ns.push(
        `<circle cx="${cx}" cy="${cy}" r="50" fill="#7fb0ff" fill-opacity="0.12" stroke="#7fb0ff" stroke-width="1.5"/>`,
        `<circle cx="${cx}" cy="${cy - 13}" r="12" fill="#7fb0ff"/>`,
        `<path d="M${cx - 22},${cy + 24} a22,18 0 0 1 44,0 z" fill="#7fb0ff"/>`,
        `<text x="${cx}" y="${q.y + q.h - 4}" fill="${C.text}" font-size="18" font-weight="600" text-anchor="middle">${esc(title)}</text>`,
      );
    }
  }
  const all = [];
  const collect = (n) => {
    for (const e of n.edges || []) all.push(e);
    for (const c of n.children || []) collect(c);
  };
  collect(laid);
  for (const e of all) {
    const kind = p.edges[Number(e.id.slice(1))][3];
    const col = K[kind];
    const [ox, oy] = abs[e.container || "root"];
    for (const s of e.sections || []) {
      const pts = [s.startPoint, ...(s.bendPoints || []), s.endPoint].map(
        (q) => [q.x + ox, q.y + oy],
      );
      ls.push(
        `<path d="${rounded(pts)}" fill="none" stroke="${col}" stroke-opacity="0.8" stroke-width="2" marker-end="url(#a-${kind})"/>`,
      );
    }
    for (const l of e.labels || []) {
      const x = l.x + ox;
      const y = l.y + oy;
      ps.push(
        `<rect x="${x}" y="${y}" width="${l.width}" height="${l.height}" rx="${l.height / 2}" fill="${C.bg}" stroke="${p.mixed[Number(e.id.slice(1))] ? C.muted : col}" stroke-opacity="0.7"/>`,
        `<text x="${x + l.width / 2}" y="${y + 16.5}" fill="${C.text}" font-size="13" text-anchor="middle">${esc(l.text)}</text>`,
      );
    }
  }
  return {
    w: laid.width,
    h: laid.height,
    body: [...zs, ...ls, ...ns, ...ps].join("\n"),
  };
}

(async () => {
  const elk = new ELK();
  const done = [];
  for (const p of P) {
    const { g, inG } = graphOf(p);
    const laid = await elk.layout(g);
    done.push({ p, ...draw(p, laid, inG) });
  }
  const M = 70;
  const head = 96;
  const gap = 90;
  const row = done.slice(2);
  const W = Math.ceil(
    Math.max(
      done[0].w,
      done[1].w,
      row.reduce((a, d) => a + d.w, 0) + gap * (row.length - 1),
    ) +
      M * 2,
  );
  let y = 190;
  const parts = [];
  const place = (d, x, y) => {
    parts.push(
      `<text x="${x}" y="${y + 30}" fill="${C.text}" font-size="26" font-weight="600">${esc(d.p.title)}</text>`,
      `<text x="${x}" y="${y + 60}" fill="${C.muted}" font-size="16">${esc(d.p.sub)}</text>`,
      `<g transform="translate(${x},${y + head})">${d.body}</g>`,
    );
  };
  const rule = (y) =>
    parts.push(
      `<line x1="${M}" y1="${y}" x2="${W - M}" y2="${y}" stroke="${C.line}" stroke-width="1.5"/>`,
    );
  place(done[0], M + (W - 2 * M - done[0].w) / 2, y);
  y += head + done[0].h + 60;
  rule(y);
  y += 50;
  place(done[1], M + (W - 2 * M - done[1].w) / 2, y);
  y += head + done[1].h + 60;
  rule(y);
  y += 50;
  const free =
    (W - 2 * M - row.reduce((a, d) => a + d.w, 0)) / (row.length - 1);
  let rx = M;
  for (const d of row) {
    place(d, rx, y);
    rx += d.w + free;
  }
  y += head + Math.max(...row.map((d) => d.h)) + 70;
  const legend = [];
  let lx = M;
  for (const [kind, col] of Object.entries(K)) {
    legend.push(
      `<line x1="${lx}" y1="${y}" x2="${lx + 36}" y2="${y}" stroke="${col}" stroke-width="2.5" marker-end="url(#a-${kind})"/>`,
      `<text x="${lx + 48}" y="${y + 5}" fill="${C.muted}" font-size="15">${esc(KN[kind])}</text>`,
    );
    lx += 80 + KN[kind].length * 7.8;
  }
  legend.push(
    `<text x="${W - M}" y="${y + 5}" fill="${C.muted}" font-size="15" text-anchor="end">Dashed hexagons are outside the NAS. Dashed cards stand for a whole zone.</text>`,
  );
  const H = Math.ceil(y + 60);
  const markers = Object.entries(K)
    .map(
      ([kind, col]) =>
        `<marker id="a-${kind}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,1 L9,5 L0,9 z" fill="${col}"/></marker>`,
    )
    .join("");
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" font-family="IBM Plex Sans, ui-sans-serif, system-ui, sans-serif">
<defs>${markers}
<filter id="lift" x="-10%" y="-20%" width="120%" height="160%"><feDropShadow dx="0" dy="3" stdDeviation="5" flood-color="#000" flood-opacity="0.35"/></filter>
<radialGradient id="glow" cx="20%" cy="0%" r="110%"><stop offset="0" stop-color="#1b2330"/><stop offset="1" stop-color="${C.bg}"/></radialGradient>
</defs>
<rect width="${W}" height="${H}" fill="url(#glow)"/>
<text x="${M}" y="88" fill="${C.text}" font-size="44" font-weight="600">Jellynas</text>
<text x="${M}" y="126" fill="${C.muted}" font-size="19">Every service of the NAS and every link between them, in five views</text>
${parts.join("\n")}
${legend.join("\n")}
</svg>`;
  const repo = path.resolve(__dirname, "../..");
  const font =
    pathToFileURL(path.join(repo, "services/dashboard/web")).href + "/";
  const page = path.join(
    fs.mkdtempSync(path.join(os.tmpdir(), "architecture-")),
    "architecture.html",
  );
  fs.writeFileSync(
    page,
    `<!DOCTYPE html><html><head><meta charset="utf-8"><style>
@font-face { font-family: "IBM Plex Sans"; font-weight: 400; src: url("${font}plex-sans-regular.woff2") format("woff2"); }
@font-face { font-family: "IBM Plex Sans"; font-weight: 600; src: url("${font}plex-sans-semibold.woff2") format("woff2"); }
html, body { margin: 0; background: ${C.bg}; } svg { display: block; }
</style></head><body>${svg}</body></html>`,
  );
  const png = path.join(repo, "docs/architecture.png");
  execFileSync(
    browser(),
    [
      "--headless=new",
      "--disable-gpu",
      "--hide-scrollbars",
      "--force-device-scale-factor=1.5",
      `--window-size=${W},${H}`,
      `--screenshot=${png}`,
      pathToFileURL(page).href,
    ],
    { stdio: "ignore" },
  );
  fs.rmSync(path.dirname(page), { recursive: true });
  console.log(`${path.relative(repo, png)}: ${W}x${H}`);
})();
