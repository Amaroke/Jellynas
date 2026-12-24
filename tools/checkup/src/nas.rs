use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;

const HOST: &str = "jellynas";
pub const CLONE: &str = "/mnt/tank/jellynas";
const LOCK: &str = "/run/jellynas-clone.lock";
const MARK: &str = "@@ ";
const LONGEST: &str = "300";
const SHOWN: usize = 300;
const ARR: &str = r#"arr() {
  key=$(sed -n "s/^$(echo "$1" | tr a-z A-Z)_API_KEY=//p" /mnt/tank/jellynas/.env | tr -d "\"'")
  { printf 'header = "X-Api-Key: %s"\n' "$key"; cat; } |
    docker exec -i cross-seed curl -sS --fail-with-body -m 120 -K -
}
"#;

fn command(limited: bool) -> Vec<&'static str> {
    let limit: &[&str] = if limited {
        &["timeout", "-k", "10", LONGEST]
    } else {
        &[]
    };
    [&[HOST, "sudo"], limit, &["sh", "-s"]].concat()
}

pub fn run(script: &str) -> Result<String, String> {
    send(script, false)
}

pub fn run_read(script: &str) -> Result<String, String> {
    send(script, true)
}

fn send(script: &str, limited: bool) -> Result<String, String> {
    let mut child = Command::new("ssh")
        .args(command(limited))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Cannot start ssh: {error}"))?;
    let mut stdin = child.stdin.take().ok_or("Cannot write to ssh")?;
    let script = format!("{ARR}{script}");
    let writer = thread::spawn(move || stdin.write_all(script.as_bytes()));
    let out = child
        .wait_with_output()
        .map_err(|error| format!("ssh failed: {error}"))?;
    writer
        .join()
        .map_err(|_| "Cannot write to ssh")?
        .map_err(|error| format!("Cannot write to ssh: {error}"))?;
    if !out.status.success() {
        if limited && out.status.code() == Some(124) {
            return Err(format!("The NAS took more than {LONGEST} seconds"));
        }
        let said = [&out.stderr, &out.stdout].map(|bytes| short(&String::from_utf8_lossy(bytes)));
        return Err(format!(
            "The NAS answered {}: {}",
            out.status,
            said.join(" ")
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn short(said: &str) -> String {
    let lines: Vec<&str> = said
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && !line.starts_with(MARK) && !line.starts_with("check Pull")
        })
        .collect();
    crate::table::cut(&lines[lines.len().saturating_sub(3)..].join(" "), SHOWN)
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn update(clone: &str, lock: &str) -> String {
    format!(
        "cd {clone}
flock -o -w 60 -E 75 {lock} git -c safe.directory={clone} pull --ff-only -q || {{
  code=$?
  [ $code != 75 ] || echo 'Another checkup is still updating the Clone' >&2
  exit $code
}}
"
    )
}

pub fn update_clone() -> Result<(), String> {
    run_read(&format!("set -e\n{}", update(CLONE, LOCK))).map(|_| ())
}

pub fn check(app: &str) -> String {
    format!(
        "{}sh {CLONE}/scripts/check.sh {app} < /dev/null\n",
        mark("report")
    )
}

pub fn base(app: &str) -> &'static str {
    if app == "radarr" {
        "http://radarr:7878"
    } else {
        "http://sonarr:8989"
    }
}

pub fn read(app: &str, path: &str, filter: &str) -> String {
    format!(
        "arr {app} <<'CALLS' | jq -c '{filter}' || true\nurl = \"{}{path}\"\nCALLS\n",
        base(app)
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
    if app == "radarr" || app == "sonarr" {
        let mut call = format!(
            "arr {app} <<'CALLS'\nurl = \"{}{path}\"\nrequest = \"{method}\"\n",
            base(app)
        );
        if let Some(body) = body {
            let body = body.replace('\\', "\\\\").replace('"', "\\\"");
            call +=
                &format!("header = \"Content-Type: application/json\"\ndata-raw = \"{body}\"\n");
        }
        return call + "CALLS\n";
    }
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
    fn the_clone_is_updated_under_a_lock_and_never_by_a_check() {
        let script = update(CLONE, LOCK);
        let at = |text: &str| script.find(text).unwrap_or_else(|| panic!("no {text}"));
        assert!(at("flock -o -w 60 -E 75 /run/jellynas-clone.lock git ") < at("pull --ff-only"));
        assert!(!check("radarr").contains("pull"));
    }

    #[test]
    fn only_a_read_is_cut_when_it_takes_too_long() {
        assert_eq!(vec!["jellynas", "sudo", "sh", "-s"], command(false));
        assert_eq!(
            vec!["jellynas", "sudo", "timeout", "-k", "10", "300", "sh", "-s"],
            command(true)
        );
    }

    #[test]
    fn a_long_error_keeps_its_last_lines_only() {
        let said = format!("{{\n{}\n@@ queue\n check Pulled\nlast\n", "x\n".repeat(900));
        assert_eq!("x x last", short(&said));
        assert_eq!(SHOWN, short(&"y".repeat(900)).chars().count());
    }

    #[test]
    fn a_read_of_an_arr_starts_no_container() {
        assert_eq!(
            "arr sonarr <<'CALLS' | jq -c 'length' || true\nurl = \"http://sonarr:8989/q\"\nCALLS\n",
            read("sonarr", "/q", "length")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn checks_started_together_all_update_the_clone() {
        let sh = |script: &str| {
            Command::new("sh")
                .args(["-ec", script])
                .output()
                .expect("sh starts")
        };
        let root = std::env::temp_dir().join(format!("checkup-clone-{}", std::process::id()));
        let root = root.to_str().expect("a readable path");
        let commit = format!(
            "git -C {root}/origin -c user.name=a -c user.email=a@example.com commit -q --allow-empty -m a"
        );
        let made = sh(&format!(
            "rm -rf {root}; git init -q -b main {root}/origin; {commit}; git clone -q {root}/origin {root}/clone"
        ));
        assert!(made.status.success(), "{made:?}");
        let script = format!(
            "set -e\n{}",
            update(&format!("{root}/clone"), &format!("{root}/lock"))
        );
        for _ in 0..5 {
            assert!(sh(&commit).status.success());
            thread::scope(|scope| {
                let pulls: Vec<_> = (0..8).map(|_| scope.spawn(|| sh(&script))).collect();
                for pull in pulls {
                    let out = pull.join().expect("the pull ends");
                    assert!(out.status.success(), "{out:?}");
                }
            });
        }
        assert!(sh(&format!("rm -rf {root}")).status.success());
    }

    #[test]
    fn a_reply_drops_the_lines_of_check_sh() {
        let found = sections("@@ reply\nHTTP 201\n check Pulled\n{\"id\": 4}\n");
        assert_eq!(json!({"id": 4}), json(&found, "reply").unwrap());
    }

    #[test]
    fn a_failed_read_lets_the_script_go_on() {
        assert_eq!(
            "arr radarr <<'CALLS' || true\nurl = \"http://radarr:7878/q\"\nrequest = \"GET\"\nCALLS\n",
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
            "arr radarr <<'CALLS'\nurl = \"http://radarr:7878/c\"\nrequest = \"POST\"\nheader = \"Content-Type: application/json\"\ndata-raw = \"{\\\"a\\\":\\\"\\\\n\\\"}\"\nCALLS\n",
            api_call("radarr", "POST", "/c", Some(r#"{"a":"\n"}"#))
        );
        assert_eq!(
            "sh /mnt/tank/jellynas/scripts/check.sh api seerr GET '/m' < /dev/null\n",
            api_call("seerr", "GET", "/m", None)
        );
    }
}
