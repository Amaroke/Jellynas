use crate::accounts::{self, Account, Directory, PRIVATE_ROOT};
use crate::agenda::{Agenda, Daily, Often};
use crate::api::{Api, Http};
use crate::apps::App;
use crate::{activity, health, hiding, idle, jellyfin, scene, shelver, trash, upgrades};
use common::discord::{self, Channel, Posts};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Instant;

const IDLE_STATE: &str = "/state/idle.json";
const UPGRADES_STATE: &str = "/state/upgrades.json";
const AURRAL_DATABASE: &str = "/sources/aurral/aurral.db";
const AUTHELIA_DATABASE: &str = "/sources/authelia/db.sqlite3";
const RATIO: &str = "http://ratio:8000";

fn day(time: Timestamp) -> Date {
    time.to_zoned_datetime(TimeZone::system()).date()
}

fn activity(apps: &[App]) -> Result<HashMap<String, Date>, String> {
    let missing: Vec<&str> = ["Jellyfin", "Kavita", "Seerr"]
        .into_iter()
        .filter(|name| !apps.iter().any(|app| app.name() == *name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "no API key for {}, its activity would be missed",
            missing.join(", ")
        ));
    }
    let mut found = vec![];
    for app in apps {
        match app {
            App::Jellyfin(api, _) => found.extend(activity::jellyfin(api)?),
            App::Kavita(api, _) => found.extend(activity::kavita(api)?),
            App::Seerr(api) => found.extend(activity::seerr(api)?),
            _ => {}
        }
    }
    found.extend(activity::aurral(Path::new(AURRAL_DATABASE))?);
    found.extend(activity::authelia(Path::new(AUTHELIA_DATABASE))?);
    let mut seen: HashMap<String, Date> = HashMap::new();
    for (name, time) in found {
        let day = day(time);
        seen.entry(name)
            .and_modify(|last| *last = (*last).max(day))
            .or_insert(day);
    }
    Ok(seen)
}

fn idle_accounts(directory: &Directory, apps: &[App], discord: &Http) -> Result<usize, String> {
    let members: Vec<idle::Member> = directory
        .accounts()?
        .into_iter()
        .map(|account| idle::Member {
            created: account.created.map(day),
            id: account.id,
            name: account.name,
            admin: account.admin,
            disabled: account.disabled,
        })
        .collect();
    let seen = activity(apps)?;
    let path = Path::new(IDLE_STATE);
    let mut state = idle::load(path)?;
    idle::save(path, &state)?;
    let world = idle::World {
        directory,
        aurral: apps.iter().find_map(|app| match app {
            App::Aurral(api) => Some(api as &dyn Api),
            _ => None,
        }),
        jellyfin: apps.iter().find_map(|app| match app {
            App::Jellyfin(api, _) => Some(api as &dyn Api),
            _ => None,
        }),
        discord,
        ratio: &Http {
            base: RATIO.into(),
            header: None,
        },
    };
    let today = ZonedDateTime::now().date();
    let outcome = idle::pass(&world, &members, &seen, &mut state, today);
    idle::save(path, &state)?;
    outcome
}

fn private_accounts(directory: &Directory) -> Result<Vec<Account>, String> {
    let accounts = directory.accounts()?;
    if !accounts.iter().any(|account| account.admin) {
        eprintln!("No Account of jellynas_users belongs to jellynas_admins in lldap");
    }
    accounts::shelve(Path::new(PRIVATE_ROOT), &accounts)?;
    Ok(accounts)
}

fn arr_of<'a>(apps: &'a [App], name: &str) -> Option<&'a dyn Api> {
    apps.iter().find_map(|app| match app {
        App::Arr(arr, api, _) if arr.name == name => Some(api as &dyn Api),
        _ => None,
    })
}

fn keep_nyaa(apps: &[App], nyaa_only: bool) -> bool {
    let mut kept = true;
    for app in apps {
        if let Err(error) = app.reserve(nyaa_only) {
            eprintln!("Cannot keep the anime of {} to Nyaa: {error}", app.name());
            kept = false;
        }
    }
    kept
}

