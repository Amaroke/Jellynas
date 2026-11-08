import datetime
import email.utils
import html
import http.cookiejar
import http.server
import json
import math
import os
import re
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid
import xml.etree.ElementTree as ET

GB = 1024**3
DAY = 86400
WEEK = 7 * DAY
FARM = "farm"
CATEGORIES = {
    "movies": "/data/torrents/movies",
    "shows": "/data/torrents/shows",
    "music": "/data/torrents/music",
    "books": "/data/torrents/books",
    FARM: "/data/torrents/farm",
}
LEGACY = {
    "ratio": FARM,
    "zen": FARM,
    "cross-seed-link": FARM,
    "radarr": "movies",
    "tv-sonarr": "shows",
    "lidarr": "music",
    "lazylibrarian": "books",
}
PUBLIC = "public"
SEEDING = ("uploading", "stalledUP", "queuedUP", "forcedUP")
SHARE_LIMITS = ("max_ratio_enabled", "max_seeding_time_enabled", "max_inactive_seeding_time_enabled")
SEEDING_STEPS = ((180, 0.5), (90, 0.35), (30, 0.25), (7, 0.1))
RARE_STEP = 0.25
BEST_NOTE = 1 + SEEDING_STEPS[0][1] + RARE_STEP
GOOD_NOTE = 0.625
SEED_STEPS = (100, 150, 200, 250, 300)
HISTORY_DAYS = 30
SOURCES = {
    "paid": "paid grab",
    "twin": "Twin",
    "freeleech": "freeleech",
    "cross-seed": "cross-seed of the Library",
    "library": "Library download",
    "zen-hunt": "Zen hunt",
    "volume-hunt": "Volume hunt",
    "unknown": "unknown",
}
FILMS = "Films & Vidéos"
QUEST_CATEGORIES = {
    FILMS: "102000,102010,102030,102050,102060,102070,102080,102090,105000,105060,105070,105080",
    "Ebook": "107000,107010,107020,107030",
    "Audio": "103000,103010,103030,103050",
    "Emulation": "101000,101030,101040,101080,101090",
    "Imprimante 3D": "108010",
}
ANIME = "102060,105070"
KINDS = {"movies": FILMS, "shows": FILMS, "music": "Audio", "books": "Ebook"}
TORZNAB = "{http://torznab.com/schemas/2015/feed}attr"


class QBittorrent:
    def __init__(self, url, username, password):
        self.url = url.rstrip("/")
        self.username = username
        self.password = password
        self.opener = None

    def torrents(self):
        return json.loads(self.send("/api/v2/torrents/info"))

    def add(self, torrent, category, save_path=None):
        boundary = uuid.uuid4().hex
        fields = {"category": category}
        if save_path:
            fields.update({"savepath": save_path, "autoTMM": "false", "stopped": "true"})
        body = b"".join(
            [
                *(
                    f'--{boundary}\r\nContent-Disposition: form-data; name="{name}"\r\n\r\n{value}\r\n'.encode()
                    for name, value in fields.items()
                ),
                f'--{boundary}\r\nContent-Disposition: form-data; name="torrents"; filename="grab.torrent"\r\n'
                "Content-Type: application/x-bittorrent\r\n\r\n".encode()
                + torrent
                + b"\r\n",
                f"--{boundary}--\r\n".encode(),
            ]
        )
        answer = self.send("/api/v2/torrents/add", body, f"multipart/form-data; boundary={boundary}")
        if answer.decode(errors="replace").strip() == "Fails.":
            raise RuntimeError("qBittorrent refused the torrent file")

    def delete(self, hashes, delete_files=True):
        self.post("/api/v2/torrents/delete", {"hashes": "|".join(hashes), "deleteFiles": str(delete_files).lower()})

    def files(self, infohash):
        return json.loads(self.send(f"/api/v2/torrents/files?hash={infohash}"))

    def match_files(self, infohash, wanted):
        files = []
        for _ in range(10):
            files = self.files(infohash)
            if files:
                break
            time.sleep(1)
        if not files:
            raise RuntimeError("qBittorrent has not read the torrent file yet")
        names = {}
        for f in wanted:
            names.setdefault(f["size"], []).append(f["name"])
        for f in files:
            name = names[f["size"]].pop(0)
            if f["name"] != name:
                self.post("/api/v2/torrents/renameFile", {"hash": infohash, "oldPath": f["name"], "newPath": name})
        self.post("/api/v2/torrents/recheck", {"hashes": infohash})

    def start(self, hashes):
        self.post("/api/v2/torrents/start", {"hashes": "|".join(hashes)})

    def set_category(self, hashes, category):
        self.post("/api/v2/torrents/setCategory", {"hashes": "|".join(hashes), "category": category})

    def categories(self):
        return json.loads(self.send("/api/v2/torrents/categories"))

    def create_category(self, name, path):
        self.post("/api/v2/torrents/createCategory", {"category": name, "savePath": path})

    def remove_categories(self, names):
        self.post("/api/v2/torrents/removeCategories", {"categories": "\n".join(names)})

    def add_tags(self, hashes, tag):
        self.post("/api/v2/torrents/addTags", {"hashes": "|".join(hashes), "tags": tag})

    def keep_in_place(self, hashes):
        self.post("/api/v2/torrents/setAutoManagement", {"hashes": "|".join(hashes), "enable": "false"})

    def reset_share_limits(self, hashes):
        self.post("/api/v2/torrents/setShareLimits", {
            "hashes": "|".join(hashes), "ratioLimit": -2, "seedingTimeLimit": -2, "inactiveSeedingTimeLimit": -2,
            "shareLimitAction": "Default", "shareLimitsMode": "Default",
        })

    def preferences(self):
        return json.loads(self.send("/api/v2/app/preferences"))

    def set_preferences(self, preferences):
        self.post("/api/v2/app/setPreferences", {"json": json.dumps(preferences)})

    def post(self, path, fields):
        return self.send(path, urllib.parse.urlencode(fields).encode(), "application/x-www-form-urlencoded")

    def send(self, path, body=None, content_type=None):
        if self.opener is None:
            self.login()
        try:
            return self.open(path, body, content_type)
        except urllib.error.HTTPError as error:
            if error.code != 403:
                raise
        self.login()
        return self.open(path, body, content_type)

    def open(self, path, body, content_type):
        headers = {"Content-Type": content_type} if content_type else {}
        request = urllib.request.Request(f"{self.url}{path}", data=body, headers=headers)
        with self.opener.open(request, timeout=30) as response:
            return response.read()

    def login(self):
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
        body = urllib.parse.urlencode({"username": self.username, "password": self.password}).encode()
        try:
            with self.opener.open(f"{self.url}/api/v2/auth/login", data=body, timeout=30) as response:
                accepted = response.status == 204 or response.read().decode().strip() == "Ok."
        except urllib.error.HTTPError as error:
            if error.code not in (401, 403):
                raise
            accepted = False
        if not accepted:
            self.opener = None
            raise RuntimeError("qBittorrent refused the login, check QBITTORRENT_USER and QBITTORRENT_PASSWORD")


class Throttled(Exception):
    def __init__(self, retry_after):
        super().__init__(f"Prowlarr asks to wait {retry_after} seconds")
        self.retry_after = retry_after


