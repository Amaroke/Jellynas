use crate::clients::{Account, Qbt, Torrent, Tracker};
use crate::farm::{
    DAY, FARM, NYAA, OTHER, Torrents, UNKNOWN, WEEK, is_seeding, on_site, origin_of, site_of_url,
    tracker_of, under_floor,
};
use crate::links::{Disk, Inode};
use crate::state::{
    Day, GB, Report, Settings, Snapshot, Standing, State, Tally, Totals, of_tracker,
};
use crate::trackers::Site;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const HISTORY_DAYS: i64 = 30;
const LIBRARY_ORIGINS: [&str; 3] = ["radarr", "sonarr", "lazylibrarian"];

pub fn gigabytes(size: f64) -> f64 {
    (size / GB * 100.0).round() / 100.0
}

fn share(uploaded: f64, downloaded: f64) -> Option<f64> {
    (downloaded != 0.0).then(|| (uploaded / downloaded * 100.0).round() / 100.0)
}

pub fn day_of(now: f64) -> Date {
    Timestamp::from_second(now as i64)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(TimeZone::system())
        .date()
}

fn shown_tracker(origin: &str, tracker: &str) -> Option<String> {
    LIBRARY_ORIGINS
        .contains(&origin)
        .then(|| tracker.to_string())
}

fn tracker_listed(qbt: &dyn Qbt, settings: &Settings, t: &Torrent) -> String {
    let mut urls = vec![t.tracker.to_lowercase()];
    urls.extend(
        qbt.trackers(&t.hash)
            .unwrap_or_default()
            .iter()
            .map(|u| u.to_lowercase()),
    );
    if let Some(site) = urls.iter().find_map(|u| site_of_url(settings, u)) {
        site.name.clone()
    } else if urls.iter().any(|u| u.contains(NYAA)) {
        NYAA.into()
    } else {
        OTHER.into()
    }
}

fn record_origins(qbt: &dyn Qbt, state: &mut State, settings: &Settings, torrents: &Torrents) {
    let hashes: Vec<String> = state.transfers.keys().cloned().collect();
    for hash in &hashes {
        match torrents.get(hash) {
            Some(t) => {
                let tracker = if on_site(state, settings, t) {
                    tracker_of(state, settings, t)
                } else {
                    tracker_listed(qbt, settings, t)
                };
                let origin = origin_of(t).unwrap_or(UNKNOWN).to_string();
                state.origins.insert(hash.clone(), (origin, tracker));
            }
            None => {
                state
                    .origins
                    .entry(hash.clone())
                    .or_insert((UNKNOWN.into(), OTHER.into()));
            }
        }
    }
    state
        .origins
        .retain(|hash, _| state.transfers.contains_key(hash));
}

fn record_history(state: &mut State, torrents: &Torrents, fresh: &BTreeSet<String>, now: f64) {
    let transfers = state.transfers.clone();
    for (hash, (downloaded, uploaded)) in transfers {
        let t = torrents.get(&hash);
        let last = state
            .history
            .get(&hash)
            .and_then(|samples| samples.last().copied());
        let restarted = t.is_some() && last.is_some_and(|(_, d, u)| downloaded < d || uploaded < u);
        if let Some(t) = t
            && (fresh.contains(&hash) || restarted)
        {
            state
                .history
                .insert(hash.clone(), vec![(t.added_on as f64, 0, 0)]);
        }
        let samples = state.history.entry(hash.clone()).or_default();
        let last = samples.last().copied();
        if t.is_some() && last.is_none_or(|(at, ..)| now - at >= DAY) {
            samples.push((now, downloaded, uploaded));
        }
        if t.is_none() && last.is_some_and(|(_, d, u)| (d, u) != (downloaded, uploaded)) {
            samples.push((now, downloaded, uploaded));
        }
        samples.retain(|(at, ..)| *at >= now - WEEK);
        if samples.is_empty() {
            state.history.remove(&hash);
        }
    }
}

fn record_zen(state: &mut State, torrents: &Torrents) {
    let hashes: Vec<String> = state.transfers.keys().cloned().collect();
    for hash in hashes {
        let Some(t) = torrents.get(&hash) else {
            continue;
        };
        let seeding = t.seeding_time;
        match state.zen.get_mut(&hash) {
            None => {
                if t.category == FARM {
                    state.zen.insert(hash, (seeding, 0));
                }
            }
            Some(entry) => {
                if t.category == FARM {
                    entry.1 += if seeding >= entry.0 {
                        seeding - entry.0
                    } else {
                        seeding
                    };
                }
                entry.0 = seeding;
            }
        }
    }
}

