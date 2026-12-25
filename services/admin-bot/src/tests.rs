use crate::grabs::{App, Button, Grabs, Sources};
use common::discord::Posts;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use tempfile::TempDir;

const NOW: i64 = 1_800_000_000;
const HOUR: i64 = 3600;
const GREEN: u64 = 0x57F287;
const RED: u64 = 0xED4245;
const BLUE: u64 = 0x3498DB;
const PURPLE: u64 = 0x9B59B6;
const GREY: u64 = 0x95A5A6;

#[derive(Default)]
struct World {
    queues: BTreeMap<&'static str, Vec<Value>>,
    files: BTreeMap<i64, Value>,
    broken: bool,
    loose: Vec<Value>,
    history: BTreeMap<String, Vec<Value>>,
    torrents: BTreeMap<String, String>,
    calls: Vec<String>,
    messages: Vec<Value>,
    edits: Vec<(String, Value)>,
    wanted: BTreeMap<(&'static str, &'static str), u64>,
    since: BTreeMap<&'static str, Vec<Value>>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<World>>);

fn name(app: App) -> &'static str {
    match app {
        App::Radarr => "radarr",
        App::Sonarr => "sonarr",
        App::Qbittorrent => "qbittorrent",
    }
}

impl Sources for Fake {
    fn queue(&self, app: App) -> Result<Vec<Value>, String> {
        Ok(self
            .0
            .borrow()
            .queues
            .get(name(app))
            .cloned()
            .unwrap_or_default())
    }

    fn file(&self, _: App, record: &Value) -> Result<Option<Value>, String> {
        let id = record["movie"]["id"]
            .as_i64()
            .or(record["episode"]["episodeFileId"].as_i64())
            .unwrap_or_default();
        if self.0.borrow().broken {
            return Err("Radarr answered HTTP 404".into());
        }
        Ok(self.0.borrow().files.get(&id).cloned())
    }

    fn history(&self, _: App, hash: &str) -> Result<Vec<Value>, String> {
        Ok(self
            .0
            .borrow()
            .history
            .get(hash)
            .cloned()
            .unwrap_or_default())
    }

    fn remove(&self, app: App, id: i64) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.calls.push(format!("remove {} {id}", name(app)));
        if let Some(queue) = world.queues.get_mut(name(app)) {
            queue.retain(|record| record["id"] != json!(id));
        }
        Ok(())
    }

    fn states(&self, hashes: &[String]) -> Result<BTreeMap<String, String>, String> {
        let world = self.0.borrow();
        Ok(hashes
            .iter()
            .filter_map(|hash| Some((hash.clone(), world.torrents.get(hash)?.clone())))
            .collect())
    }

    fn start(&self, hash: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.calls.push(format!("start {hash}"));
        world.torrents.insert(hash.into(), "downloading".into());
        Ok(())
    }

    fn rename(&self, hash: &str, name: &str) -> Result<(), String> {
        self.0
            .borrow_mut()
            .calls
            .push(format!("rename {hash} {name}"));
        Ok(())
    }

    fn stop(&self, hash: &str) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        world.calls.push(format!("stop {hash}"));
        world.torrents.insert(hash.into(), "stoppedDL".into());
        Ok(())
    }

    fn loose(&self) -> Result<Vec<Value>, String> {
        let world = self.0.borrow();
        Ok(world
            .loose
            .iter()
            .filter(|torrent| {
                world
                    .torrents
                    .get(torrent["hash"].as_str().unwrap())
                    .is_some_and(|state| state.starts_with("stopped"))
            })
            .cloned()
            .collect())
    }

    fn ratios(&self) -> Vec<(String, f64)> {
        vec![("Alpha".into(), 2.35)]
    }

    fn wanted(&self, app: App, list: &str) -> Result<u64, String> {
        let world = self.0.borrow();
        Ok(world
            .wanted
            .iter()
            .find(|((found, kind), _)| *found == name(app) && *kind == list)
            .map(|(_, count)| *count)
            .unwrap_or_default())
    }

    fn since(&self, app: App, since: i64) -> Result<Vec<Value>, String> {
        let world = self.0.borrow();
        Ok(world
            .since
            .get(name(app))
            .into_iter()
            .flatten()
            .filter(|event| event["at"].as_i64().unwrap() >= since)
            .cloned()
            .collect())
    }
}

