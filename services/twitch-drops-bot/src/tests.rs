use crate::healthy;
use crate::miner::Miner;
use crate::offers::{Choice, Offers};
use crate::page::Page;
use common::discord::Channel;
use jiff::Timestamp;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use tempfile::TempDir;
use tiny_http::{Header, Method, Request, Response, Server};

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

#[derive(Default)]
struct World {
    listed: Vec<String>,
    campaigns: Vec<Value>,
    messages: Vec<(u64, Value)>,
    posted: u64,
    writes: usize,
    logins: usize,
    limited: bool,
    miner_down: bool,
}

impl World {
    fn miner(&mut self, method: &Method, url: &str, signed: bool, body: &Value) -> (u16, Value) {
        if url == "/api/auth/login" {
            if body["password"] != "secret" {
                return (401, json!({}));
            }
            self.logins += 1;
            return (200, json!({"success": true}));
        }
        if !signed {
            return (401, json!({}));
        }
        if self.miner_down {
            return (503, json!({}));
        }
        if url == "/static/app.js" {
            return (200, json!("const miner = 1;"));
        }
        if *method == Method::Post {
            self.listed = serde_json::from_value(body["games_to_watch"].clone()).unwrap();
            return (200, json!({"success": true}));
        }
        if url == "/api/campaigns" {
            return (200, json!({"campaigns": self.campaigns}));
        }
        let available: Vec<&Value> = self.campaigns.iter().map(|one| &one["game_name"]).collect();
        (
            200,
            json!({"games_to_watch": self.listed, "games_available": available}),
        )
    }

    fn discord(&mut self, method: &Method, url: &str, body: Value) -> (u16, Value) {
        if self.limited {
            self.limited = false;
            return (429, json!({"retry_after": 0.01}));
        }
        self.writes += 1;
        if *method == Method::Post {
            self.posted += 1;
            self.messages.push((self.posted, body));
            return (200, json!({"id": self.posted.to_string()}));
        }
        let id: u64 = url.rsplit('/').next().unwrap().parse().unwrap();
        let Some(index) = self.messages.iter().position(|(found, _)| *found == id) else {
            return (404, json!({"message": "Unknown Message"}));
        };
        if *method == Method::Delete {
            self.messages.remove(index);
            return (204, Value::Null);
        }
        self.messages[index].1 = body;
        (200, json!({"id": id.to_string()}))
    }

    fn answer(&mut self, mut request: Request) {
        let mut text = String::new();
        request.as_reader().read_to_string(&mut text).unwrap();
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|header| header.field.equiv(name))
                .map(|header| header.value.to_string())
                .unwrap_or_default()
        };
        let url = request.url().to_string();
        let (code, reply) = if url.starts_with("/api/") || url.starts_with("/static/") {
            let signed = header("Cookie") == "tdm_session=abc";
            if header("X-TDM-Request") == "1" {
                self.miner(request.method(), &url, signed, &body)
            } else {
                (403, json!({}))
            }
        } else if header("Authorization") == "Bot token" {
            self.discord(request.method(), &url, body)
        } else {
            (401, json!({}))
        };
        let mut response = Response::from_string(reply.to_string()).with_status_code(code);
        if url == "/api/auth/login" && code == 200 {
            let cookie = "tdm_session=abc; HttpOnly; Secure; Path=/";
            response.add_header(Header::from_bytes("Set-Cookie", cookie).unwrap());
        }
        let _ = request.respond(response);
    }
}

struct Scene {
    world: Arc<Mutex<World>>,
    base: String,
    folder: TempDir,
    offers: Offers,
}

fn open(base: &str, folder: &TempDir, password: &str) -> Offers {
    Offers::open(
        Miner::new(base, password),
        Channel::new(&format!("{base}/discord"), "token", 7),
        folder.path().join("state.json"),
    )
    .unwrap()
}

