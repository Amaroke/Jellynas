mod github;
mod page;
mod pulls;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use pulls::{Kind, Pull, Pulls};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{env, process, thread};
use tiny_http::{Header, Method, Request, Response, Server};

const GITHUB: &str = "https://api.github.com/graphql";
const DISCORD: &str = "https://discord.com/api/v10/webhooks";
const USER_AGENT: &str = "DiscordBot (https://github.com/Amaroke/Jellynas, 1.0)";
const INTERVAL: Duration = Duration::from_secs(180);
const EMBEDS_PER_MESSAGE: usize = 10;
const PORT: u16 = 8000;

struct Radar {
    state: PathBuf,
    last_success: Mutex<Option<Timestamp>>,
}

impl Radar {
    fn new(state: PathBuf) -> Radar {
        Radar {
            state,
            last_success: Mutex::new(None),
        }
    }

    fn pulls(&self) -> Result<Pulls, String> {
        Ok(pulls::load(&self.state)?.unwrap_or_default())
    }

    fn last_success(&self) -> Option<Timestamp> {
        *self
            .last_success
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn status(&self) -> Result<Value, String> {
        Ok(pulls::stats(&self.pulls()?))
    }

    fn page(&self) -> Result<String, String> {
        let updated = self.last_success().map(|stamp| {
            stamp
                .to_zoned_datetime(TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        });
        Ok(page::pulls_page(&self.pulls()?, Timestamp::now(), updated))
    }

    fn json(&self) -> Result<Value, String> {
        Ok(page::pulls_json(&self.pulls()?, self.last_success()))
    }

    fn healthy(&self, now: Timestamp) -> bool {
        let limit = SignedDuration::try_from(INTERVAL * 3).unwrap_or(SignedDuration::MAX);
        self.last_success()
            .is_some_and(|last| now.duration_since(last) < limit)
    }

    fn run_once(
        &self,
        read: impl FnOnce() -> Result<Pulls, String>,
        send: impl FnOnce(Vec<Value>) -> Result<(), String>,
    ) -> Result<Vec<(Kind, Pull)>, String> {
        let found = pulls::poll(&self.state, read, send)?;
        *self
            .last_success
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(Timestamp::now());
        Ok(found)
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("a valid header")
}

fn answer(radar: &Radar, request: Request) {
    let found = |reply: Result<String, String>, kind: &'static str| match reply {
        Ok(body) => (200, body, kind),
        Err(error) => (500, error, "text/plain"),
    };
    let (code, body, kind) = match (request.method(), request.url()) {
        (method, _) if *method != Method::Get => (501, "unsupported method".into(), "text/plain"),
        (_, "/status") => found(
            radar.status().map(|status| status.to_string()),
            "application/json",
        ),
        (_, "/health") if radar.healthy(Timestamp::now()) => (200, "ok".into(), "text/plain"),
        (_, "/health") => (503, "no recent poll".into(), "text/plain"),
        (_, "/pulls.json") => found(
            radar.json().map(|json| json.to_string()),
            "application/json",
        ),
        (_, "/pulls") => found(radar.page(), "text/html; charset=utf-8"),
        _ => (404, "not found".into(), "text/plain"),
    };
    let mut response = Response::from_string(body)
        .with_status_code(code)
        .with_header(header("Content-Type", kind));
    if kind.starts_with("text/html") {
        response = response.with_header(header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'",
        ));
    }
    let _ = request.respond(response);
}

fn serve(radar: Arc<Radar>, address: &str) -> Result<Arc<Server>, String> {
    let server = Arc::new(Server::http(address).map_err(|error| error.to_string())?);
    let listener = Arc::clone(&server);
    thread::spawn(move || {
        for request in listener.incoming_requests() {
            let radar = Arc::clone(&radar);
            thread::spawn(move || answer(&radar, request));
        }
    });
    Ok(server)
}

fn settings(env: &HashMap<String, String>) -> Result<(String, String), String> {
    let read = |name: &str| env.get(name).map(|value| value.trim()).unwrap_or_default();
    let token = read("PR_RADAR_GITHUB_TOKEN");
    let (id, secret) = (
        read("DISCORD_PR_WEBHOOK_ID"),
        read("DISCORD_PR_WEBHOOK_TOKEN"),
    );
    if token.is_empty() {
        return Err("PR_RADAR_GITHUB_TOKEN must be set in .env".into());
    }
    if id.is_empty() || secret.is_empty() {
        return Err(
            "DISCORD_PR_WEBHOOK_ID and DISCORD_PR_WEBHOOK_TOKEN must be set in .env".into(),
        );
    }
    Ok((token.to_string(), format!("{id}/{secret}")))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn request(
    agent: &ureq::Agent,
    url: &str,
    service: &str,
    payload: &Value,
    authorization: Option<&str>,
) -> Result<Value, String> {
    let mut builder = ureq::http::Request::builder()
        .method("POST")
        .uri(url)
        .header("Content-Type", "application/json")
        .header("User-Agent", USER_AGENT);
    if let Some(authorization) = authorization {
        builder = builder.header("Authorization", authorization);
    }
    let request = builder
        .body(payload.to_string())
        .map_err(|error| error.to_string())?;
    let mut response = agent
        .run(request)
        .map_err(|error| format!("{service} is unreachable: {error}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} from {service}"));
    }
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())?;
    if text.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&text).map_err(|error| format!("{service} answered {error}"))
}