def wait_of(header):
    return max(int(header), 60) if header and header.strip().isdigit() else 3600


class Prowlarr:
    def __init__(self, url, api_key, tracker_seeders_in_peers, spacing=2):
        self.url = url.rstrip("/")
        self.api_key = api_key
        self.tracker_seeders_in_peers = tracker_seeders_in_peers
        self.spacing = spacing
        self.last = 0

    def newest(self, indexer, now):
        fields = {"t": "search", "cat": "2000,5000", "limit": 100}
        return self.query(indexer, fields, now, self.tracker_seeders_in_peers)

    def category(self, indexer, cats, now):
        return self.query(indexer, {"t": "search", "cat": cats, "limit": 100}, now, self.tracker_seeders_in_peers)

    def search(self, indexer, title, now):
        return self.query(indexer, {"t": "search", "q": re.sub(r"[._]+", " ", title), "limit": 100}, now, 1)

    def torrent(self, release):
        page = re.search(r"nyaa\.si/view/(\d+)", release["page"])
        link = f"https://nyaa.si/download/{page.group(1)}.torrent" if page else release["link"]
        return self.open(urllib.request.Request(link, headers={"User-Agent": "Mozilla/5.0 (compatible; jellynas-ratio)"}))

    def query(self, indexer, fields, now, seeders_in_peers):
        query = urllib.parse.urlencode({**fields, "apikey": self.api_key})
        return parse_torznab(self.open(urllib.request.Request(f"{self.url}/{indexer}/api?{query}")), now, seeders_in_peers)

    def hold(self, indexer, paused, profile_name, restore=None):
        profiles = self.api("/appprofile")
        held = next((p for p in profiles if p["name"] == profile_name), None)
        if held is None:
            if not paused:
                return None
            held = self.api("/appprofile", "POST", {
                "name": profile_name,
                "enableRss": False,
                "enableAutomaticSearch": False,
                "enableInteractiveSearch": False,
                "minimumSeeders": 1,
            })
        definition = self.api(f"/indexer/{indexer}")
        before = definition["appProfileId"]
        if paused == (before == held["id"]):
            return None
        if paused:
            definition["appProfileId"] = held["id"]
        else:
            others = [p["id"] for p in profiles if p["id"] != held["id"]]
            if not others:
                raise RuntimeError(f"Prowlarr has no sync profile other than {profile_name}")
            definition["appProfileId"] = restore if restore in others else others[0]
        self.api(f"/indexer/{indexer}", "PUT", definition)
        return before

    def api(self, path, method="GET", body=None):
        request = urllib.request.Request(
            f"{self.url}/api/v1{path}",
            data=None if body is None else json.dumps(body).encode(),
            headers={"X-Api-Key": self.api_key, "Content-Type": "application/json"},
            method=method,
        )
        return json.loads(self.open(request))

    def open(self, request):
        if not request.full_url.startswith(self.url):
            with urllib.request.urlopen(request, timeout=60) as response:
                return response.read()
        wait = self.last + self.spacing - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                return response.read()
        except urllib.error.HTTPError as error:
            if error.code == 429:
                raise Throttled(wait_of(error.headers.get("Retry-After"))) from error
            raise
        finally:
            self.last = time.monotonic()


class ALPHA:
    def __init__(self, api_key, url="https://alpha.example/api/user/profile"):
        self.api_key = api_key
        self.url = url

    def account(self):
        if not self.api_key:
            raise RuntimeError("ALPHA_PROFILE_API_KEY is empty")
        request = urllib.request.Request(
            self.url, headers={"Authorization": f"Bearer {self.api_key}", "User-Agent": "jellynas-ratio"}
        )
        with urllib.request.urlopen(request, timeout=30) as response:
            profile = json.load(response)
        return {
            "uploaded": profile["transfer"]["uploaded"]["total"],
            "downloaded": profile["transfer"]["downloaded"]["total"],
            "zen": profile["zen"]["balance"],
            "earned": profile["zen"].get("totalEarned"),
        }


def parse_torznab(xml_bytes, now, seeders_in_peers=1):
    releases = []
    for item in ET.fromstring(xml_bytes).iter("item"):
        attrs = {a.get("name"): a.get("value") for a in item.iter(TORZNAB)}
        try:
            published = email.utils.parsedate_to_datetime(item.findtext("pubDate")).timestamp()
        except (TypeError, ValueError):
            continue
        if not attrs.get("infohash") or not item.findtext("link"):
            continue
        seeders = int(attrs.get("seeders") or 0)
        peers = int(attrs.get("peers") or 0)
        releases.append(
            {
                "infohash": attrs["infohash"].lower(),
                "title": item.findtext("title"),
                "link": item.findtext("link"),
                "page": item.findtext("comments") or item.findtext("guid") or "",
                "size": int(item.findtext("size") or 0),
                "seeders": seeders,
                "leechers": max(peers - seeders_in_peers * seeders, 0),
                "age_hours": (now - published) / 3600,
                "free": attrs.get("downloadvolumefactor") == "0",
            }
        )
    return releases


def bdecode(data, start=0):
    kind = data[start:start + 1]
    if kind == b"i":
        end = data.index(b"e", start)
        return int(data[start + 1:end]), end + 1
    if kind in (b"l", b"d"):
        items, position = [], start + 1
        while data[position:position + 1] != b"e":
            item, position = bdecode(data, position)
            items.append(item)
        value = items if kind == b"l" else dict(zip(items[::2], items[1::2]))
        return value, position + 1
    colon = data.index(b":", start)
    length = int(data[start:colon])
    return data[colon + 1:colon + 1 + length], colon + 1 + length


def file_lengths(torrent):
    info = bdecode(torrent)[0][b"info"]
    if b"files" in info:
        return sorted(f[b"length"] for f in info[b"files"])
    return [info[b"length"]]


def rare_limit(size):
    if size < GB:
        return 24
    if size <= 100 * GB:
        return 50
    return 199


def is_rare(size, seeders):
    return seeders <= rare_limit(size)


def pick_free(releases, known, max_size):
    free = [r for r in releases if r["free"] and r["infohash"] not in known and r["seeders"] >= 1 and r["size"] <= max_size]
    return sorted(free, key=lambda r: -r["leechers"])


def cost_of(release):
    return 0 if release["free"] else release["size"]


def pick_small(releases, known, max_size):
    small = [
        r
        for r in releases
        if r["infohash"] not in known
        and r["size"] <= max_size
        and r["seeders"] >= 1
        and is_rare(r["size"], r["seeders"])
    ]
    return sorted(small, key=lambda r: (cost_of(r), r["size"], r["seeders"]))


def note_of(t):
    days = t["seeding_time"] / DAY
    note = 1 + next((step for at, step in SEEDING_STEPS if days >= at), 0)
    if is_rare(t["size"], t["num_complete"]):
        note += RARE_STEP
    return note


def nightly_zen(t):
    size = t["size"] / 1e9
    weight = (0.25 + size) / 4.25
    return note_of(t) * (weight if size <= 4 else math.sqrt(weight)) / 7


def zen_per_gb(t):
    return nightly_zen(t) / max(t["size"] / GB, 0.001)


