use crate::clients::Account;
use crate::farm::{DAY, Torrents, on_site, origin_of};
use crate::ledger::{gigabytes, timestamp_text};
use crate::sources::{Accounts, Member, Requesters};
use crate::state::{Settings, State};
use crate::trackers::Site;
use crate::viewing::{Hours, Viewing};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const PERIOD: f64 = 8.0 * 3600.0;
const KEPT: f64 = 2.0 * DAY;
const LEFT_OUT: &str = "test";
const UNREAD_WEIGHT: f64 = 1.0;
const HOURS_PER_WEIGHT: f64 = 10.0;
const MOST_WEIGHT: f64 = 2.0;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Pass {
    pub at: f64,
    pub shared: f64,
    pub kept: f64,
    pub earned: BTreeMap<String, f64>,
    pub spent: BTreeMap<String, f64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Credit {
    pub started_at: f64,
    pub next_at: f64,
    pub uploaded: BTreeMap<String, i64>,
    pub ratio: Option<f64>,
    pub admin: String,
    pub members: BTreeMap<String, String>,
    pub credits: BTreeMap<String, f64>,
    pub spent: BTreeMap<String, f64>,
    pub downloaded: BTreeMap<String, (i64, i64)>,
    pub waiting: BTreeMap<String, (String, i64)>,
    pub passes: Vec<Pass>,
    pub admin_credit: f64,
    pub handed: BTreeMap<String, f64>,
    pub hours: Option<Hours>,
}

pub struct Sources<'a> {
    pub accounts: &'a dyn Accounts,
    pub requesters: &'a dyn Requesters,
    pub viewing: &'a dyn Viewing,
}

fn weight(hours: Option<&Hours>, account: &str) -> f64 {
    let Some(hours) = hours else {
        return UNREAD_WEIGHT;
    };
    let watched = hours.get(account).copied().unwrap_or_default();
    (watched / HOURS_PER_WEIGHT).min(MOST_WEIGHT)
}

fn admin_share(ratio: f64, floor: f64) -> f64 {
    if ratio < floor { 1.0 } else { 0.5 }
}

fn ratio_of(account: &Account) -> f64 {
    if account.downloaded > 0 {
        account.uploaded as f64 / account.downloaded as f64
    } else {
        f64::INFINITY
    }
}

fn slot(credit: &Credit, now: f64) -> f64 {
    if credit.next_at <= 0.0 {
        return now;
    }
    credit.next_at + ((now - credit.next_at) / PERIOD).floor() * PERIOD
}

pub fn pass(
    state: &mut State,
    sources: &Sources,
    settings: &Settings,
    torrents: &Torrents,
    accounts: &[Option<Account>],
    now: f64,
) {
    let started = state.credit.started_at > 0.0;
    if started {
        count(state, settings, torrents);
    }
    if now < state.credit.next_at || (!started && accounts.iter().all(Option::is_none)) {
        return;
    }
    let members = sources.accounts.members().and_then(|members| {
        if members.iter().any(|member| member.admin) {
            let kept = members.into_iter().filter(|member| member.id != LEFT_OUT);
            Ok(kept.collect::<Vec<_>>())
        } else {
            Err("no Account belongs to jellynas_admins".into())
        }
    });
    let members = match members {
        Ok(members) => members,
        Err(error) => {
            println!("Credit: nothing shared nor charged, cannot read the Accounts: {error}");
            if started {
                state.credit.next_at = slot(&state.credit, now) + PERIOD;
            }
            return;
        }
    };
    let at = slot(&state.credit, now);
    let mut done = Pass {
        at,
        ..Pass::default()
    };
    if started {
        charge(&mut state.credit, sources, &members, &mut done);
    } else {
        state.credit.started_at = now;
        state.credit.downloaded = torrents
            .values()
            .map(|t| (t.hash.clone(), (t.added_on, t.downloaded)))
            .collect();
    }
    let credit = &mut state.credit;
    enrol(credit, &members);
    match sources.viewing.hours(now) {
        Ok(hours) => credit.hours = Some(hours),
        Err(error) => println!("Credit: the Weights stay as they were: {error}"),
    }
    share(credit, &settings.sites, accounts, &mut done);
    credit.next_at = at + PERIOD;
    credit.passes.push(done);
    credit.passes.retain(|pass| pass.at > at - KEPT);
}

