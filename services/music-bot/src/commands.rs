use crate::aurral::{Found, Kind};
use crate::bot::{Bot, blocking};
use crate::links::{Link, is_link, parse};
use crate::rules::{ROLE, control_refusal, cut, dj_refusal, play_refusal};
use crate::youtube;
use serenity::all::{
    AutocompleteChoice, CommandInteraction, CommandOptionType, ComponentInteraction, Context,
    CreateAllowedMentions, CreateAutocompleteResponse, CreateCommand, CreateCommandOption,
    CreateInteractionResponse, CreateInteractionResponseMessage, EditInteractionResponse, Member,
};
use std::sync::Arc;

const QUEUE_SHOWN: usize = 10;
const CHOICES: usize = 25;
const CHOICE_SIZE: usize = 100;
const MESSAGE_SIZE: usize = 2000;

pub type Answered = Result<(), Box<serenity::Error>>;

pub fn list() -> Vec<CreateCommand> {
    let search = |description: &str, required| {
        CreateCommandOption::new(CommandOptionType::String, "search", description)
            .required(required)
            .set_autocomplete(true)
    };
    let percent = CreateCommandOption::new(CommandOptionType::Integer, "percent", "From 0 to 100")
        .required(true)
        .min_int_value(0)
        .max_int_value(100);
    let command = |name: &str, description: &str| CreateCommand::new(name).description(description);
    vec![
        command(
            "play",
            "Play the whole Library in Shuffle, a track or a link",
        )
        .add_option(search(
            "Track to search or link, empty for the Shuffle",
            false,
        )),
        command("artist", "Add the tracks of an artist, in random order")
            .add_option(search("Artist to search", true)),
        command("album", "Add an album, in order").add_option(search("Album to search", true)),
        command("playlist", "Add a playlist or a flow of Aurral, in order")
            .add_option(search("Playlist or flow to search", true)),
        command("skip", "Skip the track playing"),
        command("pause", "Pause or resume the track playing"),
        command(
            "stop",
            "Empty the Queue, end the Shuffle and leave the voice channel",
        ),
        command("volume", "Set the volume of the music bot").add_option(percent),
        command("queue", "Show the track playing and the Queue"),
    ]
}

fn kind(command: &str) -> Option<Kind> {
    match command {
        "play" => Some(Kind::Song),
        "artist" => Some(Kind::Artist),
        "album" => Some(Kind::Album),
        "playlist" => Some(Kind::Playlist),
        _ => None,
    }
}

struct Caller {
    dj: bool,
    channel: Option<u64>,
}

fn caller(bot: &Bot, context: &Context, member: Option<&Member>) -> Caller {
    let Some((member, guild)) = member.zip(context.cache.guild(bot.guild)) else {
        return Caller {
            dj: false,
            channel: None,
        };
    };
    Caller {
        dj: member
            .roles
            .iter()
            .filter_map(|role| guild.roles.get(role))
            .any(|role| role.name == ROLE),
        channel: guild
            .voice_states
            .get(&member.user.id)
            .and_then(|voice| voice.channel_id)
            .map(|channel| channel.get()),
    }
}

fn message(text: &str, ephemeral: bool) -> CreateInteractionResponse {
    CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(cut(text, MESSAGE_SIZE))
            .allowed_mentions(CreateAllowedMentions::new())
            .ephemeral(ephemeral),
    )
}

async fn refusal_to_play(bot: &Bot, caller: &Caller) -> Option<String> {
    let busy = bot.state.lock().await.busy();
    play_refusal(caller.dj, caller.channel, bot.channel().await, busy)
}

pub async fn command(bot: &Arc<Bot>, context: &Context, command: &CommandInteraction) -> Answered {
    let name = command.data.name.as_str();
    let who = caller(bot, context, command.member.as_deref());
    let refusal = match name {
        "queue" => dj_refusal(who.dj),
        _ if kind(name).is_some() => refusal_to_play(bot, &who).await,
        _ => control_refusal(who.dj, who.channel, bot.channel().await),
    };
    if let Some(refusal) = refusal {
        command
            .create_response(context, message(&refusal, true))
            .await?;
        return Ok(());
    }
    let option = command.data.options.first().map(|option| &option.value);
    if let Some(kind) = kind(name) {
        command.defer(context).await?;
        let wanted = option.and_then(|value| value.as_str()).unwrap_or_default();
        let answer = add(bot, context, command, kind, wanted.trim())
            .await
            .unwrap_or_else(|error| error);
        let edit = EditInteractionResponse::new()
            .content(cut(&answer, MESSAGE_SIZE))
            .allowed_mentions(CreateAllowedMentions::new());
        command.edit_response(context, edit).await?;
        return Ok(());
    }
    if name == "stop" {
        command
            .create_response(context, message("Stopped.", false))
            .await?;
        bot.halt().await;
        return Ok(());
    }
    let answer = match name {
        "skip" => bot.skip().await,
        "pause" => bot.toggle_pause().await,
        "volume" => {
            let percent = option.and_then(|value| value.as_i64()).unwrap_or_default();
            bot.set_volume(percent).await
        }
        _ => queue(bot).await,
    };
    command
        .create_response(context, message(&answer, name == "queue"))
        .await?;
    if name == "pause" {
        bot.refresh().await;
    }
    Ok(())
}