impl Posts for Fake {
    fn post(&self, body: &Value) -> Result<String, String> {
        let mut world = self.0.borrow_mut();
        world.messages.push(body.clone());
        Ok(world.messages.len().to_string())
    }

    fn edit(&self, message: &str, body: &Value) -> Result<(), String> {
        let mut world = self.0.borrow_mut();
        let index: usize = message.parse().unwrap();
        world.messages[index - 1] = body.clone();
        world.edits.push((message.into(), body.clone()));
        Ok(())
    }
}

fn release() -> Value {
    json!({
        "quality": {"quality": {"name": "Bluray-1080p"}},
        "customFormatScore": 5400,
        "languages": [{"name": "French"}, {"name": "English"}],
        "size": 9_800_000_000_u64,
        "indexer": "Alpha (Prowlarr)",
        "title": "Dune.2021.MULTi.1080p.BluRay.x265-GRP",
    })
}

fn movie(id: i64, hash: &str, has_file: bool) -> Value {
    let mut record = release();
    record["id"] = json!(id);
    record["downloadId"] = json!(hash.to_uppercase());
    let file = if has_file { 46 } else { 0 };
    record["movie"] = json!({"id": 7, "title": "Dune", "year": 2021, "movieFileId": file});
    record
}

fn episode(id: i64, hash: &str, number: i64, file: i64) -> Value {
    let mut record = release();
    record["id"] = json!(id);
    record["downloadId"] = json!(hash.to_uppercase());
    record["indexer"] = json!("Nyaa.si (Prowlarr)");
    record["series"] = json!({"title": "Frieren"});
    record["episode"] = json!({
        "seasonNumber": 1, "episodeNumber": number,
        "hasFile": file > 0, "episodeFileId": file,
    });
    record
}

fn current() -> Value {
    json!({
        "quality": {"quality": {"name": "WEBDL-1080p"}},
        "customFormatScore": 1200,
        "languages": [{"name": "French"}],
        "size": 4_200_000_000_u64,
    })
}

struct Scene {
    world: Fake,
    grabs: Grabs<Fake, Fake>,
    _folder: TempDir,
}

impl Scene {
    fn new() -> Scene {
        let folder = TempDir::new().unwrap();
        let world = Fake::default();
        let path = folder.path().join("state.json");
        let grabs = Grabs::open(world.clone(), world.clone(), path).unwrap();
        Scene {
            world,
            grabs,
            _folder: folder,
        }
    }

    fn queue(&self, app: &'static str, records: Vec<Value>) {
        let mut world = self.world.0.borrow_mut();
        for record in &records {
            let hash = record["downloadId"].as_str().unwrap().to_lowercase();
            world.torrents.entry(hash).or_insert("stoppedDL".into());
        }
        world.queues.insert(app, records);
    }

    fn refresh(&mut self, now: i64) {
        self.grabs.refresh(now).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        self.world.0.borrow().calls.clone()
    }

    fn message(&self, index: usize) -> Value {
        self.world.0.borrow().messages[index].clone()
    }

    fn count(&self) -> usize {
        self.world.0.borrow().messages.len()
    }

    fn edits(&self) -> usize {
        self.world.0.borrow().edits.len()
    }

    fn buttons(&self, index: usize) -> Vec<String> {
        self.message(index)["components"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|row| row["components"].as_array().cloned().unwrap_or_default())
            .map(|button| button["custom_id"].as_str().unwrap().to_string())
            .collect()
    }

    fn color(&self, index: usize) -> u64 {
        self.message(index)["embeds"][0]["color"].as_u64().unwrap()
    }

    fn text(&self, index: usize) -> String {
        self.message(index).to_string()
    }
}