def size_of(torrents, category):
    return sum(t["size"] for t in torrents.values() if t["category"] == category)


def load_state(path):
    try:
        with open(path, encoding="utf-8") as file:
            state = json.load(file)
    except FileNotFoundError:
        state = {}
    return {
        "transfers": state.get("transfers", {}),
        "hunted": state.get("hunted", {}),
        "twins": state.get("twins", {}),
        "free": state.get("free", {}),
        "checked": state.get("checked", {}),
        "paused": state.get("paused", False),
        "sources": state.get("sources", {}),
        "history": state.get("history", {}),
        "zen": state.get("zen", {}),
        "report": state.get("report", {}),
        "account": state.get("account", []),
        "held": state.get("held"),
        "backoff_until": state.get("backoff_until", 0),
        "stuck": state.get("stuck", {}),
        "restore": state.get("restore", {}),
        "kinds": state.get("kinds", {}),
        "hunt_at": state.get("hunt_at", {}),
        "daily": state.get("daily", []),
    }


def save_state(path, state):
    temporary = f"{path}.tmp"
    with open(temporary, "w", encoding="utf-8") as file:
        json.dump(state, file)
    os.replace(temporary, path)


def prepare(qbt, settings):
    categories = qbt.categories()
    for name, path in CATEGORIES.items():
        if name not in categories:
            qbt.create_category(name, path)
    preferences = qbt.preferences()
    limits = {key: False for key in SHARE_LIMITS if preferences.get(key)}
    if limits:
        qbt.set_preferences(limits)
        print("qBittorrent no longer stops torrents at its global share limits, ratio removes them")
    if not settings["cross_seed_key"]:
        return
    hook = (
        "curl -XPOST http://cross-seed:2468/api/webhook "
        f'-H "X-Api-Key: {settings["cross_seed_key"]}" -d "infoHash=%I" -d "includeSingleEpisodes=true"'
    )
    if not preferences.get("autorun_enabled") or preferences.get("autorun_program") != hook:
        qbt.set_preferences({"autorun_enabled": True, "autorun_program": hook})
        print("qBittorrent now tells cross-seed about every finished torrent")


def is_alpha(state, settings, t):
    return t["hash"] in state["transfers"] or settings["tracker"] in t["tracker"].lower()


def is_public(state, settings, t):
    return bool(t["tracker"]) and not t.get("private") and not is_alpha(state, settings, t)


def is_owned(t):
    return t["category"] in CATEGORIES or t["category"] in LEGACY


def is_library(settings, category):
    return category in settings["library_categories"] or LEGACY.get(category) in settings["library_categories"]


def is_seeding(t):
    return t["progress"] >= 1 and t["state"] in SEEDING


def twin_copies(state):
    return {entry[0] for entry in state["twins"].values()}


def source_of(state, settings, copies, t):
    if t is None:
        return "unknown"
    if t["hash"] in copies:
        return "twin"
    if t["hash"] in state["free"]:
        return "freeleech"
    if t["category"] == "ratio":
        return "paid"
    if t["category"] in ("cross-seed-link", FARM):
        return "cross-seed"
    if is_library(settings, t["category"]):
        return "library"
    if t["category"] == "zen":
        return "zen-hunt"
    return "unknown"


def record_sources(state, torrents, settings):
    copies = twin_copies(state)
    for infohash in state["transfers"]:
        if infohash not in state["sources"]:
            state["sources"][infohash] = source_of(state, settings, copies, torrents.get(infohash))
    for infohash in list(state["sources"]):
        if infohash not in state["transfers"] and infohash not in torrents and infohash not in copies:
            del state["sources"][infohash]


def record_history(state, torrents, fresh, now):
    for infohash, (downloaded, uploaded) in state["transfers"].items():
        t = torrents.get(infohash)
        samples = state["history"].get(infohash, [])
        restarted = t is not None and samples and (downloaded < samples[-1][1] or uploaded < samples[-1][2])
        if infohash in fresh or restarted:
            state["history"][infohash] = [[t["added_on"], 0, 0]]
        samples = state["history"].setdefault(infohash, [])
        if t is not None and (not samples or now - samples[-1][0] >= DAY):
            samples.append([now, downloaded, uploaded])
        if t is None and samples and samples[-1][1:] != [downloaded, uploaded]:
            samples.append([now, downloaded, uploaded])
        samples[:] = [s for s in samples if s[0] >= now - WEEK]
        if not samples:
            del state["history"][infohash]


def record_zen(state, torrents):
    for infohash in state["transfers"]:
        t = torrents.get(infohash)
        if t is None:
            continue
        seeding = t["seeding_time"]
        entry = state["zen"].get(infohash)
        if entry is None:
            if t["category"] == FARM:
                state["zen"][infohash] = [seeding, 0]
            continue
        if t["category"] == FARM:
            entry[1] += seeding - entry[0] if seeding >= entry[0] else seeding
        entry[0] = seeding


def record(state, torrents, settings, now):
    fresh = set()
    for t in torrents.values():
        if t["hash"] in state["transfers"] or settings["tracker"] in t["tracker"].lower():
            if t["hash"] not in state["transfers"]:
                fresh.add(t["hash"])
            downloaded = 0 if t["hash"] in state["free"] else t["downloaded"]
            state["transfers"][t["hash"]] = [downloaded, t["uploaded"]]
    for infohash in [h for h, (at, _) in state["hunted"].items() if at < now - DAY]:
        del state["hunted"][infohash]
    for infohash in [h for h in state["free"] if h not in torrents and h in state["transfers"]]:
        del state["free"][infohash]
    for infohash in [h for h, at in state["checked"].items() if at < now - 2 * DAY]:
        del state["checked"][infohash]
    record_sources(state, torrents, settings)
    record_kinds(state, torrents, settings)
    record_history(state, torrents, fresh, now)
    record_zen(state, torrents)


def record_kinds(state, torrents, settings):
    for t in torrents.values():
        kind = KINDS.get(LEGACY.get(t["category"], t["category"]))
        if kind and t["hash"] not in state["kinds"] and is_alpha(state, settings, t):
            state["kinds"][t["hash"]] = kind
    copies = twin_copies(state)
    for infohash in [h for h in state["kinds"] if h not in torrents and h not in copies]:
        del state["kinds"][infohash]


def gigabytes(size):
    return round(size / GB, 2)


def share(uploaded, downloaded):
    return round(uploaded / downloaded, 2) if downloaded else None


def ledger_lines(state):
    for infohash, (downloaded, uploaded) in state["transfers"].items():
        samples = state["history"].get(infohash)
        _, downloaded_before, uploaded_before = samples[0] if samples else [0, downloaded, uploaded]
        zen = state["zen"].get(infohash, [0, 0])[1]
        source = state["sources"].get(infohash)
        source = source if source in SOURCES else "unknown"
        yield source, [1, downloaded, uploaded, downloaded - downloaded_before, uploaded - uploaded_before, zen]


