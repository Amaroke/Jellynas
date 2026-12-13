use crate::miner::Miner;
use crate::offers;
use std::path::{Path, PathBuf};
use tiny_http::{Header, Response, ResponseBox};

const MASK: &str = include_str!("mask.js");

pub struct Page {
    pub miner: Miner,
    pub path: PathBuf,
}

fn respond(body: Result<String, String>, kind: &str) -> ResponseBox {
    let (code, body, kind) = match body {
        Ok(body) => (200, body, kind),
        Err(error) => {
            println!("Cannot serve the page: {error}");
            (502, error, "text/plain")
        }
    };
    let mut response = Response::from_string(body).with_status_code(code);
    for (name, value) in [("Content-Type", kind), ("Cache-Control", "no-cache")] {
        response.add_header(Header::from_bytes(name, value).expect("a valid header"));
    }
    response.boxed()
}

fn masked(path: &Path) -> Result<String, String> {
    serde_json::to_string(&offers::masked(path)?).map_err(|error| error.to_string())
}

impl Page {
    pub fn answer(&mut self, url: &str) -> Option<ResponseBox> {
        match url.split('?').next()? {
            "/static/app.js" => Some(respond(
                self.miner
                    .script()
                    .map(|script| format!("{script}\n;{MASK}")),
                "text/javascript; charset=utf-8",
            )),
            "/static/masked.json" => Some(respond(masked(&self.path), "application/json")),
            _ => None,
        }
    }
}
