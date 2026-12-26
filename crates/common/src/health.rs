use crate::http;

pub fn answers(port: u16, path: &str) -> bool {
    let url = format!("http://127.0.0.1:{port}{path}");
    http::call(&http::agent(5), "GET", &url, &[], None).is_ok_and(|reply| reply.ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use tiny_http::{Response, Server};

    #[test]
    fn only_a_good_answer_is_healthy() {
        let server = Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        thread::spawn(move || {
            for request in server.incoming_requests() {
                let code = if request.url() == "/health" { 200 } else { 503 };
                let _ = request.respond(Response::empty(code));
            }
        });
        assert!(answers(port, "/health"));
        assert!(!answers(port, "/stale"));
    }
}