def figures_by_source(state):
    totals = {}
    for source, line in ledger_lines(state):
        totals[source] = [a + b for a, b in zip(totals.get(source, [0] * len(line)), line)]
    figures = {}
    for source in [s for s in SOURCES if s in totals]:
        count, downloaded, uploaded, week_downloaded, week_uploaded, zen = totals[source]
        figures[source] = {
            "torrents": count,
            "downloaded_gb": gigabytes(downloaded),
            "uploaded_gb": gigabytes(uploaded),
            "ratio": share(uploaded, downloaded),
            "week_downloaded_gb": gigabytes(week_downloaded),
            "week_uploaded_gb": gigabytes(week_uploaded),
            "week_ratio": share(week_uploaded, week_downloaded),
            "farm_days": round(zen / DAY, 1),
        }
    return figures


def shown(ratio):
    return "-" if ratio is None else f"{ratio:.2f}"


def report(state, now):
    if now - state["report"].get("at", 0) < DAY:
        return
    figures = figures_by_source(state)
    state["report"] = {"at": now, "sources": figures}
    for source, f in figures.items():
        print(
            f"Source {SOURCES[source]}: {f['torrents']} torrents, {f['downloaded_gb']:.1f} GB down, "
            f"{f['uploaded_gb']:.1f} GB up, ratio {shown(f['ratio'])}, last 7 days {f['week_downloaded_gb']:.1f} GB down, "
            f"{f['week_uploaded_gb']:.1f} GB up, ratio {shown(f['week_ratio'])}, {f['farm_days']:.1f} days in the Farm"
        )


def seeded_on_alpha(state, settings, torrents):
    return [t for t in torrents.values() if is_alpha(state, settings, t) and is_seeding(t)]


def farm_of(state, settings, torrents):
    held = [t for t in torrents.values() if t["category"] == FARM]
    size = sum(t["size"] for t in held)
    limit = settings["farm_size"]
    return {
        "seeds": len(seeded_on_alpha(state, settings, torrents)),
        "size_gb": gigabytes(size),
        "budget_gb": gigabytes(limit),
        "fill": round(100 * size / limit, 1) if limit else 0,
        "downloading": sum(1 for t in held if t["progress"] < 1),
    }


def quest_steps(state, settings, torrents):
    seeded = seeded_on_alpha(state, settings, torrents)
    kinds = [state["kinds"].get(t["hash"]) for t in seeded]
    tops = sorted((kinds.count(name) for name in QUEST_CATEGORIES), reverse=True)
    yield from ((f"Seed count {n}", len(seeded), n, "seeds") for n in SEED_STEPS)
    for n, days in ((25, 7), (150, 90)):
        yield f"{n} seeds for {days} days", sum(1 for t in seeded if t["seeding_time"] >= days * DAY), n, "seeds"
    for k in range(1, len(QUEST_CATEGORIES) + 1):
        name = f"25 seeds in {k} categor{'y' if k == 1 else 'ies'}"
        yield name, sum(min(count, 25) for count in tops[:k]), 25 * k, "seeds"
    yield from ((f"{n} seeds in one category", tops[0], n, "seeds") for n in (50, 100))
    good = sum(1 for t in seeded if note_of(t) >= GOOD_NOTE * BEST_NOTE)
    yield "50 torrents at 62.5 % of their best note", good, 50, "torrents"


def quests_of(state, settings, torrents):
    left = [step for step in quest_steps(state, settings, torrents) if step[1] < step[2]]
    if not left:
        return {"name": "every Quest reached", "progress": None, "target": None, "shown": "done"}
    name, progress, target, unit = max(left, key=lambda step: step[1] / step[2])
    return {"name": name, "progress": progress, "target": target, "shown": f"{progress} of {target} {unit}"}


def estimated_zen_by_source(state, settings, torrents):
    zen = {}
    for t in seeded_on_alpha(state, settings, torrents):
        source = state["sources"].get(t["hash"])
        source = source if source in SOURCES else "unknown"
        zen[source] = zen.get(source, 0) + nightly_zen(t)
    return zen


def record_day(state, settings, torrents, account, now):
    today = datetime.date.fromtimestamp(now)
    daily = state["daily"]
    current = daily.pop() if daily and daily[-1]["day"] == today.isoformat() else {}
    yesterday = (today - datetime.timedelta(days=1)).isoformat()
    earned = next((e["earned"] for e in daily if e["day"] == yesterday), None)
    uploads = {source: f["uploaded_gb"] for source, f in figures_by_source(state).items()}
    zen = estimated_zen_by_source(state, settings, torrents)
    entry = {
        "day": today.isoformat(),
        "floor": settings["floor"],
        "ratio": current.get("ratio"),
        "zen": current.get("zen"),
        "earned": current.get("earned"),
        "zen_paid": current.get("zen_paid"),
        "seeds": len(seeded_on_alpha(state, settings, torrents)),
        "sources": {
            source: {"uploaded_gb": uploads.get(source, 0), "zen": round(zen.get(source, 0), 3)}
            for source in SOURCES
            if source in uploads or source in zen
        },
    }
    if account is not None:
        entry.update(
            ratio=share(account["uploaded"], account["downloaded"]),
            zen=account["zen"],
            earned=account["earned"],
            zen_paid=None if earned is None or account["earned"] is None else account["earned"] - earned,
        )
    daily.append(entry)
    oldest = (today - datetime.timedelta(days=HISTORY_DAYS - 1)).isoformat()
    daily[:] = [e for e in daily if e["day"] >= oldest]


def read_account(alpha, state, now):
    try:
        account = alpha.account()
    except Exception as error:
        print(f"Cannot read the profile of ALPHA, ratio spends no download on ALPHA: {error}")
        return None
    samples = state["account"]
    if not samples or now - samples[-1][0] >= DAY:
        samples.append([now, account["uploaded"], account["downloaded"], account["zen"]])
    samples[:] = [s for s in samples if s[0] >= now - WEEK - DAY]
    return account


def is_under_floor(account, settings):
    return account is None or account["uploaded"] < settings["floor"] * account["downloaded"]


def download_left(account, settings):
    return account["uploaded"] / settings["floor"] - account["downloaded"]


def account_of(account, state, settings, now):
    if account is None:
        return {"ratio": None, "floor": settings["floor"], "paused": True, "zen": None, "week_uploaded_gb": None}
    older = [s for s in state["account"] if s[0] <= now - WEEK]
    week_start = (older[-1] if older else state["account"][0])[1]
    return {
        "ratio": share(account["uploaded"], account["downloaded"]),
        "floor": settings["floor"],
        "paused": state["paused"],
        "zen": account["zen"],
        "week_uploaded_gb": gigabytes(account["uploaded"] - week_start),
    }