#[test]
fn a_first_grab_starts_at_once_with_a_pause_button() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start aa"], scene.calls());
    assert_eq!(1, scene.count());
    assert_eq!(vec!["pause"], scene.buttons(0));
    assert!(scene.text(0).contains("Lancé"));
}

#[test]
fn an_upgrade_waits_stopped_for_the_admin() {
    let mut scene = Scene::new();
    scene.world.0.borrow_mut().files.insert(7, current());
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert_eq!(vec!["launch", "refuse"], scene.buttons(0));
    let text = scene.text(0);
    for part in [
        "En attente",
        "WEBDL-1080p",
        "Bluray-1080p",
        "Français, Anglais",
        "9.8 Go",
        "Alpha (Prowlarr)",
        "2.35",
        "Dune (2021)",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(!text.contains("score"), "{text}");
}

#[test]
fn an_upgrade_starts_with_its_message_when_the_launch_is_automatic() {
    let mut scene = Scene::new();
    scene.grabs.auto = true;
    scene.world.0.borrow_mut().files.insert(7, current());
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start aa"], scene.calls());
    assert_eq!(1, scene.count());
    assert_eq!(vec!["pause"], scene.buttons(0));
    let text = scene.text(0);
    assert!(
        text.contains("Lancé") && text.contains("Bluray-1080p"),
        "{text}"
    );
}

#[test]
fn a_nyaa_upgrade_starts_without_the_admin() {
    let mut scene = Scene::new();
    scene.queue("sonarr", vec![episode(1, "bb", 3, 30)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start bb"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

#[test]
fn a_running_torrent_is_not_started_again() {
    let mut scene = Scene::new();
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("aa".into(), "downloading".into());
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

#[test]
fn a_season_pack_is_one_message() {
    let mut scene = Scene::new();
    scene.queue(
        "sonarr",
        vec![episode(1, "bb", 1, 0), episode(2, "bb", 2, 0)],
    );
    scene.refresh(NOW);
    scene.refresh(NOW + 30);
    assert_eq!(1, scene.count());
    assert_eq!(vec!["start bb"], scene.calls());
    assert!(scene.text(0).contains("Frieren S01 (2 épisodes)"));
}

#[test]
fn launch_starts_the_torrent_and_offers_a_pause() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Launch, NOW).unwrap();
    assert_eq!(vec!["start aa"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

#[test]
fn refuse_removes_every_record_with_a_blocklist() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Refuse, NOW).unwrap();
    assert_eq!(vec!["remove radarr 1"], scene.calls());
    assert!(scene.buttons(0).is_empty());
    assert!(scene.text(0).contains("Refusé"));
    scene.refresh(NOW + 30);
    assert!(scene.text(0).contains("Refusé"));
}

#[test]
fn pause_stops_and_resume_starts_again() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Pause, NOW).unwrap();
    assert_eq!(vec!["resume"], scene.buttons(0));
    assert!(scene.text(0).contains("En pause"));
    scene.grabs.press("1", Button::Resume, NOW).unwrap();
    assert_eq!(vec!["start aa", "stop aa", "start aa"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

fn stop_behind_the_bot(scene: &Scene, hash: &str) {
    let mut world = scene.world.0.borrow_mut();
    world.torrents.insert(hash.into(), "stoppedDL".into());
}

#[test]
fn a_start_that_did_not_take_is_sent_again() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    stop_behind_the_bot(&scene, "aa");
    scene.refresh(NOW + 30);
    assert_eq!(vec!["start aa", "start aa"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
    assert_eq!(0, scene.edits());
}

#[test]
fn a_start_that_never_takes_ends_paused() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    stop_behind_the_bot(&scene, "aa");
    scene.refresh(NOW + HOUR);
    assert_eq!(vec!["start aa"], scene.calls());
    assert_eq!(vec!["resume"], scene.buttons(0));
}

#[test]
fn a_launch_that_did_not_take_is_sent_again() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Launch, NOW).unwrap();
    stop_behind_the_bot(&scene, "aa");
    scene.refresh(NOW + 30);
    assert_eq!(vec!["start aa", "start aa"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

#[test]
fn a_resume_outside_the_queues_that_did_not_take_is_sent_again() {
    let mut scene = Scene::new();
    loose(&scene, "cc", "stoppedDL");
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Resume, NOW).unwrap();
    stop_behind_the_bot(&scene, "cc");
    scene.refresh(NOW + 30);
    assert_eq!(vec!["start cc", "start cc"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
}

#[test]
fn a_torrent_the_admin_paused_stays_paused() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Pause, NOW + 10).unwrap();
    scene.refresh(NOW + 30);
    assert_eq!(vec!["start aa", "stop aa"], scene.calls());
    assert_eq!(vec!["resume"], scene.buttons(0));
}

#[test]
fn an_imported_grab_keeps_its_message_in_green() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.queue("radarr", vec![]);
    scene.world.0.borrow_mut().history.insert(
        "aa".into(),
        vec![json!({"eventType": "downloadFolderImported"})],
    );
    scene.refresh(NOW + 30);
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW + 60);
    assert_eq!(1, scene.edits());
    assert_eq!(1, scene.count());
    assert_eq!(GREEN, scene.color(0));
    assert_eq!("", scene.message(0)["content"]);
    assert!(scene.buttons(0).is_empty());
    assert!(scene.text(0).contains("Importé"));
}

#[test]
fn a_pack_imported_in_part_then_taken_off_the_queue_is_imported() {
    let mut scene = Scene::new();
    scene.queue("sonarr", vec![episode(1, "bb", 3, 30)]);
    scene.refresh(NOW);
    scene.queue("sonarr", vec![]);
    scene.world.0.borrow_mut().history.insert(
        "bb".into(),
        vec![
            json!({"eventType": "downloadIgnored"}),
            json!({"eventType": "downloadFolderImported"}),
        ],
    );
    scene.refresh(NOW + 30);
    assert!(scene.text(0).contains("Importé"), "{}", scene.text(0));
}

#[test]
fn a_failed_download_says_why() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.queue("radarr", vec![]);
    scene.world.0.borrow_mut().history.insert(
        "aa".into(),
        vec![json!({"eventType": "downloadFailed", "data": {"message": "No seeders"}})],
    );
    scene.refresh(NOW + 30);
    assert!(scene.text(0).contains("Échec"));
    assert!(scene.text(0).contains("No seeders"));
}

#[test]
fn a_blocked_import_shows_while_it_stays_in_the_queue() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    let mut blocked = movie(1, "aa", false);
    blocked["trackedDownloadState"] = json!("importBlocked");
    blocked["statusMessages"] = json!([{"messages": ["Not an upgrade"]}]);
    scene.queue("radarr", vec![blocked]);
    scene.refresh(NOW + 30);
    assert!(scene.text(0).contains("Not an upgrade"));
    assert!(scene.buttons(0).is_empty());
}

#[test]
fn a_grab_gone_without_a_trace_is_closed_after_an_hour() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.queue("radarr", vec![]);
    scene.refresh(NOW + 30);
    assert_eq!(0, scene.edits());
    scene.refresh(NOW + HOUR + 60);
    assert!(scene.text(0).contains("Retiré"));
}

