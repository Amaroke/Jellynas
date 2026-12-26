use crate::ahead::Ahead;
use crate::aurral::{Aurral, Hit};
use crate::commands;
use crate::help::{Help, PAUSE, TEXT};
use crate::links::Links;
use crate::player::{Player, Source, Track};
use crate::rules::{NICKNAME, activity, cut, should_leave, voice_status};
use crate::status::{Status, summary};
use crate::youtube;
use serenity::all::{
    ActivityData, ButtonStyle, ChannelId, ConnectionStage, Context, CreateActionRow,
    CreateAttachment, CreateButton, CreateEmbed, CreateEmbedAuthor, CreateEmbedFooter,
    CreateMessage, EditAttachments, EditMessage, EventHandler, GuildId, Interaction, Message,
    MessageFlags, MessageId, Ready, ShardStageUpdateEvent, UserId,
};
use serenity::async_trait;
use songbird::events::EventData;
use songbird::events::context_data::DisconnectReason;
use songbird::input::{HttpRequest, Input};
use songbird::tracks::{PlayMode, TrackHandle};
use songbird::{CoreEvent, Event, EventContext, Songbird, TrackEvent};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as Lock, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

const TICK: Duration = Duration::from_secs(15);
const ANNOUNCE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(60);
const FAILURES: u32 = 5;
const VOLUME: f32 = 0.5;
const NOTHING: &str = "Rien n'est en lecture.";
pub const SHUFFLE: &str = "music-bot:shuffle";

pub struct State {
    pub player: Player,
    ahead: Option<Ahead<(Track, Input)>>,
    playing: Option<TrackHandle>,
    paused: bool,
    loading: bool,
    turn: u64,
    failures: u32,
    volume: f32,
    text: Option<ChannelId>,
    alone_since: Option<u64>,
    idle_since: Option<u64>,
    lost_since: Option<u64>,
}

impl State {
    fn new() -> State {
        State {
            player: Player::default(),
            ahead: None,
            playing: None,
            paused: false,
            loading: false,
            turn: 0,
            failures: 0,
            volume: VOLUME,
            text: None,
            alone_since: None,
            idle_since: None,
            lost_since: None,
        }
    }

    pub fn busy(&self) -> bool {
        self.active() || !self.player.queue.is_empty() || self.player.shuffle
    }

    fn active(&self) -> bool {
        self.playing.is_some() || self.loading
    }

    fn drop_track(&mut self) {
        if let Some(handle) = self.playing.take() {
            let _ = handle.stop();
        }
        self.turn += 1;
        self.loading = false;
        self.paused = false;
    }
}

pub struct Menu {
    pub user: UserId,
    pub hits: Vec<Hit>,
}

struct Panel {
    channel: ChannelId,
    message: MessageId,
}

pub struct Bot {
    pub guild: GuildId,
    pub domain: String,
    pub aurral: Arc<Aurral>,
    pub links: Arc<Links>,
    pub state: Mutex<State>,
    pub menus: Mutex<HashMap<String, Menu>>,
    help: Option<Help>,
    status: Arc<Status>,
    songbird: Arc<Songbird>,
    client: reqwest::Client,
    context: Lock<Option<Context>>,
    connected: AtomicBool,
    linked: AtomicBool,
    started: OnceLock<()>,
    voice: Mutex<()>,
    panel: Mutex<Option<Panel>>,
    announced: Mutex<Option<(u64, String)>>,
}

pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|error| Err(error.to_string()))
}

fn buttons(idle: bool, queued: usize) -> Vec<CreateActionRow> {
    let button = |id: &str, label: &str, emoji: char, style| {
        CreateButton::new(id)
            .label(label)
            .emoji(emoji)
            .style(style)
            .disabled(idle)
    };
    vec![CreateActionRow::Buttons(vec![
        button(PAUSE, "Pause", '⏯', ButtonStyle::Secondary),
        button("music-bot:skip", "Suivant", '⏭', ButtonStyle::Primary),
        button("music-bot:stop", "Arrêter", '⏹', ButtonStyle::Danger),
        button(SHUFFLE, "Mélanger", '🔀', ButtonStyle::Secondary).disabled(idle || queued < 2),
    ])]
}

