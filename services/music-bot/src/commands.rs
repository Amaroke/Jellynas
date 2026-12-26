use crate::aurral::{Found, Hit, Kind};
use crate::bot::{Bot, Menu, SHUFFLE, blocking};
use crate::links::{Link, is_link, parse};
use crate::rules::{ROLE, control_refusal, cut, dj_refusal, play_refusal};
use crate::youtube;
use serenity::all::{
    AutocompleteChoice, ChannelId, CommandInteraction, CommandOptionType, ComponentInteraction,
    ComponentInteractionDataKind, Context, CreateActionRow, CreateAllowedMentions,
    CreateAutocompleteResponse, CreateCommand, CreateCommandOption, CreateInteractionResponse,
    CreateInteractionResponseMessage, CreateSelectMenu, CreateSelectMenuKind,
    CreateSelectMenuOption, EditInteractionResponse, Member,
};
use std::sync::Arc;
use std::time::Duration;

const QUEUE_SHOWN: usize = 10;
const CHOICES: usize = 25;
const CHOICE_SIZE: usize = 100;
const MESSAGE_SIZE: usize = 2000;
const MENU: &str = "music-bot:choose:";
const MENU_LIFE: Duration = Duration::from_secs(120);
const MIX: [(Kind, usize); 4] = [
    (Kind::Song, 10),
    (Kind::Artist, 5),
    (Kind::Album, 5),
    (Kind::Playlist, 5),
];

const SILENT: &str = "Aurral ne répond pas, réessaie.";

pub type Answered = Result<(), Box<serenity::Error>>;

pub fn list() -> Vec<CreateCommand> {
    let search = |description: &str, required| {
        CreateCommandOption::new(CommandOptionType::String, "search", description)
            .required(required)
            .set_autocomplete(true)
    };
    let percent = CreateCommandOption::new(CommandOptionType::Integer, "percent", "De 0 à 100")
        .required(true)
        .min_int_value(0)
        .max_int_value(100);
    let command = |name: &str, description: &str| CreateCommand::new(name).description(description);
    vec![
        command(
            "play",
            "Joue une recherche ou un lien, ou toute la musique en aléatoire",
        )
        .add_option(search("Recherche ou lien, vide pour l'aléatoire", false)),
        command("artist", "Ajoute les titres d'un artiste, dans le désordre")
            .add_option(search("Artiste à chercher ou lien", true)),
        command("album", "Ajoute un album, dans l'ordre")
            .add_option(search("Album à chercher ou lien", true)),
        command(
            "playlist",
            "Ajoute une playlist ou un flow d'Aurral, dans l'ordre",
        )
        .add_option(search("Playlist ou flow à chercher, ou lien", true)),
        command("skip", "Passe le titre en cours"),
        command("pause", "Met en pause ou reprend le titre en cours"),
        command(
            "stop",
            "Vide la file d'attente, arrête l'aléatoire et quitte le salon vocal",
        ),
        command("volume", "Règle le volume du bot musique").add_option(percent),
        command("queue", "Montre le titre en cours et la file d'attente"),
    ]
}

fn kind(command: &str) -> Option<Kind> {
    match command {
        "artist" => Some(Kind::Artist),
        "album" => Some(Kind::Album),
        "playlist" => Some(Kind::Playlist),
        _ => None,
    }
}

fn adds(command: &str) -> bool {
    command == "play" || kind(command).is_some()
}

fn mismatch(wanted: Option<Kind>, link: &Link) -> Option<String> {
    let found = link
        .kind()
        .filter(|found| wanted.is_some_and(|wanted| wanted != *found))?;
    let commands = match found {
        Kind::Song => "`/play`".into(),
        _ => format!("`/{}` ou `/play`", found.name()),
    };
    Some(format!("Ce lien est {}. Utilise {commands}.", found.noun()))
}

fn mix(hits: Vec<Hit>, typed: &str) -> Vec<Hit> {
    let mut hits: Vec<Hit> = hits
        .into_iter()
        .filter_map(|hit| {
            let label = format!("{} : {}", Kind::of(&hit.id)?.label(), hit.label);
            Some(Hit { label, ..hit })
        })
        .collect();
    hits.sort_by_key(|hit| hit.name.to_lowercase() != typed.to_lowercase());
    hits
}

