use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, PartialEq)]
pub struct Line {
    pub pass: bool,
    pub service: String,
    pub promise: String,
}

impl Line {
    pub fn pass(service: &str, promise: impl Into<String>) -> Line {
        Line {
            pass: true,
            service: service.into(),
            promise: promise.into(),
        }
    }

    pub fn fail(service: &str, promise: impl Into<String>) -> Line {
        Line {
            pass: false,
            service: service.into(),
            promise: promise.into(),
        }
    }
}

impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let verdict = if self.pass { "PASS" } else { "FAIL" };
        write!(f, "{verdict} [{}] {}", self.service, self.promise)
    }
}

pub fn running(state: &str) -> bool {
    state.starts_with("running")
}

pub fn settling(state: &str) -> bool {
    state == "running/starting"
        || state == "created"
        || state.split('/').next() == Some("restarting")
}

pub fn compose_renders(rendered: bool) -> Line {
    if rendered {
        Line::pass("compose", "config renders with .env.example")
    } else {
        Line::fail("compose", "config does not render with .env.example")
    }
}

pub fn env_filled(present: bool, missing: &[String]) -> Line {
    if !present {
        Line::fail("env", ".env is missing, copy .env.example and fill it in")
    } else if missing.is_empty() {
        Line::pass(
            "env",
            "every variable the enabled services require is set in .env",
        )
    } else {
        Line::fail(
            "env",
            format!("empty or missing in .env:{}", spaced(missing)),
        )
    }
}

pub fn container_up(service: &str, state: &str, vpn_configured: bool) -> Line {
    match state {
        "running/healthy" | "running" => Line::pass(service, format!("container is {state}")),
        "running/unhealthy" if service == "gluetun" => {
            if vpn_configured {
                Line::fail(
                    service,
                    format!("container is {state}, the VPN does not connect"),
                )
            } else {
                Line::pass(
                    service,
                    format!("container is {state}, expected while the VPN is not configured"),
                )
            }
        }
        _ => Line::fail(
            service,
            format!("container is {state}, expected healthy or running"),
        ),
    }
}

pub fn doco_cd(state: &str) -> Line {
    if state == "running" {
        Line::pass("doco-cd", "container is running, the NAS follows main")
    } else {
        let state = if state.is_empty() { "missing" } else { state };
        Line::fail(
            "doco-cd",
            format!("container is {state}, the NAS no longer follows main"),
        )
    }
}

pub enum WriteProbe {
    NotRunning,
    Unseen,
    Writable,
    Refused,
}

pub fn read_only(service: &str, path: &str, probe: WriteProbe) -> Line {
    match probe {
        WriteProbe::NotRunning => Line::fail(
            service,
            format!("is not running, cannot check that {path} is read-only"),
        ),
        WriteProbe::Unseen => Line::fail(
            service,
            format!("cannot see {path}, cannot check that it is read-only"),
        ),
        WriteProbe::Writable => Line::fail(service, format!("can write to {path}")),
        WriteProbe::Refused => Line::pass(service, format!("cannot write to {path}")),
    }
}

pub fn relative_mounts(data_root: &str, sources: &[String]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for source in sources.iter().filter(|source| !source.is_empty()) {
        if data_root.starts_with(&format!("{source}/")) {
            found.push(("/".to_string(), source.clone()));
        }
        if source == data_root {
            found.push(("/".to_string(), source.clone()));
        } else if let Some(relative) = source.strip_prefix(&format!("{data_root}/")) {
            found.push((relative.to_string(), source.clone()));
        }
    }
    found
}

fn under(relative: &str, path: &str) -> bool {
    relative == path || relative.starts_with(&format!("{path}/"))
}

pub fn not_mounted(
    service: &str,
    subpath: &str,
    promise: &str,
    mounts: &[(String, String)],
) -> Line {
    let mounted: Vec<String> = mounts
        .iter()
        .filter(|(relative, _)| subpath.is_empty() || relative == "/" || under(relative, subpath))
        .map(|(_, source)| source.clone())
        .collect();
    if mounted.is_empty() {
        Line::pass(service, promise)
    } else {
        Line::fail(
            service,
            format!("mounts{}, expected that it {promise}", spaced(&mounted)),
        )
    }
}

