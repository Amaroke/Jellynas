use jiff::ZonedDateTime;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

const API: &str = "https://discord.com/api/v10/webhooks";
const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";
const VIOLET: u32 = 0xA78BFA;
const ROSE: u32 = 0xFB7185;
const CELL: f64 = 143.0;
const GAP: f64 = 5.0;
const COLUMNS: usize = 2;
const INSET: f64 = 9.0;
const SCALE: f32 = 4.0;
const TEXT: &str = "#e2e8f0";
const MUTED: &str = "#94a3b8";
const BACK: &str = "#0f172a";
const TIER_COLORS: [&str; 5] = ["#fb7185", "#fbbf24", "#facc15", "#34d399", "#a78bfa"];
const REGULAR: &[u8] = include_bytes!("fonts/plex-sans-regular.ttf");
const SEMIBOLD: &[u8] = include_bytes!("fonts/plex-sans-semibold.ttf");
const PICTURE: &str = "farm.png";

pub type Send<'a> = dyn Fn(&str, &str, Vec<u8>, &str) -> Result<(u16, Value), String> + 'a;

pub struct Poster {
    url: String,
    state: PathBuf,
    last: Mutex<Option<(String, String)>>,
}

impl Poster {
    pub fn new(id: &str, token: &str, state: PathBuf) -> Option<Poster> {
        let (id, token) = (id.trim(), token.trim());
        if id.is_empty() || token.is_empty() {
            return None;
        }
        Some(Poster {
            url: format!("{API}/{id}/{token}"),
            last: Mutex::new(Self::saved(&state)),
            state,
        })
    }

    fn saved(state: &std::path::Path) -> Option<(String, String)> {
        let saved: Value = serde_json::from_slice(&fs::read(state).ok()?).ok()?;
        Some((
            saved["day"].as_str()?.to_string(),
            saved["message_id"].as_str()?.to_string(),
        ))
    }

    pub fn post(&self, board: &Value, now: &ZonedDateTime) -> Result<String, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .build()
            .into();
        let send = |method: &str, path: &str, body: Vec<u8>, kind: &str| {
            let url = format!("{}{path}", self.url);
            let request = ureq::http::Request::builder()
                .method(method)
                .uri(&url)
                .header("Content-Type", kind)
                .header("User-Agent", USER_AGENT)
                .body(body)
                .map_err(|error| error.to_string())?;
            let mut response = agent.run(request).map_err(|error| error.to_string())?;
            let status = response.status().as_u16();
            let text = response
                .body_mut()
                .read_to_string()
                .map_err(|error| error.to_string())?;
            Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
        };
        self.publish(board, now, &send)
    }

    pub fn publish(
        &self,
        board: &Value,
        now: &ZonedDateTime,
        send: &Send,
    ) -> Result<String, String> {
        let trackers = shown_trackers(board);
        let image = png_of(&svg_of(&trackers))?;
        let (body, kind) = multipart(&payload(&trackers, now), &image);
        let day = now.date().to_string();
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((saved_day, id)) = last.as_ref()
            && *saved_day == day
        {
            let (status, answer) = send("PATCH", &format!("/messages/{id}"), body.clone(), &kind)?;
            match status {
                200..=299 => return Ok(format!("Farm board edited, message {id} of {day}")),
                404 => {}
                _ => return Err(format!("Discord answered {status}: {answer}")),
            }
        }
        let (status, answer) = send("POST", "?wait=true", body, &kind)?;
        let id = match (status, answer["id"].as_str()) {
            (200..=299, Some(id)) => id.to_string(),
            _ => return Err(format!("Discord answered {status}: {answer}")),
        };
        *last = Some((day.clone(), id.clone()));
        let state = json!({"day": day, "message_id": id});
        let kept = match fs::write(&self.state, state.to_string()) {
            Ok(()) => String::new(),
            Err(error) => format!(", but cannot save {}: {error}", self.state.display()),
        };
        Ok(format!("Farm board posted, message {id} of {day}{kept}"))
    }
}

pub fn until_next_hour(now: &ZonedDateTime) -> std::time::Duration {
    let into = u64::from(now.minute().unsigned_abs()) * 60 + u64::from(now.second().unsigned_abs());
    std::time::Duration::from_secs(3600 - into.min(3599) + 30)
}

