use crate::clients::{Fail, Indexers, Qbt, Torrent};
use crate::links::Disk;
use crate::state::{Settings, Standing, State};
use crate::trackers::Site;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const DAY: f64 = 86400.0;
pub const WEEK: f64 = 7.0 * DAY;
pub const FARM: &str = "farm";
pub const CROSS_SEED: &str = "/data/torrents/cross-seed";
pub const CATEGORIES: [(&str, &str); 5] = [
    ("movies", "/data/torrents/movies"),
    ("shows", "/data/torrents/shows"),
    ("music", "/data/torrents/music"),
    ("books", "/data/torrents/books"),
    (FARM, "/data/torrents/farm"),
];
pub const LIBRARY: [&str; 4] = ["movies", "shows", "music", "books"];
const SHARE_LIMITS: [&str; 3] = [
    "max_ratio_enabled",
    "max_seeding_time_enabled",
    "max_inactive_seeding_time_enabled",
];
const SEEDING: [&str; 4] = ["uploading", "stalledUP", "queuedUP", "forcedUP"];
pub const NYAA: &str = "nyaa";
pub const OTHER: &str = "other";
pub const UNKNOWN: &str = "unknown";
const PAUSED_PROFILE: &str = "Paused";
const LIBRARY_SETTLE: i64 = 86400;
const PUBLIC_SEEDING: i64 = 7 * 86400;
const PUBLIC_SETTLE: i64 = 3600;
pub const TRACKER_CALLS: u32 = 30;

pub type Torrents = BTreeMap<String, Torrent>;

pub fn origin_of(t: &Torrent) -> Option<&'static str> {
    if t.save_path.trim_end_matches('/').starts_with(CROSS_SEED) {
        return Some("cross-seed");
    }
    match t.category.as_str() {
        "movies" => Some("radarr"),
        "shows" => Some("sonarr"),
        "books" => Some("lazylibrarian"),
        FARM => Some(FARM),
        "manual" => Some("manual"),
        _ => None,
    }
}

pub fn site_of_url<'a>(settings: &'a Settings, url: &str) -> Option<&'a Site> {
    let url = url.to_lowercase();
    settings
        .sites
        .iter()
        .find(|site| !url.is_empty() && url.contains(&site.announce))
}

pub fn tracker_of(state: &State, settings: &Settings, t: &Torrent) -> String {
    let known = state
        .origins
        .get(&t.hash)
        .map(|(_, tracker)| tracker.as_str());
    if let Some(name) = known
        && settings.site(name).is_some()
    {
        return name.into();
    }
    if let Some(site) = site_of_url(settings, &t.tracker) {
        return site.name.clone();
    }
    known.unwrap_or(OTHER).into()
}

pub fn on_site(state: &State, settings: &Settings, t: &Torrent) -> bool {
    settings.site(&tracker_of(state, settings, t)).is_some()
}

fn is_public(state: &State, settings: &Settings, t: &Torrent) -> bool {
    let from_nyaa = state
        .origins
        .get(&t.hash)
        .is_some_and(|(_, tracker)| tracker == NYAA);
    !t.tracker.is_empty() && (from_nyaa || t.private != Some(true)) && !on_site(state, settings, t)
}

fn is_owned(t: &Torrent) -> bool {
    CATEGORIES.iter().any(|(name, _)| *name == t.category)
}

pub fn is_seeding(t: &Torrent) -> bool {
    t.progress >= 1.0 && SEEDING.contains(&t.state.as_str())
}