pub fn hand(credit: &mut Credit, id: &str) -> f64 {
    if let Some(given) = credit.handed.get(id) {
        return *given;
    }
    let held = credit.credits.get_mut(id).map(std::mem::take);
    let given = held.unwrap_or_default().max(0.0);
    credit.admin_credit += given;
    credit.handed.insert(id.into(), given);
    given
}

pub fn take_back(credit: &mut Credit, id: &str) -> f64 {
    let Some(given) = credit.handed.remove(id) else {
        return 0.0;
    };
    credit.admin_credit -= given;
    *credit.credits.entry(id.into()).or_default() += given;
    given
}

fn enrol(credit: &mut Credit, members: &[Member]) {
    credit.admin = members
        .iter()
        .find(|member| member.admin)
        .map(|member| member.name.clone())
        .unwrap_or_default();
    credit.members = members
        .iter()
        .filter(|member| !member.admin)
        .map(|member| (member.id.clone(), member.name.clone()))
        .collect();
    for id in credit.members.keys() {
        credit.credits.entry(id.clone()).or_default();
    }
}

fn share(credit: &mut Credit, sites: &[Site], accounts: &[Option<Account>], done: &mut Pass) {
    let (mut pool, mut grown) = (0.0, 0.0);
    for (site, account) in sites.iter().zip(accounts) {
        let Some(account) = account else {
            println!(
                "Credit: the profile of {} cannot be read, its upload waits for the next pass",
                site.display
            );
            continue;
        };
        let before = credit.uploaded.get(&site.name).copied();
        let growth = (account.uploaded - before.unwrap_or_default()).max(0) as f64;
        grown += growth;
        pool += growth * (1.0 - admin_share(ratio_of(account), site.floor));
        let highest = account.uploaded.max(before.unwrap_or_default());
        credit.uploaded.insert(site.name.clone(), highest);
    }
    let read = || accounts.iter().flatten();
    let downloaded: i64 = read().map(|account| account.downloaded).sum();
    if downloaded > 0 {
        let uploaded: i64 = read().map(|account| account.uploaded).sum();
        credit.ratio = Some(uploaded as f64 / downloaded as f64);
    }
    let weights: BTreeMap<String, f64> = credit
        .members
        .keys()
        .map(|id| (id.clone(), weight(credit.hours.as_ref(), id)))
        .collect();
    let total: f64 = weights.values().sum();
    if pool <= 0.0 || total <= 0.0 {
        done.kept = grown;
        let why = if grown <= 0.0 {
            "the trackers count no new upload"
        } else if total <= 0.0 {
            "no Account has a Weight"
        } else {
            "every Account ratio is under its floor"
        };
        println!("Credit: nothing shared, {why}");
        return;
    }
    done.shared = pool;
    done.kept = grown - pool;
    for (id, weight) in weights {
        let earned = pool * weight / total;
        *credit.credits.entry(id.clone()).or_default() += earned;
        done.earned.insert(id, earned);
    }
    println!(
        "Credit: shared {:.2} GB of the {:.2} GB uploaded",
        gigabytes(pool),
        gigabytes(grown)
    );
}

fn count(state: &mut State, settings: &Settings, torrents: &Torrents) {
    for t in torrents.values() {
        let current = (t.added_on, t.downloaded);
        let growth = match state.credit.downloaded.insert(t.hash.clone(), current) {
            Some((added_on, before)) if added_on == t.added_on && t.downloaded >= before => {
                t.downloaded - before
            }
            None if (t.added_on as f64) < state.credit.started_at => 0,
            _ => t.downloaded,
        };
        let origin = origin_of(t).filter(|origin| ["radarr", "sonarr"].contains(origin));
        if let Some(origin) = origin
            && growth > 0
            && on_site(state, settings, t)
        {
            let waiting = state.credit.waiting.entry(t.hash.clone()).or_default();
            waiting.0 = origin.into();
            waiting.1 += growth;
        }
    }
}