pub type Tiers = BTreeMap<String, (usize, f64)>;

fn trackers(board: &Value) -> Vec<&Value> {
    board["trackers"]
        .as_array()
        .map(|found| found.iter().collect())
        .unwrap_or_default()
}

fn shown(tracker: &Value) -> bool {
    !tracker["account"]["ratio"].is_null()
        && tracker["history"]
            .as_array()
            .is_some_and(|days| !days.is_empty())
}

pub fn ready(board: &Value) -> bool {
    !board["updated_at"].is_null() && trackers(board).into_iter().any(shown)
}

fn tier_of_tracker(tracker: &Value) -> Option<(usize, f64)> {
    let ratio = tracker["account"]["ratio"].as_f64()?;
    let reached = tracker["tiers"]
        .as_array()?
        .iter()
        .filter(|tier| tier["ratio"].as_f64().is_some_and(|tier| ratio >= tier))
        .count();
    Some((
        reached,
        tracker["account"]["floor"].as_f64().unwrap_or_default(),
    ))
}

pub fn tier_of(board: &Value) -> Tiers {
    trackers(board)
        .into_iter()
        .filter_map(|tracker| {
            let name = tracker["name"].as_str()?.to_string();
            Some((name, tier_of_tracker(tracker)?))
        })
        .collect()
}

pub fn crossed(before: &Tiers, after: &Tiers) -> bool {
    after.iter().any(|(name, (b, now))| {
        before
            .get(name)
            .is_some_and(|(a, floor)| floor == now && a != b)
    })
}

fn shown_trackers(board: &Value) -> Vec<&Value> {
    trackers(board)
        .into_iter()
        .filter(|tracker| shown(tracker))
        .collect()
}

fn payload(trackers: &[&Value], now: &ZonedDateTime) -> Value {
    let time = now
        .timestamp()
        .strftime("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string();
    let paused = trackers
        .iter()
        .any(|tracker| tracker["account"]["paused"].as_bool().unwrap_or(false));
    json!({
        "embeds": [{
            "color": if paused { ROSE } else { VIOLET },
            "image": {"url": format!("attachment://{PICTURE}")},
            "timestamp": time,
        }],
        "attachments": [{"id": 0, "filename": PICTURE}],
    })
}

pub fn multipart(payload: &Value, image: &[u8]) -> (Vec<u8>, String) {
    let boundary = format!("{:032x}", boundary_of(image));
    let mut body = Vec::new();
    let _ = write!(
        Bytes(&mut body),
        "--{boundary}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{payload}\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"{PICTURE}\"\r\nContent-Type: image/png\r\n\r\n"
    );
    body.extend_from_slice(image);
    let _ = write!(Bytes(&mut body), "\r\n--{boundary}--\r\n");
    (body, format!("multipart/form-data; boundary={boundary}"))
}

struct Bytes<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Bytes<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

fn boundary_of(seed: &[u8]) -> u128 {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    seed.iter()
        .fold(time ^ 0x9e37_79b9_7f4a_7c15, |hash, byte| {
            (hash ^ u128::from(*byte)).wrapping_mul(0x0100_0000_0100_0000_0000_0000_013b)
        })
}

pub fn png_of(svg: &str) -> Result<Vec<u8>, String> {
    let mut options = resvg::usvg::Options::default();
    let fonts = options.fontdb_mut();
    fonts.load_font_data(REGULAR.to_vec());
    fonts.load_font_data(SEMIBOLD.to_vec());
    fonts.set_sans_serif_family("IBM Plex Sans");
    let tree = resvg::usvg::Tree::from_str(svg, &options).map_err(|error| error.to_string())?;
    let size = tree.size();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(
        (size.width() * SCALE).ceil() as u32,
        (size.height() * SCALE).ceil() as u32,
    )
    .ok_or("the Farm board has no size")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(SCALE, SCALE),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().map_err(|error| error.to_string())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn figure(value: Option<f64>, digits: usize) -> String {
    let Some(value) = value else {
        return "-".into();
    };
    let text = format!("{:.*}", digits, value.abs());
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(digit);
    }
    let sign = if value < 0.0 && text.chars().any(|c| c.is_ascii_digit() && c != '0') {
        "-"
    } else {
        ""
    };
    if part.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{part}")
    }
}

