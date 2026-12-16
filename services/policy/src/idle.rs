use crate::api::{Api, merged, rules};
use crate::jellyfin::TEST_ACCOUNT;
use jiff::ToSpan;
use jiff::civil::Date;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub admin: bool,
    pub disabled: bool,
    pub created: Option<Date>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub disabled: Option<Date>,
    pub told: bool,
    pub warned: bool,
    pub asked: bool,
    pub enabled: Option<Date>,
    pub handed: Option<f64>,
    pub flagged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Disable,
    Hand,
    Tell,
    TellUnused,
    TellFlagged,
    Noted,
    Warn(Date),
    AskDelete,
    Enabled,
}

pub fn steps(member: &Member, last: Option<Date>, entry: &Entry, today: Date) -> Vec<Step> {
    if member.admin || member.id.eq_ignore_ascii_case(TEST_ACCOUNT) {
        return vec![];
    }
    if entry.disabled.is_some() && !member.disabled {
        return vec![Step::Enabled];
    }
    let tell = match last {
        _ if entry.flagged => Step::TellFlagged,
        Some(_) => Step::Tell,
        None => Step::TellUnused,
    };
    let mut steps = vec![];
    if member.disabled {
        if entry.disabled.is_none() {
            steps.push(Step::Noted);
        }
        if entry.handed.is_none() {
            steps.push(Step::Hand);
        }
        if entry.disabled.is_some() && !entry.told {
            steps.push(tell.clone());
        }
    }
    if entry.flagged {
        if !member.disabled {
            steps.extend([Step::Disable, Step::Hand, tell]);
        }
        return steps;
    }
    let Some(since) = last.or(member.created).max(entry.enabled) else {
        return steps;
    };
    let (Ok(disable), Ok(delete)) = (since.checked_add(1.month()), since.checked_add(3.months()))
    else {
        return steps;
    };
    let warn = delete.checked_sub(14.days()).unwrap_or(delete);
    if !member.disabled && today >= disable {
        steps.extend([Step::Disable, Step::Hand, tell]);
    }
    if last.is_none() {
        return steps;
    }
    if today >= delete {
        if !entry.asked {
            steps.push(Step::AskDelete);
        }
    } else if today >= warn && !entry.warned {
        steps.push(Step::Warn(delete));
    }
    steps
}

pub trait Directory {
    fn disable(&self, id: &str) -> Result<(), String>;
}

pub struct World<'a> {
    pub directory: &'a dyn Directory,
    pub aurral: Option<&'a dyn Api>,
    pub jellyfin: Option<&'a dyn Api>,
    pub discord: &'a dyn Api,
    pub ratio: &'a dyn Api,
}

pub type State = BTreeMap<String, Entry>;

fn aurral_status(api: &dyn Api, member: &Member, status: &str) -> Result<(), String> {
    let users = api.get("/users")?;
    let Some(user) = users.as_array().into_iter().flatten().find(|user| {
        user["username"]
            .as_str()
            .is_some_and(|name| name.trim().eq_ignore_ascii_case(&member.id))
    }) else {
        return Ok(());
    };
    if user["status"] == json!(status) {
        return Ok(());
    }
    let id = user["id"].as_i64().ok_or("a user of Aurral has no id")?;
    api.send("PATCH", &format!("/users/{id}"), &json!({"status": status}))
}

