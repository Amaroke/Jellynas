use serenity::all::{
    ChannelId, EditWebhookMessage, ExecuteWebhook, Http, Message as Posted, MessageFlags,
    MessageId, MessagePagination, WebhookId,
};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

const QUIET: Duration = Duration::from_secs(3);
const RETRY: Duration = Duration::from_secs(60);
const PAGE: u8 = 100;
const PAGES: usize = 10;

pub const TEXT: &str = "\
# 🎵 Le Music bot
Il joue la musique d'Aurral dans ton salon vocal, et va chercher sur YouTube ce qu'Aurral n'a pas.
Il faut le rôle **MusicDJ** pour le commander. Rejoins un salon vocal, puis tape une commande.

**Lancer de la musique**
`/play` toute la musique en aléatoire, sans fin
`/play <recherche>` cherche un titre, un artiste, un album ou une playlist, et te laisse choisir
`/play <lien>` n'importe quel lien YouTube, Spotify, Deezer ou Aurral
`/artist <recherche>` les titres d'un artiste, dans le désordre
`/album <recherche>` un album, dans l'ordre
`/playlist <recherche>` une playlist ou un flow d'Aurral, dans l'ordre
Ces trois commandes prennent aussi un lien du même type.
Les résultats s'affichent pendant que tu tapes. Ce que tu ajoutes passe avant l'aléatoire.

**Pendant l'écoute**
`/pause` met en pause ou reprend
`/skip` passe au titre suivant
`/stop` vide la file, arrête tout et quitte le salon
`/volume <0-100>` règle le volume
`/queue` montre la file d'attente
Les boutons **Pause**, **Skip** et **Stop** sous le titre en cours font la même chose.

-# Il part tout seul après une minute sans personne ou cinq minutes sans musique.";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Message {
    pub id: u64,
    pub webhook: Option<u64>,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    Keep,
    Edit(u64),
    Post,
}

pub fn plan(newest_first: &[Message], webhook: u64, fresh: bool) -> (Vec<u64>, Step) {
    let mut ours: Vec<u64> = newest_first
        .iter()
        .filter(|message| message.webhook == Some(webhook))
        .map(|message| message.id)
        .collect();
    let last = newest_first
        .first()
        .filter(|message| message.webhook == Some(webhook));
    let Some(last) = last else {
        return (ours, Step::Post);
    };
    ours.remove(0);
    let step = if fresh {
        Step::Edit(last.id)
    } else {
        Step::Keep
    };
    (ours, step)
}

type Done<T> = Result<T, Box<serenity::Error>>;

pub struct Help {
    id: WebhookId,
    token: String,
    channel: OnceLock<ChannelId>,
    below: Notify,
    held: AtomicBool,
}

impl Help {
    pub fn new(id: &str, token: &str) -> Option<Help> {
        let id = id.parse().ok().filter(|id| *id != 0)?;
        (!token.is_empty()).then(|| Help {
            id: WebhookId::new(id),
            token: token.into(),
            channel: OnceLock::new(),
            below: Notify::new(),
            held: AtomicBool::new(false),
        })
    }

    pub fn channel(&self) -> Option<ChannelId> {
        self.channel.get().copied()
    }

    pub fn hold(&self, held: bool) {
        if self.held.swap(held, Ordering::Relaxed) && !held {
            self.below.notify_one();
        }
    }

    pub fn seen(&self, message: &Posted) {
        if self.channel.get() == Some(&message.channel_id) && message.webhook_id != Some(self.id) {
            self.below.notify_one();
        }
    }

    pub async fn keep(&self, http: &Http) {
        let mut fresh = true;
        loop {
            match self.settle(http, fresh).await {
                Ok(()) => fresh = false,
                Err(error) => {
                    eprintln!("Cannot keep the help message at the bottom: {error}");
                    sleep(RETRY).await;
                    self.below.notify_one();
                }
            }
            loop {
                self.below.notified().await;
                while timeout(QUIET, self.below.notified()).await.is_ok() {}
                if !self.held.load(Ordering::Relaxed) {
                    break;
                }
            }
        }
    }

    async fn history(&self, http: &Http, channel: ChannelId) -> Done<Vec<Message>> {
        let ours = Some(self.id.get());
        let mut found: Vec<Message> = vec![];
        for _ in 0..PAGES {
            let before = found
                .last()
                .map(|last| MessagePagination::Before(MessageId::new(last.id)));
            let page = http.get_messages(channel, before, Some(PAGE)).await?;
            found.extend(page.iter().map(|message| Message {
                id: message.id.get(),
                webhook: message.webhook_id.map(WebhookId::get),
            }));
            if page.len() < PAGE.into() || found.iter().any(|message| message.webhook == ours) {
                break;
            }
        }
        Ok(found)
    }

    async fn settle(&self, http: &Http, fresh: bool) -> Done<()> {
        let webhook = http.get_webhook_with_token(self.id, &self.token).await?;
        let Some(channel) = webhook.channel_id else {
            return Ok(());
        };
        let _ = self.channel.set(channel);
        let history = self.history(http, channel).await?;
        let (old, step) = plan(&history, self.id.get(), fresh);
        for id in old {
            webhook
                .delete_message(http, None, MessageId::new(id))
                .await?;
        }
        match step {
            Step::Keep => {}
            Step::Edit(id) => {
                let edit = EditWebhookMessage::new().content(TEXT);
                webhook.edit_message(http, MessageId::new(id), edit).await?;
            }
            Step::Post => {
                let post = ExecuteWebhook::new()
                    .content(TEXT)
                    .flags(MessageFlags::SUPPRESS_NOTIFICATIONS);
                webhook.execute(http, true, post).await?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP: u64 = 7;

    fn channel(webhooks: &[Option<u64>]) -> Vec<Message> {
        (1..)
            .zip(webhooks)
            .map(|(id, webhook)| Message {
                id,
                webhook: *webhook,
            })
            .collect()
    }

    #[test]
    fn an_empty_channel_gets_the_message() {
        assert_eq!((vec![], Step::Post), plan(&[], HELP, true));
    }

    #[test]
    fn a_message_below_moves_it_to_the_bottom() {
        let found = channel(&[None, Some(8), Some(HELP)]);
        assert_eq!((vec![3], Step::Post), plan(&found, HELP, false));
    }

    #[test]
    fn a_restart_updates_the_text_in_place() {
        let found = channel(&[Some(HELP), None]);
        assert_eq!((vec![], Step::Edit(1)), plan(&found, HELP, true));
        assert_eq!((vec![], Step::Keep), plan(&found, HELP, false));
    }

    #[test]
    fn an_older_copy_is_deleted() {
        let found = channel(&[Some(HELP), None, Some(HELP)]);
        assert_eq!((vec![3], Step::Edit(1)), plan(&found, HELP, true));
    }

    #[test]
    fn the_text_fits_in_a_discord_message() {
        assert!(TEXT.chars().count() <= 2000);
    }
}
