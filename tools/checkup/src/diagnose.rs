use crate::nas;
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

const APPDATA: &str = "/mnt/tank/appdata";
const WIDE: usize = 400;
const HEALTH_WIDE: usize = 300;

static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)((?:key|token|secret|pass|hash|salt|cookie|session|private)[a-z_]*["']?[=:] *["']?)[^"'& ,}]+"#,
    )
    .expect("a valid pattern")
});
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"inner exception| ---> |^\S+Z\s+at |^\S+Z\s*$").expect("a valid pattern")
});

pub fn run(app: &str) -> Result<(), String> {
    if !valid(app) {
        return Err(format!("Not a container name: {app}"));
    }
    println!("Reading {app} on the NAS…");
    let found = nas::sections(&nas::run(&script(app))?);
    let section = |name: &str| found.get(name).map_or("", String::as_str);
    let read = serde_json::from_str(section("state")).unwrap_or(Value::Null);
    let parts: [(&str, Vec<String>); 7] = [
        ("not healthy", lines(section("unhealthy"), usize::MAX)),
        ("shutdowns", lines(section("shutdowns"), usize::MAX)),
        ("state", state(&read, section("container").trim())),
        ("errors", lines(section("errors"), 30)),
        ("last lines", lines(section("last"), 25)),
        ("deploys", lines(section("deploys"), 5)),
        ("host", lines(section("host"), usize::MAX)),
    ];
    for (title, body) in parts {
        println!("== {title}");
        for line in body {
            println!("{line}");
        }
    }
    Ok(())
}

fn valid(app: &str) -> bool {
    app.starts_with(|first: char| first.is_ascii_lowercase() || first.is_ascii_digit())
        && app
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c))
}

fn script(app: &str) -> String {
    let words = "error|fatal|panic|exception|refused|timed? ?out|denied|no space";
    [
        nas::mark("unhealthy"),
        "docker ps -a --format '{{.Names}} {{.Status}}' | grep -E ' (Exited|Restarting|Created|Dead|Paused)|\\((unhealthy|health: starting)\\)|\\(Paused\\)' || true\n".into(),
        nas::mark("shutdowns"),
        format!("jq -c . {APPDATA}/dashboard/shutdown.json || true\n"),
        nas::mark("state"),
        format!("docker inspect '{app}' --format '{{{{json .State}}}}' || true\n"),
        nas::mark("container"),
        format!("docker inspect '{app}' --format '{{{{.RestartCount}}}} {{{{.Config.Image}}}}' || true\n"),
        nas::mark("errors"),
        format!("docker logs -t --since 24h '{app}' 2>&1 | grep -iE '{words}' | tail -200 || true\n"),
        nas::mark("last"),
        format!("docker logs -t --tail 200 '{app}' 2>&1 || true\n"),
        nas::mark("deploys"),
        "docker logs -t --since 24h doco-cd 2>&1 | grep -E '\"level\":\"(warn|error)\"' | tail -20 || true\n".into(),
        nas::mark("host"),
        format!("df -h --output=target,pcent {APPDATA} /mnt/tank | tail -n +2\n"),
        "zpool status -x\nfree -h | sed -n 2p\nuptime\n".into(),
        "dmesg -T | grep -iE 'out of memory|oom-kill|I/O error' | tail -5 || true\n".into(),
    ]
    .concat()
}

fn cut(line: &str, wide: usize) -> String {
    line.chars().take(wide).collect()
}

fn mask(line: &str) -> String {
    cut(&SECRET.replace_all(line, "${1}***"), WIDE)
}

fn kept(line: &str) -> bool {
    !line.trim().is_empty() && !NOISE.is_match(line)
}

fn state(state: &Value, container: &str) -> Vec<String> {
    let (restarts, image) = container.split_once(' ').unwrap_or((container, ""));
    let text = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let mut found = vec![format!(
        "{} exit={} oom={} restarts={restarts} started={} finished={} error={} image={image}",
        text(&state["Status"]),
        text(&state["ExitCode"]),
        text(&state["OOMKilled"]),
        text(&state["StartedAt"]),
        text(&state["FinishedAt"]),
        mask(&text(&state["Error"])),
    )];
    let health = &state["Health"];
    if !health.is_null() {
        found.push(format!(
            "{} streak={}",
            text(&health["Status"]),
            text(&health["FailingStreak"])
        ));
        let log = nas::list(&health["Log"]);
        for check in log[log.len().saturating_sub(5)..]
            .iter()
            .filter(|check| check["ExitCode"].as_i64() != Some(0))
        {
            let output = check["Output"]
                .as_str()
                .unwrap_or("")
                .trim()
                .replace('\n', " ");
            found.push(cut(
                &mask(&format!("{} {output}", text(&check["ExitCode"]))),
                HEALTH_WIDE,
            ));
        }
    }
    found
}