pub fn record(
    qbt: &dyn Qbt,
    state: &mut State,
    torrents: &Torrents,
    settings: &Settings,
    now: f64,
) {
    let mut fresh = BTreeSet::new();
    for t in torrents.values() {
        if !state.transfers.contains_key(&t.hash) {
            fresh.insert(t.hash.clone());
        }
        let downloaded = if state.free.contains_key(&t.hash) {
            0
        } else {
            t.downloaded
        };
        state
            .transfers
            .insert(t.hash.clone(), (downloaded, t.uploaded));
    }
    if !torrents.is_empty() {
        state.free.retain(|hash, _| torrents.contains_key(hash));
    }
    if !torrents.is_empty() {
        state
            .transfers
            .retain(|hash, _| torrents.contains_key(hash));
        state.history.retain(|hash, _| torrents.contains_key(hash));
        state.zen.retain(|hash, _| torrents.contains_key(hash));
    }
    record_origins(qbt, state, settings, torrents);
    record_history(state, torrents, &fresh, now);
    record_zen(state, torrents);
}

type Origin = (String, Option<String>);

fn figures_by_origin(state: &State) -> Vec<(Origin, Value)> {
    let mut totals: BTreeMap<Origin, [f64; 6]> = BTreeMap::new();
    let mut order: Vec<Origin> = vec![];
    for (hash, (downloaded, uploaded)) in &state.transfers {
        let (before_down, before_up) = state
            .history
            .get(hash)
            .and_then(|samples| samples.first())
            .map(|(_, d, u)| (*d, *u))
            .unwrap_or((*downloaded, *uploaded));
        let zen = state.zen.get(hash).map(|(_, total)| *total).unwrap_or(0);
        let (origin, tracker) = state
            .origins
            .get(hash)
            .cloned()
            .unwrap_or((UNKNOWN.into(), OTHER.into()));
        let key = (origin.clone(), shown_tracker(&origin, &tracker));
        if !totals.contains_key(&key) {
            order.push(key.clone());
        }
        let line = [
            1.0,
            *downloaded as f64,
            *uploaded as f64,
            (downloaded - before_down) as f64,
            (uploaded - before_up) as f64,
            zen as f64,
        ];
        let total = totals.entry(key).or_insert([0.0; 6]);
        for (sum, value) in total.iter_mut().zip(line) {
            *sum += value;
        }
    }
    order
        .into_iter()
        .map(|key| {
            let [count, down, up, week_down, week_up, zen] = totals[&key];
            let figures = json!({
                "torrents": count as i64,
                "downloaded_gb": gigabytes(down),
                "uploaded_gb": gigabytes(up),
                "ratio": share(up, down),
                "week_downloaded_gb": gigabytes(week_down),
                "week_uploaded_gb": gigabytes(week_up),
                "week_ratio": share(week_up, week_down),
                "farm_days": (zen / DAY * 10.0).round() / 10.0,
            });
            (key, figures)
        })
        .collect()
}

fn with_origin(key: &Origin, figures: &Value) -> Value {
    let mut entry = json!({"origin": key.0, "tracker": key.1});
    if let (Some(target), Some(source)) = (entry.as_object_mut(), figures.as_object()) {
        target.extend(source.clone());
    }
    entry
}

fn shown(ratio: &Value) -> String {
    ratio
        .as_f64()
        .map_or("-".into(), |value| format!("{value:.2}"))
}

pub fn report(state: &mut State, now: f64) {
    if now - state.report.at < DAY {
        return;
    }
    let figures = figures_by_origin(state);
    state.report = Report {
        at: now,
        origins: figures.iter().map(|(key, f)| with_origin(key, f)).collect(),
    };
    for ((origin, tracker), f) in figures {
        let name = [Some(origin), tracker]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        println!(
            "Origin {name}: {} torrents, {:.1} GB down, {:.1} GB up, ratio {}, last 7 days {:.1} GB down, {:.1} GB up, ratio {}, {:.1} days in the Farm",
            f["torrents"],
            f["downloaded_gb"].as_f64().unwrap_or_default(),
            f["uploaded_gb"].as_f64().unwrap_or_default(),
            shown(&f["ratio"]),
            f["week_downloaded_gb"].as_f64().unwrap_or_default(),
            f["week_uploaded_gb"].as_f64().unwrap_or_default(),
            shown(&f["week_ratio"]),
            f["farm_days"].as_f64().unwrap_or_default(),
        );
    }
}