async fn search(bot: &Bot, kind: Option<Kind>, typed: &str) -> Result<Vec<Hit>, String> {
    let (aurral, query) = (bot.aurral.clone(), typed.to_string());
    let hits = blocking(move || match kind {
        Some(kind) => aurral.search(&query, &[(kind, CHOICES)]),
        None => aurral.search(&query, &MIX),
    })
    .await?
    .into_iter()
    .filter(|hit| !hit.name.trim().is_empty())
    .collect();
    Ok(if kind.is_none() {
        mix(hits, typed)
    } else {
        hits
    })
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

fn message(text: &str) -> CreateInteractionResponse {
    CreateInteractionResponse::Message(
        CreateInteractionResponseMessage::new()
            .content(cut(text, MESSAGE_SIZE))
            .allowed_mentions(CreateAllowedMentions::new())
            .ephemeral(true),
    )
}

fn reply(text: &str) -> EditInteractionResponse {
    EditInteractionResponse::new()
        .content(cut(text, MESSAGE_SIZE))
        .allowed_mentions(CreateAllowedMentions::new())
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
        _ if adds(name) => refusal_to_play(bot, &who).await,
        _ => control_refusal(who.dj, who.channel, bot.channel().await),
    };
    if let Some(refusal) = refusal {
        command.create_response(context, message(&refusal)).await?;
        return Ok(());
    }
    let option = command.data.options.first().map(|option| &option.value);
    if adds(name) {
        command.defer_ephemeral(context).await?;
        let wanted = option.and_then(|value| value.as_str()).unwrap_or_default();
        let wanted = wanted.trim();
        let kind = kind(name).or_else(|| Kind::of(wanted).filter(|_| !is_link(wanted)));
        if kind.is_none() && !wanted.is_empty() && !is_link(wanted) {
            return propose(bot, context, command, wanted).await;
        }
        let found = match wanted {
            "" => Ok(None),
            _ => look_up(bot, kind, wanted).await.map(Some),
        };
        let member = command.member.as_deref();
        let answer = match found {
            Ok(found) => add(bot, context, member, command.channel_id, found).await,
            Err(error) => Err(error),
        };
        let edit = reply(&answer.unwrap_or_else(|error| error));
        command.edit_response(context, edit).await?;
        return Ok(());
    }
    if name == "stop" {
        command
            .create_response(context, message("Musique arrêtée."))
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
    command.create_response(context, message(&answer)).await?;
    if name == "pause" {
        bot.refresh().await;
    }
    Ok(())
}

async fn propose(
    bot: &Arc<Bot>,
    context: &Context,
    command: &CommandInteraction,
    typed: &str,
) -> Answered {
    let hits = match search(bot, None, typed).await {
        Ok(hits) if !hits.is_empty() => hits,
        Ok(_) => {
            let edit = reply(&format!("Rien dans Aurral ne correspond à {typed}."));
            command.edit_response(context, edit).await?;
            return Ok(());
        }
        Err(error) => {
            eprintln!("Cannot search {typed}: {error}");
            let edit = reply(SILENT);
            command.edit_response(context, edit).await?;
            return Ok(());
        }
    };
    let options = hits
        .iter()
        .enumerate()
        .map(|(index, hit)| {
            CreateSelectMenuOption::new(cut(&hit.label, CHOICE_SIZE), index.to_string())
        })
        .collect();
    let id = format!("{MENU}{}", command.id);
    let menu = CreateSelectMenu::new(&id, CreateSelectMenuKind::String { options })
        .placeholder("Que veux-tu écouter ?");
    let user = command.user.id;
    bot.menus
        .lock()
        .await
        .insert(id.clone(), Menu { user, hits });
    let edit = reply(&format!("Résultats pour **{typed}** :"))
        .components(vec![CreateActionRow::SelectMenu(menu)]);
    let shown = command.edit_response(context, edit).await;
    if shown.is_ok() {
        tokio::time::sleep(MENU_LIFE).await;
    }
    if bot.menus.lock().await.remove(&id).is_some() && shown.is_ok() {
        let edit = reply("Aucun choix n'a été fait.").components(vec![]);
        command.edit_response(context, edit).await?;
    }
    shown?;
    Ok(())
}

async fn choose(bot: &Arc<Bot>, context: &Context, press: &ComponentInteraction) -> Answered {
    let id = &press.data.custom_id;
    let owner = bot.menus.lock().await.get(id).map(|menu| menu.user);
    let who = caller(bot, context, press.member.as_ref());
    let refusal = match owner {
        None => Some("Ce menu a expiré, relance la recherche.".into()),
        Some(owner) if owner != press.user.id => {
            Some("Seule la personne qui a cherché peut choisir.".into())
        }
        _ => refusal_to_play(bot, &who).await,
    };
    if let Some(refusal) = refusal {
        press.create_response(context, message(&refusal)).await?;
        return Ok(());
    }
    press
        .create_response(context, CreateInteractionResponse::Acknowledge)
        .await?;
    let ComponentInteractionDataKind::StringSelect { values } = &press.data.kind else {
        return Ok(());
    };
    let Some(menu) = bot.menus.lock().await.remove(id) else {
        return Ok(());
    };
    let Some(hit) = values
        .first()
        .and_then(|value| menu.hits.get(value.parse::<usize>().ok()?))
    else {
        return Ok(());
    };
    let answer = match look_up(bot, Kind::of(&hit.id), &hit.id).await {
        Ok(found) => {
            let member = press.member.as_ref();
            add(bot, context, member, press.channel_id, Some(found)).await
        }
        Err(error) => Err(error),
    };
    let edit = reply(&answer.unwrap_or_else(|error| error)).components(vec![]);
    press.edit_response(context, edit).await?;
    Ok(())
}

async fn look_up(bot: &Bot, kind: Option<Kind>, wanted: &str) -> Result<(Kind, Found), String> {
    let failed = |error: String, answer: &str| {
        eprintln!("Cannot read {wanted}: {error}");
        answer.to_string()
    };
    if is_link(wanted) {
        let unread = |error| {
            failed(
                error,
                "Ce lien est illisible. Il est peut-être privé ou supprimé, ou son site ne répond pas.",
            )
        };
        let whole = matches!(kind, Some(Kind::Album | Kind::Playlist));
        let mut link = parse(wanted, &bot.domain, whole)?;
        if let Link::Short(url) = link {
            let links = bot.links.clone();
            let target = blocking(move || links.target(&url)).await.map_err(unread)?;
            link = parse(&target, &bot.domain, whole)?;
        }
        if let Some(refusal) = mismatch(kind, &link) {
            return Err(refusal);
        }
        let kind = link.kind().unwrap_or(Kind::Song);
        let found = match link {
            Link::Video(id) => youtube::video(&id).await,
            Link::VideoList(id) => youtube::list(&id).await,
            Link::Channel(path) => youtube::channel(&path).await,
            link => {
                let links = bot.links.clone();
                blocking(move || links.open(link)).await
            }
        };
        return found.map(|found| (kind, found)).map_err(unread);
    }
    let kind = kind.unwrap_or(Kind::Song);
    let (aurral, query) = (bot.aurral.clone(), wanted.to_string());
    blocking(move || aurral.open(kind, &query))
        .await
        .map_err(|error| failed(error, SILENT))?
        .map(|found| (kind, found))
        .ok_or_else(|| format!("Aurral n'a pas trouvé {} pour {wanted}.", kind.noun()))
}

async fn add(
    bot: &Arc<Bot>,
    context: &Context,
    member: Option<&Member>,
    text: ChannelId,
    found: Option<(Kind, Found)>,
) -> Result<String, String> {
    if let Some((_, found)) = found.as_ref().filter(|(_, found)| found.tracks.is_empty()) {
        return Err(format!("{} n'a aucun titre à jouer.", found.name));
    }
    let who = caller(bot, context, member);
    if let Some(refusal) = refusal_to_play(bot, &who).await {
        return Err(refusal);
    }
    let Some(channel) = who.channel else {
        return Err("Rejoins d'abord un salon vocal.".into());
    };
    bot.join(channel).await?;
    let answer = {
        let mut state = bot.state.lock().await;
        match found {
            Some((kind, found)) => {
                let count = found.tracks.len();
                state.player.add(found.tracks, kind == Kind::Artist);
                match count {
                    1 => format!("**{}** ajouté.", found.name),
                    _ => format!("**{}** ajouté, {count} titres.", found.name),
                }
            }
            None if state.player.start_shuffle() => {
                "Sans recherche, je joue toute la musique en aléatoire.".into()
            }
            None => "L'aléatoire est déjà activé.".into(),
        }
    };
    tokio::spawn(bot.clone().play_next());
    bot.load_ahead().await;
    bot.show_in(text).await;
    Ok(answer)
}

async fn queue(bot: &Bot) -> String {
    let state = bot.state.lock().await;
    let player = &state.player;
    let mut lines = vec![];
    if let Some(current) = &player.current {
        lines.push(format!("En cours : **{}**", current.label()));
    }
    for (number, track) in (1..=QUEUE_SHOWN).zip(&player.queue) {
        lines.push(format!("{number}. {}", track.label()));
    }
    if player.queue.len() > QUEUE_SHOWN {
        lines.push(format!("Et {} de plus.", player.queue.len() - QUEUE_SHOWN));
    }
    let shuffle = if player.shuffle {
        "activé"
    } else {
        "désactivé"
    };
    lines.push(format!("Aléatoire : {shuffle}."));
    lines.join("\n")
}

pub async fn suggest(bot: &Bot, context: &Context, command: &CommandInteraction) -> Answered {
    let typed = command
        .data
        .autocomplete()
        .map(|option| option.value.trim().to_string())
        .unwrap_or_default();
    let allowed = caller(bot, context, command.member.as_deref()).dj && !is_link(&typed);
    let hits = if allowed {
        search(bot, kind(&command.data.name), &typed)
            .await
            .unwrap_or_else(|error| {
                eprintln!("{error}");
                vec![]
            })
    } else {
        vec![]
    };
    let choices = hits
        .into_iter()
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
    if press.data.custom_id.starts_with(MENU) {
        return choose(bot, context, press).await;
    }
    let who = caller(bot, context, press.member.as_ref());
    if let Some(refusal) = control_refusal(who.dj, who.channel, bot.channel().await) {
        press.create_response(context, message(&refusal)).await?;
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
        SHUFFLE => bot.mix_queue().await,
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn a_link_of_another_kind_names_the_right_command() {
        let album = Link::Deezer(Kind::Album, "1".into());
        assert_eq!(None, mismatch(None, &album));
        assert_eq!(None, mismatch(Some(Kind::Album), &album));
        assert_eq!(
            Some("Ce lien est un album. Utilise `/album` ou `/play`.".into()),
            mismatch(Some(Kind::Artist), &album)
        );
        assert_eq!(
            Some("Ce lien est une playlist. Utilise `/playlist` ou `/play`.".into()),
            mismatch(
                Some(Kind::Artist),
                &Link::Deezer(Kind::Playlist, "1".into())
            )
        );
        assert_eq!(
            Some("Ce lien est un titre. Utilise `/play`.".into()),
            mismatch(Some(Kind::Album), &Link::Video("a".into()))
        );
    }

    #[test]
    fn mixed_results_say_their_kind_and_start_with_the_exact_name() {
        let hit = |id: &str, name: &str| Hit {
            id: id.into(),
            name: name.into(),
            label: name.into(),
        };
        let found = mix(
            vec![hit("song:1", "Air Bag"), hit("artist:1", "Air")],
            "air",
        );
        let labels: Vec<&str> = found.iter().map(|hit| hit.label.as_str()).collect();
        assert_eq!(vec!["Artiste : Air", "Titre : Air Bag"], labels);
    }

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
        for text in commands.as_array().unwrap() {
            let size = text["description"].as_str().unwrap().chars().count();
            assert!((1..=100).contains(&size), "{text}");
        }
        for (index, required) in [false, true, true, true].into_iter().enumerate() {
            let search = &commands[index]["options"][0];
            assert_eq!(
                (&json!(true), &json!(required)),
                (&search["autocomplete"], &search["required"])
            );
        }
    }
}
