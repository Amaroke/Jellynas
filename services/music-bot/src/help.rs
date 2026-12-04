use serenity::all::{
    ActionRowComponent, ButtonKind, ChannelId, Context, Http, Message as Posted, MessageId,
    MessagePagination, UserId, WebhookId,
};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::timeout;

pub const PAUSE: &str = "music-bot:pause";
const QUIET: Duration = Duration::from_secs(3);
const PAGE: u8 = 100;
const PAGES: usize = 10;

pub const TEXT: &str = "\
`/play` toute la musique en aléatoire, sans fin
`/play <recherche>` un titre, un artiste, un album ou une playlist au choix
`/play <lien>` un lien YouTube, Spotify, Deezer ou Aurral
`/artist <recherche>` les titres d'un artiste, dans le désordre
`/album <recherche>` un album, dans l'ordre
`/playlist <recherche>` une playlist ou un flow d'Aurral, dans l'ordre
`/pause` met en pause ou reprend
`/skip` passe au titre suivant
`/stop` vide la file, arrête tout et quitte le salon
`/volume <0-100>` règle le volume
`/queue` montre la file d'attente";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Panel,
    Webhook,
    Other,
}

pub fn plan(newest_first: &[(u64, Kind)]) -> (Option<u64>, Vec<(u64, Kind)>) {
    let kept = newest_first
        .first()
        .filter(|(_, kind)| *kind == Kind::Panel)
        .map(|(id, _)| *id);
    let old = newest_first
        .iter()
        .filter(|(id, kind)| *kind != Kind::Other && Some(*id) != kept)
        .copied()
        .collect();
    (kept, old)
}

fn is_panel(message: &Posted, me: UserId) -> bool {
    let pauses = |component: &ActionRowComponent| match component {
        ActionRowComponent::Button(button) => {
            matches!(&button.data, ButtonKind::NonLink { custom_id, .. } if custom_id == PAUSE)
        }
        _ => false,
    };
    message.author.id == me
        && message
            .components
            .iter()
            .any(|row| row.components.iter().any(pauses))
}

type Done<T> = Result<T, Box<serenity::Error>>;

pub struct Help {
    id: WebhookId,
    token: String,
    channel: OnceLock<ChannelId>,
    below: Notify,
    last: AtomicU64,
}

impl Help {
    pub fn new(id: &str, token: &str) -> Option<Help> {
        let id = id.parse().ok().filter(|id| *id != 0)?;
        (!token.is_empty()).then(|| Help {
            id: WebhookId::new(id),
            token: token.into(),
            channel: OnceLock::new(),
            below: Notify::new(),
            last: AtomicU64::new(0),
        })
    }

    pub fn channel(&self) -> Option<ChannelId> {
        self.channel.get().copied()
    }

    pub fn seen(&self, message: &Posted) {
        if self.channel.get() == Some(&message.channel_id) {
            self.last.fetch_max(message.id.get(), Ordering::Relaxed);
            self.below.notify_one();
        }
    }

    pub async fn settled(&self) -> u64 {
        self.below.notified().await;
        while timeout(QUIET, self.below.notified()).await.is_ok() {}
        self.last.load(Ordering::Relaxed)
    }

    async fn history(&self, http: &Http, channel: ChannelId, me: UserId) -> Done<Vec<(u64, Kind)>> {
        let mut found: Vec<(u64, Kind)> = vec![];
        for _ in 0..PAGES {
            let before = found
                .last()
                .map(|(id, _)| MessagePagination::Before(MessageId::new(*id)));
            let page = http.get_messages(channel, before, Some(PAGE)).await?;
            found.extend(page.iter().map(|message| {
                let kind = if is_panel(message, me) {
                    Kind::Panel
                } else if message.webhook_id == Some(self.id) {
                    Kind::Webhook
                } else {
                    Kind::Other
                };
                (message.id.get(), kind)
            }));
            if page.len() < PAGE.into() || found.iter().any(|(_, kind)| *kind != Kind::Other) {
                break;
            }
        }
        Ok(found)
    }

    pub async fn find(&self, context: &Context) -> Done<Option<(ChannelId, MessageId)>> {
        let http = &context.http;
        let me = context.cache.current_user().id;
        let webhook = http.get_webhook_with_token(self.id, &self.token).await?;
        let Some(channel) = webhook.channel_id else {
            return Ok(None);
        };
        let (kept, old) = plan(&self.history(http, channel, me).await?);
        for (id, kind) in old {
            let id = MessageId::new(id);
            if kind == Kind::Webhook {
                webhook.delete_message(http, None, id).await?;
            } else {
                http.delete_message(channel, id, None).await?;
            }
        }
        let _ = self.channel.set(channel);
        Ok(kept.map(|id| (channel, MessageId::new(id))))
    }
}

#[cfg(test)]
mod tests {
    use super::Kind::{Other, Panel, Webhook};
    use super::*;

    #[test]
    fn an_empty_channel_holds_no_panel() {
        assert_eq!((None, vec![]), plan(&[]));
    }

    #[test]
    fn a_restart_takes_back_the_panel_at_the_bottom() {
        assert_eq!((Some(3), vec![]), plan(&[(3, Panel), (2, Other)]));
    }

    #[test]
    fn a_panel_with_a_message_below_is_deleted() {
        assert_eq!(
            (None, vec![(2, Panel)]),
            plan(&[(3, Other), (2, Panel), (1, Other)])
        );
    }

    #[test]
    fn the_help_message_of_the_webhook_is_deleted() {
        assert_eq!(
            (Some(3), vec![(2, Webhook), (1, Panel)]),
            plan(&[(3, Panel), (2, Webhook), (1, Panel)])
        );
        assert_eq!((None, vec![(2, Webhook)]), plan(&[(2, Webhook)]));
    }

    #[test]
    fn the_text_fits_in_a_discord_message() {
        assert!(TEXT.chars().count() <= 2000);
    }
}