#[test]
fn a_gone_grab_back_in_the_queue_starts_again_in_its_message() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    scene.queue("radarr", vec![]);
    scene.refresh(NOW + HOUR + 60);
    assert!(scene.text(0).contains("Retiré"));
    scene.world.0.borrow_mut().calls.clear();
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("aa".into(), "stoppedDL".into());
    scene.queue("radarr", vec![movie(2, "aa", false)]);
    scene.refresh(NOW + 2 * HOUR);
    assert!(scene.text(0).contains("Lancé"));
    assert_eq!(1, scene.world.0.borrow().messages.len());
    assert_eq!(vec!["start aa"], scene.world.0.borrow().calls);
}

#[test]
fn the_messages_survive_a_restart() {
    let folder = TempDir::new().unwrap();
    let world = Fake::default();
    let path = folder.path().join("state.json");
    world
        .0
        .borrow_mut()
        .queues
        .insert("radarr", vec![movie(1, "aa", true)]);
    world
        .0
        .borrow_mut()
        .torrents
        .insert("aa".into(), "stoppedDL".into());
    let mut grabs = Grabs::open(world.clone(), world.clone(), path.clone()).unwrap();
    grabs.refresh(NOW).unwrap();
    let mut again = Grabs::open(world.clone(), world.clone(), path).unwrap();
    again.refresh(NOW + 30).unwrap();
    assert_eq!(1, world.0.borrow().messages.len());
    assert!(world.0.borrow().calls.is_empty());
    again.press("1", Button::Launch, NOW).unwrap();
    assert_eq!(vec!["start aa"], world.0.borrow().calls);
}