async fn look_up(bot: &Bot, kind: Kind, wanted: &str) -> Result<Found, String> {
    let failed = |error: String, answer: &str| {
        eprintln!("Cannot read {wanted}: {error}");
        answer.to_string()
    };
    if kind == Kind::Song && is_link(wanted) {
        let found = match parse(wanted, &bot.domain)? {
            Link::Video(id) => youtube::video(&id).await,
            Link::VideoList(id) => youtube::list(&id).await,
            link => {
                let (links, domain) = (bot.links.clone(), bot.domain.clone());
                blocking(move || links.open(link, &domain)).await
            }
        };
        return found.map_err(|error| {
            failed(
                error,
                "Cannot read this link. It may be private or gone, or its site does not answer.",
            )
        });
    }
    let (aurral, query) = (bot.aurral.clone(), wanted.to_string());
    blocking(move || aurral.open(kind, &query))
        .await
        .map_err(|error| failed(error, "Aurral does not answer, try again."))?
        .ok_or_else(|| format!("No {} of Aurral matches {wanted}.", kind.name()))
}

async fn add(
    bot: &Arc<Bot>,
    context: &Context,
    command: &CommandInteraction,
    kind: Kind,
    wanted: &str,
) -> Result<String, String> {
    let found = if wanted.is_empty() {
        None
    } else {
        Some(look_up(bot, kind, wanted).await?)
    };
    if let Some(found) = found.as_ref().filter(|found| found.tracks.is_empty()) {
        return Err(format!("{} has no track to play.", found.name));
    }
    let who = caller(bot, context, command.member.as_deref());
    if let Some(refusal) = refusal_to_play(bot, &who).await {
        return Err(refusal);
    }
    let Some(channel) = who.channel else {
        return Err("Join a voice channel first.".into());
    };
    bot.join(channel).await?;
    let answer = {
        let mut state = bot.state.lock().await;
        match found {
            Some(found) => {
                let count = found.tracks.len();
                state.player.add(found.tracks, kind == Kind::Artist);
                match count {
                    1 => format!("Added **{}**.", found.name),
                    _ => format!("Added **{}**, {count} tracks.", found.name),
                }
            }
            None if state.player.start_shuffle() => "Shuffle of the whole Library is on.".into(),
            None => "Shuffle is already on.".into(),
        }
    };
    tokio::spawn(bot.clone().play_next());
    bot.show_in(command.channel_id).await;
    Ok(answer)
}

async fn queue(bot: &Bot) -> String {
    let state = bot.state.lock().await;
    let player = &state.player;
    let mut lines = vec![];
    if let Some(current) = &player.current {
        lines.push(format!("Now: **{}**", current.label()));
    }
    for (number, track) in (1..=QUEUE_SHOWN).zip(&player.queue) {
        lines.push(format!("{number}. {}", track.label()));
    }
    if player.queue.len() > QUEUE_SHOWN {
        lines.push(format!("And {} more.", player.queue.len() - QUEUE_SHOWN));
    }
    let shuffle = if player.shuffle { "on" } else { "off" };
    lines.push(format!("Shuffle: {shuffle}."));
    lines.join("\n")
}

pub async fn suggest(bot: &Bot, context: &Context, command: &CommandInteraction) -> Answered {
    let typed = command
        .data
        .autocomplete()
        .map(|option| option.value.trim().to_string())
        .unwrap_or_default();
    let allowed = caller(bot, context, command.member.as_deref()).dj && !is_link(&typed);
    let hits = match kind(&command.data.name).filter(|_| allowed) {
        Some(kind) => {
            let aurral = bot.aurral.clone();
            blocking(move || aurral.search(kind, &typed, CHOICES))
                .await
                .unwrap_or_else(|error| {
                    eprintln!("{error}");
                    vec![]
                })
        }
        None => vec![],
    };
    let choices = hits
        .into_iter()
        .filter(|hit| !hit.name.trim().is_empty())
        .map(|hit| {
            let value = if hit.id.len() <= CHOICE_SIZE {
                hit.id
            } else {
                cut(&hit.name, CHOICE_SIZE)
            };
            AutocompleteChoice::new(cut(&hit.label, CHOICE_SIZE), value)
        })
        .collect();
    let response = CreateAutocompleteResponse::new().set_choices(choices);
    command
        .create_response(context, CreateInteractionResponse::Autocomplete(response))
        .await?;
    Ok(())
}

pub async fn button(bot: &Arc<Bot>, context: &Context, press: &ComponentInteraction) -> Answered {
    let who = caller(bot, context, press.member.as_ref());
    if let Some(refusal) = control_refusal(who.dj, who.channel, bot.channel().await) {
        press
            .create_response(context, message(&refusal, true))
            .await?;
        return Ok(());
    }
    press
        .create_response(context, CreateInteractionResponse::Acknowledge)
        .await?;
    match press.data.custom_id.as_str() {
        "music-bot:pause" => {
            bot.toggle_pause().await;
            bot.refresh().await;
        }
        "music-bot:skip" => {
            bot.skip().await;
        }
        "music-bot:stop" => bot.halt().await,
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn every_command_is_registered_with_its_search() {
        let commands = serde_json::to_value(list()).unwrap();
        let names: Vec<&Value> = commands
            .as_array()
            .unwrap()
            .iter()
            .map(|command| &command["name"])
            .collect();
        assert_eq!(
            json!([
                "play", "artist", "album", "playlist", "skip", "pause", "stop", "volume", "queue"
            ]),
            json!(names)
        );
        for (index, required) in [false, true, true, true].into_iter().enumerate() {
            let search = &commands[index]["options"][0];
            assert_eq!(
                (&json!(true), &json!(required)),
                (&search["autocomplete"], &search["required"])
            );
        }
    }
}