pub fn mounts_only(service: &str, allowed: &[&str], mounts: &[(String, String)]) -> Line {
    let stray: Vec<String> = mounts
        .iter()
        .filter(|(relative, _)| !allowed.iter().any(|path| under(relative, path)))
        .map(|(_, source)| source.clone())
        .collect();
    let allowed = allowed.join(" ");
    if stray.is_empty() {
        Line::pass(service, format!("mounts only {allowed}"))
    } else {
        Line::fail(
            service,
            format!("mounts{}, expected only {allowed}", spaced(&stray)),
        )
    }
}

pub fn mounted_read_only(service: &str, target: &str, writable: Option<Option<bool>>) -> Line {
    match writable {
        None => Line::fail(
            service,
            format!("has no container, cannot check that {target} is read-only"),
        ),
        Some(Some(false)) => Line::pass(service, format!("mounts {target} read-only")),
        Some(Some(true)) => Line::fail(service, format!("can write to {target}")),
        Some(None) => Line::fail(service, format!("does not mount {target}")),
    }
}

pub type Bindings = BTreeMap<String, Vec<(String, String)>>;

pub fn published_ports(https_port: &str, services: &[(String, Bindings)]) -> Line {
    let mut exposed = String::new();
    for (service, bindings) in services {
        let all = || bindings.values().flatten();
        let ports: String = all().map(|(_, port)| format!(" {port}")).collect();
        let pairs: String = all().map(|(ip, port)| format!(" {ip}:{port}")).collect();
        match service.as_str() {
            "caddy" if pairs != format!(" 0.0.0.0:{https_port}") => {
                exposed.push_str(&format!(" caddy({pairs} )"));
            }
            "socket-proxy" if pairs != " 127.0.0.1:2375" => {
                exposed.push_str(&format!(" socket-proxy({pairs} )"));
            }
            "caddy" | "socket-proxy" => {}
            _ if !ports.is_empty() => exposed.push_str(&format!(" {service}({ports} )")),
            _ => {}
        }
    }
    if exposed.is_empty() {
        Line::pass(
            "compose",
            format!(
                "only caddy publishes a port, {https_port} on IPv4, and socket-proxy on the loopback"
            ),
        )
    } else {
        Line::fail(
            "compose",
            format!(
                "only caddy may publish a port, {https_port} on IPv4, and socket-proxy on the loopback, found:{exposed}"
            ),
        )
    }
}

pub fn no_new_privileges(missing: &[String]) -> Line {
    if missing.is_empty() {
        Line::pass("compose", "every service runs with no-new-privileges")
    } else {
        Line::fail(
            "compose",
            format!(
                "may gain privileges, no-new-privileges is missing on:{}",
                spaced(missing)
            ),
        )
    }
}

pub fn docker_socket_read_only(writable: &[String]) -> Line {
    if writable.is_empty() {
        Line::pass("compose", "no service mounts the Docker socket read-write")
    } else {
        Line::fail(
            "compose",
            format!("mounts the Docker socket read-write:{}", spaced(writable)),
        )
    }
}

pub fn expect_code(service: &str, code: &str, wanted: &str, pass: &str, fail: &str) -> Line {
    if code == wanted {
        Line::pass(service, pass)
    } else {
        Line::fail(service, format!("{fail} (HTTP {code})"))
    }
}

pub fn hsts(host: &str, sent: bool) -> Line {
    if sent {
        Line::pass("caddy", format!("{host} sends HSTS"))
    } else {
        Line::fail("caddy", format!("{host} sends no HSTS"))
    }
}

fn redirection(code: &str) -> bool {
    code.len() == 3 && code.starts_with("30")
}

pub fn login_required(service: &str, url: &str, code: &str, redirect: &str) -> Line {
    if redirection(code) && redirect.starts_with("http://") {
        Line::fail(
            service,
            format!("web UI redirects to plain HTTP at {url} ({redirect})"),
        )
    } else if code == "401" || code == "403" {
        Line::pass(service, format!("web UI requires a login (HTTP {code})"))
    } else if redirection(code) && (redirect.contains("/login") || redirect.contains("/signin")) {
        Line::pass(
            service,
            "web UI requires a login (redirects to its login page)",
        )
    } else {
        Line::fail(
            service,
            format!("web UI does not require a login at {url} (HTTP {code})"),
        )
    }
}

pub fn last_status(output: &str) -> Option<String> {
    output
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .rev()
        .find_map(|pair| {
            let version = pair[0].strip_prefix("HTTP/")?;
            let code = pair[1].get(..3)?;
            let valid = !version.is_empty()
                && version.chars().all(|c| c.is_ascii_digit() || c == '.')
                && code.chars().all(|c| c.is_ascii_digit());
            valid.then(|| code.to_string())
        })
}