#[test]
fn a_press_on_an_unknown_message_fails() {
    let mut scene = Scene::new();
    assert!(scene.grabs.press("9", Button::Launch, NOW).is_err());
}

#[test]
fn every_button_has_its_id() {
    for button in [
        Button::Launch,
        Button::Refuse,
        Button::Pause,
        Button::Resume,
    ] {
        assert_eq!(Some(button), Button::from_id(button.id()));
    }
    assert_eq!(None, Button::from_id("other"));
}

#[test]
fn one_broken_grab_lets_the_others_start() {
    let mut scene = Scene::new();
    scene.world.0.borrow_mut().broken = true;
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.queue("sonarr", vec![episode(2, "bb", 1, 0)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start bb"], scene.calls());
    scene.world.0.borrow_mut().broken = false;
    scene.refresh(NOW + 30);
    assert_eq!(2, scene.count());
}

#[test]
fn a_season_pack_with_new_episodes_starts_at_once() {
    let mut scene = Scene::new();
    let mut known = episode(1, "bb", 1, 10);
    let mut new = episode(2, "bb", 2, 0);
    for record in [&mut known, &mut new] {
        record["indexer"] = json!("Alpha (Prowlarr)");
    }
    scene.queue("sonarr", vec![known, new]);
    scene.refresh(NOW);
    assert_eq!(vec!["start bb"], scene.calls());
    assert!(scene.text(0).contains("Nouveau"));
}

#[test]
fn a_finished_torrent_asks_for_nothing() {
    let mut scene = Scene::new();
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("aa".into(), "stoppedUP".into());
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert!(!scene.buttons(0).contains(&"refuse".to_string()));
}

#[test]
fn the_message_follows_what_qbittorrent_does() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    let set = |state: &str| {
        scene
            .world
            .0
            .borrow_mut()
            .torrents
            .insert("aa".into(), state.into());
    };
    set("downloading");
    scene.refresh(NOW + 30);
    assert_eq!(vec!["pause"], scene.buttons(0));
    let set = |state: &str| {
        scene
            .world
            .0
            .borrow_mut()
            .torrents
            .insert("aa".into(), state.into());
    };
    set("stoppedDL");
    scene.refresh(NOW + 60);
    assert_eq!(vec!["resume"], scene.buttons(0));
}

#[test]
fn the_current_files_of_a_season_pack_add_up() {
    let mut scene = Scene::new();
    let mut episodes = vec![];
    for (id, file) in [(1, 10), (2, 11)] {
        scene.world.0.borrow_mut().files.insert(file, current());
        let mut record = episode(id, "bb", id, file);
        record["indexer"] = json!("Alpha (Prowlarr)");
        episodes.push(record);
    }
    scene.queue("sonarr", episodes);
    scene.refresh(NOW);
    let text = scene.text(0);
    assert!(text.contains("8.4 Go"), "{text}");
    assert!(text.contains("9.8 Go"), "{text}");
}

#[test]
fn an_episode_repeated_in_the_queue_counts_once() {
    let mut scene = Scene::new();
    let mut episodes = vec![];
    for copy in 0..5 {
        for number in [1, 2] {
            let file = 10 + number;
            scene.world.0.borrow_mut().files.insert(file, current());
            let mut record = episode(copy * 10 + number, "bb", number, file);
            record["indexer"] = json!("Alpha (Prowlarr)");
            episodes.push(record);
        }
    }
    scene.queue("sonarr", episodes);
    scene.refresh(NOW);
    let text = scene.text(0);
    assert!(text.contains("Frieren S01 (2 épisodes)"), "{text}");
    assert!(text.contains("8.4 Go"), "{text}");
}

fn loose(scene: &Scene, hash: &str, state: &str) {
    let mut world = scene.world.0.borrow_mut();
    world.torrents.insert(hash.into(), state.into());
    world.loose.push(json!({
        "hash": hash, "name": "Some.Book.2024.EPUB", "category": "manual",
        "size": 300_000_000_u64, "state": state, "progress": 0.4,
    }));
}

#[test]
fn a_stopped_torrent_outside_the_queues_offers_resume() {
    let mut scene = Scene::new();
    loose(&scene, "cc", "stoppedDL");
    scene.refresh(NOW);
    scene.refresh(NOW + 30);
    assert_eq!(1, scene.count());
    assert!(scene.calls().is_empty());
    assert_eq!(vec!["resume"], scene.buttons(0));
    let text = scene.text(0);
    assert!(text.contains("Some.Book.2024.EPUB"), "{text}");
    assert!(text.contains("manual"), "{text}");
}

#[test]
fn a_resumed_torrent_outside_the_queues_keeps_its_message_once_finished() {
    let mut scene = Scene::new();
    loose(&scene, "cc", "stoppedDL");
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Resume, NOW).unwrap();
    assert_eq!(vec!["start cc"], scene.calls());
    assert_eq!(vec!["pause"], scene.buttons(0));
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("cc".into(), "stalledUP".into());
    scene.refresh(NOW + 30);
    scene.refresh(NOW + 60);
    assert_eq!(GREEN, scene.color(0));
    assert!(scene.text(0).contains("Terminé"));
}