fn size(value: Option<f64>) -> String {
    let digits = usize::from(value.is_none_or(|value| value.abs() < 999.95));
    format!("{} Go", figure(value, digits))
}

struct Svg(String);

impl Svg {
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        x: f64,
        y: f64,
        size: f64,
        weight: u32,
        color: &str,
        anchor: &str,
        text: &str,
    ) {
        let _ = write!(
            self.0,
            r#"<text x="{x:.1}" y="{y:.1}" font-size="{size}" font-weight="{weight}" fill="{color}" text-anchor="{anchor}">{}</text>"#,
            escape(text)
        );
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, rx: f64, fill: &str) {
        let _ = write!(
            self.0,
            r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{rx}" fill="{fill}"/>"#
        );
    }
}

fn place(ratio: f64, tiers: &[f64]) -> f64 {
    let passed = tiers.iter().filter(|tier| **tier <= ratio).count();
    let from = if passed > 0 { tiers[passed - 1] } else { 0.0 };
    let part = match tiers.get(passed) {
        Some(next) => (ratio - from) / (next - from),
        None => 0.6 * (1.0 - from / ratio),
    };
    (passed as f64 + part) / (tiers.len() + 1) as f64
}

fn gauge(svg: &mut Svg, tracker: &Value, top: f64) {
    let tiers: Vec<f64> = tracker["tiers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tier| tier["ratio"].as_f64())
        .collect();
    if tiers.is_empty() {
        return;
    }
    let width = CELL - 2.0 * INSET;
    let band = width / (tiers.len() + 1) as f64;
    svg.0.push_str(r#"<g clip-path="url(#bar)">"#);
    for index in 0..=tiers.len() {
        let color = TIER_COLORS[index % TIER_COLORS.len()];
        svg.rect(INSET + band * index as f64, top, band, 8.0, 0.0, color);
    }
    svg.0.push_str("</g>");
    for key in ["ratio", "actual_ratio"] {
        if let Some(ratio) = tracker["account"][key].as_f64() {
            let x = INSET + width * place(ratio, &tiers);
            svg.rect(x - 2.0, top - 4.0, 4.0, 16.0, 2.0, BACK);
            svg.rect(x - 1.25, top - 3.25, 2.5, 14.5, 1.25, "#ffffff");
        }
    }
    for (index, tier) in tiers.iter().enumerate() {
        let text = figure(Some(*tier), 2);
        let text = text.strip_suffix('0').unwrap_or(&text);
        let x = INSET + band * (index + 1) as f64;
        svg.text(x, top + 23.0, 10.0, 400, MUTED, "middle", text);
    }
}

fn transfers(svg: &mut Svg, tracker: &Value, top: f64) {
    let account = &tracker["account"];
    let today = tracker["history"].as_array().and_then(|days| days.last());
    let day = |key: &str| {
        today
            .and_then(|today| today[key].as_f64())
            .map(|value| size(Some(value)))
            .unwrap_or_default()
    };
    let right = CELL - INSET;
    svg.text(right, top, 10.0, 400, MUTED, "end", "24 h");
    let uploaded = account["actual_gb"]
        .as_f64()
        .or(account["uploaded_gb"].as_f64());
    let rows = [
        ("#60a5fa", "M0 8 L4 0 L8 8 Z", uploaded, "uploaded_day_gb"),
        (
            "#fb7185",
            "M0 0 L4 8 L8 0 Z",
            account["downloaded_gb"].as_f64(),
            "downloaded_day_gb",
        ),
    ];
    for (index, (color, arrow, total, key)) in rows.into_iter().enumerate() {
        let y = top + 15.0 * (index + 1) as f64;
        let _ = write!(
            svg.0,
            r#"<path transform="translate({INSET} {})" d="{arrow}" fill="{color}"/>"#,
            y - 8.0
        );
        svg.text(INSET + 12.0, y, 12.0, 600, TEXT, "start", &size(total));
        svg.text(right, y, 10.0, 400, MUTED, "end", &day(key));
    }
}

fn svg_of(trackers: &[&Value]) -> String {
    let side = |cells: usize| GAP + cells as f64 * (CELL + GAP);
    let width = side(trackers.len().clamp(1, COLUMNS));
    let height = side(trackers.len().div_ceil(COLUMNS));
    let mut body = Svg(String::new());
    for (index, tracker) in trackers.iter().enumerate() {
        let (x, y) = (side(index % COLUMNS), side(index / COLUMNS));
        let _ = write!(
            body.0,
            r#"<svg x="{x}" y="{y}" width="{CELL}" height="{CELL}">"#
        );
        body.rect(0.0, 0.0, CELL, CELL, 8.0, "rgba(255,255,255,0.06)");
        let name = tracker["display_name"]
            .as_str()
            .or(tracker["name"].as_str())
            .unwrap_or_default();
        body.text(INSET, 17.0, 12.0, 600, TEXT, "start", name);
        let ratio = figure(tracker["account"]["ratio"].as_f64(), 2);
        body.text(INSET, 46.0, 30.0, 600, "#a78bfa", "start", &ratio);
        gauge(&mut body, tracker, 59.0);
        transfers(&mut body, tracker, 103.0);
        body.0.push_str("</svg>");
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" font-family="IBM Plex Sans"><clipPath id="bar"><rect x="{INSET}" y="59" width="{}" height="8" rx="4"/></clipPath><rect width="100%" height="100%" fill="{BACK}"/>{}</svg>"#,
        CELL - 2.0 * INSET,
        body.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn tracker(name: &str) -> Value {
        json!({
            "name": name,
            "display_name": name.to_uppercase(),
            "priority": 16,
            "account": {"ratio": 1.53, "actual_ratio": 0.93, "floor": 2.0, "uploaded_gb": 1530.2, "actual_gb": 930.2, "downloaded_gb": 1000.0, "paused": false},
            "tiers": [
                {"name": "blocked", "ratio": 0.6, "gap_gb": -800.0, "actual_gap_gb": -550.3},
                {"name": "even", "ratio": 1.0, "gap_gb": -530.0, "actual_gap_gb": 69.8},
                {"name": "floor", "ratio": 2.0, "gap_gb": 470.0, "actual_gap_gb": 1069.8},
                {"name": "goal", "ratio": 2.0, "gap_gb": 470.0, "actual_gap_gb": 1069.8}
            ],
            "history": [
                {"day": "2026-11-20", "uploaded_gb": 1500.0, "actual_gb": 910.0, "downloaded_gb": 990.0},
                {"day": "2026-11-21", "uploaded_gb": 1520.0, "actual_gb": 920.0, "downloaded_gb": 995.0},
                {"day": "2026-11-22", "uploaded_gb": 1530.2, "actual_gb": 930.2, "downloaded_gb": 1000.0, "uploaded_day_gb": 10.2,"downloaded_day_gb": 5.0}
            ],
            "seeds": 117
        })
    }

    fn board() -> Value {
        json!({
            "updated_at": "2026-11-22T10:00:00+00:00",
            "trackers": [tracker("alpha")]
        })
    }

    fn now() -> ZonedDateTime {
        "2026-11-22T11:00:00+01:00[Europe/Paris]".parse().unwrap()
    }

    fn farm(names: &[&str]) -> Value {
        let mut found = board();
        found["trackers"] = names.iter().map(|name| tracker(name)).collect();
        found
    }

    fn pixels(svg: &str) -> (u32, u32) {
        let png = png_of(svg).unwrap();
        let side = |from: usize| u32::from_be_bytes(png[from..from + 4].try_into().unwrap());
        (side(16), side(20))
    }

    #[test]
    fn the_board_renders_into_a_png_with_its_figures() {
        let four = farm(&["alpha", "beta", "gamma", "delta"]);
        let svg = svg_of(&shown_trackers(&four));
        for text in [
            "ALPHA", "DELTA", "1,53", "0,6", "1,0", "2,0", "930,2 Go", "10,2 Go", "1 000 Go",
            "5,0 Go",
        ] {
            assert!(svg.contains(&format!(">{text}<")), "{text}");
        }
        for gone in ["117", "16", "22/11", "470,0 Go à envoyer"] {
            assert!(!svg.contains(&format!(">{gone}<")), "{gone}");
        }
        let png = png_of(&svg).unwrap();
        if let Some(path) = std::env::var_os("FARM_POST_PNG") {
            std::fs::write(path, &png).unwrap();
        }
        assert_eq!(b"\x89PNG", &png[..4]);
    }

    #[test]
    fn an_unknown_day_stays_blank() {
        let mut unread = board();
        unread["trackers"][0]["history"] = json!([{"day": "2026-11-22"}]);
        assert!(!svg_of(&shown_trackers(&unread)).contains(">- Go<"));
    }

    #[test]
    fn four_trackers_make_a_square_and_more_add_rows() {
        let size = |names: &[&str]| pixels(&svg_of(&shown_trackers(&farm(names))));
        let (width, height) = size(&["a", "b", "c", "d"]);
        assert_eq!(width, height);
        let (wide, tall) = size(&["a", "b", "c", "d", "e"]);
        assert_eq!(width, wide);
        assert!(tall > height);
        assert_eq!((wide, tall), size(&["a", "b", "c", "d", "e", "f"]));
    }

    #[test]
    fn a_ratio_sits_on_the_gauge_where_the_dashboard_puts_it() {
        let at = |ratio: f64| (place(ratio, &[0.8, 1.0, 1.2, 2.0]) * 1000.0).round() / 10.0;
        assert_eq!(0.0, at(0.0));
        assert_eq!(10.0, at(0.4));
        assert_eq!(20.0, at(0.8));
        assert_eq!(50.0, at(1.1));
        assert_eq!(70.0, at(1.6));
        assert_eq!(86.0, at(4.0));
    }

    #[test]
    fn the_message_holds_one_picture_framed_in_rose_once_a_tracker_is_paused() {
        let mut five = farm(&["alpha", "beta", "gamma", "delta", "epsilon"]);
        let sent = payload(&shown_trackers(&five), &now());
        assert_eq!(1, sent["embeds"].as_array().unwrap().len());
        assert_eq!(1, sent["attachments"].as_array().unwrap().len());
        assert_eq!(json!(VIOLET), sent["embeds"][0]["color"]);
        five["trackers"][3]["account"]["paused"] = json!(true);
        let sent = payload(&shown_trackers(&five), &now());
        assert_eq!(json!(ROSE), sent["embeds"][0]["color"]);
        five["trackers"][1]["account"]["ratio"] = Value::Null;
        assert_eq!(4, shown_trackers(&five).len());
    }

    #[test]
    fn a_figure_is_written_the_french_way() {
        assert_eq!("12 345", figure(Some(12345.4), 0));
        assert_eq!("-1 000,50", figure(Some(-1000.5), 2));
        assert_eq!("0,0", figure(Some(-0.01), 1));
        assert_eq!("-", figure(None, 2));
    }

    #[test]
    fn the_tier_counts_the_tiers_already_reached() {
        let alpha = |board: &Value| tier_of(board).get("alpha").copied();
        assert_eq!(Some((2, 2.0)), alpha(&board()));
        let mut unknown = board();
        unknown["trackers"][0]["account"]["ratio"] = Value::Null;
        assert_eq!(None, alpha(&unknown));
        let mut close = board();
        close["trackers"][0]["account"]["ratio"] = json!(1.999);
        close["trackers"][0]["tiers"][2]["gap_gb"] = json!(0.0);
        assert_eq!(Some((2, 2.0)), alpha(&close));
    }

    #[test]
    fn only_a_move_of_the_ratio_crosses_a_tier() {
        let tiers = |pairs: &[(&str, usize, f64)]| -> Tiers {
            pairs
                .iter()
                .map(|(name, reached, floor)| (name.to_string(), (*reached, *floor)))
                .collect()
        };
        assert!(crossed(
            &tiers(&[("a", 2, 2.0), ("b", 1, 1.2)]),
            &tiers(&[("a", 2, 2.0), ("b", 2, 1.2)])
        ));
        assert!(!crossed(&tiers(&[("a", 2, 2.0)]), &tiers(&[("a", 2, 2.0)])));
        assert!(!crossed(&tiers(&[("a", 3, 1.5)]), &tiers(&[("a", 2, 2.5)])));
        assert!(!crossed(&tiers(&[]), &tiers(&[("a", 2, 2.0)])));
    }

    #[test]
    fn the_embed_time_has_whole_seconds() {
        let at: ZonedDateTime = "2026-11-22T11:00:00.123456789+01:00[Europe/Paris]"
            .parse()
            .unwrap();
        assert_eq!(
            "2026-11-22T10:00:00+00:00",
            payload(&shown_trackers(&board()), &at)["embeds"][0]["timestamp"]
        );
    }

    #[test]
    fn a_message_whose_id_cannot_be_saved_is_still_edited() {
        let folder = tempfile::tempdir().unwrap();
        let poster = Poster::new(
            "1",
            "token",
            folder.path().join("missing").join("farm-discord.json"),
        )
        .unwrap();
        let calls = RefCell::new(vec![]);
        let send = |method: &str, path: &str, _: Vec<u8>, _: &str| {
            calls.borrow_mut().push(format!("{method} {path}"));
            Ok((200, json!({"id": "m1"})))
        };
        assert!(
            poster
                .publish(&board(), &now(), &send)
                .unwrap()
                .contains("cannot save")
        );
        poster.publish(&board(), &now(), &send).unwrap();
        assert_eq!(
            vec!["POST ?wait=true", "PATCH /messages/m1"],
            *calls.borrow()
        );
    }

    #[test]
    fn a_board_without_a_run_or_a_day_is_not_posted() {
        assert!(ready(&board()));
        let mut waiting = board();
        waiting["updated_at"] = Value::Null;
        assert!(!ready(&waiting));
        let mut empty = board();
        empty["trackers"][0]["history"] = json!([]);
        assert!(!ready(&empty));
        let mut unread = board();
        unread["trackers"][0]["account"]["ratio"] = Value::Null;
        assert!(!ready(&unread));
        let mut none = board();
        none["trackers"] = json!([]);
        assert!(!ready(&none));
    }

    #[test]
    fn the_message_of_the_day_is_edited_and_a_new_day_gets_a_new_one() {
        let folder = tempfile::tempdir().unwrap();
        let poster = Poster::new("1", "token", folder.path().join("farm-discord.json")).unwrap();
        let calls = RefCell::new(vec![]);
        let send = |method: &str, path: &str, body: Vec<u8>, kind: &str| {
            assert!(kind.starts_with("multipart/form-data; boundary="));
            assert!(String::from_utf8_lossy(&body).contains("attachment://farm.png"));
            calls.borrow_mut().push(format!("{method} {path}"));
            Ok(match method {
                "POST" => (200, json!({"id": "m1"})),
                _ => (200, json!({})),
            })
        };
        assert_eq!(
            "Farm board posted, message m1 of 2026-11-22",
            poster.publish(&board(), &now(), &send).unwrap()
        );
        assert_eq!(
            "Farm board edited, message m1 of 2026-11-22",
            poster.publish(&board(), &now(), &send).unwrap()
        );
        let tomorrow: ZonedDateTime = "2026-11-23T00:30:00+01:00[Europe/Paris]".parse().unwrap();
        poster.publish(&board(), &tomorrow, &send).unwrap();
        assert_eq!(
            vec!["POST ?wait=true", "PATCH /messages/m1", "POST ?wait=true"],
            *calls.borrow()
        );
    }

    #[test]
    fn a_deleted_message_is_posted_again() {
        let folder = tempfile::tempdir().unwrap();
        let state = folder.path().join("farm-discord.json");
        fs::write(&state, r#"{"day": "2026-11-22", "message_id": "gone"}"#).unwrap();
        let poster = Poster::new("1", "token", state.clone()).unwrap();
        let send = |method: &str, _: &str, _: Vec<u8>, _: &str| {
            Ok(match method {
                "PATCH" => (404, json!({"message": "Unknown Message"})),
                _ => (200, json!({"id": "m2"})),
            })
        };
        poster.publish(&board(), &now(), &send).unwrap();
        let saved: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert_eq!("m2", saved["message_id"]);
    }

    #[test]
    fn the_next_post_waits_for_the_next_hour() {
        let at: ZonedDateTime = "2026-11-22T10:59:50+01:00[Europe/Paris]".parse().unwrap();
        assert_eq!(40, until_next_hour(&at).as_secs());
        assert_eq!(3630, until_next_hour(&now()).as_secs());
    }

    #[test]
    fn no_webhook_means_no_poster() {
        assert!(Poster::new("", "token", PathBuf::from("x")).is_none());
        assert!(Poster::new("1", " ", PathBuf::from("x")).is_none());
    }
}