fn charge(credit: &mut Credit, sources: &Sources, members: &[Member], done: &mut Pass) {
    if credit.waiting.is_empty() {
        println!("Credit: nothing charged, the Library downloaded nothing");
        return;
    }
    let asked: Vec<(String, String)> = credit
        .waiting
        .iter()
        .map(|(hash, (origin, _))| (hash.clone(), origin.clone()))
        .collect();
    let grabs = match sources.requesters.grabs(&asked) {
        Ok(grabs) => grabs,
        Err(error) => {
            println!("Credit: nothing charged until the next pass: {error}");
            return;
        }
    };
    for (hash, (_, growth)) in std::mem::take(&mut credit.waiting) {
        let Some(id) = grabs
            .get(&hash)
            .filter(|grab| !grab.free)
            .and_then(|grab| grab.requester.as_ref())
        else {
            continue;
        };
        let member = members.iter().find(|member| member.id == *id);
        if member.is_some_and(|member| member.admin)
            || (member.is_none() && !credit.credits.contains_key(id))
        {
            continue;
        }
        *credit.credits.entry(id.clone()).or_default() -= growth as f64;
        *credit.spent.entry(id.clone()).or_default() += growth as f64;
        *done.spent.entry(id.clone()).or_default() += growth as f64;
    }
    if done.spent.is_empty() {
        println!(
            "Credit: nothing charged, the downloads are free, of the Admin or without a Request"
        );
    }
}