#[test]
fn a_torrent_outside_the_queues_gone_from_qbittorrent_is_gone() {
    let mut scene = Scene::new();
    loose(&scene, "cc", "stoppedDL");
    scene.refresh(NOW);
    scene.world.0.borrow_mut().torrents.remove("cc");
    scene.refresh(NOW + 30);
    assert!(scene.text(0).contains("Retiré"));
}

#[test]
fn a_stopped_torrent_of_the_queues_has_one_message() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    loose(&scene, "aa", "stoppedDL");
    scene.refresh(NOW);
    assert_eq!(1, scene.count());
    assert_eq!(vec!["launch", "refuse"], scene.buttons(0));
}

const DAY: i64 = 86_400;

fn event(kind: &str, reason: &str, at: i64) -> Value {
    json!({"eventType": kind, "data": {"reason": reason}, "at": at})
}

fn library(scene: &Scene) {
    let mut world = scene.world.0.borrow_mut();
    world.wanted.insert(("radarr", "cutoff"), 12);
    world.wanted.insert(("sonarr", "cutoff"), 340);
    world.wanted.insert(("radarr", "missing"), 3);
    world.wanted.insert(("sonarr", "missing"), 25);
    world.since.insert(
        "radarr",
        vec![
            event("movieFileDeleted", "Upgrade", NOW - HOUR),
            event("movieFileDeleted", "Manual", NOW - HOUR),
            event("movieFileDeleted", "Upgrade", NOW - 2 * DAY),
        ],
    );
    world.since.insert(
        "sonarr",
        vec![
            event("episodeFileDeleted", "Upgrade", NOW - HOUR),
            event("episodeFileDeleted", "Upgrade", NOW - 2 * HOUR),
            event("downloadFolderImported", "", NOW - HOUR),
        ],
    );
}