pub fn read_account(
    site: &Site,
    tracker: &dyn Tracker,
    standing: &mut Standing,
    now: f64,
) -> Option<Account> {
    let account = match tracker.account() {
        Ok(account) => account,
        Err(error) => {
            println!(
                "Cannot read the profile of {}, ratio spends no download on it: {error}",
                site.display
            );
            return None;
        }
    };
    if standing
        .account
        .last()
        .is_none_or(|(at, ..)| now - at >= DAY)
    {
        standing
            .account
            .push((now, account.uploaded, account.downloaded));
    }
    standing.account.retain(|(at, ..)| *at >= now - WEEK - DAY);
    Some(account)
}

fn entered(totals: &Totals, uploaded: i64, downloaded: i64) -> Account {
    Account {
        uploaded: (totals.uploaded_gb * GB) as i64 + uploaded,
        downloaded: (totals.downloaded_gb * GB) as i64 + downloaded,
        allowed: true,
        ..Account::default()
    }
}

pub fn count_by_hand(
    state: &mut State,
    settings: &Settings,
    torrents: &Torrents,
    site: &Site,
    totals: Option<&Totals>,
) -> Option<Account> {
    let own: Vec<&Torrent> = torrents
        .values()
        .filter(|t| tracker_of(state, settings, t) == site.name)
        .collect();
    let standing = state.trackers.entry(site.name.clone()).or_default();
    let Some(totals) = totals else {
        standing.tally = None;
        return None;
    };
    if standing
        .tally
        .as_ref()
        .is_none_or(|tally| tally.since != totals.at)
    {
        standing.received.clear();
        standing.sent.clear();
        standing.tally = None;
    }
    let tally = standing.tally.get_or_insert_with(|| Tally {
        since: totals.at,
        ..Tally::default()
    });
    for t in own {
        let current = (t.added_on, t.uploaded, t.downloaded);
        let (uploaded, downloaded) = match tally.seen.insert(t.hash.clone(), current) {
            Some((added_on, uploaded, downloaded)) if added_on == t.added_on => {
                (uploaded, downloaded)
            }
            _ if (t.added_on as f64) < totals.at => (t.uploaded, t.downloaded),
            _ => (0, 0),
        };
        tally.uploaded += (t.uploaded - uploaded).max(0);
        tally.downloaded += (t.downloaded - downloaded).max(0);
    }
    Some(entered(totals, tally.uploaded, tally.downloaded))
}

fn download_left(uploaded: f64, downloaded: f64, floor: f64) -> f64 {
    uploaded / floor - downloaded
}

fn with_account(entry: &mut Day, uploaded: f64, downloaded: f64, floor: f64) {
    entry.ratio = share(uploaded, downloaded);
    entry.left_gb = Some(gigabytes(download_left(uploaded, downloaded, floor)));
    entry.uploaded_gb = Some(gigabytes(uploaded));
    entry.downloaded_gb = Some(gigabytes(downloaded));
}

fn backfill(standing: &mut Standing, floor: f64, today: &str) {
    let first = standing
        .daily
        .first()
        .map(|e| e.day.clone())
        .unwrap_or(today.into());
    let mut older: BTreeMap<String, Day> = BTreeMap::new();
    for (at, uploaded, downloaded) in &standing.account {
        let day = day_of(*at).to_string();
        if day < first {
            let mut entry = Day {
                day: day.clone(),
                floor,
                ..Day::default()
            };
            with_account(&mut entry, *uploaded as f64, *downloaded as f64, floor);
            older.insert(day, entry);
        }
    }
    let mut daily: Vec<Day> = older.into_values().collect();
    daily.append(&mut standing.daily);
    standing.daily = daily;
}

fn base_of(samples: &mut Vec<(f64, f64)>, now: f64, value: f64) -> f64 {
    samples.push((now, value));
    let before: Vec<(f64, f64)> = samples
        .iter()
        .copied()
        .filter(|(at, _)| *at <= now - DAY)
        .collect();
    let recent: Vec<(f64, f64)> = samples
        .iter()
        .copied()
        .filter(|(at, _)| *at > now - DAY)
        .collect();
    *samples = before.last().copied().into_iter().chain(recent).collect();
    samples[0].1
}