impl Bot {
    pub fn new(
        guild: GuildId,
        domain: String,
        aurral: Aurral,
        help: Option<Help>,
        status: Arc<Status>,
        songbird: Arc<Songbird>,
    ) -> Bot {
        let aurral = Arc::new(aurral);
        Bot {
            guild,
            domain,
            links: Arc::new(Links::new(aurral.clone())),
            aurral,
            state: Mutex::new(State::new()),
            menus: Mutex::default(),
            help,
            status,
            songbird,
            client: reqwest::Client::new(),
            context: Lock::default(),
            connected: AtomicBool::new(false),
            linked: AtomicBool::new(true),
            started: OnceLock::new(),
            voice: Mutex::default(),
            panel: Mutex::default(),
            announced: Mutex::default(),
        }
    }

    fn context(&self) -> Option<Context> {
        self.context.lock().unwrap().clone()
    }

    pub async fn channel(&self) -> Option<u64> {
        let call = self.songbird.get(self.guild)?;
        let channel = call.lock().await.current_channel();
        channel.map(|channel| channel.0.get())
    }

    pub async fn join(self: &Arc<Self>, channel: u64) -> Result<(), String> {
        let _voice = self.voice.lock().await;
        let known = self.songbird.get(self.guild).is_some();
        let joined = self
            .songbird
            .join(self.guild, ChannelId::new(channel))
            .await;
        let call = match joined {
            Ok(call) => call,
            Err(error) => {
                eprintln!("Cannot join the voice channel: {error}");
                let _ = self.songbird.remove(self.guild).await;
                return Err("Le bot musique n'arrive pas à rejoindre ton salon vocal.".into());
            }
        };
        self.linked.store(true, Ordering::Relaxed);
        if known {
            return Ok(());
        }
        let mut call = call.lock().await;
        for event in [
            CoreEvent::DriverConnect,
            CoreEvent::DriverReconnect,
            CoreEvent::DriverDisconnect,
        ] {
            call.add_global_event(event.into(), Linked(self.clone()));
        }
        if let Err(error) = call.deafen(true).await {
            eprintln!("Cannot deafen the music bot: {error}");
        }
        Ok(())
    }

    pub async fn show_in(&self, channel: ChannelId) {
        self.state.lock().await.text = Some(channel);
        self.refresh().await;
    }

    async fn load(&self, mut track: Track) -> Result<(Track, Input), String> {
        if !matches!(track.source, Source::Aurral { .. }) {
            let (aurral, wanted) = (self.aurral.clone(), track.clone());
            match blocking(move || aurral.find(&wanted)).await {
                Ok(Some(found)) => track = found,
                Ok(None) => {}
                Err(error) => eprintln!("{error}"),
            }
        }
        let mut request = HttpRequest::new(self.client.clone(), String::new());
        if let Source::Aurral { id, .. } = &track.source {
            request.request = self.aurral.stream(id)?;
        } else {
            let audio = youtube::audio(&track).await?;
            request.request = audio.url;
            request.content_length = audio.size;
            for (name, value) in audio.headers {
                if let (Ok(name), Ok(value)) = (
                    reqwest::header::HeaderName::try_from(name),
                    reqwest::header::HeaderValue::try_from(value),
                ) {
                    request.headers.insert(name, value);
                }
            }
            track.source = Source::YouTube(audio.id);
        }
        Ok((track, request.into()))
    }