#[test]
fn the_report_counts_the_library_in_silence() {
    let mut scene = Scene::new();
    library(&scene);
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.queue("sonarr", vec![episode(2, "bb", 1, 0)]);
    scene.refresh(NOW);
    scene.grabs.report(NOW).unwrap();
    assert_eq!(3, scene.count());
    let report = scene.message(2);
    assert_eq!(json!(4096), report["flags"]);
    let text = report.to_string();
    for wanted in [
        "Films sous le cutoff : 12",
        "Épisodes sous le cutoff : 340",
        "Films manquants : 3",
        "Épisodes manquants : 25",
        "Upgrades en 24 h : 1 film, 2 épisodes",
        "Nouveaux grabs en 24 h : 2",
        "En attente de validation : 1",
    ] {
        assert!(text.contains(wanted), "{wanted} in {text}");
    }
}

#[test]
fn the_report_is_posted_every_eight_hours() {
    let mut scene = Scene::new();
    library(&scene);
    scene.grabs.report(NOW).unwrap();
    scene.grabs.report(NOW + 8 * HOUR - 1).unwrap();
    assert_eq!(1, scene.count());
    scene.grabs.report(NOW + 8 * HOUR).unwrap();
    assert_eq!(2, scene.count());
}

#[test]
fn a_report_posted_under_the_former_half_hours_does_not_hold_the_next_one() {
    let folder = TempDir::new().unwrap();
    let world = Fake::default();
    let path = folder.path().join("state.json");
    let state = json!({"grabs": {}, "reported": NOW / 1800, "primed": true, "style": 1});
    std::fs::write(&path, state.to_string()).unwrap();
    let mut grabs = Grabs::open(world.clone(), world.clone(), path).unwrap();
    grabs.report(NOW).unwrap();
    grabs.report(NOW + 30).unwrap();
    assert_eq!(1, world.0.borrow().messages.len());
}

fn scored(mut record: Value, score: i64) -> Value {
    record["customFormatScore"] = json!(score);
    for owner in ["movie", "series"] {
        if record[owner].is_object() {
            record[owner]["qualityProfileId"] = json!(7);
        }
    }
    record
}

#[test]
fn an_upgrade_below_the_cutoff_is_offered() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![scored(movie(1, "aa", true), 1800)]);
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert_eq!(vec!["launch", "refuse"], scene.buttons(0));
}

#[test]
fn an_upgrade_reaching_the_cutoff_is_offered() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![scored(movie(1, "aa", true), 2500)]);
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert_eq!(vec!["launch", "refuse"], scene.buttons(0));
}

#[test]
fn a_season_pack_below_the_cutoff_goes_on_whole() {
    let mut scene = Scene::new();
    scene.world.0.borrow_mut().files.insert(10, current());
    scene.world.0.borrow_mut().files.insert(11, current());
    scene.queue(
        "sonarr",
        vec![
            scored(episode(1, "bb", 1, 10), 1800),
            scored(episode(2, "bb", 2, 11), 1800),
        ],
    );
    scene.refresh(NOW);
    assert_eq!(vec!["start bb"], scene.calls());
    assert_eq!(1, scene.count());
}

#[test]
fn a_first_grab_below_the_cutoff_still_starts() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![scored(movie(1, "aa", false), 1800)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start aa"], scene.calls());
    assert_eq!(1, scene.count());
}

#[test]
fn a_running_upgrade_below_the_cutoff_is_left_alone() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![scored(movie(1, "aa", true), 1800)]);
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("aa".into(), "downloading".into());
    scene.refresh(NOW);
    assert!(scene.calls().is_empty());
    assert_eq!(1, scene.count());
}

#[test]
fn a_nyaa_grab_seen_first_outside_the_queues_starts_once_in_the_queue() {
    let mut scene = Scene::new();
    loose(&scene, "bb", "stoppedDL");
    scene.refresh(NOW);
    assert_eq!(vec!["resume"], scene.buttons(0));
    scene.world.0.borrow_mut().files.insert(30, current());
    scene.queue("sonarr", vec![episode(1, "bb", 3, 30)]);
    scene.refresh(NOW + 30);
    assert_eq!(vec!["start bb"], scene.calls());
    assert_eq!(1, scene.count());
    assert_eq!(vec!["pause"], scene.buttons(0));
    let text = scene.text(0);
    for part in [
        "Nyaa.si (Prowlarr)",
        "Bluray-1080p",
        "WEBDL-1080p",
        "Frieren",
    ] {
        assert!(text.contains(part), "{part} in {text}");
    }
}