fn real_upload(account: &Account) -> f64 {
    account.actual.unwrap_or(account.uploaded) as f64
}

pub fn record_day(
    standing: &mut Standing,
    floor: f64,
    seeds: usize,
    account: Option<&Account>,
    now: f64,
) {
    let today = day_of(now);
    let today_text = today.to_string();
    backfill(standing, floor, &today_text);
    let current = match standing.daily.last() {
        Some(last) if last.day == today_text => standing.daily.pop(),
        _ => None,
    };
    let mut entry = current.unwrap_or_default();
    entry.day = today_text;
    entry.floor = floor;
    entry.seeds = Some(seeds as i64);
    if let Some(account) = account {
        let (up, down) = (account.uploaded as f64, account.downloaded as f64);
        with_account(&mut entry, up, down, floor);
        let received = base_of(&mut standing.received, now, down);
        let sent = base_of(&mut standing.sent, now, real_upload(account));
        entry.downloaded_day_gb = Some(gigabytes(down - received));
        entry.uploaded_day_gb = Some(gigabytes(real_upload(account) - sent));
        entry.actual_gb = account.actual.map(|actual| gigabytes(actual as f64));
    }
    standing.daily.push(entry);
    let oldest = today
        .checked_sub((HISTORY_DAYS - 1).days())
        .map(|day| day.to_string())
        .unwrap_or_default();
    standing.daily.retain(|e| e.day >= oldest);
}

fn tiers_of(account: Option<&Account>, site: &Site) -> Vec<Value> {
    let mut found: Vec<(f64, Value)> = [
        ("blocked", site.blocked),
        ("even", site.even),
        ("floor", site.floor),
        ("goal", site.goal),
    ]
    .into_iter()
    .map(|(name, ratio)| {
        let gap_of = |up: f64, down: f64| {
            if up < ratio * down {
                gigabytes(ratio * down - up)
            } else {
                -gigabytes(up / ratio - down)
            }
        };
        let gap = account.map(|a| gap_of(a.uploaded as f64, a.downloaded as f64));
        let actual_gap = account.and_then(|a| {
            a.actual
                .map(|actual| gap_of(actual as f64, a.downloaded as f64))
        });
        (
            ratio,
            json!({"name": name, "ratio": ratio, "gap_gb": gap, "actual_gap_gb": actual_gap}),
        )
    })
    .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, tier)| tier).collect()
}

fn account_board(account: Option<&Account>, standing: &Standing, floor: f64) -> Value {
    let Some(a) = account else {
        return json!({"ratio": null, "floor": floor, "paused": true, "allowed": null});
    };
    let (up, down) = (a.uploaded as f64, a.downloaded as f64);
    json!({
        "ratio": share(up, down),
        "actual_ratio": a.actual.and_then(|actual| share(actual as f64, down)),
        "floor": floor,
        "paused": standing.paused,
        "allowed": a.allowed,
        "uploaded_gb": gigabytes(up),
        "downloaded_gb": gigabytes(down),
        "actual_gb": a.actual.map(|v| gigabytes(v as f64)),
        "credit_gb": a.credit.map(|v| gigabytes(v as f64)),
        "class": a.class,
        "grade": a.grade,
    })
}

