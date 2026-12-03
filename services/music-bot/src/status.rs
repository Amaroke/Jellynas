use crate::player::Player;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const STALE: Duration = Duration::from_secs(90);

pub fn summary(player: &Player, playing: bool, paused: bool, channel: Option<&str>) -> Value {
    let state = if playing {
        "Playing"
    } else if paused {
        "Paused"
    } else {
        "Idle"
    };
    let track = player.current.as_ref().filter(|_| playing || paused);
    json!({
        "state": state,
        "track": track.map_or("Nothing".into(), |track| track.label()),
        "queue": player.queue.len(),
        "shuffle": if player.shuffle { "On" } else { "Off" },
        "channel": channel.unwrap_or("None"),
        "artwork": null,
    })
}

pub struct Status {
    beat: Mutex<Option<Instant>>,
    snapshot: Mutex<Value>,
}

impl Status {
    pub fn new() -> Status {
        Status {
            beat: Mutex::new(None),
            snapshot: Mutex::new(summary(&Player::default(), false, false, None)),
        }
    }

    pub fn update(&self, connected: bool, snapshot: Value) {
        *self.snapshot.lock().unwrap() = snapshot;
        if connected {
            *self.beat.lock().unwrap() = Some(Instant::now());
        }
    }

    fn healthy(&self, now: Instant) -> bool {
        self.beat
            .lock()
            .unwrap()
            .is_some_and(|beat| now.duration_since(beat) < STALE)
    }

    fn route(&self, path: &str) -> (u16, Value) {
        match path {
            "/health" => {
                let healthy = self.healthy(Instant::now());
                (if healthy { 200 } else { 503 }, json!({"healthy": healthy}))
            }
            "/status" => (200, self.snapshot.lock().unwrap().clone()),
            _ => (404, json!({"error": "not found"})),
        }
    }
}

pub fn serve(status: Arc<Status>, address: &str) -> Result<SocketAddr, String> {
    let server = tiny_http::Server::http(address).map_err(|error| error.to_string())?;
    let address = server
        .server_addr()
        .to_ip()
        .ok_or("the status has no address")?;
    thread::spawn(move || {
        for request in server.incoming_requests() {
            let (code, body) = status.route(request.url());
            let response = tiny_http::Response::from_string(body.to_string())
                .with_status_code(code)
                .with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/json")
                        .expect("valid header"),
                );
            let _ = request.respond(response);
        }
    });
    Ok(address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::track;

    #[test]
    fn unhealthy_before_discord_connects() {
        let status = Status::new();
        status.update(false, json!({}));
        assert_eq!(503, status.route("/health").0);
    }

    #[test]
    fn healthy_while_the_beats_are_fresh() {
        let status = Status::new();
        status.update(true, json!({}));
        assert_eq!(200, status.route("/health").0);
        assert!(!status.healthy(Instant::now() + STALE));
    }

    #[test]
    fn the_status_shows_the_track_over_http() {
        let mut player = Player::default();
        player.add(vec![track(1), track(2)], false);
        player.start_shuffle();
        player.advance();
        let status = Arc::new(Status::new());
        status.update(true, summary(&player, true, false, Some("Lounge")));
        let address = serve(status, "127.0.0.1:0").unwrap();
        let found: Value = ureq::get(format!("http://{address}/status"))
            .call()
            .unwrap()
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(
            json!({
                "state": "Playing",
                "track": "Artist - Song 1",
                "queue": 1,
                "shuffle": "On",
                "channel": "Lounge",
                "artwork": null,
            }),
            found
        );
    }

    #[test]
    fn idle_shows_nothing() {
        assert_eq!(
            json!({
                "state": "Idle",
                "track": "Nothing",
                "queue": 0,
                "shuffle": "Off",
                "channel": "None",
                "artwork": null,
            }),
            Status::new().route("/status").1
        );
    }

    #[test]
    fn an_unknown_route_is_refused() {
        assert_eq!(404, Status::new().route("/").0);
    }
}
