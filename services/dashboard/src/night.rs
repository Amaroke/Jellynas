use crate::widgets::epoch;
use jiff::ZonedDateTime;
use jiff::civil::{Date, Time, Weekday, time};
use serde::Serialize;
use serde_json::Value;

const EARLY: i64 = 10 * 60;
const LATE: i64 = 3 * 3600;
const GRACE: i64 = 30 * 60;
const NIGHT_STARTS: Time = time(1, 0, 0, 0);

pub struct Logs {
    pub created: u64,
    pub text: String,
}

pub struct Sources {
    pub archives: Vec<u64>,
    pub jellyfin: Result<Value, String>,
    pub radarr: Result<Value, String>,
    pub sonarr: Result<Value, String>,
    pub prowlarr: Result<Value, String>,
    pub seerr: Result<Logs, String>,
    pub kavita: Result<Logs, String>,
    pub policy: Result<Logs, String>,
    pub truenas: Result<Value, String>,
    pub recyclarr: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub time: String,
    pub task: String,
    pub state: &'static str,
    pub started: Option<u64>,
    pub seconds: Option<u64>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct View {
    pub night: String,
    pub lines: Vec<Line>,
}

enum Days {
    Every,
    On(Weekday),
    Seventh,
}

enum Probe {
    Backup,
    Jellyfin(&'static str),
    Radarr(&'static str),
    Sonarr(&'static str),
    Prowlarr(&'static str),
    Seerr(&'static str),
    Kavita(&'static str),
    Policy(&'static str),
    Recyclarr,
    Snapshots,
    Scrub(&'static str),
}

struct Task {
    at: (i8, i8),
    days: Days,
    name: &'static str,
    probe: Probe,
}

const fn task(at: (i8, i8), days: Days, name: &'static str, probe: Probe) -> Task {
    Task {
        at,
        days,
        name,
        probe,
    }
}

const TASKS: [Task; 32] = [
    task((0, 0), Days::Every, "Sync of Recyclarr", Probe::Recyclarr),
    task(
        (0, 0),
        Days::Every,
        "Cleanup of Kavita",
        Probe::Kavita("Starting Cleanup"),
    ),
    task(
        (0, 0),
        Days::On(Weekday::Monday),
        "Backup of Kavita",
        Probe::Kavita("Beginning backup of Database"),
    ),
    task(
        (1, 0),
        Days::Every,
        "Daily tasks of Radarr",
        Probe::Radarr("Housekeeping"),
    ),
    task(
        (1, 0),
        Days::Every,
        "Daily tasks of Sonarr",
        Probe::Sonarr("Housekeeping"),
    ),
    task(
        (1, 0),
        Days::Every,
        "Daily tasks of Prowlarr",
        Probe::Prowlarr("Housekeeping"),
    ),
    task(
        (1, 10),
        Days::Every,
        "Download sync reset of Seerr",
        Probe::Seerr("Download Sync Reset"),
    ),
    task(
        (1, 30),
        Days::Every,
        "Subtitles, lyrics and plugins of Jellyfin",
        Probe::Jellyfin("DownloadSubtitles"),
    ),
    task(
        (1, 30),
        Days::On(Weekday::Monday),
        "Upcoming episodes of Jellyfin",
        Probe::Jellyfin("TmdbRefreshUpcomingEpisodes"),
    ),
    task(
        (1, 40),
        Days::Seventh,
        "Blocklisted tags of Seerr",
        Probe::Seerr("Process Blocklisted Tags"),
    ),
    task(
        (1, 45),
        Days::On(Weekday::Sunday),
        "Scrub of tank",
        Probe::Scrub("tank"),
    ),
    task(
        (1, 50),
        Days::On(Weekday::Monday),
        "People of Jellyfin",
        Probe::Jellyfin("RefreshPeople"),
    ),
    task(
        (3, 0),
        Days::Every,
        "Snapshots of TrueNAS",
        Probe::Snapshots,
    ),
    task(
        (3, 20),
        Days::Every,
        "SmartLists backup of Jellyfin",
        Probe::Jellyfin("SmartListsBackup"),
    ),
    task(
        (3, 30),
        Days::On(Weekday::Wednesday),
        "Backup",
        Probe::Backup,
    ),
    task(
        (3, 45),
        Days::Every,
        "Scrub of boot-pool",
        Probe::Scrub("boot-pool"),
    ),
    task(
        (3, 50),
        Days::Every,
        "Scan of Kavita",
        Probe::Kavita("Starting Scan of All Libraries"),
    ),
    task(
        (4, 5),
        Days::Every,
        "Scan of Jellyfin",
        Probe::Jellyfin("RefreshLibrary"),
    ),
    task(
        (4, 10),
        Days::Every,
        "Metadata of Jellyfin",
        Probe::Jellyfin("CheckForMetadataUpdatesTask"),
    ),
    task(
        (4, 15),
        Days::Every,
        "Intro Skipper",
        Probe::Jellyfin("IntroSkipperDetectSegmentsTask"),
    ),
    task(
        (4, 25),
        Days::Every,
        "Media segments of Jellyfin",
        Probe::Jellyfin("TaskExtractMediaSegments"),
    ),
    task(
        (4, 30),
        Days::Every,
        "Chapter images of Jellyfin",
        Probe::Jellyfin("RefreshChapterImages"),
    ),
    task(
        (4, 45),
        Days::Every,
        "Pass of policy",
        Probe::Policy("Next pass at"),
    ),
    task(
        (4, 55),
        Days::Every,
        "Radarr scan of Seerr",
        Probe::Seerr("Radarr Scan"),
    ),
    task(
        (5, 0),
        Days::Every,
        "Sonarr scan of Seerr",
        Probe::Seerr("Sonarr Scan"),
    ),
    task(
        (5, 5),
        Days::Every,
        "Jellyfin scan of Seerr",
        Probe::Seerr("Jellyfin Full Scan"),
    ),
    task(
        (5, 10),
        Days::Every,
        "Availability sync of Seerr",
        Probe::Seerr("Media Availability Sync"),
    ),
    task(
        (5, 15),
        Days::Every,
        "Image cache cleanup of Seerr",
        Probe::Seerr("Image Cache Cleanup"),
    ),
    task(
        (5, 20),
        Days::Every,
        "Cleanings of Jellyfin",
        Probe::Jellyfin("DeleteCacheFiles"),
    ),
    task(
        (5, 25),
        Days::Every,
        "Database of Jellyfin",
        Probe::Jellyfin("OptimizeDatabaseTask"),
    ),
    task(
        (5, 30),
        Days::Every,
        "Trickplay of Jellyfin",
        Probe::Jellyfin("RefreshTrickplayImages"),
    ),
    task(
        (5, 30),
        Days::On(Weekday::Sunday),
        "SmartLists cleanup of Jellyfin",
        Probe::Jellyfin("SmartListsCleanup"),
    ),
];

#[derive(Debug, PartialEq)]
enum Found {
    Ran {
        start: u64,
        seconds: Option<u64>,
        failed: Option<String>,
    },
    Running,
    Skipped(String),
    Unknown(String),
    Nothing,
}

struct Window {
    from: u64,
    until: u64,
}

impl Window {
    fn holds(&self, at: u64) -> bool {
        (self.from..=self.until).contains(&at)
    }
}

fn runs(days: &Days, date: Date) -> bool {
    match days {
        Days::Every => true,
        Days::On(weekday) => date.weekday() == *weekday,
        Days::Seventh => date.day() % 7 == 1,
    }
}

fn duration(text: &str) -> Option<u64> {
    let mut parts = text.split(':');
    let first = parts.next()?;
    let (days, hours) = first.split_once('.').unwrap_or(("0", first));
    let (days, hours): (u64, u64) = (days.parse().ok()?, hours.parse().ok()?);
    let minutes: u64 = parts.next()?.parse().ok()?;
    let seconds: f64 = parts.next()?.parse().ok()?;
    Some(days * 86400 + hours * 3600 + minutes * 60 + seconds.round() as u64)
}

fn stamped(line: &str) -> Option<(u64, &str)> {
    let (stamp, message) = line.split_once(' ')?;
    Some((epoch(stamp)?, message))
}

fn running(task: &Value) -> Found {
    if task["State"] == "Running" {
        Found::Running
    } else {
        Found::Nothing
    }
}

fn jellyfin(tasks: &Value, key: &str, window: &Window) -> Found {
    let Some(task) = tasks
        .as_array()
        .into_iter()
        .flatten()
        .find(|task| task["Key"] == key)
    else {
        return Found::Unknown(format!("Jellyfin has no task {key}"));
    };
    let result = &task["LastExecutionResult"];
    let (Some(start), Some(end)) = (
        result["StartTimeUtc"].as_str().and_then(epoch),
        result["EndTimeUtc"].as_str().and_then(epoch),
    ) else {
        return running(task);
    };
    if !window.holds(start) {
        return running(task);
    }
    let status = result["Status"].as_str().unwrap_or_default();
    Found::Ran {
        start,
        seconds: Some(end.saturating_sub(start)),
        failed: (status != "Completed").then(|| {
            result["ErrorMessage"]
                .as_str()
                .map_or_else(|| status.to_string(), str::to_string)
        }),
    }
}

fn arr(tasks: &Value, name: &str, window: &Window) -> Found {
    let Some(task) = tasks
        .as_array()
        .into_iter()
        .flatten()
        .find(|task| task["taskName"] == name)
    else {
        return Found::Unknown(format!("no task {name}"));
    };
    match task["lastStartTime"].as_str().and_then(epoch) {
        Some(start) if window.holds(start) => Found::Ran {
            start,
            seconds: task["lastDuration"].as_str().and_then(duration),
            failed: None,
        },
        _ => Found::Nothing,
    }
}

fn logged(logs: &Logs, pattern: &str, window: &Window) -> Found {
    if logs.created > window.from {
        return Found::Unknown("the container was created after it".into());
    }
    match logs
        .text
        .lines()
        .filter_map(stamped)
        .find(|(at, message)| window.holds(*at) && message.contains(pattern))
    {
        Some((start, _)) => Found::Ran {
            start,
            seconds: None,
            failed: None,
        },
        None => Found::Nothing,
    }
}

fn policy(logs: &Logs, pattern: &str, window: &Window) -> Found {
    let found = logged(logs, pattern, window);
    let Found::Ran { start, .. } = found else {
        return found;
    };
    let failed = logs
        .text
        .lines()
        .filter_map(stamped)
        .filter(|(at, _)| (window.from..=start).contains(at))
        .find(|(_, message)| message.starts_with("Cannot "))
        .map(|(_, message)| message.to_string());
    Found::Ran {
        start,
        seconds: None,
        failed,
    }
}

fn recyclarr(jobs: &Value, window: &Window) -> Found {
    let Some(job) = crate::recyclarr::scheduled(jobs)
        .into_iter()
        .find(|job| crate::recyclarr::created(job).is_some_and(|at| window.holds(at)))
    else {
        return Found::Nothing;
    };
    if !crate::recyclarr::finished(job) {
        return Found::Running;
    }
    let status = job["status"].as_str().unwrap_or("unknown");
    Found::Ran {
        start: crate::recyclarr::created(job).unwrap_or_default(),
        seconds: None,
        failed: (status != "Succeeded").then(|| format!("ended {status}")),
    }
}

fn snapshots(truenas: &Value, window: &Window) -> Found {
    let tasks: Vec<&Value> = truenas["snapshots"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    if tasks.is_empty() {
        return Found::Unknown("TrueNAS has no snapshot task".into());
    }
    let mut start = u64::MAX;
    for task in &tasks {
        match task["at"].as_u64() {
            Some(at) if window.holds(at) => start = start.min(at),
            _ => return Found::Nothing,
        }
    }
    let failed = tasks
        .iter()
        .find(|task| task["state"] != "FINISHED")
        .map(|task| {
            format!(
                "{} is {}",
                task["dataset"].as_str().unwrap_or_default(),
                task["state"].as_str().unwrap_or("unknown")
            )
        });
    Found::Ran {
        start,
        seconds: None,
        failed,
    }
}

fn scrub(truenas: &Value, pool: &str, window: &Window, zone: &ZonedDateTime) -> Found {
    let Some(scan) = truenas["scrubs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|scan| scan["pool"] == pool)
    else {
        return Found::Unknown(format!("TrueNAS has no pool {pool}"));
    };
    let Some(start) = scan["start"].as_u64() else {
        return Found::Skipped("never scrubbed".into());
    };
    if !window.holds(start) {
        let day = jiff::Timestamp::from_second(start as i64)
            .map(|at| {
                at.to_zoned_datetime(zone.time_zone().clone())
                    .date()
                    .to_string()
            })
            .unwrap_or_default();
        return Found::Skipped(format!("not due, last on {day}"));
    }
    if scan["state"] == "SCANNING" {
        return Found::Running;
    }
    let errors = scan["errors"].as_u64().unwrap_or_default();
    Found::Ran {
        start,
        seconds: scan["end"].as_u64().map(|end| end.saturating_sub(start)),
        failed: (scan["state"] != "FINISHED" || errors > 0).then(|| {
            format!(
                "{}, {errors} errors",
                scan["state"].as_str().unwrap_or("unknown")
            )
        }),
    }
}

fn backup(archives: &[u64], start: u64, window: &Window) -> Found {
    match archives.iter().filter(|at| window.holds(**at)).min() {
        Some(end) => Found::Ran {
            start,
            seconds: Some(end.saturating_sub(start)),
            failed: None,
        },
        None => Found::Nothing,
    }
}

fn either<T>(source: &Result<T, String>, read: impl FnOnce(&T) -> Found) -> Found {
    match source {
        Ok(found) => read(found),
        Err(error) => Found::Unknown(error.clone()),
    }
}

fn probe(
    sources: &Sources,
    probe: &Probe,
    start: u64,
    window: &Window,
    zone: &ZonedDateTime,
) -> Found {
    match probe {
        Probe::Backup => backup(&sources.archives, start, window),
        Probe::Jellyfin(key) => either(&sources.jellyfin, |tasks| jellyfin(tasks, key, window)),
        Probe::Radarr(name) => either(&sources.radarr, |tasks| arr(tasks, name, window)),
        Probe::Sonarr(name) => either(&sources.sonarr, |tasks| arr(tasks, name, window)),
        Probe::Prowlarr(name) => either(&sources.prowlarr, |tasks| arr(tasks, name, window)),
        Probe::Seerr(job) => either(&sources.seerr, |logs| {
            logged(logs, &format!("Starting scheduled job: {job}"), window)
        }),
        Probe::Kavita(pattern) => either(&sources.kavita, |logs| logged(logs, pattern, window)),
        Probe::Policy(pattern) => either(&sources.policy, |logs| policy(logs, pattern, window)),
        Probe::Recyclarr => either(&sources.recyclarr, |jobs| recyclarr(jobs, window)),
        Probe::Snapshots => either(&sources.truenas, |truenas| snapshots(truenas, window)),
        Probe::Scrub(pool) => either(&sources.truenas, |truenas| {
            scrub(truenas, pool, window, zone)
        }),
    }
}

pub fn night(now: &ZonedDateTime) -> Date {
    if now.time() >= NIGHT_STARTS {
        now.date()
    } else {
        now.date().yesterday().unwrap_or(now.date())
    }
}

pub fn view(sources: &Sources, now: &ZonedDateTime) -> View {
    let date = night(now);
    let clock = now.timestamp().as_second();
    let lines = TASKS
        .iter()
        .filter(|task| runs(&task.days, date))
        .filter_map(|task| {
            let expected = date
                .at(task.at.0, task.at.1, 0, 0)
                .to_zoned_datetime(now.time_zone().clone())
                .ok()?
                .timestamp()
                .as_second();
            let window = Window {
                from: (expected - EARLY).max(0) as u64,
                until: (expected + LATE).max(0) as u64,
            };
            let found = probe(sources, &task.probe, expected as u64, &window, now);
            let (state, started, seconds, detail) = match found {
                Found::Ran {
                    start,
                    seconds,
                    failed,
                } => (
                    if failed.is_some() { "failed" } else { "ok" },
                    Some(start),
                    seconds,
                    failed,
                ),
                Found::Running => ("running", None, None, None),
                Found::Skipped(why) => ("skipped", None, None, Some(why)),
                Found::Unknown(why) => ("unknown", None, None, Some(why)),
                Found::Nothing if clock < expected + GRACE => ("pending", None, None, None),
                Found::Nothing => ("missed", None, None, None),
            };
            Some(Line {
                time: format!("{}:{:02}", task.at.0, task.at.1),
                task: task.name.into(),
                state,
                started,
                seconds,
                detail,
            })
        })
        .collect();
    View {
        night: date.to_string(),
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(moment: &str) -> ZonedDateTime {
        moment.parse().unwrap()
    }

    fn second(moment: &str) -> u64 {
        at(moment).timestamp().as_second() as u64
    }

    fn logs(created: u64, lines: &[&str]) -> Result<Logs, String> {
        Ok(Logs {
            created,
            text: lines.join(
                "
",
            ),
        })
    }

    fn nothing() -> Sources {
        Sources {
            archives: vec![],
            jellyfin: Ok(json!([])),
            radarr: Ok(json!([])),
            sonarr: Ok(json!([])),
            prowlarr: Ok(json!([])),
            seerr: logs(0, &[]),
            kavita: logs(0, &[]),
            policy: logs(0, &[]),
            truenas: Ok(json!({"snapshots": [], "scrubs": []})),
            recyclarr: Ok(json!({"jobs": []})),
        }
    }

    fn line<'a>(view: &'a View, task: &str) -> &'a Line {
        view.lines
            .iter()
            .find(|line| line.task == task)
            .unwrap_or_else(|| panic!("no line {task} in {view:?}"))
    }

    const MORNING: &str = "2026-12-10T08:00:00+01:00[Europe/Paris]";
    const WEDNESDAY: &str = "2026-12-09T08:00:00+01:00[Europe/Paris]";

    #[test]
    fn before_one_oclock_the_night_shown_is_the_one_before() {
        assert_eq!(
            "2026-12-09",
            night(&at("2026-12-10T00:59:00+01:00[Europe/Paris]")).to_string()
        );
        assert_eq!("2026-12-10", night(&at(MORNING)).to_string());
    }

    #[test]
    fn the_lines_follow_the_order_of_the_night_and_skip_the_other_days() {
        let thursday = view(&nothing(), &at(MORNING));
        assert_eq!(
            ("0:00", "Sync of Recyclarr"),
            (
                thursday.lines[0].time.as_str(),
                thursday.lines[0].task.as_str()
            )
        );
        assert_eq!("5:30", thursday.lines.last().unwrap().time);
        assert!(
            thursday
                .lines
                .iter()
                .all(|line| line.task != "Scrub of tank")
        );
        let sunday = view(&nothing(), &at("2026-12-13T08:00:00+01:00[Europe/Paris]"));
        assert!(sunday.lines.iter().any(|line| line.task == "Scrub of tank"));
    }

    #[test]
    fn a_backup_with_its_archive_took_until_the_archive_was_written() {
        let mut sources = nothing();
        sources.archives = vec![second("2026-12-09T03:38:21+01:00[Europe/Paris]")];
        let found = view(&sources, &at(WEDNESDAY));
        let backup = line(&found, "Backup");
        assert_eq!("ok", backup.state);
        assert_eq!(Some(501), backup.seconds);
    }

    #[test]
    fn a_backup_without_an_archive_is_missed_once_its_time_is_past() {
        assert_eq!(
            "missed",
            line(&view(&nothing(), &at(WEDNESDAY)), "Backup").state
        );
        let early = view(&nothing(), &at("2026-12-09T03:40:00+01:00[Europe/Paris]"));
        assert_eq!("pending", line(&early, "Backup").state);
    }

    #[test]
    fn the_backup_is_expected_on_wednesday_only() {
        let expected: Vec<i8> = (7..14)
            .filter(|day| {
                let morning = format!("2026-12-{day:02}T08:00:00+01:00[Europe/Paris]");
                view(&nothing(), &at(&morning))
                    .lines
                    .iter()
                    .any(|line| line.task == "Backup")
            })
            .collect();
        assert_eq!(vec![9], expected);
    }

    #[test]
    fn a_jellyfin_task_reads_its_last_run() {
        let mut sources = nothing();
        sources.jellyfin = Ok(json!([
            {"Key": "RefreshLibrary", "State": "Idle", "LastExecutionResult": {
                "StartTimeUtc": "2026-12-10T03:05:00.0000000Z",
                "EndTimeUtc": "2026-12-10T03:05:25.0064489Z",
                "Status": "Completed"}},
            {"Key": "TaskExtractMediaSegments", "State": "Idle", "LastExecutionResult": {
                "StartTimeUtc": "2026-12-10T03:25:00Z",
                "EndTimeUtc": "2026-12-10T03:25:02Z",
                "Status": "Failed",
                "ErrorMessage": "ffmpeg crashed"}},
            {"Key": "RefreshTrickplayImages", "State": "Running"},
            {"Key": "RefreshChapterImages", "State": "Idle", "LastExecutionResult": {
                "StartTimeUtc": "2026-12-08T03:30:00Z",
                "EndTimeUtc": "2026-12-08T03:30:01Z",
                "Status": "Completed"}},
        ]));
        let found = view(&sources, &at(MORNING));
        let scan = line(&found, "Scan of Jellyfin");
        assert_eq!(("ok", Some(25)), (scan.state, scan.seconds));
        let segments = line(&found, "Media segments of Jellyfin");
        assert_eq!("failed", segments.state);
        assert_eq!(Some("ffmpeg crashed".to_string()), segments.detail);
        assert_eq!("running", line(&found, "Trickplay of Jellyfin").state);
        assert_eq!("missed", line(&found, "Chapter images of Jellyfin").state);
        assert_eq!("unknown", line(&found, "Intro Skipper").state);
    }

    #[test]
    fn a_task_run_again_by_hand_keeps_its_run_of_the_night() {
        let mut sources = nothing();
        sources.jellyfin = Ok(json!([
            {"Key": "RefreshLibrary", "State": "Running", "LastExecutionResult": {
                "StartTimeUtc": "2026-12-10T03:05:00Z",
                "EndTimeUtc": "2026-12-10T03:05:25Z",
                "Status": "Completed"}},
        ]));
        let found = view(&sources, &at("2026-12-10T15:00:00+01:00[Europe/Paris]"));
        assert_eq!("ok", line(&found, "Scan of Jellyfin").state);
    }

    #[test]
    fn the_daily_tasks_of_an_arr_read_their_last_start_and_duration() {
        let mut sources = nothing();
        sources.radarr = Ok(json!([{
            "taskName": "Housekeeping",
            "lastStartTime": "2026-12-10T00:00:01Z",
            "lastDuration": "00:01:02.5",
        }]));
        let found = view(&sources, &at(MORNING));
        let radarr = line(&found, "Daily tasks of Radarr");
        assert_eq!(("ok", Some(63)), (radarr.state, radarr.seconds));
    }

    #[test]
    fn seerr_and_kavita_are_read_in_their_logs() {
        let mut sources = nothing();
        sources.seerr = logs(
            0,
            &[
                "2026-12-09T23:00:00.0Z [info][Jobs]: Starting scheduled job: Jellyfin Recently Added Scan",
                "2026-12-10T03:55:00.014Z [info][Jobs]: Starting scheduled job: Radarr Scan",
                "2026-12-10T04:05:00.017Z [info][Jobs]: Starting scheduled job: Jellyfin Full Scan",
            ],
        );
        sources.kavita = logs(second("2026-12-10T06:00:00+01:00[Europe/Paris]"), &[]);
        let found = view(&sources, &at(MORNING));
        let radarr = line(&found, "Radarr scan of Seerr");
        assert_eq!("ok", radarr.state);
        assert_eq!(
            Some(second("2026-12-10T04:55:00+01:00[Europe/Paris]")),
            radarr.started
        );
        assert_eq!("missed", line(&found, "Sonarr scan of Seerr").state);
        assert_eq!("ok", line(&found, "Jellyfin scan of Seerr").state);
        assert_eq!("unknown", line(&found, "Scan of Kavita").state);
    }

    #[test]
    fn the_scheduled_sync_of_recyclarr_shows_its_status() {
        let mut sources = nothing();
        sources.recyclarr = Ok(json!({"jobs": [
            {"id": "a", "status": "Succeeded", "trigger": "Manual", "createdAt": "2026-12-09T23:05:00+00:00"},
            {"id": "b", "status": "Partial", "trigger": "Scheduled", "createdAt": "2026-12-09T23:00:00+00:00"},
        ]}));
        let found = view(&sources, &at(MORNING));
        let sync = line(&found, "Sync of Recyclarr");
        assert_eq!("failed", sync.state);
        assert_eq!(Some("ended Partial".to_string()), sync.detail);
    }

    #[test]
    fn a_manual_sync_of_recyclarr_is_not_the_nightly_one() {
        let mut sources = nothing();
        sources.recyclarr = Ok(json!({"jobs": [
            {"id": "a", "status": "Succeeded", "trigger": "Manual", "createdAt": "2026-12-09T23:05:00+00:00"},
        ]}));
        let found = view(&sources, &at(MORNING));
        assert_ne!("ok", line(&found, "Sync of Recyclarr").state);
    }

    #[test]
    fn a_pass_of_policy_that_could_not_keep_an_app_failed() {
        let mut sources = nothing();
        sources.policy = logs(
            0,
            &[
                "2026-12-09T12:00:00.0Z Next pass at 2026-12-10T04:45:00+01:00[Europe/Paris]",
                "2026-12-10T03:45:02.0Z Cannot keep the settings of Kavita: timeout",
                "2026-12-10T03:46:00.0Z Next pass at 2026-12-10T03:46:30+01:00[Europe/Paris]",
            ],
        );
        let found = view(&sources, &at(MORNING));
        let pass = line(&found, "Pass of policy");
        assert_eq!("failed", pass.state);
        assert_eq!(
            Some("Cannot keep the settings of Kavita: timeout".to_string()),
            pass.detail
        );
    }

    #[test]
    fn the_snapshots_and_a_scrub_not_due_come_from_truenas() {
        let mut sources = nothing();
        let three = second("2026-12-13T03:00:00+01:00[Europe/Paris]");
        sources.truenas = Ok(json!({
            "snapshots": [
                {"dataset": "tank/appdata", "state": "FINISHED", "at": three},
                {"dataset": "tank/data", "state": "FINISHED", "at": three},
            ],
            "scrubs": [
                {"pool": "tank", "state": "FINISHED", "start": 1795530014, "end": 1795531907, "errors": 0},
                {"pool": "boot-pool", "state": "FINISHED", "start": second("2026-12-13T03:45:00+01:00[Europe/Paris]"), "end": second("2026-12-13T03:45:05+01:00[Europe/Paris]"), "errors": 2},
            ],
        }));
        let found = view(&sources, &at("2026-12-13T08:00:00+01:00[Europe/Paris]"));
        assert_eq!("ok", line(&found, "Snapshots of TrueNAS").state);
        let tank = line(&found, "Scrub of tank");
        assert_eq!("skipped", tank.state);
        assert_eq!(Some("not due, last on 2026-11-24".to_string()), tank.detail);
        let boot = line(&found, "Scrub of boot-pool");
        assert_eq!(("failed", Some(5)), (boot.state, boot.seconds));
    }

    #[test]
    fn an_unreadable_source_leaves_its_tasks_unknown() {
        let mut sources = nothing();
        sources.truenas = Err("cannot reach TrueNAS".into());
        let found = view(&sources, &at(MORNING));
        let snapshots = line(&found, "Snapshots of TrueNAS");
        assert_eq!("unknown", snapshots.state);
        assert_eq!(Some("cannot reach TrueNAS".to_string()), snapshots.detail);
    }

    #[test]
    fn durations_of_the_arrs_read_days_hours_minutes_and_seconds() {
        assert_eq!(Some(12), duration("00:00:11.7187388"));
        assert_eq!(Some(90061), duration("1.01:01:01"));
    }
}
