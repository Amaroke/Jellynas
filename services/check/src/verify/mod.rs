mod docker;
mod env;
mod verdict;
mod web;

use env::Env;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::thread;
use std::time::{Duration, Instant};
use verdict::{Bindings, Line, WriteProbe};
use web::Probe;

const MEDIA: &str = "has no media mount";
const MEDIA_TREE: &str = "does not mount the media tree";
const TORRENTS: &str = "does not mount the torrents tree";

struct Verify {
    env: Env,
    devices: BTreeMap<String, String>,
    services: Vec<String>,
    vpn_provider: String,
    host_ip: String,
    https_port: String,
    lan_subnet: String,
    health_timeout: Duration,
    failures: usize,
}

pub fn roots() -> Vec<String> {
    let env = fs::read_to_string(".env")
        .map(|text| Env::parse(&text))
        .unwrap_or_default();
    ["DATA_ROOT", "APPDATA_ROOT", "BACKUP_ROOT"]
        .iter()
        .map(|name| verdict::trim_slash(&env.value(name)).to_string())
        .filter(|root| !root.is_empty())
        .collect()
}

pub fn run(devices: BTreeMap<String, String>, health_timeout: Duration) -> bool {
    let env_text = fs::read_to_string(".env").ok();
    let env = env_text.as_deref().map(Env::parse).unwrap_or_default();
    let https_port = Some(env.value("CADDY_HTTPS_PORT"))
        .filter(|port| !port.is_empty())
        .unwrap_or_else(|| "443".into());
    let mut verify = Verify {
        vpn_provider: env.value("VPN_SERVICE_PROVIDER"),
        lan_subnet: env.value("LAN_SUBNET"),
        host_ip: web::host_ip(),
        services: docker::services(),
        https_port,
        env,
        devices,
        health_timeout,
        failures: 0,
    };
    verify.all(env_text.is_some());
    verify.failures == 0
}

fn hostname(domain: &str, name: &str) -> String {
    if domain.is_empty() {
        String::new()
    } else {
        format!("{name}.{domain}")
    }
}

impl Verify {
    fn report(&mut self, line: Line) {
        if !line.pass {
            self.failures += 1;
        }
        println!("{line}");
    }

    fn enabled(&self, service: &str) -> bool {
        self.services.iter().any(|name| name == service)
    }