fn name_files(named: &mut BTreeMap<String, i64>) {
    for (database, table) in scene::LIBRARIES {
        let database = Path::new(database);
        if !database.exists() {
            continue;
        }
        let after = named.get(table).copied().unwrap_or(0);
        match scene::fix_library(database, table, after) {
            Ok((count, last)) => {
                named.insert(table.into(), last);
                if count > 0 {
                    println!("Named {count} files of {table} after what they hold");
                }
            }
            Err(error) => eprintln!("Cannot name the files of {table}: {error}"),
        }
    }
}

fn news(
    what: &str,
    last: &mut Option<String>,
    outcome: Result<usize, String>,
) -> Option<Result<String, String>> {
    match outcome {
        Ok(changed) => {
            *last = None;
            (changed > 0).then(|| Ok(format!("{what}: made {changed} changes")))
        }
        Err(error) if last.as_ref() == Some(&error) => None,
        Err(error) => {
            *last = Some(error.clone());
            Some(Err(format!("Cannot keep the {what}: {error}")))
        }
    }
}

fn hiding_news(
    last: &mut Option<String>,
    outcome: Result<usize, String>,
) -> Option<Result<String, String>> {
    news("hidden items of Jellyfin", last, outcome)
}

fn tell(news: Option<Result<String, String>>) {
    match news {
        Some(Ok(news)) => println!("{news}"),
        Some(Err(error)) => eprintln!("{error}"),
        None => {}
    }
}

fn keep_hidden(api: Option<&Http>, last: &mut Option<String>) {
    tell(api.and_then(|api| hiding_news(last, hiding::sync(api))));
}

pub struct Trash {
    jellyfin: Http,
    seerr: Http,
    radarr: Option<Http>,
    sonarr: Option<Http>,
    token: Option<String>,
    bot: Option<(String, Channel)>,
    last_bot_error: Option<String>,
}