def summary(state, torrents, settings, account, now):
    count, downloaded, uploaded, week_downloaded, week_uploaded, _ = [
        sum(column) for column in zip(*(line for _, line in ledger_lines(state)), strict=True)
    ] or [0] * 6
    sources = [
        {
            "name": SOURCES[source],
            "figures": f"{f['torrents']} torrent{'s' if f['torrents'] != 1 else ''}, "
                       f"{f['uploaded_gb']:.1f} / {f['downloaded_gb']:.1f} GB, ratio {shown(f['ratio'])}",
        }
        for source, f in figures_by_source(state).items()
    ]
    return {
        "updated_at": datetime.datetime.fromtimestamp(now, datetime.UTC).isoformat(),
        "ledger": {
            "torrents": count,
            "downloaded_gb": gigabytes(downloaded),
            "uploaded_gb": gigabytes(uploaded),
            "ratio": share(uploaded, downloaded),
            "surplus_gb": gigabytes(uploaded - downloaded),
            "week_downloaded_gb": gigabytes(week_downloaded),
            "week_uploaded_gb": gigabytes(week_uploaded),
            "week_ratio": share(week_uploaded, week_downloaded),
        },
        "account": account_of(account, state, settings, now),
        "farm": farm_of(state, settings, torrents),
        "quests": quests_of(state, settings, torrents),
        "sources": sources,
    }


WIDTH, HEIGHT, LEFT, RIGHT, TOP, BOTTOM = 320, 150, 34, 8, 10, 20
STYLE = """
:root { color-scheme: dark; }
body { margin: 0; padding: 8px; background: transparent; color: #e2e8f0; font: 12px system-ui, sans-serif; }
main { display: grid; grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); gap: 12px; }
section { background: rgba(15, 23, 42, 0.55); border-radius: 8px; padding: 8px; min-width: 0; }
h2 { margin: 0 0 4px; font-size: 13px; font-weight: 600; }
p { margin: 0 0 4px; color: #94a3b8; }
svg { width: 100%; height: auto; display: block; }
text { fill: #94a3b8; font-size: 10px; }
.axis { stroke: #475569; }
.guide { stroke: #94a3b8; stroke-dasharray: 4 3; }
.ratio, .seeds, .balance { fill: none; stroke-width: 2; }
.ratio { stroke: #a78bfa; }
.seeds { stroke: #34d399; }
.balance { stroke: #34d399; }
circle.ratio { fill: #a78bfa; }
circle.seeds, circle.balance { fill: #34d399; }
.paid, .zen { fill: #fbbf24; }
.upload { fill: #60a5fa; }
.key-paid { color: #fbbf24; }
.key-balance { color: #34d399; }
.key-upload { color: #60a5fa; }
"""


def highest(values):
    return max([v for v in values if v is not None] or [0])


def ceiling(values):
    top = highest(values)
    return top * 1.15 if top > 0 else 1


def runs(offsets, values):
    run = []
    for at, value in zip(offsets, values):
        if run and (value is None or at > run[-1][0] + 1):
            yield run
            run = []
        if value is not None:
            run.append((at, value))
    if run:
        yield run


def span_of(days):
    first, last = (datetime.date.fromisoformat(d) for d in (days[0], days[-1]))
    return (last - first).days + 1


def plot(label, days, series, guides=()):
    first = datetime.date.fromisoformat(days[0])
    offsets = [(datetime.date.fromisoformat(d) - first).days for d in days]
    count = offsets[-1] + 1
    width, height = WIDTH - LEFT - RIGHT, HEIGHT - TOP - BOTTOM
    tops = [ceiling(values + ([v for v, _ in guides] if n == 0 else [])) for n, (_, _, values) in enumerate(series)]

    def x(at):
        return LEFT + (at + 0.5) * width / count

    def y(value, top):
        return TOP + height * (1 - value / top)

    parts = [
        f'<line class="axis" x1="{LEFT}" y1="{TOP + height}" x2="{WIDTH - RIGHT}" y2="{TOP + height}"/>',
        f'<text x="{LEFT - 4}" y="{TOP + 4}" text-anchor="end">{highest(series[0][2]):.3g}</text>',
        f'<text x="{LEFT - 4}" y="{TOP + height}" text-anchor="end">0</text>',
        f'<text x="{LEFT}" y="{HEIGHT - 4}">{html.escape(days[0][5:])}</text>',
        f'<text x="{WIDTH - RIGHT}" y="{HEIGHT - 4}" text-anchor="end">{html.escape(days[-1][5:])}</text>',
    ]
    if len(series) > 1:
        parts.append(f'<text x="{WIDTH - RIGHT}" y="{TOP + 4}" text-anchor="end">{highest(series[1][2]):.3g}</text>')
    for value, name in guides:
        at = round(y(value, tops[0]), 1)
        parts.append(f'<line class="guide" x1="{LEFT}" y1="{at}" x2="{WIDTH - RIGHT}" y2="{at}"/>')
        parts.append(f'<text x="{WIDTH - RIGHT - 2}" y="{at - 3}" text-anchor="end">{html.escape(name)}</text>')
    for (kind, css, values), top in zip(series, tops):
        if kind == "bar":
            bar = max(width / count * 0.6, 1)
            for at, value in zip(offsets, values):
                if value and value > 0:
                    high = y(value, top)
                    parts.append(
                        f'<rect class="{css}" x="{x(at) - bar / 2:.1f}" y="{high:.1f}" '
                        f'width="{bar:.1f}" height="{TOP + height - high:.1f}"/>'
                    )
            continue
        for run in runs(offsets, values):
            if len(run) == 1:
                at, value = run[0]
                parts.append(f'<circle class="{css}" cx="{x(at):.1f}" cy="{y(value, top):.1f}" r="2.5"/>')
            else:
                points = " ".join(f"{x(at):.1f},{y(value, top):.1f}" for at, value in run)
                parts.append(f'<polyline class="{css}" points="{points}"/>')
    return (
        f'<svg viewBox="0 0 {WIDTH} {HEIGHT}" role="img" aria-label="{html.escape(label)}">' + "".join(parts) + "</svg>"
    )


def section(title, legend, svg):
    return f"<section><h2>{html.escape(title)}</h2><p>{legend}</p>{svg}</section>"


def ratio_graph(history, days):
    ratios = [e["ratio"] for e in history]
    floor = history[-1]["floor"]
    svg = plot("Account ratio", days, [("line", "ratio", ratios)], [(floor, f"floor {floor:g}")])
    last = next((r for r in reversed(ratios) if r is not None), None)
    return section("Account ratio", f"Now {shown(last)}, over {span_of(days)} days", svg)


def zen_graph(history, days):
    paid = [e["zen_paid"] for e in history]
    balance = [e["zen"] for e in history]
    svg = plot("Zen", days, [("bar", "paid", paid), ("line", "balance", balance)])
    most = highest(paid)
    held = next((b for b in reversed(balance) if b is not None), None)
    legend = (
        f'<span class="key-paid">■ paid each night, up to {most:g}, left scale</span> '
        f'<span class="key-balance">— balance, right scale, now {"-" if held is None else f"{held:g}"}</span>'
    )
    return section("Zen", legend, svg)


def seeds_graph(history, days):
    seeds = [e["seeds"] for e in history]
    most = max(seeds)
    steps = [n for n in SEED_STEPS if n <= most] + [n for n in SEED_STEPS if n > most][:1]
    svg = plot("Seed count", days, [("line", "seeds", seeds)], [(n, f"Quest {n}") for n in steps])
    return section("Seed count", f"Now {seeds[-1]}, Quest steps dashed", svg)


