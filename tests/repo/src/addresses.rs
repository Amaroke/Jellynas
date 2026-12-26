use crate::compose::{files, re, read, root};
use std::path::Path;

const CHECKED: [&str; 7] = ["md", "yaml", "yml", "json", "sh", "html", "js"];
const NAMED: [&str; 2] = ["Caddyfile", ".env.example"];

fn is_checked(path: &str) -> bool {
    let path = Path::new(path);
    let is_in = |known: &[&str], name: Option<&std::ffi::OsStr>| {
        name.is_some_and(|name| known.iter().any(|known| name == *known))
    };
    is_in(&CHECKED, path.extension()) || is_in(&NAMED, path.file_name())
}

fn portless_addresses(text: &str) -> Vec<String> {
    let address =
        re(r"https?://[a-z0-9.-]*(?:<DOMAIN>|\$\{DOMAIN\}|\{\$DOMAIN\}|\{env\.DOMAIN\})(:)?");
    address
        .captures_iter(text)
        .filter(|found| found.get(1).is_none())
        .map(|found| found[0].to_string())
        .collect()
}

#[test]
fn a_portless_address_is_caught() {
    assert_eq!(
        portless_addresses("Open `https://kavita.lan.<DOMAIN>` now"),
        ["https://kavita.lan.<DOMAIN>"]
    );
    assert!(portless_addresses("https://kavita.lan.<DOMAIN>:<CADDY_HTTPS_PORT>").is_empty());
    assert!(portless_addresses("https://kavita.${DOMAIN}:${CADDY_HTTPS_PORT:-443}").is_empty());
    assert!(portless_addresses("https://kavita.{$DOMAIN}:{$CADDY_HTTPS_PORT}").is_empty());
}

#[test]
fn every_address_behind_caddy_names_its_port() {
    let portless: Vec<String> = files()
        .into_iter()
        .filter(|path| is_checked(path))
        .flat_map(|path| {
            portless_addresses(&read(&root().join(&path)))
                .into_iter()
                .map(move |address| format!("{path}: {address}"))
        })
        .collect();
    assert!(
        portless.is_empty(),
        "port 443 of the NAS is TrueNAS, so these lead there:\n{}",
        portless.join("\n")
    );
}