    fn all(&mut self, env_present: bool) {
        let domain = self.env.value("DOMAIN");
        let lan = format!("lan.{domain}");
        let port = self.https_port.clone();
        let public: Vec<String> = ["jellyfin", "seerr", "auth", "aurral", "kavita"]
            .iter()
            .map(|name| hostname(&domain, name))
            .collect();
        let lan_host = |name: &str| hostname(&domain, &format!("{name}.lan"));

        self.report(verdict::compose_renders(docker::compose_renders()));
        self.env_filled(env_present);
        self.containers_up();
        self.read_only("jellyfin", "/data/media");
        self.read_only("kavita", "/data/media/books");
        self.read_only("kavita", "/data/media/manga");
        self.read_only("kavita", "/data/media/private");
        self.mounts_only("kavita", &["media/books", "media/manga", "media/private"]);
        self.report(verdict::doco_cd(&docker::status_of("doco-cd")));
        self.not_mounted("caddy", "", MEDIA);
        self.not_mounted("gluetun", "", MEDIA);
        self.not_mounted("jellyfin", "torrents", TORRENTS);
        self.not_mounted("qbittorrent", "media", MEDIA_TREE);
        self.mounts_only("slskd", &["media/aurral", "torrents/soulseek"]);
        self.read_only("slskd", "/data/media/aurral");
        self.not_mounted("music-bot", "", MEDIA);
        if self.enabled("slskd") {
            let line = verdict::slskd_port(
                &self.env.value("SLSKD_LISTEN_PORT"),
                &self.env.value("VPN_FORWARDED_PORT"),
            );
            self.report(line);
        }
        self.mounts_only("lazylibrarian", &["media/books", "media/manga", "torrents"]);
        self.mounts_only("policy", &["media/books", "media/manga", "media/private"]);
        for service in ["seerr", "lldap", "authelia"] {
            self.not_mounted(service, "", MEDIA);
        }
        self.mounts_only("aurral", &["media/aurral", "torrents/soulseek"]);
        for service in ["aurral-guard", "prowlarr", "flaresolverr", "recyclarr"] {
            self.not_mounted(service, "", MEDIA);
        }
        self.not_mounted("bazarr", "torrents", TORRENTS);
        self.not_mounted("tdarr", "torrents", TORRENTS);
        self.not_mounted("cross-seed", "media", MEDIA_TREE);
        for service in [
            "ratio",
            "discord-posts",
            "pr-radar",
            "twitch-drops-miner",
            "twitch-drops-bot",
            "ups",
            "beszel",
        ] {
            self.not_mounted(service, "", MEDIA);
        }
        self.not_mounted("beszel-agent", "media", MEDIA_TREE);
        self.not_mounted("beszel-agent", "torrents", TORRENTS);
        for service in ["uptime-kuma", "autokuma", "dozzle"] {
            self.not_mounted(service, "", MEDIA);
        }
        self.not_mounted("dashboard", "media", MEDIA_TREE);
        self.mounted_read_only("dashboard", "/backup");
        self.not_mounted("dashboard", "torrents", TORRENTS);
        self.not_mounted("backup", "", MEDIA);
        self.read_only("backup", "/backup/appdata");
        self.backup_root();
        self.containers_policy();
        self.socket_proxy();
        for (service, path) in [
            ("qbittorrent", "/api/v2/app/version"),
            ("prowlarr", "/"),
            ("radarr", "/"),
            ("sonarr", "/"),
            ("lazylibrarian", "/home"),
            ("slskd", "/api/v0/application"),
            ("bazarr", "/bazarr.log"),
            ("tdarr", "/api/v2/get-nodes"),
            ("beszel", "/api/beszel/info"),
            ("uptime-kuma", "/metrics"),
            ("dozzle", "/"),
            ("twitch-drops-miner", "/api/status"),
        ] {
            self.login_required(service, &format!("https://{service}.{lan}:{port}{path}"));
        }
        self.api_key_required("cross-seed", "http://cross-seed:2468/api/status");
        self.exit_ip("qbittorrent");
        self.exit_ip("slskd");
        self.kill_switch(&["qbittorrent", "slskd"]);
        for host in &public {
            self.public_hostname(host, "127.0.0.1");
        }
        let host_ip = self.host_ip.clone();
        for name in ["truenas", "jellyfin", "seerr", "qbittorrent", "dashboard"] {
            self.public_hostname(&lan_host(name), &host_ip);
        }
        for name in ["radarr", "truenas", "dashboard", "lldap"] {
            self.lan_refused_outside(&format!("{name}.{lan}"));
        }
        self.unknown_host_refused(&public[0]);
        self.hsts(&public[0]);
        self.closing(&public);
    }

    fn closing(&self, public: &[String]) {
        let public_port = if self.https_port == "443" {
            String::new()
        } else {
            format!(":{}", self.https_port)
        };
        let phone: Vec<&str> = [0, 1, 3, 4].iter().map(|&i| public[i].as_str()).collect();
        let addresses = verdict::phone_addresses(&phone, &public_port);
        if !addresses.is_empty() {
            println!(
                "\nOn a phone on 4G with wifi off, open each address and check that it loads:"
            );
            for address in addresses {
                println!("  {address}");
            }
        }
        if self.failures > 0 {
            println!("\n{} check(s) failed", self.failures);
        } else {
            println!("\nAll checks passed");
        }
    }

    fn env_filled(&mut self, present: bool) {
        if !present {
            self.report(verdict::env_filled(false, &[]));
            return;
        }
        let compose = fs::read_to_string("compose.yaml").unwrap_or_default();
        let texts: Vec<String> = env::included_compose_files(&compose)
            .iter()
            .filter_map(|file| fs::read_to_string(file).ok())
            .collect();
        let missing: Vec<String> = env::required_variables(texts.iter().map(String::as_str))
            .into_iter()
            .filter(|name| self.env.value(name).is_empty())
            .collect();
        self.report(verdict::env_filled(true, &missing));
    }

