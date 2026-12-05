use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::tls::TlsConfig;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

pub const UNANSWERED: &str = "000";

#[derive(Debug)]
struct Pinned(Option<IpAddr>);

impl Resolver for Pinned {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let Some(ip) = self.0 else {
            return DefaultResolver::default().resolve(uri, config, timeout);
        };
        let default = if uri.scheme_str() == Some("http") {
            80
        } else {
            443
        };
        let mut addresses = self.empty();
        addresses.push(SocketAddr::new(ip, uri.port_u16().unwrap_or(default)));
        Ok(addresses)
    }
}

pub struct Probe<'a> {
    pub url: &'a str,
    pub method: &'a str,
    pub to: Option<&'a str>,
    pub insecure: bool,
    pub host: Option<&'a str>,
}

pub struct Answer {
    pub code: String,
    pub location: String,
    pub hsts: bool,
    pub body: String,
}

impl Answer {
    fn none() -> Answer {
        Answer {
            code: UNANSWERED.into(),
            location: String::new(),
            hsts: false,
            body: String::new(),
        }
    }
}

impl<'a> Probe<'a> {
    pub fn get(url: &'a str) -> Probe<'a> {
        Probe {
            url,
            method: "GET",
            to: None,
            insecure: false,
            host: None,
        }
    }

    pub fn to(mut self, address: &'a str) -> Probe<'a> {
        self.to = Some(address);
        self
    }

    pub fn method(mut self, method: &'a str) -> Probe<'a> {
        self.method = method;
        self
    }

    pub fn insecure(mut self) -> Probe<'a> {
        self.insecure = true;
        self
    }

    pub fn host(mut self, host: &'a str) -> Probe<'a> {
        self.host = Some(host);
        self
    }

    pub fn send(&self) -> Answer {
        let pinned = match self.to {
            Some(address) => match address.parse() {
                Ok(ip) => Some(ip),
                Err(_) => return Answer::none(),
            },
            None => None,
        };
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .max_redirects(0)
            .tls_config(
                TlsConfig::builder()
                    .disable_verification(self.insecure)
                    .build(),
            )
            .build();
        let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), Pinned(pinned));
        let mut request = ureq::http::Request::builder()
            .method(self.method)
            .uri(self.url);
        if let Some(host) = self.host {
            request = request.header("Host", host);
        }
        let Ok(request) = request.body(()) else {
            return Answer::none();
        };
        match agent.run(request) {
            Ok(mut response) => {
                let header = |name: &str| {
                    response
                        .headers()
                        .get(name)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string)
                };
                let location = header("location").unwrap_or_default();
                let hsts = header("strict-transport-security").is_some();
                let code = response.status().as_u16().to_string();
                let body = if self.method == "HEAD" {
                    String::new()
                } else {
                    response.body_mut().read_to_string().unwrap_or_default()
                };
                Answer {
                    code,
                    location,
                    hsts,
                    body,
                }
            }
            Err(_) => Answer::none(),
        }
    }
}

pub fn host_ip() -> String {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("1.1.1.1:80")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_default()
}