pub fn prepare(qbt: &dyn Qbt, settings: &Settings) -> Result<(), String> {
    let categories = qbt.categories()?;
    for (name, path) in CATEGORIES {
        if !categories.iter().any(|found| found == name) {
            qbt.create_category(name, path)?;
        }
    }
    let preferences = qbt.preferences()?;
    let on = |key: &str| preferences[key].as_bool().unwrap_or(false);
    let limits: serde_json::Map<String, Value> = SHARE_LIMITS
        .iter()
        .filter(|key| on(key))
        .map(|key| (key.to_string(), json!(false)))
        .collect();
    if !limits.is_empty() {
        qbt.set_preferences(&Value::Object(limits))?;
        println!("qBittorrent no longer stops torrents at its global share limits");
    }
    if on("queueing_enabled") {
        qbt.set_preferences(&json!({"queueing_enabled": false}))?;
        println!("qBittorrent no longer queues torrents, so every torrent announces and seeds");
    }
    if settings.cross_seed_key.is_empty() {
        return Ok(());
    }
    let hook = format!(
        "curl -XPOST http://cross-seed:2468/api/webhook -H \"X-Api-Key: {}\" -d \"infoHash=%I\" -d \"includeSingleEpisodes=true\"",
        settings.cross_seed_key
    );
    if !on("autorun_enabled") || preferences["autorun_program"].as_str() != Some(hook.as_str()) {
        qbt.set_preferences(&json!({"autorun_enabled": true, "autorun_program": hook}))?;
        println!("qBittorrent now tells cross-seed about every finished torrent");
    }
    Ok(())
}

pub fn use_prowlarr(
    standing: &mut Standing,
    step: impl FnOnce(&mut Standing) -> Result<(), Fail>,
) -> Result<(), Fail> {
    match step(standing) {
        Err(Fail::Throttled { wait, disabled }) => {
            let why = if disabled {
                "has disabled the indexer after failures"
            } else {
                "asks to slow down"
            };
            println!(
                "Prowlarr {why}, ratio leaves it alone for {} minutes",
                wait / 60.0
            );
            Ok(())
        }
        other => other,
    }
}

pub fn under_floor(site: &Site, account: Option<&crate::clients::Account>) -> bool {
    account.is_none_or(|a| (a.uploaded as f64) < site.floor * a.downloaded as f64)
}

pub fn weigh_floor(
    site: &Site,
    standing: &mut Standing,
    account: Option<&crate::clients::Account>,
) {
    let paused = under_floor(site, account);
    if paused && !standing.paused {
        println!(
            "Paused: the Account ratio of {} is unknown or under {}, ratio spends no download on it",
            site.display, site.floor
        );
    }
    if standing.paused && !paused {
        println!(
            "Resumed: the Account ratio of {} is back over {}",
            site.display, site.floor
        );
    }
    standing.paused = paused;
}

pub fn hold(
    prowlarr: &dyn Indexers,
    site: &Site,
    standing: &mut Standing,
    wanted: bool,
) -> Result<(), Fail> {
    if standing.held == Some(wanted) || site.indexers.is_empty() {
        return Ok(());
    }
    for indexer in &site.indexers {
        let restore = standing.restore.get(indexer).copied();
        match prowlarr.hold(indexer, wanted, PAUSED_PROFILE, restore) {
            Ok(Some(before)) if wanted => {
                standing.restore.insert(indexer.clone(), before);
            }
            Ok(_) => {
                standing.restore.remove(indexer);
            }
            Err(throttled @ Fail::Throttled { .. }) => return Err(throttled),
            Err(error) => {
                let verb = if wanted { "hold" } else { "release" };
                println!("Cannot {verb} {} in Prowlarr: {error}", site.display);
                return Ok(());
            }
        }
    }
    standing.held = Some(wanted);
    let how = if wanted { "held" } else { "open again" };
    println!("{} is {how} for Radarr and Sonarr", site.display);
    Ok(())
}

fn into_farm(qbt: &dyn Qbt, t: &mut Torrent) -> Result<(), String> {
    let hashes = [t.hash.clone()];
    qbt.keep_in_place(&hashes)?;
    qbt.set_category(&hashes, FARM)?;
    qbt.reset_share_limits(&hashes)?;
    if t.progress >= 1.0 && t.state.starts_with("stopped") {
        qbt.start(&hashes)?;
        t.state = "stalledUP".into();
    }
    t.category = FARM.into();
    Ok(())
}