    fn containers_up(&mut self) {
        if self.services.is_empty() {
            self.report(Line::fail(
                "compose",
                "cannot list services from the config",
            ));
            return;
        }
        let deadline = Instant::now() + self.health_timeout;
        let vpn = !self.vpn_provider.is_empty();
        for service in self.services.clone() {
            let mut state = docker::state(&service);
            while verdict::settling(&state) && Instant::now() < deadline {
                thread::sleep(Duration::from_secs(5));
                state = docker::state(&service);
            }
            self.report(verdict::container_up(&service, &state, vpn));
        }
    }

    fn read_only(&mut self, service: &str, path: &str) {
        if !self.enabled(service) {
            return;
        }
        let probe_file = format!("{path}/.verify-write-probe");
        let probe = if !verdict::running(&docker::state(service)) {
            WriteProbe::NotRunning
        } else if !docker::exec(service, &["test", "-d", path]) {
            WriteProbe::Unseen
        } else if docker::exec(service, &["sh", "-c", &format!("touch '{probe_file}'")]) {
            docker::exec(service, &["rm", "-f", &probe_file]);
            WriteProbe::Writable
        } else {
            WriteProbe::Refused
        };
        self.report(verdict::read_only(service, path, probe));
    }

    fn data_mounts(&mut self, service: &str, promise: &str) -> Option<Vec<(String, String)>> {
        if !self.enabled(service) {
            return None;
        }
        let data_root = self.env.value("DATA_ROOT");
        let data_root = verdict::trim_slash(&data_root).to_string();
        if data_root.is_empty() {
            self.report(Line::fail(
                service,
                format!("DATA_ROOT is empty, cannot check that it {promise}"),
            ));
            return None;
        }
        if !verdict::running(&docker::state(service)) {
            self.report(Line::fail(
                service,
                format!("is not running, cannot check that it {promise}"),
            ));
            return None;
        }
        let sources: Vec<String> = docker::container(service, false)
            .and_then(|id| docker::inspect(&id))
            .map(|details| {
                mounts(&details)
                    .iter()
                    .filter_map(|mount| mount["Source"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Some(verdict::relative_mounts(&data_root, &sources))
    }

    fn not_mounted(&mut self, service: &str, subpath: &str, promise: &str) {
        if let Some(mounts) = self.data_mounts(service, promise) {
            self.report(verdict::not_mounted(service, subpath, promise, &mounts));
        }
    }

    fn mounts_only(&mut self, service: &str, allowed: &[&str]) {
        let promise = format!("mounts only {}", allowed.join(" "));
        if let Some(mounts) = self.data_mounts(service, &promise) {
            self.report(verdict::mounts_only(service, allowed, &mounts));
        }
    }

    fn mounted_read_only(&mut self, service: &str, target: &str) {
        if !self.enabled(service) {
            return;
        }
        let writable = docker::container(service, false).map(|id| {
            docker::inspect(&id).and_then(|details| {
                mounts(&details)
                    .iter()
                    .find(|mount| mount["Destination"] == target)
                    .and_then(|mount| mount["RW"].as_bool())
            })
        });
        self.report(verdict::mounted_read_only(service, target, writable));
    }

    fn backup_root(&mut self) {
        if !self.enabled("backup") {
            return;
        }
        let data = self.env.value("DATA_ROOT");
        let appdata = self.env.value("APPDATA_ROOT");
        let lines = verdict::backup_root(
            &self.env.value("BACKUP_ROOT"),
            &[("DATA_ROOT", &data), ("APPDATA_ROOT", &appdata)],
            &self.devices,
        );
        for line in lines {
            self.report(line);
        }
    }

    fn containers_policy(&mut self) {
        let mut ports = Vec::new();
        let mut privileged = Vec::new();
        let mut sockets = Vec::new();
        for service in &self.services {
            let Some(details) =
                docker::container(service, false).and_then(|id| docker::inspect(&id))
            else {
                continue;
            };
            ports.push((service.clone(), bindings(&details)));
            let options = details["HostConfig"]["SecurityOpt"].as_array();
            if !options.is_some_and(|options| {
                options.iter().any(|option| {
                    option
                        .as_str()
                        .is_some_and(|o| o.contains("no-new-privileges"))
                })
            }) {
                privileged.push(service.clone());
            }
            if mounts(&details).iter().any(|mount| {
                mount["RW"].as_bool() == Some(true)
                    && mount["Source"]
                        .as_str()
                        .is_some_and(|source| source.ends_with("docker.sock"))
            }) {
                sockets.push(service.clone());
            }
        }
        self.report(verdict::published_ports(&self.https_port, &ports));
        self.report(verdict::no_new_privileges(&privileged));
        self.report(verdict::docker_socket_read_only(&sockets));
    }

    fn socket_proxy(&mut self) {
        if !self.enabled("socket-proxy") {
            return;
        }
        let base = "http://127.0.0.1:2375";
        let read = Probe::get(&format!("{base}/version")).send().code;
        self.report(verdict::expect_code(
            "socket-proxy",
            &read,
            "200",
            "answers a read on the loopback",
            "does not answer a read on the loopback",
        ));
        let write = Probe::get(&format!("{base}/containers/socket-proxy/restart"))
            .method("POST")
            .send()
            .code;
        self.report(verdict::expect_code(
            "socket-proxy",
            &write,
            "403",
            "refuses a write",
            "does not refuse a write",
        ));
        let inspect = Probe::get(&format!("{base}/containers/socket-proxy/json"))
            .send()
            .code;
        self.report(verdict::expect_code(
            "socket-proxy",
            &inspect,
            "403",
            "refuses an inspect",
            "does not refuse an inspect",
        ));
    }

    fn caddy_running(&mut self, what: &str) -> bool {
        if !self.enabled("caddy") {
            return false;
        }
        if verdict::running(&docker::state("caddy")) {
            return true;
        }
        self.report(Line::fail(
            "caddy",
            format!("is not running, cannot check {what}"),
        ));
        false
    }

    fn url(&self, host: &str) -> String {
        format!("https://{host}:{}/", self.https_port)
    }

    fn hsts(&mut self, host: &str) {
        if host.is_empty() || !self.caddy_running(&format!("HSTS on {host}")) {
            return;
        }
        let url = self.url(host);
        let answer = Probe::get(&url).method("HEAD").to("127.0.0.1").send();
        self.report(verdict::hsts(host, answer.hsts));
    }

    fn login_required(&mut self, service: &str, url: &str) {
        if !self.enabled(service) {
            return;
        }
        if !verdict::running(&docker::state(service)) {
            self.report(Line::fail(
                service,
                "is not running, cannot check that its web UI requires a login",
            ));
            return;
        }
        let host_ip = self.host_ip.clone();
        let answer = Probe::get(url).to(&host_ip).send();
        let redirect = location(url, &answer);
        self.report(verdict::login_required(
            service,
            url,
            &answer.code,
            &redirect,
        ));
    }

    fn api_key_required(&mut self, service: &str, url: &str) {
        if !self.enabled(service) {
            return;
        }
        if !verdict::running(&docker::state(service)) {
            self.report(Line::fail(
                service,
                "is not running, cannot check that its API requires a key",
            ));
            return;
        }
        let output = docker::combined(&[
            "compose",
            "exec",
            "-T",
            "caddy",
            "wget",
            "--server-response",
            "--spider",
            url,
        ]);
        let status = verdict::last_status(&output);
        self.report(verdict::api_key_required(service, url, status.as_deref()));
    }

    fn exit_ip(&mut self, service: &str) {
        if self.vpn_provider.is_empty() || !self.enabled(service) {
            return;
        }
        if !verdict::running(&docker::state(service)) {
            self.report(Line::fail(
                service,
                "is not running, cannot check that it goes through the VPN",
            ));
            return;
        }
        let home = Probe::get("https://api.ipify.org").send().body;
        let vpn = docker::fetch_in(service, "https://api.ipify.org", "10");
        self.report(verdict::exit_ip(service, home.trim(), vpn.trim()));
    }

    fn kill_switch(&mut self, services: &[&str]) {
        if !self.enabled("gluetun") {
            return;
        }
        let mut probed = Vec::new();
        for &service in services {
            if !self.enabled(service) {
                continue;
            }
            if verdict::running(&docker::state("gluetun"))
                && verdict::running(&docker::state(service))
            {
                probed.push(service);
            } else {
                self.report(Line::fail(
                    service,
                    format!("gluetun or {service} is not running, cannot check the kill switch"),
                ));
            }
        }
        if probed.is_empty() {
            return;
        }
        if !docker::exec("gluetun", &["ip", "link", "set", "tun0", "down"]) {
            self.report(Line::fail(
                "gluetun",
                "cannot take the VPN interface tun0 down, cannot check the kill switch",
            ));
            return;
        }
        let children: Vec<_> = probed
            .iter()
            .map(|service| docker::spawn_fetch(service, "http://1.1.1.1", "5"))
            .collect();
        for (service, child) in probed.iter().zip(children) {
            let exit = child
                .and_then(|mut child| child.wait().ok())
                .and_then(|status| status.code());
            self.report(verdict::kill_switch(service, exit));
        }
        let links = docker::stdout(&[
            "compose", "exec", "-T", "gluetun", "ip", "-br", "link", "show", "tun0",
        ]);
        if verdict::vpn_back_up(&links) {
            self.report(Line::fail(
                "gluetun",
                "brought the VPN back up during the probes, the kill switch results above are not reliable",
            ));
        }
        let mut restarted = vec!["gluetun"];
        restarted.extend(probed);
        docker::restart(&restarted);
    }

    fn public_hostname(&mut self, host: &str, target: &str) {
        if host.is_empty() || !self.caddy_running(&format!("https://{host}")) {
            return;
        }
        let url = self.url(host);
        let deadline = Instant::now() + self.health_timeout;
        let mut answer = Probe::get(&url).to(target).send();
        while !target.is_empty() && verdict::unanswered(&answer.code) && Instant::now() < deadline {
            thread::sleep(Duration::from_secs(5));
            answer = Probe::get(&url).to(target).send();
        }
        let redirect = location(&url, &answer);
        self.report(verdict::public_hostname(host, &answer.code, &redirect));
    }

    fn lan_refused_outside(&mut self, host: &str) {
        if !self.caddy_running(&format!("that {host} is refused outside the local network")) {
            return;
        }
        let code = Probe::get(&self.url(host))
            .to("127.0.0.1")
            .insecure()
            .send()
            .code;
        let subnet = &self.lan_subnet;
        let line = verdict::refused(
            &code,
            format!("refuses https://{host} from outside {subnet}"),
            format!("answers {code} to https://{host} from outside {subnet}"),
        );
        self.report(line);
    }

    fn unknown_host_refused(&mut self, known: &str) {
        let unknown = "unknown.invalid";
        if !self.caddy_running("that unknown hosts are refused") {
            return;
        }
        let code = Probe::get(&self.url(unknown))
            .to("127.0.0.1")
            .insecure()
            .send()
            .code;
        self.report(verdict::refused(
            &code,
            "refuses an unknown host over HTTPS".into(),
            format!("answers {code} to an unknown host over HTTPS"),
        ));
        if known.is_empty() {
            return;
        }
        let code = Probe::get(&self.url(known))
            .to("127.0.0.1")
            .insecure()
            .host(unknown)
            .send()
            .code;
        self.report(verdict::refused(
            &code,
            "refuses an unknown host sent over a known TLS name".into(),
            format!("answers {code} to an unknown host sent over a known TLS name"),
        ));
    }
}

fn location(url: &str, answer: &web::Answer) -> String {
    if answer.code.starts_with('3') {
        verdict::resolve_location(url, &answer.location)
    } else {
        String::new()
    }
}

fn mounts(details: &Value) -> Vec<Value> {
    details["Mounts"].as_array().cloned().unwrap_or_default()
}

fn bindings(details: &Value) -> Bindings {
    let mut found = Bindings::new();
    if let Some(ports) = details["HostConfig"]["PortBindings"].as_object() {
        for (port, list) in ports {
            let pairs = list
                .as_array()
                .map(|list| {
                    list.iter()
                        .map(|binding| {
                            let field =
                                |name: &str| binding[name].as_str().unwrap_or("").to_string();
                            (field("HostIp"), field("HostPort"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            found.insert(port.clone(), pairs);
        }
    }
    found
}
