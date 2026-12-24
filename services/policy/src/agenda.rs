use jiff::ZonedDateTime;
use jiff::civil::{Date, Time, time};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const PASS_AT: Time = time(4, 45, 0, 0);
const HOUSEKEEPING_AT: Time = time(1, 0, 0, 0);
const RETRY: i64 = 30;
const TRASH_EVERY: Duration = Duration::from_secs(60);
const NAMES_EVERY: Duration = Duration::from_secs(5 * 60);
const UPGRADE_EVERY: Duration = Duration::from_secs(10 * 60);
const SHELVING_EVERY: Duration = Duration::from_secs(15 * 60);
const LONGEST_NAP: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Daily {
    Idle,
    Search,
    Tuck,
    Housekeep,
}

impl Daily {
    fn at(self) -> Time {
        match self {
            Daily::Idle | Daily::Tuck => time(0, 0, 0, 0),
            Daily::Search => PASS_AT,
            Daily::Housekeep => HOUSEKEEPING_AT,
        }
    }

    fn waits_for_tomorrow(self) -> bool {
        !matches!(self, Daily::Idle)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Often {
    Trash,
    Names,
    Upgrade,
    Shelve,
}

impl Often {
    fn every(self) -> Duration {
        match self {
            Often::Trash => TRASH_EVERY,
            Often::Names => NAMES_EVERY,
            Often::Upgrade => UPGRADE_EVERY,
            Often::Shelve => SHELVING_EVERY,
        }
    }
}

pub struct Agenda {
    days: BTreeMap<Daily, Date>,
    turns: BTreeMap<Often, Instant>,
}

impl Agenda {
    pub fn new(now: &ZonedDateTime) -> Self {
        let mut agenda = Agenda {
            days: BTreeMap::new(),
            turns: BTreeMap::new(),
        };
        for task in [Daily::Idle, Daily::Search, Daily::Tuck, Daily::Housekeep] {
            if task.waits_for_tomorrow() && agenda.is_due(task, now) {
                agenda.did(task, now);
            }
        }
        agenda
    }

    pub fn is_due(&self, task: Daily, now: &ZonedDateTime) -> bool {
        now.time() >= task.at() && self.days.get(&task) != Some(&now.date())
    }

    pub fn did(&mut self, task: Daily, now: &ZonedDateTime) {
        self.days.insert(task, now.date());
    }

    pub fn is_turn(&self, task: Often, now: Instant) -> bool {
        self.turns
            .get(&task)
            .is_none_or(|last| now.duration_since(*last) >= task.every())
    }

    pub fn took_turn(&mut self, task: Often, now: Instant) {
        self.turns.insert(task, now);
    }
}

pub fn next_pass(failed: bool, now: &ZonedDateTime) -> Result<ZonedDateTime, String> {
    if failed {
        return now
            .checked_add(jiff::Span::new().seconds(RETRY))
            .map_err(|error| error.to_string());
    }
    let today = now
        .with()
        .time(PASS_AT)
        .build()
        .map_err(|error| error.to_string())?;
    if today > *now {
        return Ok(today);
    }
    now.tomorrow()
        .and_then(|day| day.with().time(PASS_AT).build())
        .map_err(|error| error.to_string())
}

pub fn nap(now: &ZonedDateTime, next: &ZonedDateTime) -> Option<Duration> {
    let left = Duration::try_from(now.duration_until(next)).unwrap_or_default();
    (!left.is_zero()).then(|| left.min(LONGEST_NAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> ZonedDateTime {
        moment.parse().unwrap()
    }

    #[test]
    fn a_pass_before_a_quarter_to_five_waits_for_the_same_night() {
        assert_eq!(
            at("2026-11-21T04:45:00+01:00[Europe/Paris]"),
            next_pass(false, &at("2026-11-21T01:00:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn a_pass_from_a_quarter_to_five_waits_for_the_next_night() {
        assert_eq!(
            at("2026-11-22T04:45:00+01:00[Europe/Paris]"),
            next_pass(false, &at("2026-11-21T04:45:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn a_failed_pass_tries_again_half_a_minute_later() {
        assert_eq!(
            at("2026-11-21T15:10:30+01:00[Europe/Paris]"),
            next_pass(true, &at("2026-11-21T15:10:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn the_pass_keeps_local_time_across_a_change_of_hour() {
        assert_eq!(
            at("2026-03-29T04:45:00+02:00[Europe/Paris]"),
            next_pass(false, &at("2026-03-28T12:00:00+01:00[Europe/Paris]")).unwrap()
        );
    }

    #[test]
    fn a_start_in_the_day_only_owes_the_idle_accounts() {
        let afternoon = at("2026-11-21T14:00:00+01:00[Europe/Paris]");
        let agenda = Agenda::new(&afternoon);
        assert!(agenda.is_due(Daily::Idle, &afternoon));
        assert!(!agenda.is_due(Daily::Search, &afternoon));
        assert!(!agenda.is_due(Daily::Tuck, &afternoon));
        assert!(!agenda.is_due(Daily::Housekeep, &afternoon));
    }

    #[test]
    fn midnight_brings_back_the_tasks_that_have_no_later_time() {
        let mut agenda = Agenda::new(&at("2026-11-20T14:00:00+01:00[Europe/Paris]"));
        agenda.did(Daily::Idle, &at("2026-11-20T14:00:00+01:00[Europe/Paris]"));
        let late = at("2026-11-20T23:59:59+01:00[Europe/Paris]");
        assert!(!agenda.is_due(Daily::Idle, &late));
        assert!(!agenda.is_due(Daily::Tuck, &late));
        let midnight = at("2026-11-21T00:00:00+01:00[Europe/Paris]");
        assert!(agenda.is_due(Daily::Idle, &midnight));
        assert!(!agenda.is_due(Daily::Search, &midnight));
        assert!(agenda.is_due(Daily::Tuck, &midnight));
        assert!(!agenda.is_due(Daily::Housekeep, &midnight));
    }

    #[test]
    fn a_restart_by_the_backup_keeps_the_search_of_the_night() {
        let restart = at("2026-11-21T03:39:00+01:00[Europe/Paris]");
        let mut agenda = Agenda::new(&restart);
        assert!(!agenda.is_due(Daily::Search, &restart));
        let pass = at("2026-11-21T04:45:00+01:00[Europe/Paris]");
        assert!(agenda.is_due(Daily::Search, &pass));
        agenda.did(Daily::Search, &pass);
        assert!(!agenda.is_due(Daily::Search, &pass));
    }

    #[test]
    fn the_housekeeping_is_due_once_a_night_from_one_oclock() {
        let mut agenda = Agenda::new(&at("2026-11-20T14:00:00+01:00[Europe/Paris]"));
        let before = at("2026-11-21T00:59:00+01:00[Europe/Paris]");
        assert!(!agenda.is_due(Daily::Housekeep, &before));
        let night = at("2026-11-21T01:00:00+01:00[Europe/Paris]");
        assert!(agenda.is_due(Daily::Housekeep, &night));
        agenda.did(Daily::Housekeep, &night);
        assert!(!agenda.is_due(Daily::Housekeep, &night));
    }

    #[test]
    fn a_start_between_midnight_and_one_still_housekeeps_the_same_night() {
        let agenda = Agenda::new(&at("2026-11-21T00:30:00+01:00[Europe/Paris]"));
        let night = at("2026-11-21T01:00:00+01:00[Europe/Paris]");
        assert!(agenda.is_due(Daily::Housekeep, &night));
    }

    #[test]
    fn a_task_takes_its_first_turn_at_once_then_waits() {
        let mut agenda = Agenda::new(&at("2026-11-20T14:00:00+01:00[Europe/Paris]"));
        let start = Instant::now();
        for (task, wait) in [
            (Often::Trash, 60),
            (Often::Names, 300),
            (Often::Upgrade, 600),
            (Often::Shelve, 900),
        ] {
            assert!(agenda.is_turn(task, start));
            agenda.took_turn(task, start);
            assert!(!agenda.is_turn(task, start + Duration::from_secs(wait - 1)));
            assert!(agenda.is_turn(task, start + Duration::from_secs(wait)));
        }
    }

    #[test]
    fn a_nap_lasts_a_minute_at_most_and_ends_with_the_next_pass() {
        let now = at("2026-11-21T04:40:00+01:00[Europe/Paris]");
        let next = at("2026-11-21T04:45:00+01:00[Europe/Paris]");
        assert_eq!(Some(Duration::from_secs(60)), nap(&now, &next));
        let close = at("2026-11-21T04:44:50+01:00[Europe/Paris]");
        assert_eq!(Some(Duration::from_secs(10)), nap(&close, &next));
        assert_eq!(None, nap(&next, &next));
        assert_eq!(
            None,
            nap(&at("2026-11-21T04:46:00+01:00[Europe/Paris]"), &next)
        );
    }
}