fn timestamp_text(now: f64) -> String {
    Timestamp::from_second(now as i64)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .strftime("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

fn origins_board(state: &State) -> Vec<Value> {
    let mut figures = figures_by_origin(state);
    figures.sort_by(|a, b| {
        let up = |f: &Value| f["uploaded_gb"].as_f64().unwrap_or_default();
        up(&b.1).total_cmp(&up(&a.1))
    });
    figures.iter().map(|(key, f)| with_origin(key, f)).collect()
}

pub fn seeded_on(state: &State, settings: &Settings, torrents: &Torrents, site: &Site) -> usize {
    torrents
        .values()
        .filter(|t| is_seeding(t) && tracker_of(state, settings, t) == site.name)
        .count()
}

fn tracker_board(site: &Site, standing: &Standing, seeds: Option<usize>) -> Value {
    let account = standing.shown_account.as_ref();
    json!({
        "name": site.name,
        "display_name": site.display,
        "by_hand": site.by_hand(),
        "account": account_board(account, standing, site.floor),
        "tiers": tiers_of(account, site),
        "priority": standing.priority,
        "history": standing.daily,
        "seeds": seeds,
    })
}

pub fn show_entries(board: &mut Value, settings: &Settings, controls: &Snapshot, state: &State) {
    let trackers = board["trackers"].as_array_mut().into_iter().flatten();
    for (site, tracker) in settings.sites.iter().zip(trackers) {
        let counted = state
            .trackers
            .get(&site.name)
            .and_then(|standing| standing.tally.as_ref())
            .map(|tally| tally.since);
        if let Some(totals) = controls.totals.get(&of_tracker("totals", &site.name))
            && counted != Some(totals.at)
        {
            show_entry(tracker, site, totals);
        }
    }
}

pub fn show_entry(tracker: &mut Value, site: &Site, totals: &Totals) {
    let account = entered(totals, 0, 0);
    let standing = Standing {
        paused: under_floor(site, Some(&account)),
        ..Standing::default()
    };
    tracker["account"] = account_board(Some(&account), &standing, site.floor);
    tracker["tiers"] = json!(tiers_of(Some(&account), site));
}

pub fn farm_disk(qbt: &dyn Qbt, disk: &dyn Disk, torrents: &Torrents) -> BTreeMap<String, f64> {
    let mut weights = BTreeMap::new();
    let mut inodes: BTreeMap<Inode, (u64, u64, String)> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for t in torrents.values().filter(|t| t.category == FARM) {
        let names = match qbt.files(&t.hash) {
            Ok(names) => names,
            Err(error) => {
                println!("Cannot list the files of {}: {error}", t.name);
                continue;
            }
        };
        let root = t.save_path.trim_end_matches('/');
        let found: Vec<_> = names
            .iter()
            .map(|name| format!("{root}/{name}"))
            .filter_map(|path| disk.file(&path).map(|file| (path, file)))
            .collect();
        if found.is_empty() {
            weights.insert(t.hash.clone(), t.size as f64);
            continue;
        }
        weights.insert(t.hash.clone(), 0.0);
        for (path, file) in found {
            let entry = inodes
                .entry(file.inode)
                .or_insert((file.links, file.size, t.hash.clone()));
            if seen.insert(path) {
                entry.0 = entry.0.saturating_sub(1);
            }
        }
    }
    for (left, size, hash) in inodes.into_values() {
        if left == 0 {
            *weights.entry(hash).or_default() += size as f64;
        }
    }
    weights
}

pub fn board_of(
    state: &State,
    settings: &Settings,
    controls: &Snapshot,
    torrents: &Torrents,
    now: f64,
) -> Value {
    let empty = Standing::default();
    let trackers: Vec<Value> = settings
        .sites
        .iter()
        .map(|site| {
            let seeds = seeded_on(state, settings, torrents, site);
            tracker_board(
                site,
                state.trackers.get(&site.name).unwrap_or(&empty),
                Some(seeds),
            )
        })
        .collect();
    let mut slices: Vec<(Origin, f64)> = vec![];
    for t in torrents.values().filter(|t| t.category == FARM) {
        let origin = origin_of(t).unwrap_or(UNKNOWN).to_string();
        let weight = state
            .farm_disk
            .get(&t.hash)
            .copied()
            .unwrap_or(t.size as f64);
        let key = (
            origin.clone(),
            shown_tracker(&origin, &tracker_of(state, settings, t)),
        );
        match slices.iter_mut().find(|(k, _)| *k == key) {
            Some((_, size)) => *size += weight,
            None => slices.push((key, weight)),
        }
    }
    slices.sort_by(|a, b| b.1.total_cmp(&a.1));
    json!({
        "updated_at": timestamp_text(now),
        "trackers": trackers,
        "controls": controls,
        "farm": {
            "budget_gb": gigabytes(settings.farm_size),
            "slices": slices.iter().map(|((o, t), size)| json!({"origin": o, "tracker": t, "gb": gigabytes(*size)})).collect::<Vec<_>>(),
        },
        "origins": origins_board(state),
    })
}

pub fn waiting_board(state: &State, settings: &Settings, controls: &Snapshot) -> Value {
    let empty = Standing::default();
    let trackers: Vec<Value> = settings
        .sites
        .iter()
        .map(|site| tracker_board(site, state.trackers.get(&site.name).unwrap_or(&empty), None))
        .collect();
    json!({
        "updated_at": null,
        "trackers": trackers,
        "controls": controls,
        "farm": {"budget_gb": gigabytes(settings.farm_size), "slices": []},
        "origins": [],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::farm::fakes::*;

    fn account(uploaded: i64, downloaded: i64) -> Account {
        Account {
            uploaded,
            downloaded,
            allowed: true,
            ..Account::default()
        }
    }

    #[test]
    fn the_ledger_counts_each_torrent_under_its_origin_and_tracker() {
        let qbt = FakeQbt::default();
        let mut state = State::default();
        let mut movie = torrent("m", "movies");
        movie.downloaded = 100;
        movie.uploaded = 50;
        movie.tracker = ANNOUNCE.into();
        let mut farm = torrent("f", FARM);
        farm.uploaded = 70;
        farm.seeding_time = 3600;
        let torrents: Torrents = [movie, farm]
            .into_iter()
            .map(|t| (t.hash.clone(), t))
            .collect();
        record(&qbt, &mut state, &torrents, &settings(), 1000.0);
        assert_eq!(
            ("radarr".to_string(), "alpha".to_string()),
            state.origins["m"]
        );
        assert_eq!(
            ("farm".to_string(), "other".to_string()),
            state.origins["f"]
        );
        assert_eq!((3600, 0), state.zen["f"]);
        let board = origins_board(&state);
        assert_eq!("farm", board[0]["origin"]);
        assert_eq!(Value::Null, board[0]["tracker"]);
        assert_eq!("alpha", board[1]["tracker"]);
    }

    #[test]
    fn a_past_freeleech_grab_still_counts_no_download() {
        let mut state = State::default();
        state.free.insert("f".into(), 0.0);
        state.free.insert("gone".into(), 0.0);
        let mut farm = torrent("f", FARM);
        farm.downloaded = 500;
        let torrents: Torrents = [(farm.hash.clone(), farm)].into();
        record(
            &FakeQbt::default(),
            &mut state,
            &torrents,
            &settings(),
            10.0,
        );
        assert_eq!((0, 0), state.transfers["f"]);
        assert!(!state.free.contains_key("gone"));
    }

    #[test]
    fn totals_entered_by_hand_follow_the_transfers_made_since() {
        let mut settings = settings();
        settings.sites[0].key.clear();
        let site = settings.sites[0].clone();
        let mut state = State::default();
        let mut totals = Totals {
            uploaded_gb: 3.0,
            downloaded_gb: 1.0,
            at: 1000.0,
        };
        let gb = GB as i64;
        let on_alpha = |hash: &str, added_on: i64, uploaded: i64, downloaded: i64| {
            let mut t = torrent(hash, FARM);
            t.tracker = ANNOUNCE.into();
            t.added_on = added_on;
            t.uploaded = uploaded;
            t.downloaded = downloaded;
            t
        };
        let mut count = |list: Vec<Torrent>, totals: Option<&Totals>| {
            let torrents: Torrents = list.into_iter().map(|t| (t.hash.clone(), t)).collect();
            count_by_hand(&mut state, &settings, &torrents, &site, totals)
                .map(|found| (found.uploaded, found.downloaded))
        };
        assert_eq!(None, count(vec![on_alpha("old", 5, 50, 50)], None));
        let mut elsewhere = on_alpha("public", 2000, 70, 70);
        elsewhere.tracker = "https://nyaa.example/announce".into();
        let old = on_alpha("old", 5, 50, 50);
        assert_eq!(
            Some((3 * gb, gb)),
            count(vec![old, elsewhere], Some(&totals))
        );
        let moved = vec![on_alpha("old", 5, 60, 50), on_alpha("new", 1500, 4, 9)];
        assert_eq!(Some((3 * gb + 14, gb + 9)), count(moved, Some(&totals)));
        assert_eq!(Some((3 * gb + 14, gb + 9)), count(vec![], Some(&totals)));
        let back = vec![on_alpha("old", 5, 61, 50), on_alpha("new", 1600, 2, 1)];
        assert_eq!(Some((3 * gb + 17, gb + 10)), count(back, Some(&totals)));
        totals.uploaded_gb = 5.0;
        totals.at = 3000.0;
        let again = vec![on_alpha("old", 5, 61, 50), on_alpha("new", 1600, 2, 1)];
        assert_eq!(Some((5 * gb, gb)), count(again, Some(&totals)));
    }

    #[test]
    fn the_day_keeps_the_account_and_what_moved_since_yesterday() {
        let mut standing = Standing::default();
        let now = 1_800_000_000.0;
        record_day(
            &mut standing,
            2.0,
            4,
            Some(&account(300 * GB as i64, 100 * GB as i64)),
            now - DAY,
        );
        let mut later = account(400 * GB as i64, 120 * GB as i64);
        later.actual = Some(380 * GB as i64);
        record_day(&mut standing, 2.0, 5, Some(&later), now);
        let today = standing.daily.last().unwrap();
        assert_eq!(2, standing.daily.len());
        assert_eq!(Some(3.33), today.ratio);
        assert_eq!(Some(80.0), today.uploaded_day_gb);
        assert_eq!(Some(380.0), today.actual_gb);
        assert_eq!(Some(20.0), today.downloaded_day_gb);
        assert_eq!(Some(80.0), today.left_gb);
        assert_eq!(Some(5), today.seeds);
    }

    #[test]
    fn the_tiers_sort_with_the_floor_and_tell_how_far_each_is() {
        let tiers = tiers_of(
            Some(&account(150, 100)),
            &crate::state::fakes::site("alpha"),
        );
        let names: Vec<&str> = tiers.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(vec!["blocked", "even", "floor", "goal"], names);
    }

    #[test]
    fn the_tiers_and_the_account_tell_the_ratio_without_the_upload_credit() {
        let mut held = account(300 * GB as i64, 100 * GB as i64);
        held.actual = Some(80 * GB as i64);
        let site = crate::state::fakes::site("alpha");
        let tiers = tiers_of(Some(&held), &site);
        let even = tiers.iter().find(|t| t["name"] == "even").unwrap();
        assert_eq!(json!(-200.0), even["gap_gb"]);
        assert_eq!(json!(20.0), even["actual_gap_gb"]);
        let board = account_board(Some(&held), &Standing::default(), 2.0);
        assert_eq!(json!(3.0), board["ratio"]);
        assert_eq!(json!(0.8), board["actual_ratio"]);
        assert_eq!(
            Value::Null,
            tiers_of(Some(&account(1, 1)), &site)[0]["actual_gap_gb"]
        );
    }

    #[test]
    fn each_tier_follows_the_settings_of_its_tracker() {
        let mut site = crate::state::fakes::site("alpha");
        site.blocked = 0.5;
        site.even = 1.5;
        site.goal = 4.0;
        let ratios: Vec<f64> = tiers_of(None, &site)
            .iter()
            .map(|t| t["ratio"].as_f64().unwrap())
            .collect();
        assert_eq!(vec![0.5, 1.5, 2.0, 4.0], ratios);
    }

    #[test]
    fn the_farm_weighs_only_the_files_no_one_else_links() {
        let mut cross = torrent("x", FARM);
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        cross.size = 10;
        let mut twin = torrent("t", FARM);
        twin.save_path = "/data/torrents/farm".into();
        twin.size = 4;
        let mut unread = torrent("u", FARM);
        unread.size = 7;
        let library = torrent("l", "shows");
        let torrents: Torrents = [cross, twin, unread, library]
            .into_iter()
            .map(|t| (t.hash.clone(), t))
            .collect();
        let qbt = FakeQbt {
            files: [
                (
                    "x",
                    vec!["Show/linked.mkv", "Show/alone.mkv", "Show/shared.mkv"],
                ),
                ("t", vec!["shared.mkv"]),
                ("l", vec!["linked.mkv"]),
            ]
            .into_iter()
            .map(|(hash, names)| (hash.into(), names.into_iter().map(Into::into).collect()))
            .collect(),
            ..FakeQbt::default()
        };
        let file = |inode, links, size| DiskFile {
            inode: (1, inode),
            links,
            size,
        };
        let disk = FakeDisk {
            files: [
                (
                    "/data/torrents/cross-seed/Alpha/Show/linked.mkv",
                    file(1, 2, 6),
                ),
                (
                    "/data/torrents/cross-seed/Alpha/Show/alone.mkv",
                    file(2, 1, 3),
                ),
                (
                    "/data/torrents/cross-seed/Alpha/Show/shared.mkv",
                    file(3, 2, 1),
                ),
                ("/data/torrents/farm/shared.mkv", file(3, 2, 1)),
            ]
            .into_iter()
            .map(|(path, found)| (path.into(), found))
            .collect(),
            ..FakeDisk::default()
        };
        let weights = farm_disk(&qbt, &disk, &torrents);
        assert_eq!(3.0, weights["x"]);
        assert_eq!(1.0, weights["t"]);
        assert_eq!(7.0, weights["u"]);
        assert!(!weights.contains_key("l"));
    }

    #[test]
    fn the_farm_takes_one_link_off_per_path_and_skips_an_unlisted_torrent() {
        let first = torrent("a", FARM);
        let second = torrent("b", FARM);
        let unlisted = torrent("c", FARM);
        let torrents: Torrents = [first, second, unlisted]
            .into_iter()
            .map(|t| (t.hash.clone(), t))
            .collect();
        let qbt = FakeQbt {
            files: [("a", "same.mkv"), ("b", "same.mkv")]
                .into_iter()
                .map(|(hash, name)| (hash.into(), vec![name.into()]))
                .collect(),
            unlisted: ["c".to_string()].into(),
            ..FakeQbt::default()
        };
        let disk = FakeDisk {
            files: [(
                "/data/torrents/farm/same.mkv".to_string(),
                DiskFile {
                    inode: (1, 1),
                    links: 2,
                    size: 9,
                },
            )]
            .into(),
            ..FakeDisk::default()
        };
        let weights = farm_disk(&qbt, &disk, &torrents);
        assert_eq!(0.0, weights["a"]);
        assert_eq!(0.0, weights["b"]);
        assert!(!weights.contains_key("c"));
    }

    #[test]
    fn the_board_counts_the_weighed_disk_of_the_farm() {
        let mut cross = torrent("x", FARM);
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        cross.size = 3 * GB as i64;
        let torrents: Torrents = [(cross.hash.clone(), cross)].into_iter().collect();
        let mut state = State::default();
        state.farm_disk.insert("x".into(), GB);
        let snapshot = Snapshot {
            switches: BTreeMap::new(),
            numbers: BTreeMap::new(),
            totals: BTreeMap::new(),
        };
        let board = board_of(&state, &settings(), &snapshot, &torrents, 0.0);
        assert_eq!(1.0, board["farm"]["slices"][0]["gb"]);
    }

    #[test]
    fn the_board_splits_the_farm_disk_by_origin() {
        let mut state = State::default();
        state.trackers.insert(
            "alpha".into(),
            Standing {
                shown_account: Some(account(150, 100)),
                ..Standing::default()
            },
        );
        let mut cross = torrent("x", FARM);
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        cross.size = 3 * GB as i64;
        cross.tracker = ANNOUNCE.into();
        let farm = torrent("f", FARM);
        let torrents: Torrents = [cross, farm]
            .into_iter()
            .map(|t| (t.hash.clone(), t))
            .collect();
        let snapshot = Snapshot {
            switches: BTreeMap::new(),
            numbers: BTreeMap::new(),
            totals: BTreeMap::new(),
        };
        let board = board_of(&state, &settings(), &snapshot, &torrents, 0.0);
        assert_eq!("cross-seed", board["farm"]["slices"][0]["origin"]);
        assert_eq!(3.0, board["farm"]["slices"][0]["gb"]);
        assert_eq!("1970-01-01T00:00:00+00:00", board["updated_at"]);
        let alpha = &board["trackers"][0];
        assert_eq!("alpha", alpha["name"]);
        assert_eq!("ALPHA", alpha["display_name"]);
        assert_eq!(1, alpha["seeds"]);
        assert_eq!(4, alpha["tiers"].as_array().unwrap().len());
    }

    #[test]
    fn each_tracker_counts_only_its_own_seeds() {
        let mut settings = settings();
        settings.sites.push(crate::state::fakes::site("beta"));
        let mut a = torrent("a", FARM);
        a.tracker = ANNOUNCE.into();
        let mut b = torrent("b", FARM);
        b.tracker = "https://beta.example/announce".into();
        let mut c = torrent("c", FARM);
        c.tracker = "https://beta.example/announce".into();
        let torrents: Torrents = [a, b, c].into_iter().map(|t| (t.hash.clone(), t)).collect();
        let state = State::default();
        assert_eq!(
            1,
            seeded_on(&state, &settings, &torrents, &settings.sites[0])
        );
        assert_eq!(
            2,
            seeded_on(&state, &settings, &torrents, &settings.sites[1])
        );
    }
}
