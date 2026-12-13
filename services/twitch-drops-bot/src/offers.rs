use crate::channel::Channel;
use crate::message::{self, Game};
use crate::miner::{Miner, key};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Choice {
    Pending,
    Mined,
    Masked,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub enum Trial {
    Due,
    Running,
    #[default]
    Over,
}

#[derive(Deserialize, Serialize)]
pub struct Offer {
    pub name: String,
    pub choice: Choice,
    #[serde(default)]
    pub trial: Trial,
    pub until: i64,
    pub embed: Value,
    pub message: Option<String>,
    pub shown: Option<Value>,
}

#[derive(Default, Deserialize, Serialize)]
struct State {
    offers: BTreeMap<String, Offer>,
}

pub struct Offers {
    miner: Miner,
    channel: Channel,
    path: PathBuf,
    state: State,
}

fn read(path: &Path) -> Result<State, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map_err(|error| format!("Cannot read {}: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(error) => Err(format!("Cannot read {}: {error}", path.display())),
    }
}

pub fn masked(path: &Path) -> Result<Vec<String>, String> {
    let offers = read(path)?.offers.into_iter();
    Ok(offers
        .filter(|(_, offer)| offer.choice == Choice::Masked)
        .map(|(key, _)| key)
        .collect())
}

impl Offers {
    pub fn open(miner: Miner, channel: Channel, path: PathBuf) -> Result<Offers, String> {
        let state = read(&path)?;
        let offers = Offers {
            miner,
            channel,
            path,
            state,
        };
        offers.save()?;
        Ok(offers)
    }

    fn save(&self) -> Result<(), String> {
        let fail = |error: io::Error| format!("Cannot write {}: {error}", self.path.display());
        let text = serde_json::to_string_pretty(&self.state).map_err(|error| error.to_string())?;
        let temporary = self.path.with_extension("tmp");
        fs::write(&temporary, text).map_err(fail)?;
        fs::rename(&temporary, &self.path).map_err(fail)
    }

    fn follow(&mut self, listed: &BTreeSet<String>) {
        for (key, offer) in &mut self.state.offers {
            let running = offer.trial == Trial::Running;
            if listed.contains(key) {
                if !running {
                    offer.choice = Choice::Mined;
                    offer.trial = Trial::Over;
                }
            } else if running || offer.choice == Choice::Mined {
                offer.choice = Choice::Pending;
                offer.trial = Trial::Over;
            }
        }
    }

    fn try_new(&mut self) -> Result<(), String> {
        let due = |offer: &&mut Offer| offer.trial == Trial::Due;
        let offers = &mut self.state.offers;
        let games: Vec<String> = offers
            .values_mut()
            .filter(due)
            .map(|offer| offer.name.clone())
            .collect();
        if games.is_empty() {
            return Ok(());
        }
        self.miner.first(&games)?;
        for offer in offers.values_mut().filter(due) {
            offer.trial = Trial::Running;
        }
        self.save()
    }

    fn take(
        &mut self,
        key: &str,
        game: Game,
        listed: bool,
        trial: Trial,
        now: i64,
    ) -> Result<(), String> {
        let Some(offer) = self.state.offers.get_mut(key) else {
            if !listed {
                let offer = Offer {
                    name: game.name,
                    choice: Choice::Pending,
                    trial,
                    until: game.until,
                    embed: game.embed,
                    message: None,
                    shown: None,
                };
                self.state.offers.insert(key.into(), offer);
            }
            return Ok(());
        };
        offer.embed = game.embed;
        if offer.choice != Choice::Pending {
            return Ok(());
        }
        if offer.until <= now
            && let Some(message) = &offer.message
        {
            self.channel.delete(message)?;
            offer.message = None;
            offer.shown = None;
        }
        offer.until = game.until;
        Ok(())
    }

    fn show(&mut self, key: &str, now: i64) -> Result<(), String> {
        let Some(offer) = self.state.offers.get_mut(key) else {
            return Ok(());
        };
        if offer.choice != Choice::Pending {
            let Some(message) = &offer.message else {
                return Ok(());
            };
            self.channel.delete(message)?;
            offer.message = None;
            offer.shown = None;
            return self.save();
        }
        let body = message::body(&offer.embed, offer.trial == Trial::Running);
        if offer.message.is_some() && offer.shown.as_ref() == Some(&body) {
            return Ok(());
        }
        if let Some(message) = &offer.message
            && !self.channel.edit(message, &body)?
        {
            offer.message = None;
        }
        if offer.message.is_none() && offer.until > now {
            offer.message = Some(self.channel.post(&body)?);
        }
        offer.shown = offer.message.is_some().then_some(body);
        self.save()
    }

    pub fn refresh(&mut self, now: i64) -> Result<usize, String> {
        let settings = self.miner.settings()?;
        let listed = settings.listed.iter().map(|name| key(name)).collect();
        let games = message::games(self.miner.campaigns()?, now)?;
        self.follow(&listed);
        let trial = if self.state.offers.is_empty() {
            Trial::Over
        } else {
            Trial::Due
        };
        let mut errors = Vec::new();
        for (key, game) in games {
            let listed = listed.contains(&key);
            errors.extend(self.take(&key, game, listed, trial, now).err());
        }
        self.save()?;
        errors.extend(self.try_new().err());
        let keys: Vec<String> = self.state.offers.keys().cloned().collect();
        for key in &keys {
            errors.extend(self.show(key, now).err());
        }
        if let Some(error) = errors.into_iter().next() {
            return Err(error);
        }
        Ok(keys.len())
    }

    pub fn press(&mut self, message: &str, choice: Choice, now: i64) -> Result<(), String> {
        let (key, offer) = self
            .state
            .offers
            .iter_mut()
            .find(|(_, offer)| offer.message.as_deref() == Some(message))
            .ok_or("this message offers no game any more")?;
        let key = key.clone();
        match choice {
            Choice::Mined => self.miner.last(&offer.name)?,
            Choice::Masked => self.miner.remove(&offer.name)?,
            Choice::Pending => {}
        }
        offer.choice = choice;
        offer.trial = Trial::Over;
        self.save()?;
        self.show(&key, now)
    }
}
