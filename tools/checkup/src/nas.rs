use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

const HOST: &str = "jellynas";
pub const CLONE: &str = "/mnt/tank/jellynas";
const MARK: &str = "@@ ";

pub fn run(script: &str) -> Result<String, String> {
    let mut child = Command::new("ssh")
        .args([HOST, "sudo", "sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start ssh: {error}"))?;
    let mut stdin = child.stdin.take().ok_or("Cannot write to ssh")?;
    let script = script.to_string();
    let writer = thread::spawn(move || stdin.write_all(script.as_bytes()));
    let out = child
        .wait_with_output()
        .map_err(|error| format!("ssh failed: {error}"))?;
    writer
        .join()
        .map_err(|_| "Cannot write to ssh")?
        .map_err(|error| format!("Cannot write to ssh: {error}"))?;
    if !out.status.success() {
        let said: Vec<String> = [&out.stderr, &out.stdout]
            .iter()
            .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
            .filter(|text| !text.is_empty())
            .collect();
        return Err(format!(
            "The NAS answered {}: {}",
            out.status,
            said.join("\n")
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn check(app: &str) -> String {
    format!(
        "set -e
cd {CLONE}
git -c safe.directory={CLONE} pull --ff-only -q
{}sh scripts/check.sh {app} < /dev/null
",
        mark("report")
    )
}

pub fn mark(name: &str) -> String {
    format!("echo '{MARK}{name}'\n")
}

pub fn sections(text: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        if let Some(name) = line.strip_prefix(MARK) {
            current = Some(name.trim().to_string());
            found.insert(name.trim().to_string(), String::new());
        } else if let Some(name) = &current {
            let section = found.entry(name.clone()).or_insert_with(String::new);
            section.push_str(line);
            section.push('\n');
        }
    }
    found
}

pub fn text(sections: &BTreeMap<String, String>, name: &str) -> String {
    reply(sections.get(name).map_or("", String::as_str))
        .trim()
        .to_string()
}

pub fn reply(text: &str) -> String {
    text.lines()
        .filter(|line| !line.starts_with("HTTP ") && !line.starts_with(" check "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn json(sections: &BTreeMap<String, String>, name: &str) -> Result<Value, String> {
    let text = reply(sections.get(name).map_or("", String::as_str));
    serde_json::from_str(&text)
        .map_err(|error| format!("Cannot read the {name} of the NAS: {error}"))
}

pub fn api_call(app: &str, method: &str, path: &str, body: Option<&str>) -> String {
    let check = format!("sh {CLONE}/scripts/check.sh api {app} {method} '{path}'");
    match body {
        Some(body) => format!("{check} - <<'BODY'\n{body}\nBODY\n"),
        None => format!("{check} < /dev/null\n"),
    }
}

pub fn going_on(call: &str) -> String {
    let (first, rest) = call.split_once('\n').unwrap_or((call, ""));
    format!("{first} || true\n{rest}")
}

pub fn api(app: &str, method: &str, path: &str, body: Option<&str>) -> Result<Value, String> {
    let script = format!(
        "set -e\n{}{}",
        mark("reply"),
        api_call(app, method, path, body)
    );
    json(&sections(&run(&script)?), "reply")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_output_splits_at_each_mark() {
        let found = sections("noise\n@@ report\n{\"a\": 1}\n@@ queue\n check Pulling\n[]\n");
        assert_eq!(Some(&"{\"a\": 1}\n".to_string()), found.get("report"));
        assert_eq!(
            Some(&" check Pulling\n[]\n".to_string()),
            found.get("queue")
        );
        assert_eq!(None, found.get("noise"));
    }

    #[test]
    fn a_reply_drops_the_lines_of_check_sh() {
        let found = sections("@@ reply\nHTTP 201\n check Pulled\n{\"id\": 4}\n");
        assert_eq!(json!({"id": 4}), json(&found, "reply").unwrap());
    }

    #[test]
    fn a_failed_read_lets_the_script_go_on() {
        assert_eq!(
            "sh /mnt/tank/jellynas/scripts/check.sh api radarr GET '/q' < /dev/null || true\n",
            going_on(&api_call("radarr", "GET", "/q", None))
        );
        assert_eq!(
            "sh /mnt/tank/jellynas/scripts/check.sh api ratio POST '/c' - <<'BODY' || true\n{}\nBODY\n",
            going_on(&api_call("ratio", "POST", "/c", Some("{}")))
        );
    }

    #[test]
    fn a_body_goes_on_the_standard_input() {
        assert_eq!(
            "sh /mnt/tank/jellynas/scripts/check.sh api radarr POST '/api/v3/command' - <<'BODY'\n{}\nBODY\n",
            api_call("radarr", "POST", "/api/v3/command", Some("{}"))
        );
        assert_eq!(
            "sh /mnt/tank/jellynas/scripts/check.sh api radarr GET '/api/v3/queue' < /dev/null\n",
            api_call("radarr", "GET", "/api/v3/queue", None)
        );
    }
}