#[test]
fn a_private_upgrade_seen_first_outside_the_queues_waits_for_the_admin() {
    let mut scene = Scene::new();
    loose(&scene, "aa", "stoppedDL");
    scene.refresh(NOW);
    scene.world.0.borrow_mut().files.insert(7, current());
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW + 30);
    assert!(scene.calls().is_empty());
    assert_eq!(1, scene.count());
    assert_eq!(vec!["launch", "refuse"], scene.buttons(0));
    assert!(scene.text(0).contains("Alpha (Prowlarr)"));
}

#[test]
fn a_finished_torrent_outside_the_queues_that_shows_in_a_queue_gets_a_new_message() {
    let mut scene = Scene::new();
    loose(&scene, "cc", "stoppedDL");
    scene.refresh(NOW);
    scene.grabs.press("1", Button::Resume, NOW).unwrap();
    scene
        .world
        .0
        .borrow_mut()
        .torrents
        .insert("cc".into(), "stalledUP".into());
    scene.refresh(NOW + 30);
    let edits = scene.edits();
    scene.queue("radarr", vec![movie(1, "cc", false)]);
    scene.refresh(NOW + 60);
    assert_eq!(edits, scene.edits());
    assert_eq!(2, scene.count());
    assert!(scene.text(1).contains("Dune (2021)"));
}

fn grabbed_as(scene: &Scene, hash: &str, title: &str) {
    scene.world.0.borrow_mut().history.insert(
        hash.into(),
        vec![json!({"eventType": "grabbed", "sourceTitle": title, "customFormatScore": 5400})],
    );
}

#[test]
fn a_grab_takes_back_the_title_it_was_grabbed_under() {
    let mut scene = Scene::new();
    grabbed_as(&scene, "bb", "Frieren S01E03 1080p WEB (VOSTFR, Frieren)");
    scene.queue("sonarr", vec![episode(1, "bb", 3, 0)]);
    scene.refresh(NOW);
    assert_eq!(
        vec![
            "rename bb Frieren S01E03 1080p WEB (VOSTFR, Frieren)",
            "start bb"
        ],
        scene.calls()
    );
}

#[test]
fn a_grab_under_its_own_title_is_not_renamed() {
    let mut scene = Scene::new();
    grabbed_as(&scene, "bb", "Dune.2021.MULTi.1080p.BluRay.x265-GRP");
    scene.queue("sonarr", vec![episode(1, "bb", 3, 0)]);
    scene.refresh(NOW);
    assert_eq!(vec!["start bb"], scene.calls());
}

#[test]
fn each_stage_has_its_color() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", false)]);
    scene.refresh(NOW);
    assert_eq!(PURPLE, scene.color(0));
    scene.grabs.press("1", Button::Pause, NOW).unwrap();
    assert_eq!(BLUE, scene.color(0));
    scene.queue("radarr", vec![]);
    scene.world.0.borrow_mut().history.insert(
        "aa".into(),
        vec![json!({"eventType": "downloadFailed", "data": {"message": "dead"}})],
    );
    scene.refresh(NOW + 30);
    assert_eq!(RED, scene.color(0));
    assert_eq!("", scene.message(0)["content"]);
}

#[test]
fn a_waiting_upgrade_is_blue_and_a_refused_one_grey() {
    let mut scene = Scene::new();
    scene.queue("radarr", vec![movie(1, "aa", true)]);
    scene.refresh(NOW);
    assert_eq!(BLUE, scene.color(0));
    scene.grabs.press("1", Button::Refuse, NOW).unwrap();
    assert_eq!(GREY, scene.color(0));
}