    pub async fn play_next(self: Arc<Self>) {
        loop {
            let Some(call) = self.songbird.get(self.guild) else {
                return;
            };
            let (turn, refill) = {
                let mut state = self.state.lock().await;
                if state.active() {
                    return;
                }
                if state.failures >= FAILURES {
                    eprintln!("Stopped after {FAILURES} tracks in a row failed");
                    state.player.stop();
                    state.failures = 0;
                }
                state.turn += 1;
                state.loading = true;
                (state.turn, state.player.needs_library())
            };
            let library = if refill {
                let aurral = self.aurral.clone();
                Some(blocking(move || aurral.library()).await)
            } else {
                None
            };
            let (track, ahead) = {
                let mut state = self.state.lock().await;
                if state.turn != turn {
                    return;
                }
                match library {
                    Some(Ok(tracks)) => state.player.refill(tracks),
                    Some(Err(error)) => {
                        eprintln!("{error}");
                        state.player.shuffle = false;
                    }
                    None => {}
                }
                let track = state.player.advance();
                state.loading = track.is_some();
                let ahead = state.ahead.take();
                (track, ahead)
            };
            let Some(track) = track else {
                return self.refresh().await;
            };
            let label = track.label();
            let ready = match ahead.filter(|ahead| ahead.is_for(&track)) {
                Some(ahead) => ahead.finish().await,
                None => None,
            };
            let loaded = match ready {
                Some(ready) => Ok(ready),
                None => self.load(track).await,
            };
            let mut state = self.state.lock().await;
            if state.turn != turn {
                return;
            }
            state.loading = false;
            match loaded {
                Ok((track, input)) => {
                    let mut song = songbird::tracks::Track::new(input).volume(state.volume);
                    song.events.add_event(
                        EventData::new(Event::Track(TrackEvent::End), Finished(self.clone())),
                        Duration::ZERO,
                    );
                    state.playing = Some(call.lock().await.play(song));
                    state.player.current = Some(track);
                    drop(state);
                    self.load_ahead().await;
                    return self.refresh().await;
                }
                Err(error) => {
                    eprintln!("Cannot play {label}: {error}");
                    state.failures += 1;
                }
            }
        }
    }

    pub async fn load_ahead(self: &Arc<Self>) {
        let mut state = self.state.lock().await;
        if state.playing.is_none() {
            return;
        }
        let next = state.player.next().cloned();
        let loading = |next| state.ahead.as_ref().is_some_and(|ahead| ahead.is_for(next));
        if next.as_ref().is_some_and(loading) {
            return;
        }
        state.ahead = next.map(|track| {
            let (bot, wanted) = (self.clone(), track.clone());
            Ahead::start(track, async move { bot.load(wanted).await })
        });
    }

    async fn finished(self: Arc<Self>, handle: &TrackHandle, failed: bool) {
        {
            let mut state = self.state.lock().await;
            if state.playing.as_ref().map(TrackHandle::uuid) != Some(handle.uuid()) {
                return;
            }
            state.playing = None;
            state.paused = false;
            state.failures = if failed { state.failures + 1 } else { 0 };
        }
        self.play_next().await;
    }

    pub async fn skip(self: &Arc<Self>) -> String {
        let mut state = self.state.lock().await;
        if !state.active() {
            return NOTHING.into();
        }
        if state.playing.is_some() {
            state.failures = 0;
        }
        state.drop_track();
        drop(state);
        tokio::spawn(self.clone().play_next());
        "Titre passé.".into()
    }

    pub async fn toggle_pause(&self) -> String {
        let mut state = self.state.lock().await;
        let Some(handle) = &state.playing else {
            return NOTHING.into();
        };
        let paused = !state.paused;
        let _ = if paused {
            handle.pause()
        } else {
            handle.play()
        };
        state.paused = paused;
        if paused {
            "Mis en pause."
        } else {
            "Lecture reprise."
        }
        .into()
    }

    pub async fn mix_queue(self: &Arc<Self>) {
        self.state.lock().await.player.mix_queue();
        self.load_ahead().await;
        self.refresh().await;
    }

    pub async fn set_volume(&self, percent: i64) -> String {
        let mut state = self.state.lock().await;
        state.volume = percent as f32 / 100.0;
        if let Some(handle) = &state.playing {
            let _ = handle.set_volume(state.volume);
        }
        format!("Volume à {percent} %.")
    }

    pub async fn halt(&self) {
        {
            let mut state = self.state.lock().await;
            state.drop_track();
            state.player.stop();
            state.ahead = None;
            state.failures = 0;
            state.alone_since = None;
            state.idle_since = None;
            state.lost_since = None;
        }
        self.announce().await;
        {
            let _voice = self.voice.lock().await;
            let _ = self.songbird.remove(self.guild).await;
        }
        self.refresh().await;
        self.rename().await;
    }

    async fn rename(&self) {
        let Some(context) = self.context() else {
            return;
        };
        let me = context.cache.current_user().id;
        let named = context
            .cache
            .guild(self.guild)
            .and_then(|guild| guild.members.get(&me)?.nick.clone());
        if named.as_deref() != Some(NICKNAME)
            && let Err(error) = context
                .http
                .edit_nickname(self.guild, Some(NICKNAME), None)
                .await
        {
            eprintln!("Cannot rename the music bot: {error}");
        }
    }