def sources_graph(history, days):
    first, last = history[0]["sources"], history[-1]["sources"]
    names = [s for s in SOURCES if any(s in e["sources"] for e in history)]
    rows = [
        (
            s,
            max(last.get(s, {}).get("uploaded_gb", 0) - first.get(s, {}).get("uploaded_gb", 0), 0),
            sum(e["sources"].get(s, {}).get("zen", 0) for e in history[1:]),
        )
        for s in names
    ]
    most_upload = max([r[1] for r in rows] or [0]) or 1
    most_zen = max([r[2] for r in rows] or [0]) or 1
    row, start, span = 40, 96, WIDTH - 96 - 80
    parts = []
    for n, (source, upload, zen) in enumerate(rows):
        top = 6 + n * row
        parts += [
            f'<text x="0" y="{top + 12}">{html.escape(SOURCES[source])}</text>',
            f'<rect class="upload" x="{start}" y="{top + 2}" width="{span * upload / most_upload:.1f}" height="12"/>',
            f'<text x="{WIDTH - 2}" y="{top + 12}" text-anchor="end">{upload:.1f} GB</text>',
            f'<rect class="zen" x="{start}" y="{top + 18}" width="{span * zen / most_zen:.1f}" height="12"/>',
            f'<text x="{WIDTH - 2}" y="{top + 28}" text-anchor="end">{zen:.1f} Zen, estimate</text>',
        ]
    height = max(6 + len(rows) * row, 20)
    svg = f'<svg viewBox="0 0 {WIDTH} {height}" role="img" aria-label="Sources">' + "".join(parts) + "</svg>"
    legend = (
        f'<span class="key-upload">■ upload</span> <span class="key-paid">■ Zen, estimated from the seeding '
        f"of each torrent, not what ALPHA paid</span>, over the {span_of(days) - 1} nights since {html.escape(days[0])}"
    )
    return section("Sources", legend, svg)


def graphs_page(history):
    if history:
        days = [e["day"] for e in history]
        body = "".join(
            [ratio_graph(history, days), zen_graph(history, days), seeds_graph(history, days), sources_graph(history, days)]
        )
    else:
        body = "<p>No history yet, ratio records one day after its first run.</p>"
    return (
        '<!doctype html><html lang="en"><head><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        f"<title>Farm graphs</title><style>{STYLE}</style></head><body><main>{body}</main></body></html>"
    )


