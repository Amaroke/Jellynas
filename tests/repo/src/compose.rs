use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub type Services = BTreeMap<String, Value>;

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

pub fn read(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .replace("\r\n", "\n")
}

pub fn re(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap()
}

pub fn set<'a>(items: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    items.into_iter().map(str::to_string).collect()
}

pub fn yaml(path: &Path) -> Value {
    serde_saphyr::from_str(&read(path))
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        _ => None,
    }
}

pub fn texts(list: &Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .flat_map(text)
        .collect()
}

pub fn label(service: &Value, key: &str) -> Option<String> {
    text(&service["labels"][key])
}

pub fn volumes(service: &Value) -> Vec<String> {
    let listed = service["volumes"].as_array().map_or(0, Vec::len);
    let found = texts(&service["volumes"]);
    assert_eq!(listed, found.len(), "write each volume as source:target");
    found
}

pub fn holds_docker_socket(service: &Value) -> bool {
    volumes(service)
        .iter()
        .any(|volume| volume.starts_with("/var/run/docker.sock:"))
}

pub fn files() -> BTreeSet<String> {
    let output = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others"])
        .arg("--exclude-standard")
        .current_dir(root())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .split('\0')
        .filter(|path| !path.is_empty() && root().join(path).is_file())
        .map(str::to_string)
        .collect()
}

pub fn doco_cd() -> PathBuf {
    root().join("services/doco-cd/compose.yaml")
}

pub fn check_compose() -> PathBuf {
    root().join("services/check/compose.yaml")
}

pub fn caddyfile() -> String {
    read(&root().join("services/caddy/Caddyfile"))
}

pub fn included_compose_files() -> Vec<PathBuf> {
    let found: Vec<PathBuf> = texts(&yaml(&root().join("compose.yaml"))["include"])
        .iter()
        .map(|path| root().join(path))
        .collect();
    assert!(!found.is_empty());
    found
}

pub fn service_blocks(path: &Path) -> Services {
    serde_json::from_value(yaml(path)["services"].take()).unwrap()
}

pub fn all_services() -> Services {
    included_compose_files()
        .iter()
        .flat_map(|path| service_blocks(path))
        .collect()
}

pub fn services_with_doco_cd() -> Services {
    let mut services = all_services();
    services.extend(service_blocks(&doco_cd()));
    services
}
