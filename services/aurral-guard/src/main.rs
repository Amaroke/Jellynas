mod guard;

use guard::{Aurral, Call, Reply, answer};
use std::io::Read;
use std::time::Duration;
use std::{env, process, thread};

const AURRAL: &str = "http://aurral:3001";
const PORT: u16 = 8000;
const WORKERS: usize = 8;
const LARGEST_BODY: u64 = 5 * 1024 * 1024;
const LARGEST_APP_BODY: u64 = 100 * 1024;
const PER_CONNECTION: [&str; 7] = [
    "accept-encoding",
    "connection",
    "content-encoding",
    "content-length",
    "expect",
    "keep-alive",
    "transfer-encoding",
];

struct Http {
    base: String,
    agent: ureq::Agent,
}

impl Http {
    fn new(base: &str) -> Self {
        Http {
            base: base.into(),
            agent: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(120)))
                .build()
                .into(),
        }
    }
}

fn crosses(name: &str) -> bool {
    !PER_CONNECTION
        .iter()
        .any(|kept| name.eq_ignore_ascii_case(kept))
}

impl Aurral for Http {
    fn send(&self, call: &Call) -> Result<Reply, String> {
        let mut builder = ureq::http::Request::builder()
            .method(call.method.as_str())
            .uri(format!("{}{}", self.base, call.url))
            .header("accept-encoding", "identity");
        for (name, value) in call.headers.iter().filter(|(name, _)| crosses(name)) {
            builder = builder.header(name, value);
        }
        let sent = if matches!(call.method.as_str(), "GET" | "HEAD" | "DELETE" | "OPTIONS") {
            builder
                .body(())
                .map(|request| self.agent.run(request))
                .map_err(|error| error.to_string())?
        } else {
            builder
                .body(call.body.as_slice())
                .map(|request| self.agent.run(request))
                .map_err(|error| error.to_string())?
        };
        let mut response = sent.map_err(|error| error.to_string())?;
        Ok(Reply {
            status: response.status().as_u16(),
            headers: response
                .headers()
                .iter()
                .filter(|(name, _)| crosses(name.as_str()))
                .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.into())))
                .collect(),
            body: response
                .body_mut()
                .read_to_vec()
                .map_err(|error| error.to_string())?,
        })
    }
}

fn handle(aurral: &Http, request: &mut tiny_http::Request) -> Reply {
    if request.url() == "/health" {
        return Reply::new(200, "text/plain", "ok".into());
    }
    let largest = if request.url().starts_with("/rest/") {
        LARGEST_APP_BODY
    } else {
        LARGEST_BODY
    };
    let mut body = vec![];
    let read = request.as_reader().take(largest + 1).read_to_end(&mut body);
    if read.is_err() {
        return Reply::error(400, "Unreadable request");
    }
    if body.len() as u64 > largest {
        return Reply::error(413, "Payload too large");
    }
    let call = Call {
        method: request.method().to_string(),
        url: request.url().to_string(),
        headers: request
            .headers()
            .iter()
            .map(|header| (header.field.to_string(), header.value.to_string()))
            .collect(),
        body,
    };
    answer(aurral, &call).unwrap_or_else(|error| {
        eprintln!("Cannot ask Aurral: {error}");
        Reply::error(502, "Aurral did not answer")
    })
}

fn respond(aurral: &Http, mut request: tiny_http::Request) {
    let reply = handle(aurral, &mut request);
    let headers = reply
        .headers
        .iter()
        .filter_map(|(name, value)| {
            tiny_http::Header::from_bytes(name.as_str(), value.as_str()).ok()
        })
        .collect();
    let length = reply.body.len();
    let _ = request.respond(tiny_http::Response::new(
        reply.status.into(),
        headers,
        reply.body.as_slice(),
        Some(length),
        None,
    ));
}

fn serve(server: &tiny_http::Server, aurral: &Http) {
    thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                for request in server.incoming_requests() {
                    respond(aurral, request);
                }
            });
        }
    });
}

fn main() {
    if env::args().nth(1).as_deref() == Some("health") {
        let healthy = ureq::get(format!("http://127.0.0.1:{PORT}/health")).call();
        process::exit(healthy.is_err().into());
    }
    let server = tiny_http::Server::http(("0.0.0.0", PORT)).unwrap_or_else(|error| {
        eprintln!("Cannot listen: {error}");
        process::exit(1);
    });
    println!("Keeping the playlists of Aurral to their owners");
    serve(&server, &Http::new(AURRAL));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(handler: impl Fn(tiny_http::Request) + Send + 'static) -> String {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        thread::spawn(move || server.incoming_requests().for_each(handler));
        base
    }

    #[test]
    fn a_request_reaches_aurral_whole_and_its_reply_comes_back() {
        let aurral = start(|mut request| {
            let mut body = String::new();
            request.as_reader().read_to_string(&mut body).unwrap();
            let host = request
                .headers()
                .iter()
                .filter(|header| header.field.equiv("Host"))
                .map(|header| header.value.to_string())
                .collect::<Vec<_>>()
                .join(",");
            let text = format!("{} {} {host} {body}", request.method(), request.url());
            let status = if request.url().contains("/people") {
                200
            } else {
                202
            };
            let _ =
                request.respond(tiny_http::Response::from_string(text).with_status_code(status));
        });
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let guard = format!("http://{}", server.server_addr());
        thread::spawn(move || serve(&server, &Http::new(&aurral)));
        for (method, path, body) in [
            (
                "POST",
                "/api/playlists/static-playlists/a/tracks?q=1",
                "{\"tracks\":[]}",
            ),
            ("PUT", "/api/playlists/static-playlists/a/track-order", "{}"),
            (
                "POST",
                "/api/playlists/static-playlists/a/tracks/1/research",
                "",
            ),
            ("DELETE", "/api/playlists/static-playlists/a/tracks/1", ""),
            ("GET", "/rest/createPlaylist?name=New", ""),
            ("OPTIONS", "/rest/createPlaylist", ""),
        ] {
            let reply = Http::new(&guard)
                .send(&Call {
                    method: method.into(),
                    url: path.into(),
                    headers: vec![("Host".into(), "aurral.example.org".into())],
                    body: body.into(),
                })
                .unwrap();
            assert_eq!(202, reply.status, "{method} {path}");
            assert_eq!(
                format!("{method} {path} aurral.example.org {body}"),
                String::from_utf8(reply.body).unwrap()
            );
        }
    }
}