    async fn announce(&self) {
        let Some(context) = self.context() else {
            return;
        };
        let mut announced = self.announced.lock().await;
        let Some(channel) = self.channel().await else {
            *announced = None;
            return;
        };
        let text = voice_status(self.state.lock().await.player.current.as_ref());
        let shown = announced
            .as_ref()
            .filter(|(old, _)| *old == channel)
            .map_or("", |(_, shown)| shown);
        if shown == text {
            return;
        }
        let body = serde_json::json!({"status": text});
        let edit = context
            .http
            .edit_voice_status(ChannelId::new(channel), &body, None);
        match tokio::time::timeout(ANNOUNCE, edit).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => eprintln!("Cannot set the status of the voice channel: {error}"),
            Err(_) => eprintln!("Cannot set the status of the voice channel in time"),
        }
        *announced = Some((channel, text));
    }

    pub async fn refresh(&self) {
        self.announce().await;
        let Some(context) = self.context() else {
            return;
        };
        let mut panel = self.panel.lock().await;
        let home = self.help.as_ref().and_then(Help::channel);
        let (track, next, paused, queued, channel) = {
            let state = self.state.lock().await;
            (
                state.player.current.clone(),
                state.player.next().map(Track::label),
                state.paused,
                state.player.queue.len(),
                home.or(state.text),
            )
        };
        let shown = home.is_some() || track.is_some();
        context.set_activity(activity(track.as_ref()).map(ActivityData::listening));
        if let Some(old) = panel.as_ref()
            && (!shown || channel != Some(old.channel))
        {
            let _ = context
                .http
                .delete_message(old.channel, old.message, None)
                .await;
            *panel = None;
        }
        let Some(channel) = channel.filter(|_| shown) else {
            return;
        };
        let text = if home.is_some() { TEXT } else { "" };
        let (embed, cover) = self.embed(track.as_ref(), next, paused).await;
        if let Some(old) = panel.as_ref() {
            let attachments = cover
                .clone()
                .into_iter()
                .fold(EditAttachments::new(), EditAttachments::add);
            let edit = EditMessage::new()
                .content(text)
                .embed(embed.clone())
                .components(buttons(track.is_none(), queued))
                .attachments(attachments);
            match old.channel.edit_message(&context, old.message, edit).await {
                Ok(_) => return,
                Err(error) => eprintln!("Cannot update the playing panel: {error}"),
            }
            let _ = context
                .http
                .delete_message(old.channel, old.message, None)
                .await;
            *panel = None;
        }
        let post = CreateMessage::new()
            .content(text)
            .flags(MessageFlags::SUPPRESS_NOTIFICATIONS)
            .embed(embed)
            .components(buttons(track.is_none(), queued))
            .add_files(cover);
        match channel.send_message(&context, post).await {
            Ok(message) => {
                *panel = Some(Panel {
                    channel,
                    message: message.id,
                });
            }
            Err(error) => eprintln!("Cannot post the playing panel: {error}"),
        }
    }

    async fn embed(
        &self,
        track: Option<&Track>,
        next: Option<String>,
        paused: bool,
    ) -> (CreateEmbed, Option<CreateAttachment>) {
        let Some(track) = track else {
            let idle = CreateEmbedAuthor::new("Rien n'est en lecture");
            return (CreateEmbed::new().author(idle), None);
        };
        let state = if paused { "En pause" } else { "En lecture" };
        let next = next.unwrap_or_else(|| "Rien".into());
        let embed = CreateEmbed::new()
            .author(CreateEmbedAuthor::new(state))
            .title(cut(&track.title, 256))
            .description(cut(&track.artist, 1024))
            .field("Ensuite", cut(&next, 1024), false);
        match &track.source {
            Source::Aurral { cover, .. } => {
                let embed = embed.footer(CreateEmbedFooter::new(cut(&track.album, 1024)));
                let (aurral, id) = (self.aurral.clone(), cover.clone());
                let found = blocking(move || aurral.cover(&id)).await;
                match found {
                    Ok(Some((name, image))) => (
                        embed.thumbnail(format!("attachment://{name}")),
                        Some(CreateAttachment::bytes(image, name)),
                    ),
                    Ok(None) => (embed, None),
                    Err(error) => {
                        eprintln!("{error}");
                        (embed, None)
                    }
                }
            }
            Source::YouTube(id) => (
                embed
                    .footer(CreateEmbedFooter::new("YouTube"))
                    .thumbnail(youtube::thumbnail(id)),
                None,
            ),
            Source::Unknown => (embed, None),
        }
    }

    async fn drop_panel(&self, context: &Context, next: Option<Panel>) {
        let old = std::mem::replace(&mut *self.panel.lock().await, next);
        if let Some(old) = old {
            let _ = context
                .http
                .delete_message(old.channel, old.message, None)
                .await;
        }
    }

    async fn covered(&self, last: u64) -> bool {
        let panel = self.panel.lock().await;
        panel
            .as_ref()
            .is_none_or(|panel| last > panel.message.get())
    }

    async fn keep_panel(&self, help: &Help) {
        let Some(context) = self.context() else {
            return;
        };
        let found = loop {
            match help.find(&context).await {
                Ok(found) => break found,
                Err(error) => eprintln!("Cannot find the panel: {error}"),
            }
            tokio::time::sleep(RETRY).await;
        };
        let found = found.map(|(channel, message)| Panel { channel, message });
        self.drop_panel(&context, found).await;
        loop {
            self.refresh().await;
            if self.panel.lock().await.is_none() {
                tokio::time::sleep(RETRY).await;
                continue;
            }
            while !self.covered(help.settled().await).await {}
            self.drop_panel(&context, None).await;
        }
    }

    fn alone(&self, context: &Context, channel: u64) -> bool {
        let me = context.cache.current_user().id;
        let Some(guild) = context.cache.guild(self.guild) else {
            return false;
        };
        !guild.voice_states.iter().any(|(user, voice)| {
            voice.channel_id.map(ChannelId::get) == Some(channel)
                && *user != me
                && guild
                    .members
                    .get(user)
                    .is_none_or(|member| !member.user.bot)
        })
    }

    async fn watch(&self) {
        let started = Instant::now();
        loop {
            self.tick(started.elapsed().as_secs()).await;
            tokio::time::sleep(TICK).await;
        }
    }

    async fn tick(&self, now: u64) {
        let Some(context) = self.context() else {
            return;
        };
        let kicked = match self.voice.try_lock() {
            Ok(_voice) => self.songbird.get(self.guild).is_some() && self.channel().await.is_none(),
            Err(_) => false,
        };
        let mut leave = kicked;
        if let Some(channel) = self.channel().await {
            let alone = self.alone(&context, channel);
            let mut state = self.state.lock().await;
            let idle = !state.active() || state.paused;
            state.alone_since = alone.then(|| state.alone_since.unwrap_or(now));
            state.idle_since = idle.then(|| state.idle_since.unwrap_or(now));
            let lost = !self.linked.load(Ordering::Relaxed);
            state.lost_since = lost.then(|| state.lost_since.unwrap_or(now));
            leave |= should_leave(now, state.alone_since, state.idle_since, state.lost_since);
        }
        if leave {
            self.halt().await;
        }
        let channel = self.channel().await.and_then(|channel| {
            let guild = context.cache.guild(self.guild)?;
            Some(guild.channels.get(&ChannelId::new(channel))?.name.clone())
        });
        let snapshot = {
            let state = self.state.lock().await;
            let playing = state.playing.is_some();
            summary(
                &state.player,
                playing && !state.paused,
                playing && state.paused,
                channel.as_deref(),
            )
        };
        self.status
            .update(self.connected.load(Ordering::Relaxed), snapshot);
    }
}