fn scene(listed: &[&str], campaigns: Vec<Value>) -> Scene {
    let world = Arc::new(Mutex::new(World {
        listed: listed.iter().map(|name| name.to_string()).collect(),
        campaigns,
        ..World::default()
    }));
    let server = Server::http("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.server_addr().to_ip().unwrap());
    let shared = Arc::clone(&world);
    thread::spawn(move || {
        for request in server.incoming_requests() {
            shared.lock().unwrap().answer(request);
        }
    });
    let folder = tempfile::tempdir().unwrap();
    let offers = open(&base, &folder, "secret");
    Scene {
        world,
        base,
        folder,
        offers,
    }
}

fn date(second: i64) -> String {
    let date = Timestamp::from_second(second).unwrap().to_string();
    date.replace('Z', "+00:00")
}

fn campaign(game: &str, start: i64, end: i64) -> Value {
    json!({
        "id": format!("{game}-{start}"),
        "name": format!("{game} week"),
        "game_name": game,
        "game_box_art_url": "https://example.test/{width}x{height}.jpg",
        "starts_at": date(start),
        "ends_at": date(end),
        "linked": true,
        "finished": false,
        "drops": [{
            "name": "Drop",
            "required_minutes": 60,
            "benefits": [{"name": "Blue hat"}],
        }],
    })
}

fn live(game: &str) -> Value {
    campaign(game, NOW - DAY, NOW + DAY)
}

impl Scene {
    fn refresh(&mut self, now: i64) {
        self.offers.refresh(now).unwrap();
    }

    fn press(&mut self, message: &str, choice: Choice) {
        self.offers.press(message, choice, NOW).unwrap();
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn body(&self, index: usize) -> Value {
        self.world().messages[index].1.clone()
    }

    fn ids(&self) -> Vec<u64> {
        self.world().messages.iter().map(|(id, _)| *id).collect()
    }

    fn waits(&self, index: usize) -> bool {
        let body = self.body(index);
        let buttons = &body["components"][0]["components"];
        body["embeds"][0]["title"].is_string()
            && buttons[0]["label"] == "Miner"
            && buttons[1]["label"] == "Masquer"
    }
}

#[test]
fn every_game_but_the_listed_ones_is_offered_once_with_a_notification() {
    let mut scene = scene(
        &["Rust"],
        vec![live("rust"), live("Apex"), live("Valorant")],
    );
    scene.refresh(NOW);
    scene.refresh(NOW);
    assert_eq!(vec![1, 2], scene.ids());
    assert_eq!("Apex", scene.body(0)["embeds"][0]["title"]);
    assert_eq!("Valorant", scene.body(1)["embeds"][0]["title"]);
    assert!((0..2).all(|index| scene.waits(index) && scene.body(index)["flags"].is_null()));
    assert_eq!(2, scene.world().writes);
    assert_eq!(1, scene.world().logins);
}

#[test]
fn the_message_shows_what_the_campaign_gives() {
    let (start, end) = (NOW + DAY, NOW + 2 * DAY);
    let mut unlinked = campaign("Apex", start, end);
    unlinked["linked"] = json!(false);
    let mut scene = scene(&[], vec![unlinked]);
    scene.refresh(NOW);
    let embed = &scene.body(0)["embeds"][0];
    assert_eq!("⚠️ Compte non lié", embed["description"]);
    assert_eq!(
        "https://example.test/285x380.jpg",
        embed["thumbnail"]["url"]
    );
    assert_eq!(
        format!("Du <t:{start}:f> au <t:{end}:f>\n• Blue hat (60 min)"),
        embed["fields"][0]["value"]
    );
}

#[test]
fn a_huge_campaign_stays_under_the_limits_of_discord() {
    let mut scene = scene(&[], Vec::new());
    for index in 0..9 {
        let mut huge = campaign("Apex", NOW + index, NOW + DAY);
        huge["name"] = json!("n".repeat(400));
        let drop = json!({
            "name": "Drop",
            "required_minutes": 60,
            "benefits": [{"name": "b".repeat(300)}],
        });
        huge["drops"] = json!(vec![drop; 30]);
        scene.world().campaigns.push(huge);
    }
    scene.refresh(NOW);
    let embed = &scene.body(0)["embeds"][0];
    let length = |value: &Value| value.as_str().unwrap().chars().count();
    let fields = embed["fields"].as_array().unwrap();
    assert!(fields.iter().all(|field| length(&field["value"]) <= 1024));
    let total: usize = fields
        .iter()
        .map(|field| length(&field["name"]) + length(&field["value"]))
        .sum();
    assert!(total + length(&embed["title"]) + length(&embed["description"]) <= 6000);
    assert_eq!("Et 4 campagne(s) de plus", embed["description"]);
}

#[test]
fn mine_adds_the_game_last_and_deletes_its_message() {
    let mut scene = scene(&["Rust"], vec![live("Apex"), live("Valorant")]);
    scene.refresh(NOW);
    scene.press("1", Choice::Mined);
    assert_eq!(vec!["Rust", "Apex"], scene.world().listed);
    assert_eq!(vec![2], scene.ids());
    scene.refresh(NOW);
    assert_eq!(vec![2], scene.ids());
}

#[test]
fn a_masked_game_never_comes_back_with_any_later_campaign() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.press("1", Choice::Masked);
    assert!(scene.ids().is_empty());
    scene.offers = open(&scene.base, &scene.folder, "secret");
    for week in 1..5 {
        let start = NOW + week * 7 * DAY;
        scene.world().campaigns = Vec::new();
        scene.refresh(start - DAY);
        scene.world().campaigns = vec![campaign("Apex", start, start + 3 * DAY)];
        scene.refresh(start);
    }
    assert!(scene.ids().is_empty());
    assert_eq!(1, scene.world().posted);
    assert!(scene.world().listed.is_empty());
}

fn known() -> Scene {
    let mut scene = scene(&["Rust"], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.press("1", Choice::Masked);
    let new = [live("Expo"), live("Gala")];
    scene.world().campaigns.extend(new);
    scene.refresh(NOW);
    scene
}

#[test]
fn a_new_game_is_mined_first_until_the_choice() {
    let mut scene = known();
    scene.refresh(NOW);
    assert_eq!(vec!["Expo", "Gala", "Rust"], scene.world().listed);
    assert_eq!(vec![2, 3], scene.ids());
    let body = scene.body(0);
    assert_eq!("⛏️ Miné en attendant ta réponse", body["content"]);
    assert_eq!("Garder", body["components"][0]["components"][0]["label"]);
}

#[test]
fn keeping_a_new_game_moves_it_last() {
    let mut scene = known();
    scene.press("2", Choice::Mined);
    scene.refresh(NOW);
    assert_eq!(vec!["Gala", "Rust", "Expo"], scene.world().listed);
    assert_eq!(vec![3], scene.ids());
}

#[test]
fn masking_a_new_game_takes_it_off_the_list_for_good() {
    let mut scene = known();
    scene.press("2", Choice::Masked);
    scene.refresh(NOW);
    assert_eq!(vec!["Gala", "Rust"], scene.world().listed);
    assert_eq!(vec![3], scene.ids());
}

#[test]
fn a_new_game_removed_in_the_miner_is_not_mined_again() {
    let mut scene = known();
    scene.world().listed.remove(0);
    scene.refresh(NOW);
    scene.refresh(NOW);
    assert_eq!(vec!["Gala", "Rust"], scene.world().listed);
    assert_eq!(vec![2, 3], scene.ids());
    assert!(scene.waits(0));
}

#[test]
fn the_games_of_a_first_start_wait_for_the_choice() {
    let mut scene = scene(&["Rust"], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.refresh(NOW);
    assert_eq!(vec!["Rust"], scene.world().listed);
}

fn page(scene: &Scene, password: &str, url: &str) -> (u16, String) {
    let mut page = Page {
        miner: Miner::new(&scene.base, password),
        path: scene.folder.path().join("state.json"),
    };
    let response = page.answer(url).unwrap();
    let code = response.status_code().0;
    let mut body = String::new();
    response.into_reader().read_to_string(&mut body).unwrap();
    (code, body)
}

#[test]
fn the_page_of_the_miner_gets_the_masked_games_only() {
    let mut scene = scene(
        &["Rust"],
        vec![live("Apex"), live("Rust"), live("Valorant")],
    );
    scene.refresh(NOW);
    scene.press("1", Choice::Masked);
    let expected = (200, r#"["apex"]"#.to_string());
    assert_eq!(expected, page(&scene, "secret", "/static/masked.json"));
}

#[test]
fn the_script_of_the_miner_comes_first_and_the_mask_after_it() {
    let scene = scene(&[], vec![]);
    let (code, script) = page(&scene, "secret", "/static/app.js?v=2.7.0");
    assert_eq!(200, code);
    assert!(script.starts_with("const miner = 1;\n;(() => {"));
    assert!(script.contains("/static/masked.json"));
}

#[test]
fn a_script_out_of_reach_lets_caddy_turn_to_the_miner() {
    let scene = scene(&[], vec![]);
    assert_eq!(502, page(&scene, "wrong", "/static/app.js").0);
}

#[test]
fn a_game_without_an_answer_is_offered_anew_by_its_next_campaign() {
    let long = campaign("Rust", NOW, NOW + 99 * DAY);
    let mut scene = scene(&[], vec![live("Apex"), long]);
    scene.refresh(NOW);
    scene.world().campaigns.remove(0);
    scene.refresh(NOW + 2 * DAY);
    assert_eq!(vec![1, 2], scene.ids());
    assert!(scene.waits(0));

    let next = campaign("Apex", NOW + 5 * DAY, NOW + 9 * DAY);
    scene.world().campaigns.push(next);
    scene.refresh(NOW + 3 * DAY);
    assert_eq!(vec![2, 3], scene.ids());
}

#[test]
fn a_change_in_the_miner_is_followed() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.world().listed.push("apex".into());
    scene.refresh(NOW);
    assert!(scene.ids().is_empty());
    scene.world().listed.clear();
    scene.refresh(NOW);
    assert_eq!(vec![2], scene.ids());
    assert!(scene.waits(0));
}

#[test]
fn a_miner_that_fails_keeps_the_message_and_the_choice() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.world().miner_down = true;
    assert!(scene.offers.press("1", Choice::Mined, NOW).is_err());
    assert!(scene.offers.refresh(NOW).is_err());
    assert!(scene.waits(0));
}

#[test]
fn a_message_of_no_game_changes_nothing() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.refresh(NOW);
    assert!(scene.offers.press("99", Choice::Mined, NOW).is_err());
    assert!(scene.world().listed.is_empty());
}

#[test]
fn a_finished_or_ended_campaign_is_not_offered() {
    let mut finished = live("Apex");
    finished["finished"] = json!(true);
    let ended = campaign("Rust", NOW - 2 * DAY, NOW - DAY);
    let mut scene = scene(&[], vec![finished, ended]);
    scene.refresh(NOW);
    assert!(scene.ids().is_empty());
}

#[test]
fn a_rate_limit_is_waited_for() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.world().limited = true;
    scene.refresh(NOW);
    assert_eq!(vec![1], scene.ids());
}

#[test]
fn a_message_deleted_by_hand_is_posted_again_when_it_changes() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.refresh(NOW);
    scene.world().messages.clear();
    scene.world().campaigns[0]["linked"] = json!(false);
    scene.refresh(NOW);
    assert_eq!(vec![2], scene.ids());
}

#[test]
fn a_wrong_password_is_named() {
    let mut scene = scene(&[], vec![live("Apex")]);
    scene.offers = open(&scene.base, &scene.folder, "wrong");
    let error = scene.offers.refresh(NOW).unwrap_err();
    assert!(error.contains("TWITCH_DROPS_MINER_PASSWORD"), "{error}");
}

#[test]
fn health_fails_fifteen_minutes_after_the_last_refresh() {
    assert!(healthy(NOW, NOW + 899));
    assert!(!healthy(NOW, NOW + 900));
    assert!(!healthy(0, NOW));
}