pub fn board(credit: &Credit) -> Value {
    let Some(last) = credit.passes.last() else {
        return Value::Null;
    };
    let day: Vec<&Pass> = credit
        .passes
        .iter()
        .filter(|pass| pass.at > last.at - DAY)
        .collect();
    let over = |figure: &dyn Fn(&Pass) -> f64| gigabytes(day.iter().map(|pass| figure(pass)).sum());
    let of = |found: &BTreeMap<String, f64>, id: &str| found.get(id).copied().unwrap_or_default();
    let hours = credit.hours.as_ref();
    let total: f64 = credit.members.keys().map(|id| weight(hours, id)).sum();
    let sum = |figure: fn(&Pass) -> f64| day.iter().map(|pass| figure(pass)).sum::<f64>();
    let (kept, shared) = (sum(|pass| pass.kept), sum(|pass| pass.shared));
    let admin_part =
        (kept + shared > 0.0).then(|| (1000.0 * kept / (kept + shared)).round() / 1000.0);
    let mut lines: Vec<(f64, f64, Value)> = credit
        .members
        .iter()
        .map(|(id, name)| {
            let weight = weight(hours, id);
            let held = of(&credit.credits, id);
            let spent = of(&credit.spent, id);
            let line = json!({
                "account": id,
                "name": name,
                "hours": hours.map(|hours| (of(hours, id) * 10.0).round() / 10.0),
                "weight": weight,
                "part": if total > 0.0 { weight / total } else { 0.0 },
                "credit_gb": gigabytes(held),
                "earned_gb": gigabytes(held + spent),
                "spent_gb": gigabytes(spent),
                "earned_day_gb": over(&|pass| of(&pass.earned, id)),
                "spent_day_gb": over(&|pass| of(&pass.spent, id)),
            });
            let watched = hours.map_or(0.0, |hours| of(hours, id));
            (watched, held, line)
        })
        .collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));
    json!({
        "passed_at": timestamp_text(last.at),
        "next_at": timestamp_text(credit.next_at),
        "ratio": credit.ratio.map(|ratio| (ratio * 100.0).round() / 100.0),
        "admin_share": admin_part,
        "shared_day_gb": over(&|pass| pass.shared),
        "admin": {
            "name": credit.admin,
            "earned_day_gb": over(&|pass| pass.kept),
            "credit_gb": gigabytes(credit.admin_credit),
        },
        "accounts": lines.into_iter().map(|(_, _, line)| line).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::farm::fakes::{
        ANNOUNCE, FakeDisk, FakeProwlarr, FakeQbt, FakeTracker, settings, torrent,
    };
    use crate::sources::Grab;
    use crate::sources::fakes::{FakeAccounts, FakeRequesters};
    use crate::state::{Controls, GB};
    use crate::viewing::fakes::FakeViewing;

    const START: f64 = 1_800_000_000.0;

    struct Nas {
        qbt: FakeQbt,
        accounts: FakeAccounts,
        requesters: FakeRequesters,
        viewing: FakeViewing,
        controls: Controls,
        state: State,
        _folder: tempfile::TempDir,
    }

    impl Nas {
        fn new(ids: &[&str]) -> Nas {
            let folder = tempfile::tempdir().unwrap();
            Nas {
                qbt: FakeQbt::default(),
                accounts: FakeAccounts::new(ids),
                requesters: FakeRequesters::default(),
                viewing: FakeViewing::default(),
                controls: Controls::load(&folder.path().join("controls.json"), &settings()),
                state: State::default(),
                _folder: folder,
            }
        }

        fn run(&mut self, hours: f64, account: Option<(f64, f64)>) -> Value {
            let gb = |size: f64| (size * GB) as i64;
            let tracker = FakeTracker {
                account: account.map(|(up, down)| Account {
                    uploaded: gb(up),
                    downloaded: gb(down),
                    ..Account::default()
                }),
            };
            let settings = settings();
            crate::run_once(
                &self.qbt,
                &FakeProwlarr::default(),
                &[],
                &[&tracker],
                &FakeDisk::default(),
                Some(&Sources {
                    accounts: &self.accounts,
                    requesters: &self.requesters,
                    viewing: &self.viewing,
                }),
                &settings,
                &self.controls.snapshot(),
                &mut self.state,
                START + hours * 3600.0,
            )
            .unwrap()["credit"]
                .clone()
        }

        fn add(&self, hash: &str, category: &str, gb: f64, added: f64) {
            let mut t = torrent(hash, category);
            t.tracker = ANNOUNCE.into();
            t.downloaded = (gb * GB) as i64;
            t.added_on = (START + added * 3600.0) as i64;
            let mut torrents = self.qbt.torrents.borrow_mut();
            torrents.retain(|known| known.hash != hash);
            torrents.push(t);
        }

        fn requested(&mut self, hash: &str, requester: Option<&str>, free: bool) {
            let grab = Grab {
                requester: requester.map(str::to_string),
                free,
            };
            self.requesters.grabs.insert(hash.into(), grab);
        }
    }

    fn line<'a>(board: &'a Value, account: &str) -> &'a Value {
        let mut lines = board["accounts"].as_array().unwrap().iter();
        lines.find(|line| line["account"] == account).unwrap()
    }

    fn held(board: &Value, account: &str) -> f64 {
        line(board, account)["credit_gb"].as_f64().unwrap()
    }

    #[test]
    fn the_admin_keeps_the_whole_upload_under_the_floor_and_half_above() {
        for (ratio, share) in [(0.5, 1.0), (1.2, 1.0), (1.99, 1.0), (2.0, 0.5), (9.0, 0.5)] {
            assert_eq!(share, admin_share(ratio, 2.0), "{ratio}");
        }
    }

    #[test]
    fn the_first_pass_shares_the_whole_upload_once() {
        for (uploaded, shared) in [(90.0, 0.0), (190.0, 0.0), (200.0, 100.0), (300.0, 150.0)] {
            let mut nas = Nas::new(&["boss", "a"]);
            let board = nas.run(0.0, Some((uploaded, 100.0)));
            assert_eq!(shared, held(&board, "a"), "{uploaded}");
            assert_eq!(uploaded - shared, board["admin"]["earned_day_gb"]);
            assert_eq!(shared, held(&nas.run(8.0, Some((uploaded, 100.0))), "a"));
        }
    }

    #[test]
    fn each_pass_shares_the_growth_by_the_weights_every_8_hours() {
        let mut nas = Nas::new(&["boss", "otto", "renee", "a", "test"]);
        nas.viewing
            .set(&[("otto", 15.0), ("renee", 44.7), ("a", 10.0)]);
        nas.run(0.0, Some((0.0, 100.0)));
        assert_eq!(0.0, held(&nas.run(7.9, Some((200.0, 100.0))), "a"));
        let board = nas.run(8.1, Some((290.0, 100.0)));
        assert_eq!(48.33, held(&board, "otto"));
        assert_eq!(64.44, held(&board, "renee"));
        assert_eq!(32.22, held(&board, "a"));
        assert_eq!(3, board["accounts"].as_array().unwrap().len());
        assert_eq!(145.0, board["shared_day_gb"]);
        assert_eq!(0.5, board["admin_share"]);
        assert_eq!(2.9, board["ratio"]);
        assert_eq!("BOSS", board["admin"]["name"]);
        assert_eq!(timestamp_text(START + 8.0 * 3600.0), board["passed_at"]);
        assert_eq!(timestamp_text(START + 16.0 * 3600.0), board["next_at"]);
        assert_eq!("renee", board["accounts"][0]["account"]);
    }

    #[test]
    fn a_weight_follows_the_hours_watched_up_to_two() {
        let hours: Hours = [("a", 5.0), ("b", 20.0), ("c", 44.7), ("d", 0.0)]
            .map(|(id, hours)| (id.to_string(), hours))
            .into();
        let of = |id| weight(Some(&hours), id);
        assert_eq!([0.5, 2.0, 2.0, 0.0], ["a", "b", "c", "d"].map(of));
        assert_eq!(0.0, of("newcomer"));
        assert_eq!(1.0, weight(None, "a"));
    }

    #[test]
    fn the_board_goes_from_the_most_hours_to_the_least_then_by_credit() {
        let mut nas = Nas::new(&["boss", "a", "b", "c", "d"]);
        nas.viewing.set(&[("a", 1.0), ("b", 44.7), ("c", 23.6)]);
        nas.run(0.0, Some((200.0, 100.0)));
        nas.state.credit.credits.insert("a".into(), 900.0 * GB);
        let order = |nas: &Nas| -> Vec<String> {
            let board = board(&nas.state.credit);
            let lines = board["accounts"].as_array().unwrap().iter();
            lines
                .map(|line| line["account"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(vec!["b", "c", "a", "d"], order(&nas));
        nas.state.credit.hours = None;
        assert_eq!("a", order(&nas)[0]);
    }

    #[test]
    fn the_last_hours_stay_while_jellyfin_is_down() {
        let mut nas = Nas::new(&["boss", "a", "b"]);
        nas.viewing.set(&[("a", 12.34)]);
        nas.run(0.0, Some((200.0, 100.0)));
        *nas.viewing.0.borrow_mut() = None;
        let board = nas.run(8.0, Some((220.0, 100.0)));
        assert_eq!(110.0, held(&board, "a"));
        assert_eq!(0.0, held(&board, "b"));
        assert_eq!(12.3, line(&board, "a")["hours"]);
    }

    #[test]
    fn an_unread_profile_keeps_its_upload_for_the_next_pass() {
        let mut nas = Nas::new(&["boss", "a"]);
        assert_eq!(Value::Null, nas.run(0.0, None));
        nas.run(1.0, Some((200.0, 100.0)));
        assert_eq!(100.0, held(&nas.run(9.0, None), "a"));
        assert_eq!(100.0, held(&nas.run(17.0, Some((190.0, 95.0))), "a"));
        assert_eq!(100.0, held(&nas.run(25.0, Some((200.0, 95.0))), "a"));
        assert_eq!(105.0, held(&nas.run(33.0, Some((210.0, 95.0))), "a"));
    }

    #[test]
    fn unread_accounts_lose_no_upload() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.run(0.0, Some((200.0, 100.0)));
        *nas.accounts.0.borrow_mut() = None;
        assert_eq!(100.0, held(&nas.run(8.0, Some((210.0, 100.0))), "a"));
        nas.accounts.set(&["a"]);
        assert_eq!(100.0, held(&nas.run(8.5, Some((210.0, 100.0))), "a"));
        assert_eq!(100.0, held(&nas.run(16.0, Some((210.0, 100.0))), "a"));
        nas.accounts.set(&["boss", "a"]);
        assert_eq!(110.0, held(&nas.run(24.0, Some((220.0, 100.0))), "a"));
    }

    #[test]
    fn new_hours_apply_from_the_next_pass_only() {
        let mut nas = Nas::new(&["boss", "a", "b"]);
        nas.run(0.0, Some((200.0, 100.0)));
        nas.viewing.set(&[("a", 15.0), ("b", 5.0)]);
        let board = nas.run(1.0, Some((200.0, 100.0)));
        assert_eq!(50.0, held(&board, "a"));
        assert_eq!(Value::Null, line(&board, "a")["hours"]);
        let board = nas.run(8.0, Some((216.0, 100.0)));
        assert_eq!(56.0, held(&board, "a"));
        assert_eq!(52.0, held(&board, "b"));
        assert_eq!(0.75, line(&board, "a")["part"]);
    }

    #[test]
    fn an_account_joins_at_zero_and_finds_its_credit_when_it_comes_back() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.run(0.0, Some((200.0, 100.0)));
        nas.accounts.set(&["boss", "b"]);
        let board = nas.run(8.0, Some((210.0, 100.0)));
        assert_eq!(1, board["accounts"].as_array().unwrap().len());
        assert_eq!(5.0, held(&board, "b"));
        nas.accounts.set(&["boss", "a", "b"]);
        assert_eq!(100.0, held(&nas.run(16.0, Some((210.0, 100.0))), "a"));
    }

    #[test]
    fn a_request_is_charged_to_its_requester_down_below_zero() {
        let mut nas = Nas::new(&["boss", "a", "b"]);
        nas.add("old", "movies", 50.0, -9.0);
        for hash in ["old", "new", "farm"] {
            nas.requested(hash, Some("a"), false);
        }
        nas.requested("free", Some("a"), true);
        nas.requested("boss", Some("boss"), false);
        nas.requested("none", None, false);
        nas.run(0.0, Some((0.0, 100.0)));
        nas.add("old", "movies", 51.0, -9.0);
        nas.add("new", "shows", 4.0, 1.0);
        nas.add("farm", "farm", 70.0, 1.0);
        nas.add("late", "shows", 70.0, -2.0);
        for hash in ["free", "boss", "none", "unknown"] {
            nas.add(hash, "shows", 70.0, 1.0);
        }
        let mut public = torrent("public", "movies");
        public.downloaded = GB as i64;
        public.added_on = START as i64 + 60;
        nas.qbt.torrents.borrow_mut().push(public);
        nas.requested("public", Some("a"), false);
        let board = nas.run(8.0, Some((0.0, 100.0)));
        assert_eq!(-5.0, held(&board, "a"));
        assert_eq!(5.0, line(&board, "a")["spent_day_gb"]);
        assert_eq!(0.0, held(&board, "b"));
        let board = nas.run(16.0, Some((0.0, 100.0)));
        assert_eq!(-5.0, held(&board, "a"));
        let board = nas.run(32.0, Some((0.0, 100.0)));
        assert_eq!(0.0, line(&board, "a")["spent_day_gb"]);
        assert_eq!(5.0, line(&board, "a")["spent_gb"]);
        assert_eq!(0.0, line(&board, "a")["earned_gb"]);
    }

    #[test]
    fn unread_requests_are_charged_at_the_next_pass() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.run(0.0, Some((0.0, 100.0)));
        nas.add("new", "shows", 4.0, 1.0);
        nas.requested("new", Some("a"), false);
        nas.requesters.down.set(true);
        assert_eq!(0.0, held(&nas.run(8.0, Some((0.0, 100.0))), "a"));
        nas.requesters.down.set(false);
        assert_eq!(-4.0, held(&nas.run(16.0, Some((0.0, 100.0))), "a"));
    }

    #[test]
    fn a_torrent_removed_taken_again_or_let_go_between_two_passes_is_charged() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.requested("new", Some("a"), false);
        nas.run(0.0, Some((0.0, 100.0)));
        nas.add("new", "movies", 4.0, 1.0);
        nas.run(2.0, Some((0.0, 100.0)));
        nas.add("new", "movies", 4.0, 3.0);
        nas.run(4.0, Some((0.0, 100.0)));
        nas.add("new", "farm", 4.0, 3.0);
        nas.run(5.0, Some((0.0, 100.0)));
        nas.qbt.torrents.borrow_mut().clear();
        assert_eq!(-8.0, held(&nas.run(8.0, Some((0.0, 100.0))), "a"));
    }

    #[test]
    fn a_late_pass_keeps_the_hours_of_the_passes() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.run(0.0, Some((200.0, 100.0)));
        let board = nas.run(30.0, Some((200.0, 100.0)));
        assert_eq!(timestamp_text(START + 24.0 * 3600.0), board["passed_at"]);
        assert_eq!(timestamp_text(START + 32.0 * 3600.0), board["next_at"]);
    }

    #[test]
    fn a_disabled_account_hands_its_positive_credit_to_the_admin_once() {
        let mut credit = Credit::default();
        credit.credits.insert("a".into(), 30.0 * GB);
        assert_eq!(30.0 * GB, hand(&mut credit, "a"));
        assert_eq!(30.0 * GB, hand(&mut credit, "a"));
        assert_eq!(30.0 * GB, credit.admin_credit);
        assert_eq!(0.0, credit.credits["a"]);
    }

    #[test]
    fn a_disabled_account_in_debt_starts_again_at_zero() {
        let mut credit = Credit::default();
        credit.credits.insert("a".into(), -5.0 * GB);
        assert_eq!(0.0, hand(&mut credit, "a"));
        assert_eq!(0.0, credit.admin_credit);
        assert_eq!(0.0, credit.credits["a"]);
        assert_eq!(0.0, take_back(&mut credit, "a"));
        assert_eq!(0.0, credit.credits["a"]);
    }

    #[test]
    fn an_account_enabled_again_takes_back_what_it_handed_once() {
        let mut credit = Credit::default();
        credit.credits.insert("a".into(), 30.0 * GB);
        hand(&mut credit, "a");
        *credit.credits.get_mut("a").unwrap() -= 2.0 * GB;
        assert_eq!(30.0 * GB, take_back(&mut credit, "a"));
        assert_eq!(0.0, take_back(&mut credit, "a"));
        assert_eq!(28.0 * GB, credit.credits["a"]);
        assert_eq!(0.0, credit.admin_credit);
    }

    #[test]
    fn an_account_never_handed_takes_nothing_back() {
        let mut credit = Credit::default();
        credit.credits.insert("a".into(), 4.0 * GB);
        assert_eq!(0.0, take_back(&mut credit, "a"));
        assert_eq!(4.0 * GB, credit.credits["a"]);
    }

    #[test]
    fn the_board_shows_the_credit_of_the_admin() {
        let mut nas = Nas::new(&["boss", "a"]);
        nas.run(0.0, Some((200.0, 100.0)));
        hand(&mut nas.state.credit, "a");
        let board = nas.run(8.0, Some((200.0, 100.0)));
        assert_eq!(100.0, board["admin"]["credit_gb"]);
        assert_eq!(0.0, held(&board, "a"));
    }

    #[test]
    fn every_tracker_shares_its_upload_at_its_own_ratio() {
        let gb = |up: f64, down: f64| {
            Some(Account {
                uploaded: (up * GB) as i64,
                downloaded: (down * GB) as i64,
                ..Account::default()
            })
        };
        let sites = ["alpha", "beta", "gamma"].map(crate::state::fakes::site);
        let mut credit = Credit::default();
        credit.members.insert("a".into(), "A".into());
        let mut pass = |accounts: &[Option<Account>]| {
            share(&mut credit, &sites, accounts, &mut Pass::default());
            gigabytes(credit.credits["a"])
        };
        let first = [gb(200.0, 100.0), gb(50.0, 100.0), None];
        assert_eq!(100.0, pass(&first));
        let late = [gb(210.0, 100.0), gb(60.0, 100.0), gb(200.0, 100.0)];
        assert_eq!(205.0, pass(&late));
        assert_eq!(205.0, pass(&late));
    }
}