fn lines(text: &str, last: usize) -> Vec<String> {
    let kept: Vec<String> = text.lines().filter(|line| kept(line)).map(mask).collect();
    kept[kept.len().saturating_sub(last)..].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_container_name_is_accepted() {
        assert!(valid("radarr"));
        assert!(valid("cross-seed"));
        assert!(valid("twitch_drops.bot2"));
        assert!(!valid(""));
        assert!(!valid("radarr; reboot"));
        assert!(!valid("Radarr"));
        assert!(!valid("-rf"));
    }

    #[test]
    fn the_script_reads_the_app_and_not_its_environment() {
        let script = script("sonarr");
        for read in [
            "docker inspect 'sonarr' --format '{{json .State}}'",
            "docker logs -t --since 24h 'sonarr'",
            "docker logs -t --tail 200 'sonarr'",
            "docker logs -t --since 24h doco-cd",
            "/mnt/tank/appdata/dashboard/shutdown.json",
            "zpool status -x",
        ] {
            assert!(script.contains(read), "no {read}");
        }
        assert!(!script.contains(".Config.Env"));
        assert!(!script.contains("docker inspect 'sonarr'\n"));
    }

    #[test]
    fn a_secret_is_masked_whatever_its_case_or_quotes() {
        assert_eq!(
            "GET /api?apikey=***&page=2",
            mask("GET /api?apikey=0123abcd&page=2")
        );
        assert_eq!(
            r#"{"Password": "***", "user": "bob"}"#,
            mask(r#"{"Password": "hunter2", "user": "bob"}"#)
        );
        assert_eq!("SESSION_ID=***", mask("SESSION_ID=xyz"));
        assert_eq!("private_key: ***", mask("private_key: abc"));
        assert_eq!("salt=*** hash=***", mask("salt=aa hash=bb"));
        assert_eq!("Connection refused", mask("Connection refused"));
    }

    #[test]
    fn a_long_line_is_cut() {
        assert_eq!(400, mask(&"é".repeat(500)).chars().count());
    }

    #[test]
    fn stack_frames_and_blank_lines_are_dropped() {
        assert!(kept("2026-12-20T10:00:00Z [Error] Database is locked"));
        assert!(!kept("2026-12-20T10:00:00Z    at NzbDrone.Core.Foo()"));
        assert!(!kept(" ---> System.IO.IOException"));
        assert!(!kept("System.Exception: inner exception stack trace"));
        assert!(!kept("2026-12-20T10:00:00.123Z   "));
    }

    #[test]
    fn lines_keep_the_last_ones_masked() {
        let text = "a\n   at X()\ntoken=1\nb\n";
        assert_eq!(vec!["token=***", "b"], lines(text, 2));
    }

    #[test]
    fn the_state_names_the_failing_healthchecks() {
        let read = json!({
            "Status": "running",
            "ExitCode": 0,
            "OOMKilled": false,
            "Error": "",
            "StartedAt": "2026-12-20T10:00:00Z",
            "FinishedAt": "0001-01-01T00:00:00Z",
            "Health": {
                "Status": "unhealthy",
                "FailingStreak": 3,
                "Log": [
                    {"ExitCode": 0, "Output": "ok"},
                    {"ExitCode": 1, "Output": "curl: (7) refused apikey=abc\n"}
                ]
            }
        });
        assert_eq!(
            vec![
                "running exit=0 oom=false restarts=2 started=2026-12-20T10:00:00Z finished=0001-01-01T00:00:00Z error= image=ghcr.io/x:1",
                "unhealthy streak=3",
                "1 curl: (7) refused apikey=***",
            ],
            state(&read, "2 ghcr.io/x:1")
        );
    }

    #[test]
    fn a_state_without_healthcheck_is_one_line() {
        let read = json!({"Status": "exited", "ExitCode": 137, "OOMKilled": true, "Error": "", "StartedAt": "a", "FinishedAt": "b"});
        assert_eq!(
            vec!["exited exit=137 oom=true restarts=0 started=a finished=b error= image=x"],
            state(&read, "0 x")
        );
    }
}
