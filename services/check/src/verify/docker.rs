use serde_json::Value;
use std::process::{Child, Command, Output, Stdio};

const FETCH: &str = "if command -v curl >/dev/null 2>&1; then curl --silent --max-time \"$2\" \"$1\"; elif command -v wget >/dev/null 2>&1; then wget -q -t 1 -T \"$2\" -O - \"$1\" || exit 7; else exit 127; fi";

fn command(args: &[&str]) -> Command {
    let mut command = Command::new("docker");
    command.args(args).stdin(Stdio::null());
    command
}

fn output(args: &[&str]) -> Option<Output> {
    command(args).stderr(Stdio::null()).output().ok()
}

pub fn stdout(args: &[&str]) -> String {
    output(args)
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

pub fn succeeds(args: &[&str]) -> bool {
    output(args).is_some_and(|out| out.status.success())
}

pub fn combined(args: &[&str]) -> String {
    command(args)
        .output()
        .map(|out| {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            text
        })
        .unwrap_or_default()
}

pub fn compose_renders() -> bool {
    command(&["compose", "--env-file", ".env.example", "config", "--quiet"])
        .status()
        .is_ok_and(|status| status.success())
}

pub fn services() -> Vec<String> {
    stdout(&["compose", "config", "--services"])
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn container(service: &str, all: bool) -> Option<String> {
    let mut args = vec!["compose", "ps"];
    if all {
        args.push("-a");
    }
    args.extend(["-q", service]);
    stdout(&args)
        .lines()
        .next()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

pub fn inspect(id: &str) -> Option<Value> {
    let text = stdout(&["inspect", id]);
    serde_json::from_str::<Value>(&text)
        .ok()?
        .as_array()?
        .first()
        .cloned()
}

pub fn state(service: &str) -> String {
    let Some(id) = container(service, true) else {
        return "missing".into();
    };
    stdout(&[
        "inspect",
        "-f",
        "{{.State.Status}}{{if .State.Health}}/{{.State.Health.Status}}{{end}}",
        &id,
    ])
    .trim()
    .to_string()
}

pub fn status_of(name: &str) -> String {
    stdout(&["inspect", "-f", "{{.State.Status}}", name])
        .trim()
        .to_string()
}

pub fn exec(service: &str, args: &[&str]) -> bool {
    let mut all = vec!["compose", "exec", "-T", service];
    all.extend(args);
    succeeds(&all)
}

pub fn fetch_in(service: &str, url: &str, seconds: &str) -> String {
    stdout(&[
        "compose", "exec", "-T", service, "sh", "-c", FETCH, "sh", url, seconds,
    ])
}

pub fn spawn_fetch(service: &str, url: &str, seconds: &str) -> Option<Child> {
    command(&[
        "compose", "exec", "-T", service, "sh", "-c", FETCH, "sh", url, seconds,
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .ok()
}

pub fn restart(services: &[&str]) {
    let mut args = vec!["compose", "restart"];
    args.extend(services);
    let _ = output(&args);
}