fn channel_of(webhook: &dyn Api, token: &str) -> Result<Channel, String> {
    webhook.get("")?["channel_id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .map(|id| Channel::new(discord::API, token, id))
        .ok_or("Discord gave no channel for the webhook of Seerr".into())
}

impl Trash {
    fn connect(&mut self, webhook: Option<&Http>) {
        let (Some(webhook), Some(token)) = (webhook, &self.token) else {
            self.bot = None;
            return;
        };
        if self
            .bot
            .as_ref()
            .is_some_and(|(base, _)| *base == webhook.base)
        {
            return;
        }
        match channel_of(webhook, token) {
            Ok(channel) => {
                self.bot = Some((webhook.base.clone(), channel));
                self.last_bot_error = None;
            }
            Err(error) => {
                self.bot = None;
                if self.last_bot_error.as_ref() != Some(&error) {
                    eprintln!("Cannot find the channel of the trash proposals: {error}");
                }
                self.last_bot_error = Some(error);
            }
        }
    }

    fn world<'a>(&'a self, discord: Option<&'a Http>) -> trash::World<'a> {
        trash::World {
            jellyfin: &self.jellyfin,
            seerr: &self.seerr,
            radarr: self.radarr.as_ref().map(|api| api as &dyn Api),
            sonarr: self.sonarr.as_ref().map(|api| api as &dyn Api),
            discord: discord.map(|api| api as &dyn Api),
            bot: self.bot.as_ref().map(|(_, channel)| channel as &dyn Posts),
        }
    }
}

pub fn trash_of(apps: &[App], token: Option<String>) -> Option<Trash> {
    let mut found = Trash {
        jellyfin: apps.iter().find_map(|app| match app {
            App::Jellyfin(api, _) => Some(api.clone()),
            _ => None,
        })?,
        seerr: apps.iter().find_map(|app| match app {
            App::Seerr(api) => Some(api.clone()),
            _ => None,
        })?,
        radarr: None,
        sonarr: None,
        token: token.filter(|token| !token.trim().is_empty()),
        bot: None,
        last_bot_error: None,
    };
    for app in apps {
        if let App::Arr(arr, api, _) = app {
            match arr.name {
                "Radarr" => found.radarr = Some(api.clone()),
                _ => found.sonarr = Some(api.clone()),
            }
        }
    }
    Some(found)
}

pub struct Keeper<'a> {
    pub apps: &'a [App],
    pub directory: Option<Directory>,
    pub nyaa_only: bool,
    pub jellyfin: Option<&'a Http>,
    pub discord: Http,
    pub trash: Option<Trash>,
    pub health: Vec<(health::Watch, &'a Http, Http)>,
    pub agenda: Agenda,
    pub last_hiding_error: Option<String>,
    pub last_trash_error: Option<String>,
}

impl Keeper<'_> {
    fn tend_files(&mut self) {
        let path = Path::new(UPGRADES_STATE);
        let mut book = upgrades::load(path);
        name_files(&mut book.named);
        if let Some(sonarr) = arr_of(self.apps, "Sonarr") {
            match upgrades::clear(sonarr) {
                Ok(0) => {}
                Ok(count) => println!("Took {count} imported episodes off the queue of Sonarr"),
                Err(error) => eprintln!("Cannot clear the queue of Sonarr: {error}"),
            }
        }
        let reserved = keep_nyaa(self.apps, self.nyaa_only);
        if let Some(sonarr) = arr_of(self.apps, "Sonarr")
            && reserved
            && self.agenda.is_turn(Often::Upgrade, Instant::now())
        {
            match upgrades::search(sonarr, &mut book) {
                Ok(Some(done)) => println!("Upgrade: {done}"),
                Ok(None) => {}
                Err(error) => eprintln!("Cannot search an Upgrade: {error}"),
            }
            self.agenda.took_turn(Often::Upgrade, Instant::now());
        }
        if let Err(error) = upgrades::save(path, &book) {
            eprintln!("Cannot save the Upgrades: {error}");
        }
    }

    pub fn pass(&mut self) -> (bool, Option<Vec<Account>>) {
        let mut failed = false;
        let today = ZonedDateTime::now();
        if let Some(directory) = &self.directory
            && self.agenda.is_due(Daily::Idle, &today)
        {
            match idle_accounts(directory, self.apps, &self.discord) {
                Ok(_) => self.agenda.did(Daily::Idle, &today),
                Err(error) => eprintln!("Cannot keep the idle Accounts: {error}"),
            }
        }
        let accounts = match &self.directory {
            Some(directory) => match private_accounts(directory) {
                Ok(accounts) => Some(accounts),
                Err(error) => {
                    eprintln!("Cannot prepare the private libraries: {error}");
                    failed = true;
                    None
                }
            },
            None => Some(vec![]),
        };
        for app in self.apps {
            if let Err(error) = app.enforce(accounts.as_deref()) {
                eprintln!("Cannot keep the settings of {}: {error}", app.name());
                failed = true;
            }
        }
        if self.agenda.is_due(Daily::Search, &today) {
            for app in self.apps {
                if let Err(error) = app.search() {
                    eprintln!("Cannot search the missing items of {}: {error}", app.name());
                }
            }
            self.agenda.did(Daily::Search, &today);
        }
        (failed, accounts)
    }

    pub fn turn(&mut self, accounts: Option<&[Account]>) {
        keep_hidden(self.jellyfin, &mut self.last_hiding_error);
        for (watch, api, discord) in &mut self.health {
            watch.tend(*api, discord, Instant::now());
        }
        if self.agenda.is_turn(Often::Shelve, Instant::now()) {
            shelver::shelve();
            self.agenda.took_turn(Often::Shelve, Instant::now());
        }
        if self.agenda.is_turn(Often::Names, Instant::now()) {
            self.tend_files();
            self.agenda.took_turn(Often::Names, Instant::now());
        }
        let now = ZonedDateTime::now();
        if let Some(trash) = &mut self.trash
            && self.agenda.is_turn(Often::Trash, Instant::now())
        {
            let done = trash::channel(&trash.seerr).and_then(|base| {
                let channel = base.map(|base| Http { base, header: None });
                trash.connect(channel.as_ref());
                trash::sync(&trash.world(channel.as_ref()))
            });
            tell(news("trash proposals", &mut self.last_trash_error, done));
            self.agenda.took_turn(Often::Trash, Instant::now());
        }
        if let (Some(api), Some(accounts)) = (self.jellyfin, accounts)
            && self.agenda.is_due(Daily::Tuck, &now)
        {
            match jellyfin::tuck(api, accounts) {
                Ok(_) => self.agenda.did(Daily::Tuck, &now),
                Err(error) => eprintln!("Cannot hide the Private libraries: {error}"),
            }
        }
        if self.agenda.is_due(Daily::Housekeep, &now) {
            for app in self.apps {
                if let Err(error) = app.housekeep() {
                    eprintln!("Cannot start the daily tasks of {}: {error}", app.name());
                }
            }
            self.agenda.did(Daily::Housekeep, &now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::apps;

    fn vars(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    fn secret(api: &Http) -> Option<&str> {
        api.header.as_ref().map(|(_, value)| value.as_str())
    }

    #[test]
    fn the_activity_is_not_read_without_every_app_that_records_it() {
        let found = apps(vars(&[
            ("DOMAIN", "example.org"),
            ("CADDY_HTTPS_PORT", "50000"),
            ("JELLYFIN_API_KEY", "j"),
            ("KAVITA_API_KEY", "k"),
        ]));
        let error = activity(&found).unwrap_err();
        assert!(error.contains("Seerr"), "{error}");
    }

    #[test]
    fn hiding_speaks_only_when_something_changed() {
        let mut last = None;
        assert_eq!(None, hiding_news(&mut last, Ok(0)));
        assert_eq!(
            Some(Ok("hidden items of Jellyfin: made 2 changes".to_string())),
            hiding_news(&mut last, Ok(2))
        );
    }

    #[test]
    fn a_hiding_error_is_told_once_until_it_changes() {
        let mut last = None;
        let told = Some(Err(
            "Cannot keep the hidden items of Jellyfin: down".to_string()
        ));
        assert_eq!(told, hiding_news(&mut last, Err("down".into())));
        assert_eq!(None, hiding_news(&mut last, Err("down".into())));
        assert_eq!(None, hiding_news(&mut last, Ok(0)));
        assert_eq!(told, hiding_news(&mut last, Err("down".into())));
    }

    #[test]
    fn the_trash_needs_jellyfin_and_seerr() {
        let only_jellyfin = vars(&[("DOMAIN", "example.org"), ("JELLYFIN_API_KEY", "j")]);
        assert!(trash_of(&apps(only_jellyfin), None).is_none());
        let every = vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
            ("SEERR_API_KEY", "e"),
            ("RADARR_API_KEY", "r"),
            ("SONARR_API_KEY", "s"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
        ]);
        let found = trash_of(&apps(&every), None).unwrap();
        assert_eq!("https://seerr.example.org:443/api/v1", found.seerr.base);
        assert_eq!(Some("r"), found.radarr.as_ref().and_then(secret));
        assert_eq!(Some("s"), found.sonarr.as_ref().and_then(secret));
    }

    #[test]
    fn the_trash_tells_the_admin_without_radarr_or_sonarr() {
        let some = vars(&[
            ("DOMAIN", "example.org"),
            ("JELLYFIN_API_KEY", "j"),
            ("SEERR_API_KEY", "e"),
            ("DISCORD_ALERTS_WEBHOOK_ID", "1"),
            ("DISCORD_ALERTS_WEBHOOK_TOKEN", "secret"),
        ]);
        let found = trash_of(&apps(&some), None).unwrap();
        assert!(found.radarr.is_none());
    }
}