def serve(latest, port=8000):
    class Handler(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            path = urllib.parse.urlsplit(self.path).path.rstrip("/")
            if path == "/graphs":
                self.answer(graphs_page(latest.get("history", [])).encode(), "text/html; charset=utf-8", {
                    "Content-Security-Policy": "default-src 'none'; style-src 'unsafe-inline'",
                })
                return
            if path != "/summary" or "summary" not in latest:
                self.send_error(404)
                return
            self.answer(json.dumps(latest["summary"]).encode(), "application/json")

        def answer(self, body, content_type, headers=None):
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            for name, value in (headers or {}).items():
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *args):
            pass

    server = http.server.ThreadingHTTPServer(("", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def drop_twins(qbt, state, torrents):
    for twin, (original, *_) in list(state["twins"].items()):
        if twin not in torrents:
            del state["twins"][twin]
            continue
        seeding = torrents.get(original)
        if seeding is None or seeding["progress"] < 1:
            continue
        if seeding["state"].startswith("stopped"):
            qbt.start([original])
        qbt.delete([twin], seeding["save_path"] != torrents[twin]["save_path"])
        del torrents[twin]
        del state["twins"][twin]
        print(f"{seeding['name']} now seeds on the tracker, its public twin is gone")


def seed_twins(qbt, prowlarr, settings, state, torrents, now):
    for twin in [t for t in state["stuck"] if t not in state["twins"]]:
        del state["stuck"][twin]
    for twin, (original, _, grabbed_at, link) in list(state["twins"].items()):
        public = torrents.get(twin)
        if original in torrents or public is None or public["progress"] < 1:
            continue
        if now - grabbed_at < settings["twin_seed_after"]:
            continue
        attempts, next_at = state["stuck"].get(twin, [0, 0])
        if now < next_at:
            continue
        try:
            qbt.add(prowlarr.torrent({"page": "", "link": link}), FARM, public["save_path"])
            qbt.match_files(original, qbt.files(twin))
        except Throttled:
            raise
        except Exception as error:
            wait = min(settings["twin_seed_after"] * 2**attempts, DAY)
            state["stuck"][twin] = [attempts + 1, now + wait]
            print(f"Cannot seed the tracker copy of {public['name']}, next try in {wait // 60:g} minutes: {error}")
            continue
        state["stuck"].pop(twin, None)
        print(f"cross-seed missed {public['name']}, its tracker copy now checks the same files")


def into_farm(qbt, t):
    qbt.keep_in_place([t["hash"]])
    qbt.set_category([t["hash"]], FARM)
    qbt.reset_share_limits([t["hash"]])
    if t["progress"] >= 1 and t["state"].startswith("stopped"):
        qbt.start([t["hash"]])
        t["state"] = "stalledUP"
    t["category"] = FARM


def adopt(qbt, settings, state, torrents):
    room = settings["farm_size"] - size_of(torrents, FARM)
    for t in torrents.values():
        if (
            is_library(settings, t["category"])
            and is_alpha(state, settings, t)
            and t["progress"] >= 1
            and t["seeding_time"] >= settings["adopt_after"]
            and t["size"] <= room
        ):
            category = t["category"]
            into_farm(qbt, t)
            room -= t["size"]
            print(f"Moved {t['name']} from {category} to the Farm, it keeps paying Zen")


def migrate(qbt, settings, torrents):
    for t in torrents.values():
        target = LEGACY.get(t["category"])
        if target == FARM:
            into_farm(qbt, t)
        elif target and t["progress"] >= 1 and t["seeding_time"] >= settings["adopt_after"]:
            qbt.keep_in_place([t["hash"]])
            qbt.set_category([t["hash"]], target)
            t["category"] = target
    used = {t["category"] for t in torrents.values()}
    old = [name for name in qbt.categories() if name in LEGACY and name not in used]
    if old:
        qbt.remove_categories(old)
        print(f"Removed the old categories {', '.join(old)} of qBittorrent")


def file_sizes(qbt, t, cache):
    if t["hash"] not in cache:
        cache[t["hash"]] = sorted(f["size"] for f in qbt.files(t["hash"]))
    return cache[t["hash"]]


def same_files(qbt, a, b, cache):
    return a["size"] == b["size"] and file_sizes(qbt, a, cache) == file_sizes(qbt, b, cache)


def shares_its_folder(t, torrents):
    return any(o is not t and o["save_path"] == t["save_path"] and o["size"] == t["size"] for o in torrents.values())


def clean_public(qbt, settings, state, torrents):
    copies = [t for t in torrents.values() if is_alpha(state, settings, t) and is_seeding(t)]
    cache = {}
    for t in [t for t in torrents.values() if is_owned(t) and is_public(state, settings, t) and t["progress"] >= 1]:
        if t["seeding_time"] >= settings["public_seeding"]:
            qbt.delete([t["hash"]], not shares_its_folder(t, torrents))
            del torrents[t["hash"]]
            print(f"Removed {t['name']}, a Public torrent that seeded two weeks")
            continue
        if t["seeding_time"] < settings["adopt_after"]:
            continue
        copy = next((c for c in copies if same_files(qbt, c, t, cache)), None)
        if copy is not None:
            qbt.delete([t["hash"]], not shares_its_folder(t, torrents))
            del torrents[t["hash"]]
            print(f"Removed {t['name']}, a Public torrent whose files {copy['name']} now seeds on ALPHA")


def clean_farm(qbt, settings, state, torrents):
    farm = [t for t in torrents.values() if t["category"] == FARM]
    used = sum(t["size"] for t in farm)
    candidates = sorted(
        (
            t
            for t in farm
            if is_alpha(state, settings, t) and t["progress"] >= 1 and t["seeding_time"] >= settings["min_seeding"]
        ),
        key=lambda t: (zen_per_gb(t), t["completion_on"]),
    )
    for t in candidates:
        if used <= settings["farm_size"]:
            break
        qbt.delete([t["hash"]])
        del torrents[t["hash"]]
        used -= t["size"]
        print(f"Removed {t['name']}, the Farm is full and it pays the least Zen for its size")
    if used > settings["farm_size"]:
        print(f"The Farm holds {used / GB:.1f} GB, over {settings['farm_size'] / GB:g} GB, the rest is still downloading or short of its Seeding goal")


def tag(qbt, settings, state, torrents):
    wanted = {}
    for t in torrents.values():
        if is_owned(t) and is_public(state, settings, t):
            name = PUBLIC
        elif is_alpha(state, settings, t) and t["hash"] in state["sources"]:
            name = state["sources"][t["hash"]]
        else:
            continue
        if name not in {x.strip() for x in t.get("tags", "").split(",")}:
            wanted.setdefault(name, []).append(t["hash"])
    for name, hashes in wanted.items():
        qbt.add_tags(hashes, name)


def episode_of(title):
    found = re.search(r"S\d{2}E\d{2}", title, re.IGNORECASE)
    return found.group(0).upper() if found else None


def language_of(title):
    upper = title.upper()
    return next((language for language in ("VOSTFR", "MULTI", "FRENCH") if language in upper), None)


def squeeze(text):
    return re.sub(r"[^a-z0-9]", "", text.lower())


def group_of(title):
    return squeeze(title.rsplit("-", 1)[1]) if "-" in title else ""


def may_be_twin(release, candidate):
    group = group_of(release["title"])
    return (
        group != ""
        and group in squeeze(candidate["title"])
        and episode_of(candidate["title"]) == episode_of(release["title"])
        and abs(candidate["size"] - release["size"]) <= 0.05 * release["size"]
        and candidate["seeders"] >= 1
    )


def fetched(prowlarr, release, cache):
    key = ("torrent", release["infohash"])
    if key not in cache:
        cache[key] = prowlarr.torrent(release)
    return cache[key]


def find_twin(prowlarr, settings, release, now, cache):
    episode, language = episode_of(release["title"]), language_of(release["title"])
    if not episode or not language:
        return None
    for indexer in settings["twin_indexers"]:
        query = (indexer, f"{episode} {language}")
        if query not in cache:
            cache[query] = prowlarr.search(indexer, query[1], now)
        for candidate in cache[query]:
            if may_be_twin(release, candidate):
                twin_torrent = fetched(prowlarr, candidate, cache)
                if file_lengths(twin_torrent) == file_lengths(fetched(prowlarr, release, cache)):
                    return {**candidate, "torrent": twin_torrent}
    return None


def fetch(settings, read, what="indexer"):
    releases = []
    for indexer in settings["indexers"]:
        try:
            releases += read(indexer)
        except Throttled:
            raise
        except Exception as error:
            print(f"Cannot read {what} {indexer} from Prowlarr: {error}")
    return releases


def weigh_floor(state, account, settings):
    paused = is_under_floor(account, settings)
    if paused and not state["paused"]:
        print(f"Paused: the Account ratio is unknown or under {settings['floor']:g}, ratio spends no download on ALPHA")
    if state["paused"] and not paused:
        print(f"Resumed: the Account ratio is back over {settings['floor']:g}")
    state["paused"] = paused


def hold_alpha(prowlarr, settings, state):
    paused = state["paused"]
    if state["held"] == paused or not settings["indexers"]:
        return
    try:
        for indexer in settings["indexers"]:
            before = prowlarr.hold(indexer, paused, settings["paused_profile"], state["restore"].get(indexer))
            if paused and before is not None:
                state["restore"][indexer] = before
    except Throttled:
        raise
    except Exception as error:
        print(f"Cannot {'hold' if paused else 'release'} ALPHA in Prowlarr: {error}")
        return
    state["held"] = paused
    print(f"ALPHA is {'held' if paused else 'open again'} for Radarr, Sonarr and Lidarr")


def use_prowlarr(state, now, step, always=False):
    if now < state["backoff_until"] and not always:
        return
    try:
        step()
    except Throttled as throttled:
        state["backoff_until"] = now + throttled.retry_after
        print(f"Prowlarr asks to slow down, ratio leaves it alone for {throttled.retry_after // 60:g} minutes")


def take(qbt, state, budget, known, release, torrent, source, via):
    qbt.add(torrent, FARM)
    known.add(release["infohash"])
    state["sources"][release["infohash"]] = source
    budget[FARM] -= release["size"]
    budget["slots"] -= 1
    print(
        f"Grabbed {release['title']} for the Farm from {via}, "
        f"{release['seeders']} seeders, {release['leechers']} leechers, {release['size'] / GB:.1f} GB"
    )


def grab_twins(qbt, prowlarr, settings, state, releases, known, budget, now):
    searches = {}
    lookups = settings["twin_lookups"]
    episodes = [
        r
        for r in releases
        if r["infohash"] not in known
        and episode_of(r["title"])
        and r["age_hours"] <= settings["twin_max_age_hours"]
        and r["leechers"] >= settings["twin_min_leechers"]
        and state["checked"].get(r["infohash"], 0) < now - settings["twin_recheck"]
    ]
    for release in sorted(episodes, key=lambda r: -r["leechers"]):
        if budget["slots"] <= 0 or lookups <= 0:
            return
        if release["size"] > budget[FARM]:
            continue
        lookups -= 1
        state["checked"][release["infohash"]] = now
        try:
            twin = find_twin(prowlarr, settings, release, now, searches)
            if twin:
                take(qbt, state, budget, known, release, twin["torrent"], "twin", f"its public twin {twin['title']}")
                state["twins"][twin["infohash"]] = [release["infohash"], FARM, now, release["link"]]
                state["kinds"][release["infohash"]] = FILMS
        except Throttled:
            raise
        except Exception as error:
            print(f"Cannot look for a twin of {release['title']}: {error}")


def take_from_tracker(qbt, prowlarr, state, budget, known, release, source, via):
    try:
        take(qbt, state, budget, known, release, prowlarr.torrent(release), source, via)
    except Throttled:
        raise
    except Exception as error:
        print(f"Cannot grab {release['title']}: {error}")
        return False
    return True


def grab_free(qbt, prowlarr, settings, state, releases, known, budget, now):
    for release in pick_free(releases, known, settings["free_max_size"]):
        if budget["slots"] <= 0:
            return
        if release["infohash"] in known or release["size"] > budget[FARM]:
            continue
        if take_from_tracker(qbt, prowlarr, state, budget, known, release, "freeleech", "the tracker, freeleech"):
            state["free"][release["infohash"]] = now


def hunt_target(settings, state, counts, now):
    short = [name for name in QUEST_CATEGORIES if counts[name] < settings["volume"]["per_category"]]
    if not short:
        return FILMS, ANIME, False
    kind = min(short, key=lambda name: state["hunt_at"].get(name, 0))
    return kind, QUEST_CATEGORIES[kind], True


def hunt_volume(qbt, prowlarr, settings, state, torrents, known, budget, now):
    rules = settings["volume"]
    held = [state["kinds"].get(t["hash"]) for t in torrents.values() if is_alpha(state, settings, t)]
    counts = {name: held.count(name) for name in QUEST_CATEGORIES}
    kind, cats, filling = hunt_target(settings, state, counts, now)
    releases = fetch(settings, lambda indexer: prowlarr.category(indexer, cats, now), f"{kind} of indexer")
    if filling:
        state["hunt_at"][kind] = now
    for release in pick_small(releases, known, rules["max_size"]):
        if budget["slots"] <= 0 or (filling and counts[kind] >= rules["per_category"]):
            return
        if release["infohash"] in known or release["size"] > budget[FARM]:
            continue
        if not release["free"] and release["size"] > budget["download"]:
            continue
        free = release["free"]
        source, via = ("freeleech", "the tracker, freeleech") if free else ("volume-hunt", "the tracker")
        if not take_from_tracker(qbt, prowlarr, state, budget, known, release, source, via):
            continue
        state["kinds"][release["infohash"]] = kind
        counts[kind] += 1
        if free:
            state["free"][release["infohash"]] = now
        else:
            state["hunted"][release["infohash"]] = [now, release["size"]]
            budget["download"] -= release["size"]


def pending(state, torrents):
    return sum(
        t["size"] * (1 - t["progress"])
        for t in torrents.values()
        if t["hash"] in state["transfers"] and t["hash"] not in state["free"] and t["progress"] < 1
    )


def grab(qbt, prowlarr, settings, state, torrents, account, now):
    downloading = sum(1 for t in torrents.values() if t["category"] == FARM and t["progress"] < 1)
    spent = sum(size for _, size in state["hunted"].values())
    budget = {
        "slots": settings["max_downloading"] - downloading,
        FARM: settings["farm_size"] - size_of(torrents, FARM),
        "download": 0 if state["paused"] else min(
            download_left(account, settings) - pending(state, torrents), settings["volume"]["daily"] - spent
        ),
    }
    if budget["slots"] <= 0 or not settings["indexers"]:
        return
    known = set(torrents) | twin_copies(state)
    releases = fetch(settings, lambda indexer: prowlarr.newest(indexer, now))
    grab_twins(qbt, prowlarr, settings, state, releases, known, budget, now)
    grab_free(qbt, prowlarr, settings, state, releases, known, budget, now)
    hunt_volume(qbt, prowlarr, settings, state, torrents, known, budget, now)


def run_once(qbt, prowlarr, alpha, settings, state, now):
    prepare(qbt, settings)
    account = read_account(alpha, state, now)
    weigh_floor(state, account, settings)
    torrents = {t["hash"].lower(): {**t, "hash": t["hash"].lower()} for t in qbt.torrents()}
    record(state, torrents, settings, now)
    report(state, now)
    use_prowlarr(state, now, lambda: hold_alpha(prowlarr, settings, state), always=True)
    adopt(qbt, settings, state, torrents)
    migrate(qbt, settings, torrents)
    drop_twins(qbt, state, torrents)
    use_prowlarr(state, now, lambda: seed_twins(qbt, prowlarr, settings, state, torrents, now))
    clean_public(qbt, settings, state, torrents)
    clean_farm(qbt, settings, state, torrents)
    tag(qbt, settings, state, torrents)
    use_prowlarr(state, now, lambda: grab(qbt, prowlarr, settings, state, torrents, account, now))
    torrents = {t["hash"].lower(): {**t, "hash": t["hash"].lower()} for t in qbt.torrents()}
    record_day(state, settings, torrents, account, now)
    return summary(state, torrents, settings, account, now)


def number(name, default=None):
    value = os.environ.get(name) or default
    try:
        return float(value)
    except (TypeError, ValueError):
        sys.exit(f"Set {name} in .env to a number, then recreate ratio")


def positive(name, default):
    value = number(name, default)
    if value <= 0:
        sys.exit(f"Set {name} in .env to a number over 0, then recreate ratio")
    return value


def ids(name):
    return [i.strip() for i in os.environ.get(name, "").split(",") if i.strip()]


def settings_from_env():
    return {
        "tracker": (os.environ.get("RATIO_TRACKER") or "alpha").lower(),
        "indexers": ids("RATIO_GRAB_INDEXER_IDS"),
        "twin_indexers": ids("RATIO_TWIN_INDEXER_IDS"),
        "cross_seed_key": os.environ.get("CROSS_SEED_API_KEY", ""),
        "farm_size": positive("RATIO_MAX_SIZE_GB", 100) * GB,
        "floor": positive("RATIO_FLOOR", 1.2),
        "paused_profile": "Paused",
        "volume": {"max_size": GB, "per_category": 25, "daily": number("RATIO_VOLUME_DAILY_GB", 2) * GB},
        "free_max_size": 5 * GB,
        "min_seeding": number("RATIO_MIN_SEEDING_DAYS") * DAY,
        "public_seeding": 14 * DAY,
        "max_downloading": 2,
        "twin_lookups": 10,
        "twin_max_age_hours": 24,
        "twin_min_leechers": 1,
        "twin_recheck": 2 * 3600,
        "twin_seed_after": 3600,
        "library_categories": ("movies", "shows", "music", "books"),
        "adopt_after": 6 * 3600,
        "tracker_seeders_in_peers": 2,
    }


def main():
    settings = settings_from_env()
    qbt = QBittorrent(
        "http://gluetun:8080",
        os.environ.get("QBITTORRENT_USER", ""),
        os.environ.get("QBITTORRENT_PASSWORD", ""),
    )
    prowlarr = Prowlarr(
        "http://prowlarr:9696",
        os.environ.get("PROWLARR_API_KEY", ""),
        settings["tracker_seeders_in_peers"],
    )
    alpha = ALPHA(os.environ.get("ALPHA_PROFILE_API_KEY", ""))
    state_path = "/state/state.json"
    state = load_state(state_path)
    latest = {"history": list(state["daily"])}
    serve(latest)
    if not settings["indexers"]:
        print("RATIO_GRAB_INDEXER_IDS is empty, ratio grabs nothing and only cleans")
    while True:
        try:
            latest["summary"] = run_once(qbt, prowlarr, alpha, settings, state, time.time())
        except Exception as error:
            print(f"Cannot run the Farm: {error}")
        latest["history"] = list(state["daily"])
        try:
            save_state(state_path, state)
        except OSError as error:
            print(f"Cannot save {state_path}: {error}")
        time.sleep(600)


if __name__ == "__main__":
    main()