pub fn file_library(
    qbt: &dyn Qbt,
    disk: &dyn Disk,
    settings: &Settings,
    state: &State,
    torrents: &mut Torrents,
) -> Result<(), String> {
    let hashes: Vec<String> = torrents.keys().cloned().collect();
    for hash in hashes {
        let t = &torrents[&hash];
        if t.progress < 1.0 || !on_site(state, settings, t) {
            continue;
        }
        let home = library_of(&t.save_path);
        let leaving = LIBRARY.contains(&t.category.as_str()) && t.seeding_time >= LIBRARY_SETTLE;
        let back = t.category == FARM && home.is_some();
        if !leaving && !back {
            continue;
        }
        let root = t.save_path.trim_end_matches('/').to_string();
        let names = match qbt.files(&hash) {
            Ok(names) => names,
            Err(error) => {
                println!("Cannot list the files of {}: {error}", t.name);
                continue;
            }
        };
        let paths: Vec<String> = names.iter().map(|name| format!("{root}/{name}")).collect();
        let Some(held) = disk.in_library(&paths) else {
            continue;
        };
        let t = torrents.get_mut(&hash).expect("listed above");
        if leaving && !held {
            let category = t.category.clone();
            into_farm(qbt, t)?;
            println!(
                "Moved {} from {category} to the Farm, the Library no longer holds its files",
                t.name
            );
        } else if back && held {
            let category = home.expect("checked above");
            qbt.set_category(std::slice::from_ref(&hash), category)?;
            t.category = category.into();
            println!(
                "Moved {} from the Farm back to {category}, the Library still holds its files",
                t.name
            );
        }
    }
    Ok(())
}

fn library_of(save_path: &str) -> Option<&'static str> {
    let path = save_path.trim_end_matches('/');
    CATEGORIES
        .iter()
        .filter(|(name, _)| LIBRARY.contains(name))
        .find(|(_, root)| path == *root || path.starts_with(&format!("{root}/")))
        .map(|(name, _)| *name)
}

fn shares_its_folder(t: &Torrent, torrents: &Torrents) -> bool {
    torrents
        .values()
        .any(|o| o.hash != t.hash && o.save_path == t.save_path && o.size == t.size)
}