fn graphql(
    agent: &ureq::Agent,
    token: &str,
    query: &str,
    variables: Value,
) -> Result<Value, String> {
    let reply = request(
        agent,
        GITHUB,
        "GitHub",
        &json!({"query": query, "variables": variables}),
        Some(&format!("Bearer {token}")),
    )?;
    github::answer(reply)
}

fn post(agent: &ureq::Agent, hook: &str, embeds: Vec<Value>) -> Result<(), String> {
    for chunk in embeds.chunks(EMBEDS_PER_MESSAGE) {
        let payload = json!({
            "content": "",
            "embeds": chunk,
            "allowed_mentions": {"parse": []},
        });
        request(
            agent,
            &format!("{DISCORD}/{hook}"),
            "Discord",
            &payload,
            None,
        )?;
    }
    Ok(())
}

fn health() -> bool {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .into();
    agent
        .get(format!("http://127.0.0.1:{PORT}/status"))
        .call()
        .is_ok()
}

fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        process::exit(if health() { 0 } else { 1 });
    }
    let (token, hook) = settings(&env::vars().collect()).unwrap_or_else(|error| {
        eprintln!("{error}");
        process::exit(1);
    });
    let state = env::var("PR_RADAR_STATE").unwrap_or_else(|_| "/state/state.json".into());
    let radar = Arc::new(Radar::new(PathBuf::from(state)));
    if let Err(error) = serve(Arc::clone(&radar), &format!("0.0.0.0:{PORT}")) {
        eprintln!("Cannot listen on port {PORT}: {error}");
        process::exit(1);
    }
    let agent = agent();
    loop {
        let found = radar.run_once(
            || {
                github::fetch(
                    |query, variables| graphql(&agent, &token, query, variables),
                    Timestamp::now(),
                )
            },
            |embeds| post(&agent, &hook, embeds),
        );
        match found {
            Ok(found) => println!("Polled GitHub, {} event(s) sent to Discord", found.len()),
            Err(error) => println!("Cannot poll: {error}"),
        }
        thread::sleep(INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulls::tests::{keyed, pull};

    fn get(base: &str, path: &str) -> (u16, Option<String>, String) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut response = agent.get(format!("{base}{path}")).call().unwrap();
        let policy = response
            .headers()
            .get("Content-Security-Policy")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let body = response.body_mut().read_to_string().unwrap();
        (response.status().as_u16(), policy, body)
    }

    #[test]
    fn the_server_gives_the_counts_and_the_health() {
        let folder = tempfile::tempdir().unwrap();
        let radar = Arc::new(Radar::new(folder.path().join("state.json")));
        let server = serve(Arc::clone(&radar), "127.0.0.1:0").unwrap();
        let base = format!(
            "http://127.0.0.1:{}",
            server.server_addr().to_ip().unwrap().port()
        );
        let json = |text: &str| serde_json::from_str::<Value>(text).unwrap();

        let (code, _, body) = get(&base, "/status");
        assert_eq!(
            (200, json!({"open": 0, "bots": 0, "failing": 0})),
            (code, json(&body))
        );
        assert_eq!(503, get(&base, "/health").0);

        radar.run_once(|| Ok(keyed([pull(1)])), |_| Ok(())).unwrap();
        assert_eq!(200, get(&base, "/health").0);
        assert_eq!(1, json(&get(&base, "/status").2)["open"]);
        let listed = json(&get(&base, "/pulls.json").2);
        assert_eq!(json!([1]), json!([listed["pulls"][0]["number"]]));
        let (code, policy, page) = get(&base, "/pulls");
        assert_eq!(200, code);
        assert!(policy.unwrap().contains("default-src 'none'"));
        assert!(page.contains("1 ouverte(s)"));
        assert_eq!(404, get(&base, "/other").0);
        std::fs::write(folder.path().join("state.json"), "{").unwrap();
        assert_eq!(500, get(&base, "/status").0);
        assert_eq!(500, get(&base, "/pulls.json").0);
        server.unblock();
    }

    #[test]
    fn health_fails_after_three_missed_polls() {
        let radar = Radar::new(PathBuf::from("unused"));
        let now = Timestamp::now();
        *radar.last_success.lock().unwrap() = Some(now - SignedDuration::from_secs(3 * 180 + 1));
        assert!(!radar.healthy(now));
        *radar.last_success.lock().unwrap() = Some(now - SignedDuration::from_secs(3 * 180 - 1));
        assert!(radar.healthy(now));
    }

    #[test]
    fn the_token_and_both_parts_of_the_webhook_are_required() {
        let full: HashMap<String, String> = [
            ("PR_RADAR_GITHUB_TOKEN", "t"),
            ("DISCORD_PR_WEBHOOK_ID", "1"),
            ("DISCORD_PR_WEBHOOK_TOKEN", " x "),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        assert_eq!(Ok(("t".to_string(), "1/x".to_string())), settings(&full));
        for missing in full.keys() {
            let mut env = full.clone();
            env.insert(missing.clone(), "  ".into());
            assert!(settings(&env).is_err(), "{missing}");
        }
    }
}