struct Finished(Arc<Bot>);

#[async_trait]
impl songbird::EventHandler for Finished {
    async fn act(&self, context: &EventContext<'_>) -> Option<Event> {
        if let EventContext::Track([(state, handle), ..]) = context {
            let failed = if let PlayMode::Errored(error) = &state.playing {
                eprintln!("The playback failed: {error}");
                true
            } else {
                false
            };
            let (bot, handle) = (self.0.clone(), (*handle).clone());
            tokio::spawn(async move { bot.finished(&handle, failed).await });
        }
        None
    }
}

struct Linked(Arc<Bot>);

#[async_trait]
impl songbird::EventHandler for Linked {
    async fn act(&self, context: &EventContext<'_>) -> Option<Event> {
        let linked = match context {
            EventContext::DriverConnect(_) | EventContext::DriverReconnect(_) => true,
            EventContext::DriverDisconnect(lost)
                if !matches!(lost.reason, None | Some(DisconnectReason::Requested)) =>
            {
                eprintln!("The voice connection dropped: {:?}", lost.reason);
                false
            }
            _ => return None,
        };
        self.0.linked.store(linked, Ordering::Relaxed);
        None
    }
}

pub struct Handler(pub Arc<Bot>);

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, context: Context, _: Ready) {
        let bot = &self.0;
        *bot.context.lock().unwrap() = Some(context.clone());
        bot.connected.store(true, Ordering::Relaxed);
        if let Err(error) = bot
            .guild
            .set_commands(&context.http, commands::list())
            .await
        {
            eprintln!("Cannot register the commands: {error}");
        }
        if bot.started.set(()).is_ok() {
            let watcher = bot.clone();
            tokio::spawn(async move {
                watcher.rename().await;
                watcher.watch().await
            });
            let keeper = bot.clone();
            tokio::spawn(async move {
                if let Some(help) = &keeper.help {
                    keeper.keep_panel(help).await;
                }
            });
        }
    }

    async fn shard_stage_update(&self, _: Context, update: ShardStageUpdateEvent) {
        self.0
            .connected
            .store(update.new == ConnectionStage::Connected, Ordering::Relaxed);
    }

    async fn message(&self, _: Context, message: Message) {
        if let Some(help) = &self.0.help {
            help.seen(&message);
        }
    }

    async fn interaction_create(&self, context: Context, interaction: Interaction) {
        let answered = match interaction {
            Interaction::Command(command) => commands::command(&self.0, &context, &command).await,
            Interaction::Autocomplete(command) => {
                commands::suggest(&self.0, &context, &command).await
            }
            Interaction::Component(press) => commands::button(&self.0, &context, &press).await,
            _ => Ok(()),
        };
        if let Err(error) = answered {
            eprintln!("Cannot answer Discord: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::buttons;
    use serde_json::{Value, json};
    use songbird::input::Input;
    use songbird::input::codecs::{get_codec_registry, get_probe};

    async fn plays(name: &str, audio: &'static [u8]) {
        let opened = Input::from(audio)
            .make_playable_async(get_codec_registry(), get_probe())
            .await;
        assert!(opened.is_ok(), "{name}: {:?}", opened.err());
    }

    fn shown(idle: bool, queued: usize) -> Vec<(Value, Value, Value)> {
        let rows = serde_json::to_value(buttons(idle, queued)).unwrap();
        rows[0]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|button| {
                (
                    button["custom_id"].clone(),
                    button["style"].clone(),
                    button["disabled"].clone(),
                )
            })
            .collect()
    }

    #[test]
    fn the_shuffle_button_sits_after_stop_and_needs_two_queued_tracks() {
        let ids: Vec<Value> = shown(false, 2).into_iter().map(|b| b.0).collect();
        assert_eq!(
            json!([
                "music-bot:pause",
                "music-bot:skip",
                "music-bot:stop",
                "music-bot:shuffle"
            ]),
            json!(ids)
        );
        assert_eq!(json!(false), shown(false, 2)[3].2);
        assert_eq!(json!(true), shown(false, 1)[3].2);
        assert_eq!(json!(true), shown(true, 2)[3].2);
    }

    #[test]
    fn the_buttons_are_in_french() {
        let rows = serde_json::to_value(buttons(false, 2)).unwrap();
        let labels: Vec<&Value> = rows[0]["components"]
            .as_array()
            .unwrap()
            .iter()
            .map(|button| &button["label"])
            .collect();
        assert_eq!(
            json!(["Pause", "Suivant", "Arrêter", "Mélanger"]),
            json!(labels)
        );
    }

    #[tokio::test]
    async fn songbird_plays_the_formats_of_aurral_and_youtube() {
        plays("flac", include_bytes!("../fixtures/tone.flac")).await;
        plays("m4a", include_bytes!("../fixtures/tone.m4a")).await;
        plays("webm", include_bytes!("../fixtures/tone.webm")).await;
    }
}