pub fn clean_public(
    qbt: &dyn Qbt,
    settings: &Settings,
    state: &State,
    torrents: &mut Torrents,
) -> Result<(), String> {
    let done: Vec<(String, &'static str)> = torrents
        .values()
        .filter(|t| is_owned(t) && is_public(state, settings, t) && t.progress >= 1.0)
        .filter_map(|t| {
            if t.uploaded >= t.size && t.size > 0 && t.seeding_time >= PUBLIC_SETTLE {
                Some((t.hash.clone(), "reached ratio 1"))
            } else if t.seeding_time >= PUBLIC_SEEDING {
                Some((t.hash.clone(), "seeded a week"))
            } else {
                None
            }
        })
        .collect();
    for (hash, why) in done {
        let keep = shares_its_folder(&torrents[&hash], torrents);
        qbt.delete(std::slice::from_ref(&hash), !keep)?;
        let gone = torrents.remove(&hash).expect("listed above");
        println!("Removed {}, a Public torrent that {why}", gone.name);
    }
    Ok(())
}

pub fn tag(qbt: &dyn Qbt, torrents: &Torrents) -> Result<(), String> {
    let origins = [
        "cross-seed",
        "radarr",
        "sonarr",
        "lazylibrarian",
        FARM,
        "manual",
    ];
    let mut wanted: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut stale: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for t in torrents.values() {
        let name = origin_of(t);
        let tags: BTreeSet<&str> = t
            .tags
            .split(',')
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .collect();
        if let Some(name) = name
            && !tags.contains(name)
        {
            wanted.entry(name).or_default().push(t.hash.clone());
        }
        for old in tags.into_iter().filter(|old| Some(*old) != name) {
            stale.entry(old.into()).or_default().push(t.hash.clone());
        }
    }
    for (name, hashes) in wanted {
        qbt.add_tags(&hashes, name)?;
    }
    for (name, hashes) in stale {
        qbt.remove_tags(&hashes, &name)?;
    }
    let unused: Vec<String> = qbt
        .tags()?
        .into_iter()
        .filter(|name| !origins.contains(&name.as_str()))
        .collect();
    if !unused.is_empty() {
        qbt.delete_tags(&unused)?;
    }
    Ok(())
}

#[cfg(test)]
pub mod fakes {
    use super::*;
    use crate::clients::{Account, Tracker};
    pub use crate::links::DiskFile;
    use crate::state::GB;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct FakeQbt {
        pub torrents: RefCell<Vec<Torrent>>,
        pub calls: RefCell<Vec<String>>,
        pub preferences: RefCell<Value>,
        pub tags: RefCell<Vec<String>>,
        pub files: HashMap<String, Vec<String>>,
        pub unlisted: BTreeSet<String>,
    }

    impl FakeQbt {
        fn note(&self, call: String) -> Result<(), String> {
            self.calls.borrow_mut().push(call);
            Ok(())
        }

        pub fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl Qbt for FakeQbt {
        fn torrents(&self) -> Result<Vec<Torrent>, String> {
            Ok(self.torrents.borrow().clone())
        }
        fn delete(&self, hashes: &[String], delete_files: bool) -> Result<(), String> {
            self.note(format!("delete {} {delete_files}", hashes.join("|")))
        }
        fn start(&self, hashes: &[String]) -> Result<(), String> {
            self.note(format!("start {}", hashes.join("|")))
        }
        fn set_category(&self, hashes: &[String], category: &str) -> Result<(), String> {
            self.note(format!("category {} {category}", hashes.join("|")))
        }
        fn categories(&self) -> Result<Vec<String>, String> {
            Ok(vec!["movies".into()])
        }
        fn create_category(&self, name: &str, _path: &str) -> Result<(), String> {
            self.note(format!("create {name}"))
        }
        fn add_tags(&self, hashes: &[String], tag: &str) -> Result<(), String> {
            self.note(format!("tag {} {tag}", hashes.join("|")))
        }
        fn remove_tags(&self, hashes: &[String], tag: &str) -> Result<(), String> {
            self.note(format!("untag {} {tag}", hashes.join("|")))
        }
        fn tags(&self) -> Result<Vec<String>, String> {
            Ok(self.tags.borrow().clone())
        }
        fn delete_tags(&self, names: &[String]) -> Result<(), String> {
            self.note(format!("deletetags {}", names.join(",")))
        }
        fn trackers(&self, _hash: &str) -> Result<Vec<String>, String> {
            Ok(vec![])
        }
        fn files(&self, hash: &str) -> Result<Vec<String>, String> {
            if self.unlisted.contains(hash) {
                return Err("down".into());
            }
            Ok(self.files.get(hash).cloned().unwrap_or_default())
        }
        fn keep_in_place(&self, hashes: &[String]) -> Result<(), String> {
            self.note(format!("inplace {}", hashes.join("|")))
        }
        fn reset_share_limits(&self, hashes: &[String]) -> Result<(), String> {
            self.note(format!("limits {}", hashes.join("|")))
        }
        fn preferences(&self) -> Result<Value, String> {
            Ok(self.preferences.borrow().clone())
        }
        fn set_preferences(&self, preferences: &Value) -> Result<(), String> {
            self.note(format!("prefs {preferences}"))
        }
    }

    #[derive(Default)]
    pub struct FakeProwlarr {
        pub throttle: bool,
        pub holds: RefCell<Vec<(String, bool, Option<i64>)>>,
        pub ranks: RefCell<Vec<(String, i64)>>,
        pub refuse: bool,
        pub already_paused: bool,
    }

    impl Indexers for FakeProwlarr {
        fn hold(
            &self,
            indexer: &str,
            paused: bool,
            _profile: &str,
            restore: Option<i64>,
        ) -> Result<Option<i64>, Fail> {
            if self.throttle {
                return Err(Fail::Throttled {
                    wait: 120.0,
                    disabled: false,
                });
            }
            self.holds
                .borrow_mut()
                .push((indexer.into(), paused, restore));
            if self.already_paused && paused {
                return Ok(None);
            }
            Ok(Some(1))
        }
        fn rank(&self, indexer: &str, priority: i64) -> Result<(), Fail> {
            if self.throttle {
                return Err(Fail::Throttled {
                    wait: 120.0,
                    disabled: false,
                });
            }
            if self.refuse {
                return Err(Fail::Other("refused".into()));
            }
            self.ranks.borrow_mut().push((indexer.into(), priority));
            Ok(())
        }
    }

    #[derive(Default)]
    pub struct FakeTracker {
        pub account: Option<Account>,
    }

    impl Tracker for FakeTracker {
        fn allow(&self, _calls: u32) {}
        fn account(&self) -> Result<Account, Fail> {
            self.account.clone().ok_or(Fail::Other("down".into()))
        }
    }

    #[derive(Default)]
    pub struct FakeDisk {
        pub linked: BTreeSet<String>,
        pub files: HashMap<String, DiskFile>,
    }

    impl Disk for FakeDisk {
        fn in_library(&self, paths: &[String]) -> Option<bool> {
            if paths.is_empty() {
                return None;
            }
            Some(paths.iter().any(|path| self.linked.contains(path)))
        }
        fn file(&self, path: &str) -> Option<DiskFile> {
            self.files.get(path).copied()
        }
    }

    pub const ANNOUNCE: &str = "https://alpha.example/announce";

    pub fn settings() -> Settings {
        let mut alpha = crate::state::fakes::site("alpha");
        alpha.indexers = vec!["3".into()];
        Settings {
            sites: vec![alpha],
            cross_seed_key: "key".into(),
            farm_size: 100.0 * GB,
        }
    }

    pub fn torrent(hash: &str, category: &str) -> Torrent {
        Torrent {
            hash: hash.into(),
            name: format!("name-{hash}"),
            category: category.into(),
            progress: 1.0,
            state: "stalledUP".into(),
            size: GB as i64,
            save_path: format!("/data/torrents/{category}"),
            tracker: "https://tracker.example/announce".into(),
            ..Torrent::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fakes::*;
    use super::*;

    fn by_hash(list: Vec<Torrent>) -> Torrents {
        list.into_iter().map(|t| (t.hash.clone(), t)).collect()
    }

    #[test]
    fn a_throttled_prowlarr_is_left_alone() {
        let prowlarr = FakeProwlarr {
            throttle: true,
            ..FakeProwlarr::default()
        };
        let mut standing = Standing {
            paused: true,
            ..Standing::default()
        };
        use_prowlarr(&mut standing, |standing| {
            hold(&prowlarr, &settings().sites[0], standing, true)
        })
        .unwrap();
        assert!(prowlarr.holds.borrow().is_empty());
    }

    #[test]
    fn a_public_torrent_leaves_after_a_week_or_at_ratio_one() {
        let qbt = FakeQbt::default();
        let mut week = torrent("week", FARM);
        week.seeding_time = 7 * 86400;
        let mut shared = torrent("shared", FARM);
        shared.uploaded = shared.size;
        shared.seeding_time = 3600;
        shared.save_path = "/data/torrents/farm/x".into();
        let mut copy = torrent("copy", FARM);
        copy.tracker = ANNOUNCE.into();
        copy.save_path = shared.save_path.clone();
        let mut young = torrent("young", FARM);
        young.save_path = "/data/torrents/farm/young".into();
        let mut torrents = by_hash(vec![week, shared, copy, young]);
        clean_public(&qbt, &settings(), &State::default(), &mut torrents).unwrap();
        assert_eq!(vec!["delete shared false", "delete week true"], qbt.calls());
        assert!(torrents.contains_key("young"));
        assert!(torrents.contains_key("copy"));
    }

    #[test]
    fn a_public_torrent_at_ratio_one_waits_for_its_import() {
        let qbt = FakeQbt::default();
        let mut fresh = torrent("fresh", "shows");
        fresh.uploaded = fresh.size * 2;
        fresh.seeding_time = 60;
        fresh.save_path = "/data/torrents/shows/fresh".into();
        let state = State::default();
        let mut torrents = by_hash(vec![fresh]);
        clean_public(&qbt, &settings(), &state, &mut torrents).unwrap();
        assert!(qbt.calls().is_empty());
    }

    #[test]
    fn a_nyaa_torrent_leaves_despite_its_private_flag() {
        let qbt = FakeQbt::default();
        let mut flagged = torrent("flagged", "shows");
        flagged.private = Some(true);
        flagged.seeding_time = 7 * 86400;
        let mut ours = torrent("ours", "movies");
        ours.private = Some(true);
        ours.tracker = ANNOUNCE.into();
        ours.seeding_time = 30 * 86400;
        let nyaa = |origin: &str| (origin.to_string(), NYAA.to_string());
        let state = State {
            origins: [
                ("flagged".to_string(), nyaa("sonarr")),
                ("ours".to_string(), nyaa("radarr")),
            ]
            .into(),
            ..State::default()
        };
        let mut torrents = by_hash(vec![flagged, ours]);
        clean_public(&qbt, &settings(), &state, &mut torrents).unwrap();
        assert_eq!(vec!["delete flagged true"], qbt.calls());
    }

    #[test]
    fn a_private_or_tracker_torrent_never_leaves() {
        let qbt = FakeQbt::default();
        let mut private = torrent("p", FARM);
        private.private = Some(true);
        private.seeding_time = 30 * 86400;
        let mut ours = torrent("c", "movies");
        ours.tracker = ANNOUNCE.into();
        ours.uploaded = ours.size * 3;
        let mut torrents = by_hash(vec![private, ours]);
        clean_public(&qbt, &settings(), &State::default(), &mut torrents).unwrap();
        assert!(qbt.calls().is_empty());
    }

    #[test]
    fn the_floor_pauses_and_the_hold_moves_the_tracker_in_prowlarr() {
        let site = &settings().sites[0];
        let mut standing = Standing::default();
        let account = crate::clients::Account {
            uploaded: 150,
            downloaded: 100,
            ..Default::default()
        };
        weigh_floor(site, &mut standing, Some(&account));
        assert!(standing.paused);
        let prowlarr = FakeProwlarr::default();
        hold(&prowlarr, site, &mut standing, true).unwrap();
        assert_eq!(
            vec![("3".to_string(), true, None)],
            *prowlarr.holds.borrow()
        );
        assert_eq!(Some(true), standing.held);
        assert_eq!(1, standing.restore["3"]);
        hold(&prowlarr, site, &mut standing, true).unwrap();
        assert_eq!(1, prowlarr.holds.borrow().len());
        let account = crate::clients::Account {
            uploaded: 250,
            downloaded: 100,
            ..Default::default()
        };
        weigh_floor(site, &mut standing, Some(&account));
        assert!(!standing.paused);
    }

    #[test]
    fn a_tracker_already_paused_is_still_opened_again() {
        let site = &settings().sites[0];
        let prowlarr = FakeProwlarr {
            already_paused: true,
            ..FakeProwlarr::default()
        };
        let mut standing = Standing {
            restore: [("3".to_string(), 1)].into(),
            ..Standing::default()
        };
        hold(&prowlarr, site, &mut standing, true).unwrap();
        assert!(standing.restore.is_empty());
        hold(&prowlarr, site, &mut standing, false).unwrap();
        assert_eq!(
            vec![
                ("3".to_string(), true, Some(1)),
                ("3".to_string(), false, None)
            ],
            *prowlarr.holds.borrow()
        );
        assert_eq!(Some(false), standing.held);
    }

    #[test]
    fn a_torrent_counts_for_the_tracker_its_announce_names() {
        let mut settings = settings();
        let mut beta = crate::state::fakes::site("beta");
        beta.announce = "beta-track".into();
        settings.sites.push(beta);
        let mut state = State::default();
        let mut t = torrent("b", "movies");
        t.tracker = "https://beta-track.example/announce".into();
        assert_eq!("beta", tracker_of(&state, &settings, &t));
        let public = torrent("p", "movies");
        assert_eq!(OTHER, tracker_of(&state, &settings, &public));
        assert!(!on_site(&state, &settings, &public));
        state
            .origins
            .insert("p".into(), ("radarr".into(), "beta".into()));
        assert!(on_site(&state, &settings, &public));
        state
            .origins
            .insert("p".into(), ("radarr".into(), "gone".into()));
        assert_eq!("gone", tracker_of(&state, &settings, &public));
        assert!(!on_site(&state, &settings, &public));
    }

    fn on_alpha(mut t: Torrent) -> Torrent {
        t.tracker = ANNOUNCE.into();
        t
    }

    #[test]
    fn a_tracker_torrent_the_library_let_go_moves_into_the_farm() {
        let mut gone = on_alpha(torrent("gone", "shows"));
        gone.seeding_time = DAY as i64;
        let mut kept = gone.clone();
        kept.hash = "kept".into();
        let mut fresh = gone.clone();
        fresh.hash = "fresh".into();
        fresh.seeding_time = 60;
        let mut public = gone.clone();
        public.hash = "public".into();
        public.tracker = "udp://tracker.example/announce".into();
        let qbt = FakeQbt {
            files: ["gone", "kept", "fresh", "public"]
                .map(|hash| (hash.to_string(), vec![format!("{hash}.mkv")]))
                .into(),
            ..FakeQbt::default()
        };
        let disk = FakeDisk {
            linked: ["/data/torrents/shows/kept.mkv".to_string()].into(),
            ..FakeDisk::default()
        };
        let mut torrents = by_hash(vec![gone, kept, fresh, public]);
        file_library(&qbt, &disk, &settings(), &State::default(), &mut torrents).unwrap();
        assert_eq!(
            vec!["inplace gone", "category gone farm", "limits gone"],
            qbt.calls()
        );
        assert_eq!(FARM, torrents["gone"].category);
        assert_eq!("shows", torrents["kept"].category);
    }

    #[test]
    fn a_farm_torrent_the_library_still_holds_goes_back_to_its_category() {
        let mut adopted = on_alpha(torrent("adopted", FARM));
        adopted.save_path = "/data/torrents/movies".into();
        let mut left = adopted.clone();
        left.hash = "left".into();
        let grabbed = on_alpha(torrent("grabbed", FARM));
        let mut cross = on_alpha(torrent("cross", FARM));
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        let qbt = FakeQbt {
            files: ["adopted", "left", "grabbed", "cross"]
                .map(|hash| (hash.to_string(), vec![format!("Movie/{hash}.mkv")]))
                .into(),
            ..FakeQbt::default()
        };
        let disk = FakeDisk {
            linked: [
                "/data/torrents/movies/Movie/adopted.mkv",
                "/data/torrents/farm/Movie/grabbed.mkv",
                "/data/torrents/cross-seed/Alpha/Movie/cross.mkv",
            ]
            .map(str::to_string)
            .into(),
            ..FakeDisk::default()
        };
        let mut torrents = by_hash(vec![adopted, left, grabbed, cross]);
        file_library(&qbt, &disk, &settings(), &State::default(), &mut torrents).unwrap();
        assert_eq!(vec!["category adopted movies"], qbt.calls());
        assert_eq!("movies", torrents["adopted"].category);
        assert_eq!(FARM, torrents["left"].category);
    }

    #[test]
    fn each_torrent_carries_only_its_origin_tag() {
        let qbt = FakeQbt::default();
        *qbt.tags.borrow_mut() = vec!["radarr".into(), "old".into()];
        let mut movie = torrent("m", "movies");
        movie.tags = "old".into();
        let mut cross = torrent("x", FARM);
        cross.save_path = "/data/torrents/cross-seed/Alpha".into();
        cross.tags = "cross-seed".into();
        let by_hand = torrent("h", "manual");
        let stray = torrent("s", "");
        tag(&qbt, &by_hash(vec![movie, cross, by_hand, stray])).unwrap();
        assert_eq!(
            vec![
                "tag h manual",
                "tag m radarr",
                "untag m old",
                "deletetags old"
            ],
            qbt.calls()
        );
    }

    #[test]
    fn prepare_turns_off_share_limits_and_queueing_and_sets_the_hook() {
        let qbt = FakeQbt::default();
        *qbt.preferences.borrow_mut() =
            json!({"max_ratio_enabled": true, "queueing_enabled": true});
        prepare(&qbt, &settings()).unwrap();
        let calls = qbt.calls();
        assert!(calls.contains(&"create farm".to_string()));
        assert!(!calls.contains(&"create movies".to_string()));
        assert!(calls.contains(&"prefs {\"max_ratio_enabled\":false}".to_string()));
        assert!(calls.contains(&"prefs {\"queueing_enabled\":false}".to_string()));
        assert!(calls.iter().any(|call| call.contains("cross-seed:2468")));
    }
}