pub fn api_key_required(service: &str, url: &str, status: Option<&str>) -> Line {
    match status {
        Some(code @ ("401" | "403")) => {
            Line::pass(service, format!("API requires a key (HTTP {code})"))
        }
        _ => Line::fail(
            service,
            format!(
                "API answers {} without a key at {url}",
                status.unwrap_or("nothing")
            ),
        ),
    }
}

pub fn exit_ip(service: &str, home: &str, vpn: &str) -> Line {
    if vpn.is_empty() {
        Line::fail(service, "cannot reach the internet through the VPN")
    } else if home.is_empty() {
        Line::fail(service, "cannot get the home IP to compare with the VPN IP")
    } else if vpn == home {
        Line::fail(service, "goes out with the home IP, not through the VPN")
    } else {
        Line::pass(service, "goes out through the VPN, not with the home IP")
    }
}

pub fn kill_switch(service: &str, exit: Option<i32>) -> Line {
    match exit {
        Some(0) => Line::fail(service, "reaches the internet with the VPN down"),
        Some(6 | 7 | 28) => Line::pass(service, "has no connectivity with the VPN down"),
        _ => Line::fail(service, "cannot probe its connectivity with curl or wget"),
    }
}

pub fn vpn_back_up(links: &str) -> bool {
    links.lines().any(|line| !line.contains("DOWN"))
}

pub fn slskd_port(port: &str, forwarded: &str) -> Line {
    let port = if port.is_empty() { "50300" } else { port };
    let forwarded: String = forwarded.chars().filter(|c| *c != ' ').collect();
    let opened = forwarded
        .split_once(',')
        .is_some_and(|(_, rest)| format!(",{rest},").contains(&format!(",{port},")));
    if opened {
        Line::pass(
            "slskd",
            format!("listens on {port}, a port Gluetun opens from VPN_FORWARDED_PORT"),
        )
    } else {
        Line::fail(
            "slskd",
            format!(
                "listens on {port}, not one of VPN_FORWARDED_PORT after the qBittorrent one, other Soulseek users cannot reach it"
            ),
        )
    }
}

pub fn trim_slash(path: &str) -> &str {
    path.strip_suffix('/').unwrap_or(path)
}

pub fn backup_root(
    backup: &str,
    roots: &[(&str, &str)],
    devices: &BTreeMap<String, String>,
) -> Vec<Line> {
    let device = |path: &str| devices.get(trim_slash(path));
    let Some(backup_device) = device(backup) else {
        return vec![Line::fail(
            "backup",
            "BACKUP_ROOT is not a folder of the Host, the archives have nowhere to go",
        )];
    };
    roots
        .iter()
        .map(|(name, root)| {
            let root = trim_slash(root);
            match device(root) {
                None => Line::fail(
                    "backup",
                    format!(
                        "{name} is not a folder of the Host, cannot check that BACKUP_ROOT is on another dataset"
                    ),
                ),
                Some(_)
                    if trim_slash(backup) == root || backup.starts_with(&format!("{root}/")) =>
                {
                    Line::fail(
                        "backup",
                        format!(
                            "BACKUP_ROOT is inside {name}, the archives would land in what they back up"
                        ),
                    )
                }
                Some(root_device) if root_device == backup_device => Line::fail(
                    "backup",
                    format!("BACKUP_ROOT is on the same dataset as {name}, one loss takes both"),
                ),
                Some(_) => Line::pass(
                    "backup",
                    format!("BACKUP_ROOT is on another dataset than {name}"),
                ),
            }
        })
        .collect()
}

pub fn public_hostname(host: &str, code: &str, redirect: &str) -> Line {
    let class = if code.len() == 3 {
        code.chars().next()
    } else {
        None
    };
    match class {
        Some('3') if redirect.starts_with("http://") => Line::fail(
            "caddy",
            format!("https://{host} redirects to plain HTTP ({redirect})"),
        ),
        Some('2' | '3') => Line::pass(
            "caddy",
            format!("https://{host} answers {code} with a valid certificate"),
        ),
        _ => Line::fail(
            "caddy",
            format!("https://{host} does not answer with a valid certificate (HTTP {code})"),
        ),
    }
}

pub fn unanswered(code: &str) -> bool {
    code == "000" || code.starts_with('5')
}

pub fn refused(code: &str, pass: String, fail: String) -> Line {
    if code == "000" {
        Line::pass("caddy", pass)
    } else {
        Line::fail("caddy", fail)
    }
}

