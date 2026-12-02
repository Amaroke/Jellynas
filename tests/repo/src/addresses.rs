use crate::compose::{re, read, root};
use std::fs;
use std::path::{Path, PathBuf};

const SKIPPED: [&str; 4] = [".git", "target", "node_modules", ".claude"];
const CHECKED: [&str; 7] = ["md", "yaml", "yml", "json", "sh", "html", "js"];
const NAMED: [&str; 2] = ["Caddyfile", ".env.example"];

fn checked_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() {
            if !SKIPPED.contains(&name.as_str()) {
                checked_files(&path, found);
            }
            continue;
        }
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_string())
            .unwrap_or_default();
        if CHECKED.contains(&extension.as_str()) || NAMED.contains(&name.as_str()) {
            found.push(path);
        }
    }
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
    let mut files = Vec::new();
    checked_files(&root(), &mut files);
    let portless: Vec<String> = files
        .iter()
        .flat_map(|path| {
            let shown = path.strip_prefix(root()).unwrap().display().to_string();
            portless_addresses(&read(path))
                .into_iter()
                .map(move |address| format!("{shown}: {address}"))
        })
        .collect();
    assert!(
        portless.is_empty(),
        "port 443 of the NAS is TrueNAS, so these lead there:\n{}",
        portless.join("\n")
    );
}