fn jellyfin_enable(api: &dyn Api, member: &Member) -> Result<(), String> {
    let users = api.get("/Users")?;
    let Some(user) = users.as_array().into_iter().flatten().find(|user| {
        user["Name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(&member.id))
    }) else {
        return Ok(());
    };
    if user["Policy"]["IsDisabled"] != json!(true) {
        return Ok(());
    }
    let id = user["Id"].as_str().ok_or("a user of Jellyfin has no Id")?;
    let policy = merged(&user["Policy"], &rules(json!({"IsDisabled": false})));
    api.send("POST", &format!("/Users/{id}/Policy"), &policy)
}

fn tell(world: &World, member: &Member, kind: &str, extra: Value) -> Result<(), String> {
    let mut body = json!({"kind": kind, "account": member.id, "name": member.name});
    for (key, value) in extra.as_object().into_iter().flatten() {
        body[key] = value.clone();
    }
    world.discord.send("POST", "/notice", &body)
}

fn credit(world: &World, member: &Member, order: &str) -> Result<f64, String> {
    let reply = world.ratio.post(order, &json!({"account": member.id}))?;
    reply["credit_gb"]
        .as_f64()
        .ok_or(format!("ratio sent no credit_gb for {order}"))
}

fn apply(
    world: &World,
    member: &Member,
    step: &Step,
    entry: &mut Entry,
    today: Date,
) -> Result<(), String> {
    match step {
        Step::Disable => {
            world.directory.disable(&member.id)?;
            entry.disabled = Some(today);
            Ok(())
        }
        Step::Hand => {
            entry.handed = Some(credit(world, member, "/credit/disable")?);
            Ok(())
        }
        Step::Tell | Step::TellUnused | Step::TellFlagged => {
            let kind = match step {
                Step::Tell => "disabled",
                Step::TellUnused => "unused",
                _ => "removed",
            };
            tell(world, member, kind, json!({"credit_gb": entry.handed}))?;
            entry.told = true;
            Ok(())
        }
        Step::Noted => {
            entry.disabled = Some(today);
            entry.told = true;
            Ok(())
        }
        Step::Warn(day) => {
            tell(world, member, "warning", json!({"date": day.to_string()}))?;
            entry.warned = true;
            Ok(())
        }
        Step::AskDelete => {
            tell(world, member, "delete", json!({}))?;
            entry.asked = true;
            Ok(())
        }
        Step::Enabled => {
            if let Some(aurral) = world.aurral {
                aurral_status(aurral, member, "active")?;
            }
            if let Some(jellyfin) = world.jellyfin {
                jellyfin_enable(jellyfin, member)?;
            }
            let back = credit(world, member, "/credit/enable")?;
            println!(
                "Idle Accounts: {} takes back {back:.2} GB of Credit",
                member.id
            );
            *entry = Entry {
                enabled: Some(today),
                ..Entry::default()
            };
            Ok(())
        }
    }
}

pub fn pass(
    world: &World,
    members: &[Member],
    seen: &HashMap<String, Date>,
    state: &mut State,
    today: Date,
) -> Result<usize, String> {
    let mut changed = 0;
    let mut errors = vec![];
    for member in members {
        let last = [member.id.to_lowercase(), member.name.to_lowercase()]
            .iter()
            .filter_map(|key| seen.get(key).copied())
            .max();
        let mut entry = state.get(&member.id).cloned().unwrap_or_default();
        let due = steps(member, last, &entry, today);
        for step in &due {
            if let Err(error) = apply(world, member, step, &mut entry, today) {
                errors.push(format!("{}: {error}", member.id));
                break;
            }
            println!("Idle Accounts: {} {}", member.id, said(step));
        }
        if (member.disabled || entry.disabled == Some(today))
            && !due.contains(&Step::Enabled)
            && let Some(aurral) = world.aurral
            && let Err(error) = aurral_status(aurral, member, "disabled")
        {
            errors.push(format!("{}: {error}", member.id));
        }
        if entry != Entry::default() || state.contains_key(&member.id) {
            state.insert(member.id.clone(), entry);
        }
        changed += usize::from(!due.is_empty());
    }
    match errors.is_empty() {
        true => Ok(changed),
        false => Err(errors.join(", ")),
    }
}

fn said(step: &Step) -> String {
    match step {
        Step::Disable => "disabled after a month without activity".into(),
        Step::Hand => "handed its Credit to the Admin".into(),
        Step::Tell => "told of the disabling".into(),
        Step::TellUnused => "never used, the Admin was asked to delete it".into(),
        Step::TellFlagged => "flagged without activity, the Admin was asked to delete it".into(),
        Step::Noted => "noted as disabled by the Admin".into(),
        Step::Warn(day) => format!("warned of the deletion on {day}"),
        Step::AskDelete => "idle for three months, the Admin was asked to delete it".into(),
        Step::Enabled => "enabled again by the Admin".into(),
    }
}

pub fn load(path: &Path) -> Result<State, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(State::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let saved: Value =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    let day = |entry: &Value, key: &str| entry[key].as_str().and_then(|day| day.parse().ok());
    Ok(saved
        .as_object()
        .ok_or(format!("{} holds no object", path.display()))?
        .iter()
        .map(|(id, entry)| {
            let entry = Entry {
                disabled: day(entry, "disabled"),
                told: entry["told"] == json!(true),
                warned: entry["warned"] == json!(true),
                asked: entry["asked"] == json!(true),
                enabled: day(entry, "enabled"),
                handed: entry["handed"].as_f64(),
                flagged: entry["flagged"] == json!(true),
            };
            (id.clone(), entry)
        })
        .collect())
}

pub fn save(path: &Path, state: &State) -> Result<(), String> {
    let day = |day: Option<Date>| day.map(|day| day.to_string());
    let saved: serde_json::Map<String, Value> = state
        .iter()
        .map(|(id, entry)| {
            let entry = json!({
                "disabled": day(entry.disabled),
                "told": entry.told,
                "warned": entry.warned,
                "asked": entry.asked,
                "enabled": day(entry.enabled),
                "handed": entry.handed,
                "flagged": entry.flagged,
            });
            (id.clone(), entry)
        })
        .collect();
    let text = serde_json::to_string_pretty(&saved).map_err(|error| error.to_string())?;
    std::fs::write(path, text + "\n").map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod saved {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn the_state_is_kept_between_passes() {
        let folder = tempfile::TempDir::new().unwrap();
        let path = folder.path().join("idle.json");
        assert_eq!(Ok(State::new()), load(&path));
        let state = State::from([
            (
                "yann".to_string(),
                Entry {
                    disabled: Some(date(2026, 12, 19)),
                    told: true,
                    warned: true,
                    asked: false,
                    enabled: None,
                    handed: Some(12.5),
                    flagged: true,
                },
            ),
            (
                "nima".to_string(),
                Entry {
                    enabled: Some(date(2027, 1, 5)),
                    ..Entry::default()
                },
            ),
        ]);
        save(&path, &state).unwrap();
        assert_eq!(Ok(state), load(&path));
    }

    #[test]
    fn a_broken_state_stops_the_pass() {
        let folder = tempfile::TempDir::new().unwrap();
        let path = folder.path().join("idle.json");
        std::fs::write(&path, "{").unwrap();
        assert!(load(&path).is_err());
    }
}

#[cfg(test)]
mod world {
    use super::*;
    use crate::api::fake::Fake;
    use jiff::civil::date;
    use serde_json::json;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Lldap {
        disabled: RefCell<Vec<String>>,
        down: bool,
    }

    impl Directory for Lldap {
        fn disable(&self, id: &str) -> Result<(), String> {
            if self.down {
                return Err("lldap is down".into());
            }
            self.disabled.borrow_mut().push(id.into());
            Ok(())
        }
    }

    fn aurral() -> Fake {
        Fake::new(BTreeMap::from([(
            "/users".to_string(),
            json!([{"id": 4, "username": "Yann", "status": "active"}]),
        )]))
    }

    fn jellyfin() -> Fake {
        Fake::new(BTreeMap::from([(
            "/Users".to_string(),
            json!([{"Id": "j-yann", "Name": "yann", "Policy": {"IsDisabled": true, "MaxActiveSessions": 3}}]),
        )]))
    }

    fn ratio() -> Fake {
        let moved = json!({"account": "yann", "credit_gb": 12.5});
        Fake::new(BTreeMap::from([
            ("/credit/disable".to_string(), moved.clone()),
            ("/credit/enable".to_string(), moved),
        ]))
    }

    fn yann(disabled: bool) -> Member {
        Member {
            id: "yann".into(),
            name: "Yann".into(),
            admin: false,
            disabled,
            created: Some(date(2026, 11, 19)),
        }
    }

    fn seen() -> HashMap<String, Date> {
        HashMap::from([("yann".to_string(), date(2026, 11, 19))])
    }

    #[test]
    fn an_idle_friend_is_disabled_everywhere_and_told() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 19)
            )
        );
        assert_eq!(vec!["yann".to_string()], *lldap.disabled.borrow());
        assert_eq!(vec!["PATCH /users/4"], aurral.paths());
        assert_eq!(json!({"status": "disabled"}), aurral.body(0));
        assert_eq!(vec!["POST /credit/disable"], ratio.paths());
        assert_eq!(json!({"account": "yann"}), ratio.body(0));
        assert_eq!(vec!["POST /notice"], discord.paths());
        assert_eq!(
            json!({"kind": "disabled", "account": "yann", "name": "Yann", "credit_gb": 12.5}),
            discord.body(0)
        );
        assert_eq!(Some(date(2026, 12, 19)), state["yann"].disabled);
        assert_eq!(Some(12.5), state["yann"].handed);
        assert!(state["yann"].told);
    }

    #[test]
    fn a_flagged_friend_is_told_it_goes_and_stays_flagged_across_passes() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::from([(
            "yann".to_string(),
            Entry {
                flagged: true,
                ..Entry::default()
            },
        )]);
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 16)
            )
        );
        assert_eq!(vec!["yann".to_string()], *lldap.disabled.borrow());
        assert_eq!(
            json!({"kind": "removed", "account": "yann", "name": "Yann", "credit_gb": 12.5}),
            discord.body(0)
        );
        assert!(state["yann"].flagged);
    }

    #[test]
    fn an_account_never_used_tags_the_admin_to_delete_it_at_once() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        let never = HashMap::new();
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(false)],
                &never,
                &mut state,
                date(2026, 12, 19)
            )
        );
        assert_eq!(
            json!({"kind": "unused", "account": "yann", "name": "Yann", "credit_gb": 12.5}),
            discord.body(0)
        );
        assert_eq!(
            Ok(0),
            pass(&world, &[yann(true)], &never, &mut state, date(2027, 9, 1))
        );
        assert_eq!(1, discord.paths().len());
    }

    #[test]
    fn a_disabled_friend_is_told_once_ratio_took_the_credit() {
        let ratio = Fake::new(BTreeMap::new());
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        assert!(
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 19)
            )
            .is_err()
        );
        assert!(discord.paths().is_empty());
        assert_eq!(Some(date(2026, 12, 19)), state["yann"].disabled);
        assert_eq!(None, state["yann"].handed);
        let ratio = self::ratio();
        let world = World {
            ratio: &ratio,
            ..world
        };
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(true)],
                &seen(),
                &mut state,
                date(2026, 12, 20)
            )
        );
        assert_eq!(json!(12.5), discord.body(0)["credit_gb"]);
        assert_eq!(1, lldap.disabled.borrow().len());
    }

    struct Down;

    impl Api for Down {
        fn get(&self, _: &str) -> Result<Value, String> {
            Err("discord-posts is down".into())
        }

        fn send(&self, _: &str, _: &str, _: &Value) -> Result<(), String> {
            Err("discord-posts is down".into())
        }

        fn text(&self, _: &str) -> Result<String, String> {
            Err("discord-posts is down".into())
        }

        fn post(&self, _: &str, _: &Value) -> Result<Value, String> {
            Err("discord-posts is down".into())
        }
    }

    #[test]
    fn a_disabled_friend_is_told_later_when_discord_is_down() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin) = (Lldap::default(), aurral(), jellyfin());
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &Down,
            ratio: &ratio,
        };
        let mut state = State::new();
        assert!(
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 19)
            )
            .is_err()
        );
        assert_eq!(Some(date(2026, 12, 19)), state["yann"].disabled);
        assert!(!state["yann"].told);
        let discord = Fake::new(BTreeMap::new());
        let world = World {
            discord: &discord,
            ..world
        };
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(true)],
                &seen(),
                &mut state,
                date(2026, 12, 20)
            )
        );
        assert_eq!(
            json!({"kind": "disabled", "account": "yann", "name": "Yann", "credit_gb": 12.5}),
            discord.body(0)
        );
        assert!(state["yann"].told);
        assert_eq!(1, lldap.disabled.borrow().len());
        assert_eq!(1, ratio.paths().len());
    }

    #[test]
    fn a_friend_disabled_by_the_admin_can_be_put_back() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        pass(
            &world,
            &[yann(true)],
            &seen(),
            &mut state,
            date(2026, 12, 9),
        )
        .unwrap();
        assert!(discord.paths().is_empty());
        pass(
            &world,
            &[yann(false)],
            &seen(),
            &mut state,
            date(2026, 12, 10),
        )
        .unwrap();
        assert_eq!(Some(date(2026, 12, 10)), state["yann"].enabled);
        assert_eq!(vec!["POST /Users/j-yann/Policy"], jellyfin.paths());
        assert_eq!(
            vec!["POST /credit/disable", "POST /credit/enable"],
            ratio.paths()
        );
    }

    #[test]
    fn nothing_is_told_when_lldap_cannot_disable() {
        let ratio = ratio();
        let lldap = Lldap {
            down: true,
            ..Lldap::default()
        };
        let (aurral, jellyfin, discord) = (aurral(), jellyfin(), Fake::new(BTreeMap::new()));
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        assert!(
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 19)
            )
            .is_err()
        );
        assert!(discord.paths().is_empty());
        assert!(ratio.paths().is_empty());
        assert!(state.is_empty());
    }

    #[test]
    fn the_warning_and_the_question_to_the_admin_are_noted_once_sent() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::from([(
            "yann".to_string(),
            Entry {
                disabled: Some(date(2026, 12, 19)),
                told: true,
                handed: Some(0.0),
                ..Entry::default()
            },
        )]);
        assert_eq!(
            Ok(1),
            pass(&world, &[yann(true)], &seen(), &mut state, date(2027, 2, 5))
        );
        assert_eq!(
            json!({"kind": "warning", "account": "yann", "name": "Yann", "date": "2027-02-19"}),
            discord.body(0)
        );
        assert!(state["yann"].warned);
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(true)],
                &seen(),
                &mut state,
                date(2027, 2, 19)
            )
        );
        assert_eq!(
            json!({"kind": "delete", "account": "yann", "name": "Yann"}),
            discord.body(1)
        );
        assert!(state["yann"].asked);
        assert!(lldap.disabled.borrow().is_empty());
    }

    #[test]
    fn a_friend_put_back_by_the_admin_is_enabled_in_aurral_and_jellyfin() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            Fake::new(BTreeMap::from([(
                "/users".to_string(),
                json!([{"id": 4, "username": "yann", "status": "disabled"}]),
            )])),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::from([(
            "yann".to_string(),
            Entry {
                disabled: Some(date(2026, 12, 19)),
                warned: true,
                handed: Some(12.5),
                ..Entry::default()
            },
        )]);
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2027, 1, 5)
            )
        );
        assert_eq!(json!({"status": "active"}), aurral.body(0));
        assert_eq!(vec!["POST /credit/enable"], ratio.paths());
        assert_eq!(json!({"account": "yann"}), ratio.body(0));
        assert_eq!(vec!["POST /Users/j-yann/Policy"], jellyfin.paths());
        assert_eq!(
            json!({"IsDisabled": false, "MaxActiveSessions": 3}),
            jellyfin.body(0)
        );
        assert!(discord.paths().is_empty());
        assert_eq!(
            Entry {
                enabled: Some(date(2027, 1, 5)),
                ..Entry::default()
            },
            state["yann"]
        );
    }

    #[test]
    fn a_friend_put_back_while_ratio_is_down_is_enabled_at_the_next_pass() {
        let ratio = Fake::new(BTreeMap::new());
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::from([(
            "yann".to_string(),
            Entry {
                disabled: Some(date(2026, 12, 19)),
                handed: Some(12.5),
                ..Entry::default()
            },
        )]);
        let today = date(2027, 1, 5);
        assert!(pass(&world, &[yann(false)], &seen(), &mut state, today).is_err());
        assert_eq!(Some(12.5), state["yann"].handed);
        let ratio = self::ratio();
        let world = World {
            ratio: &ratio,
            ..world
        };
        assert_eq!(
            Ok(1),
            pass(&world, &[yann(false)], &seen(), &mut state, today)
        );
        assert_eq!(None, state["yann"].handed);
    }

    #[test]
    fn a_disabled_friend_still_active_in_aurral_is_disabled_there_at_the_next_pass() {
        let ratio = ratio();
        let (lldap, aurral, jellyfin, discord) = (
            Lldap::default(),
            aurral(),
            jellyfin(),
            Fake::new(BTreeMap::new()),
        );
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::from([(
            "yann".to_string(),
            Entry {
                disabled: Some(date(2026, 12, 19)),
                told: true,
                handed: Some(0.0),
                ..Entry::default()
            },
        )]);
        assert_eq!(
            Ok(0),
            pass(
                &world,
                &[yann(true)],
                &seen(),
                &mut state,
                date(2026, 12, 20)
            )
        );
        assert_eq!(vec!["PATCH /users/4"], aurral.paths());
        assert!(discord.paths().is_empty());
    }

    #[test]
    fn a_friend_missing_from_aurral_is_disabled_in_lldap_only() {
        let ratio = ratio();
        let (lldap, jellyfin, discord) = (Lldap::default(), jellyfin(), Fake::new(BTreeMap::new()));
        let aurral = Fake::new(BTreeMap::from([("/users".to_string(), json!([]))]));
        let world = World {
            directory: &lldap,
            aurral: Some(&aurral),
            jellyfin: Some(&jellyfin),
            discord: &discord,
            ratio: &ratio,
        };
        let mut state = State::new();
        assert_eq!(
            Ok(1),
            pass(
                &world,
                &[yann(false)],
                &seen(),
                &mut state,
                date(2026, 12, 19)
            )
        );
        assert!(aurral.paths().is_empty());
        assert_eq!(vec!["POST /notice"], discord.paths());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn friend() -> Member {
        Member {
            id: "yann".into(),
            name: "Yann".into(),
            admin: false,
            disabled: false,
            created: Some(date(2026, 11, 19)),
        }
    }

    #[test]
    fn a_friend_seen_less_than_a_month_ago_is_kept() {
        let found = steps(
            &friend(),
            Some(date(2026, 11, 19)),
            &Entry::default(),
            date(2026, 12, 18),
        );
        assert_eq!(Vec::<Step>::new(), found);
    }

    #[test]
    fn a_friend_idle_for_a_month_is_disabled() {
        let found = steps(
            &friend(),
            Some(date(2026, 11, 19)),
            &Entry::default(),
            date(2026, 12, 19),
        );
        assert_eq!(vec![Step::Disable, Step::Hand, Step::Tell], found);
    }

    fn disabled() -> Member {
        Member {
            disabled: true,
            ..friend()
        }
    }

    fn noted() -> Entry {
        Entry {
            disabled: Some(date(2026, 12, 19)),
            told: true,
            handed: Some(0.0),
            ..Entry::default()
        }
    }

    #[test]
    fn a_disabled_friend_is_warned_two_weeks_before_three_months() {
        let last = Some(date(2026, 11, 19));
        assert_eq!(
            Vec::<Step>::new(),
            steps(&disabled(), last, &noted(), date(2027, 2, 4))
        );
        assert_eq!(
            vec![Step::Warn(date(2027, 2, 19))],
            steps(&disabled(), last, &noted(), date(2027, 2, 5))
        );
    }

    #[test]
    fn a_friend_is_warned_once() {
        let entry = Entry {
            warned: true,
            ..noted()
        };
        let found = steps(
            &disabled(),
            Some(date(2026, 11, 19)),
            &entry,
            date(2027, 2, 10),
        );
        assert_eq!(Vec::<Step>::new(), found);
    }

    #[test]
    fn the_admin_is_asked_to_delete_after_three_months_once() {
        let warned = Entry {
            warned: true,
            ..noted()
        };
        let last = Some(date(2026, 11, 19));
        assert_eq!(
            Vec::<Step>::new(),
            steps(&disabled(), last, &warned, date(2027, 2, 18))
        );
        assert_eq!(
            vec![Step::AskDelete],
            steps(&disabled(), last, &warned, date(2027, 2, 19))
        );
        let asked = Entry {
            asked: true,
            ..warned
        };
        assert_eq!(
            Vec::<Step>::new(),
            steps(&disabled(), last, &asked, date(2027, 9, 1))
        );
    }

    #[test]
    fn a_friend_found_past_three_months_is_disabled_and_the_admin_asked_without_a_warning() {
        let found = steps(
            &friend(),
            Some(date(2026, 8, 1)),
            &Entry::default(),
            date(2026, 12, 10),
        );
        assert_eq!(
            vec![Step::Disable, Step::Hand, Step::Tell, Step::AskDelete],
            found
        );
    }

    #[test]
    fn the_admin_and_test_are_never_touched() {
        let long_ago = Some(date(2020, 1, 1));
        let admin = Member {
            admin: true,
            ..friend()
        };
        let test = Member {
            id: "test".into(),
            ..friend()
        };
        for member in [admin, test] {
            assert_eq!(
                Vec::<Step>::new(),
                steps(&member, long_ago, &Entry::default(), date(2026, 12, 10))
            );
        }
    }

    #[test]
    fn an_account_never_used_is_disabled_at_a_month_and_the_admin_asked_at_once() {
        assert_eq!(
            Vec::<Step>::new(),
            steps(&friend(), None, &Entry::default(), date(2026, 12, 18))
        );
        assert_eq!(
            vec![Step::Disable, Step::Hand, Step::TellUnused],
            steps(&friend(), None, &Entry::default(), date(2026, 12, 19))
        );
        assert_eq!(
            Vec::<Step>::new(),
            steps(&disabled(), None, &noted(), date(2027, 9, 1))
        );
        let unknown = Member {
            created: None,
            ..friend()
        };
        assert_eq!(
            Vec::<Step>::new(),
            steps(&unknown, None, &Entry::default(), date(2027, 12, 19))
        );
    }

    #[test]
    fn a_friend_put_back_by_the_admin_is_noted_as_enabled() {
        let found = steps(
            &friend(),
            Some(date(2026, 11, 19)),
            &noted(),
            date(2027, 1, 5),
        );
        assert_eq!(vec![Step::Enabled], found);
    }

    #[test]
    fn a_friend_enabled_again_counts_from_that_day() {
        let entry = Entry {
            enabled: Some(date(2027, 1, 5)),
            ..Entry::default()
        };
        let last = Some(date(2026, 11, 19));
        assert_eq!(
            Vec::<Step>::new(),
            steps(&friend(), last, &entry, date(2027, 2, 4))
        );
        assert_eq!(
            vec![Step::Disable, Step::Hand, Step::Tell],
            steps(&friend(), last, &entry, date(2027, 2, 5))
        );
    }

    #[test]
    fn a_friend_disabled_but_not_yet_told_is_told_at_the_next_pass() {
        let entry = Entry {
            told: false,
            ..noted()
        };
        assert_eq!(
            vec![Step::Tell],
            steps(
                &disabled(),
                Some(date(2026, 11, 19)),
                &entry,
                date(2026, 12, 20)
            )
        );
    }

    #[test]
    fn a_disabled_friend_whose_credit_did_not_move_yet_hands_it_before_being_told() {
        let entry = Entry {
            told: false,
            handed: None,
            ..noted()
        };
        let last = Some(date(2026, 11, 19));
        assert_eq!(
            vec![Step::Hand, Step::Tell],
            steps(&disabled(), last, &entry, date(2026, 12, 20))
        );
        let told = Entry {
            handed: None,
            ..noted()
        };
        assert_eq!(
            vec![Step::Hand],
            steps(&disabled(), last, &told, date(2026, 12, 20))
        );
    }

    #[test]
    fn a_friend_flagged_by_the_admin_is_disabled_and_told_at_once_whatever_its_activity() {
        let flagged = Entry {
            flagged: true,
            ..Entry::default()
        };
        assert_eq!(
            vec![Step::Disable, Step::Hand, Step::TellFlagged],
            steps(
                &friend(),
                Some(date(2026, 12, 15)),
                &flagged,
                date(2026, 12, 16)
            )
        );
        let told = Entry {
            disabled: Some(date(2026, 12, 16)),
            told: true,
            handed: Some(0.0),
            ..flagged.clone()
        };
        assert_eq!(
            Vec::<Step>::new(),
            steps(
                &disabled(),
                Some(date(2026, 12, 15)),
                &told,
                date(2027, 9, 1)
            )
        );
        let untold = Entry {
            told: false,
            ..told
        };
        assert_eq!(
            vec![Step::TellFlagged],
            steps(&disabled(), None, &untold, date(2026, 12, 17))
        );
    }

    #[test]
    fn a_friend_disabled_by_the_admin_is_noted_without_a_word() {
        assert_eq!(
            vec![Step::Noted, Step::Hand],
            steps(
                &disabled(),
                Some(date(2026, 12, 1)),
                &Entry::default(),
                date(2026, 12, 9)
            )
        );
    }
}