pub fn resolve_location(url: &str, location: &str) -> String {
    if location.is_empty() || location.contains("://") {
        return location.to_string();
    }
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    if let Some(network) = location.strip_prefix("//") {
        return format!("{scheme}://{network}");
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    if location.starts_with('/') {
        return format!("{scheme}://{authority}{location}");
    }
    let path = rest[authority.len()..]
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    let folder = &path[..path.rfind('/').map_or(0, |end| end + 1)];
    let folder = if folder.is_empty() { "/" } else { folder };
    format!("{scheme}://{authority}{folder}{location}")
}

pub fn phone_addresses(hosts: &[&str], public_port: &str) -> Vec<String> {
    hosts
        .iter()
        .filter(|host| !host.is_empty())
        .map(|host| format!("https://{host}{public_port}"))
        .collect()
}

fn spaced(items: &[String]) -> String {
    items.iter().map(|item| format!(" {item}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn prints_like_the_script() {
        assert_eq!(
            Line::pass("jellyfin", "container is running").to_string(),
            "PASS [jellyfin] container is running"
        );
        assert_eq!(Line::fail("env", "x").to_string(), "FAIL [env] x");
    }

    #[test]
    fn waits_while_a_container_settles() {
        assert!(settling("running/starting"));
        assert!(settling("created"));
        assert!(settling("restarting"));
        assert!(settling("restarting/unhealthy"));
        assert!(!settling("running/healthy"));
        assert!(!settling("exited"));
    }

    #[test]
    fn lists_the_empty_variables() {
        assert!(!env_filled(false, &[]).pass);
        assert!(env_filled(true, &[]).pass);
        assert_eq!(
            env_filled(true, &strings(&["A", "B"])).promise,
            "empty or missing in .env: A B"
        );
    }

    #[test]
    fn judges_container_states() {
        assert!(container_up("radarr", "running/healthy", true).pass);
        assert!(container_up("radarr", "running", true).pass);
        assert!(!container_up("radarr", "running/unhealthy", true).pass);
        assert!(!container_up("radarr", "missing", true).pass);
        assert!(container_up("gluetun", "running/unhealthy", false).pass);
        assert_eq!(
            container_up("gluetun", "running/unhealthy", true).promise,
            "container is running/unhealthy, the VPN does not connect"
        );
    }

    #[test]
    fn doco_cd_must_run() {
        assert!(doco_cd("running").pass);
        assert_eq!(
            doco_cd("").promise,
            "container is missing, the NAS no longer follows main"
        );
    }

    #[test]
    fn maps_mounts_under_the_data_root() {
        let sources = strings(&[
            "/mnt/tank/data/media",
            "/mnt/tank",
            "/mnt/tank/data",
            "/config",
            "",
        ]);
        assert_eq!(
            relative_mounts("/mnt/tank/data", &sources),
            vec![
                ("media".to_string(), "/mnt/tank/data/media".to_string()),
                ("/".to_string(), "/mnt/tank".to_string()),
                ("/".to_string(), "/mnt/tank/data".to_string()),
            ]
        );
    }

    #[test]
    fn finds_forbidden_mounts() {
        let mounts = vec![
            ("torrents/x".to_string(), "/d/torrents/x".to_string()),
            ("mediafiles".to_string(), "/d/mediafiles".to_string()),
        ];
        assert!(not_mounted("a", "media", "does not mount the media tree", &mounts).pass);
        assert_eq!(
            not_mounted("a", "torrents", "does not mount the torrents tree", &mounts).promise,
            "mounts /d/torrents/x, expected that it does not mount the torrents tree"
        );
        assert_eq!(
            not_mounted("a", "", "has no media mount", &mounts).promise,
            "mounts /d/torrents/x /d/mediafiles, expected that it has no media mount"
        );
        let root = vec![("/".to_string(), "/d".to_string())];
        assert!(!not_mounted("a", "media", "p", &root).pass);
    }

    #[test]
    fn allows_only_the_listed_mounts() {
        let mounts = vec![
            ("media/books/x".to_string(), "/d/media/books/x".to_string()),
            ("media/movies".to_string(), "/d/media/movies".to_string()),
        ];
        assert_eq!(
            mounts_only("kavita", &["media/books", "media/manga"], &mounts).promise,
            "mounts /d/media/movies, expected only media/books media/manga"
        );
        assert_eq!(
            mounts_only("kavita", &["media"], &mounts),
            Line::pass("kavita", "mounts only media")
        );
    }

    #[test]
    fn judges_a_read_only_target() {
        assert!(mounted_read_only("d", "/backup", Some(Some(false))).pass);
        assert!(!mounted_read_only("d", "/backup", Some(Some(true))).pass);
        assert_eq!(
            mounted_read_only("d", "/backup", Some(None)).promise,
            "does not mount /backup"
        );
        assert!(!mounted_read_only("d", "/backup", None).pass);
    }

    #[test]
    fn judges_a_write_probe() {
        assert!(read_only("j", "/m", WriteProbe::Refused).pass);
        assert_eq!(
            read_only("j", "/m", WriteProbe::Writable).promise,
            "can write to /m"
        );
        assert!(!read_only("j", "/m", WriteProbe::Unseen).pass);
        assert!(!read_only("j", "/m", WriteProbe::NotRunning).pass);
    }

    fn bindings(pairs: &[(&str, &str, &str)]) -> Bindings {
        let mut map = Bindings::new();
        for (key, ip, port) in pairs {
            map.entry(key.to_string())
                .or_default()
                .push((ip.to_string(), port.to_string()));
        }
        map
    }

    #[test]
    fn only_caddy_and_the_proxy_publish_ports() {
        let good = vec![
            (
                "caddy".to_string(),
                bindings(&[("443/tcp", "0.0.0.0", "443")]),
            ),
            (
                "socket-proxy".to_string(),
                bindings(&[("2375/tcp", "127.0.0.1", "2375")]),
            ),
            ("radarr".to_string(), Bindings::new()),
        ];
        assert!(published_ports("443", &good).pass);
        let bad = vec![
            (
                "caddy".to_string(),
                bindings(&[("443/tcp", "0.0.0.0", "443"), ("443/udp", "::", "443")]),
            ),
            ("radarr".to_string(), bindings(&[("7878/tcp", "", "7878")])),
        ];
        assert_eq!(
            published_ports("443", &bad).promise,
            "only caddy may publish a port, 443 on IPv4, and socket-proxy on the loopback, found: caddy( 0.0.0.0:443 :::443 ) radarr( 7878 )"
        );
    }

    #[test]
    fn lists_privileges_and_sockets() {
        assert!(no_new_privileges(&[]).pass);
        assert_eq!(
            no_new_privileges(&strings(&["a"])).promise,
            "may gain privileges, no-new-privileges is missing on: a"
        );
        assert!(docker_socket_read_only(&[]).pass);
        assert!(!docker_socket_read_only(&strings(&["dozzle"])).pass);
    }

    #[test]
    fn compares_status_codes() {
        assert!(expect_code("socket-proxy", "403", "403", "refuses a write", "x").pass);
        assert_eq!(
            expect_code(
                "socket-proxy",
                "000",
                "200",
                "y",
                "does not answer a read on the loopback"
            )
            .promise,
            "does not answer a read on the loopback (HTTP 000)"
        );
    }

    #[test]
    fn judges_a_login_page() {
        let url = "https://radarr.lan.example.com:443/";
        assert!(login_required("radarr", url, "401", "").pass);
        assert!(login_required("radarr", url, "403", "").pass);
        assert_eq!(
            login_required("radarr", url, "302", "https://auth.example.com/login?rd=x").promise,
            "web UI requires a login (redirects to its login page)"
        );
        assert!(login_required("radarr", url, "307", "https://x/signin").pass);
        assert_eq!(
            login_required("radarr", url, "302", "http://x/login").promise,
            "web UI redirects to plain HTTP at https://radarr.lan.example.com:443/ (http://x/login)"
        );
        assert_eq!(
            login_required("radarr", url, "200", "").promise,
            "web UI does not require a login at https://radarr.lan.example.com:443/ (HTTP 200)"
        );
        assert!(!login_required("radarr", url, "310", "https://x/login").pass);
    }

    #[test]
    fn reads_the_last_status_of_wget() {
        let output = "Connecting to cross-seed:2468\n  HTTP/1.1 301 Moved\n  HTTP/1.1 401 Unauthorized\nwget: server returned error: HTTP/1.1 401 Unauthorized\n";
        assert_eq!(last_status(output).as_deref(), Some("401"));
        assert_eq!(last_status("wget: bad address"), None);
        assert!(api_key_required("cross-seed", "u", Some("403")).pass);
        assert_eq!(
            api_key_required("cross-seed", "http://c/api", None).promise,
            "API answers nothing without a key at http://c/api"
        );
    }

    #[test]
    fn compares_the_exit_ips() {
        assert!(!exit_ip("s", "1.1.1.1", "").pass);
        assert!(!exit_ip("s", "", "2.2.2.2").pass);
        assert!(!exit_ip("s", "1.1.1.1", "1.1.1.1").pass);
        assert!(exit_ip("s", "1.1.1.1", "2.2.2.2").pass);
    }

    #[test]
    fn judges_the_kill_switch_probes() {
        assert!(!kill_switch("q", Some(0)).pass);
        for code in [6, 7, 28] {
            assert!(kill_switch("q", Some(code)).pass);
        }
        assert!(!kill_switch("q", Some(127)).pass);
        assert!(!kill_switch("q", None).pass);
        assert!(vpn_back_up("tun0 UNKNOWN\n"));
        assert!(!vpn_back_up("tun0 DOWN\n"));
        assert!(!vpn_back_up(""));
    }

    #[test]
    fn the_slskd_port_follows_the_qbittorrent_one() {
        assert!(slskd_port("50300", "6881, 50300").pass);
        assert!(slskd_port("", "6881,1,50300").pass);
        assert!(!slskd_port("50300", "50300").pass);
        assert!(!slskd_port("50300", "50300,6881").pass);
        assert!(!slskd_port("503", "6881,50300").pass);
    }

    #[test]
    fn the_backup_root_lives_on_another_dataset() {
        let devices: BTreeMap<String, String> = [
            ("/mnt/backup", "1"),
            ("/mnt/tank/data", "2"),
            ("/mnt/tank/appdata", "1"),
        ]
        .into_iter()
        .map(|(path, device)| (path.to_string(), device.to_string()))
        .collect();
        let lines = backup_root(
            "/mnt/backup/",
            &[
                ("DATA_ROOT", "/mnt/tank/data/"),
                ("APPDATA_ROOT", "/mnt/tank/appdata"),
            ],
            &devices,
        );
        assert_eq!(
            lines,
            vec![
                Line::pass("backup", "BACKUP_ROOT is on another dataset than DATA_ROOT"),
                Line::fail(
                    "backup",
                    "BACKUP_ROOT is on the same dataset as APPDATA_ROOT, one loss takes both"
                ),
            ]
        );
        let inside = backup_root(
            "/mnt/tank/data/backup",
            &[("DATA_ROOT", "/mnt/tank/data")],
            &[("/mnt/tank/data/backup", "3"), ("/mnt/tank/data", "2")]
                .into_iter()
                .map(|(path, device)| (path.to_string(), device.to_string()))
                .collect(),
        );
        assert_eq!(
            inside[0].promise,
            "BACKUP_ROOT is inside DATA_ROOT, the archives would land in what they back up"
        );
        assert_eq!(
            backup_root("/nope", &[("DATA_ROOT", "/mnt/tank/data")], &devices).len(),
            1
        );
        assert_eq!(
            backup_root("/mnt/backup", &[("DATA_ROOT", "/gone")], &devices)[0].promise,
            "DATA_ROOT is not a folder of the Host, cannot check that BACKUP_ROOT is on another dataset"
        );
    }

    #[test]
    fn judges_a_public_hostname() {
        assert!(public_hostname("j.example.com", "200", "").pass);
        assert!(public_hostname("j.example.com", "302", "https://j.example.com/web").pass);
        assert!(!public_hostname("j.example.com", "301", "http://j.example.com/").pass);
        assert_eq!(
            public_hostname("j.example.com", "000", "").promise,
            "https://j.example.com does not answer with a valid certificate (HTTP 000)"
        );
        assert!(unanswered("000"));
        assert!(unanswered("502"));
        assert!(!unanswered("404"));
    }

    #[test]
    fn resolves_a_location_like_curl() {
        let url = "https://radarr.lan.x:443/a/b?c";
        assert_eq!(resolve_location(url, ""), "");
        assert_eq!(resolve_location(url, "http://y/login"), "http://y/login");
        assert_eq!(resolve_location(url, "//y/z"), "https://y/z");
        assert_eq!(
            resolve_location(url, "/login"),
            "https://radarr.lan.x:443/login"
        );
        assert_eq!(
            resolve_location(url, "login"),
            "https://radarr.lan.x:443/a/login"
        );
        assert_eq!(
            resolve_location("https://h:443", "login"),
            "https://h:443/login"
        );
    }

    #[test]
    fn lists_the_addresses_to_try_on_a_phone() {
        assert_eq!(
            phone_addresses(&["j.x", "", "s.x"], ":8443"),
            vec!["https://j.x:8443", "https://s.x:8443"]
        );
    }
}
