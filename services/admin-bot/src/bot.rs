use crate::Live;
use crate::grabs::Button;
use crate::trash::Jellyfin;
use common::trash::Answer;
use jiff::Timestamp;
use serenity::all::{
    ComponentInteraction, Context, CreateInteractionResponse, CreateInteractionResponseFollowup,
    CreateInteractionResponseMessage, EditInteractionResponse, EventHandler, Interaction, Ready,
    UserId,
};
use serenity::async_trait;
use std::sync::{Arc, PoisonError};

const REFUSED: &str = "Seul l'administrateur peut utiliser ces boutons.";
const FAILED: &str = "L'action n'a pas pu être appliquée, réessaie dans une minute.";

pub struct Handler {
    pub admin: UserId,
    pub grabs: Arc<Live>,
    pub jellyfin: Arc<Jellyfin>,
}

#[derive(Debug, PartialEq)]
enum Press {
    Grab(Button),
    Trash(Answer, String),
}

impl Press {
    fn of(id: &str) -> Option<Press> {
        let trash = || Answer::of(id).map(|(answer, target)| Press::Trash(answer, target.into()));
        Button::from_id(id).map(Press::Grab).or_else(trash)
    }
}

fn noted(answer: Answer) -> &'static str {
    match answer {
        Answer::Approve => "✅ Acceptée, suppression dans la minute.",
        Answer::Decline => "🚫 Refusée, le titre reste.",
    }
}

#[derive(Debug, PartialEq)]
enum Reply<T> {
    Ignore,
    Refuse,
    Act(T),
}

fn decide(id: &str, user: UserId, admin: UserId) -> Reply<Press> {
    match Press::of(id) {
        None => Reply::Ignore,
        Some(_) if user != admin => Reply::Refuse,
        Some(press) => Reply::Act(press),
    }
}

impl Handler {
    async fn answer(
        &self,
        context: &Context,
        press: &ComponentInteraction,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let action = match decide(&press.data.custom_id, press.user.id, self.admin) {
            Reply::Ignore => return Ok(()),
            Reply::Refuse => {
                let refusal = CreateInteractionResponseMessage::new()
                    .content(REFUSED)
                    .ephemeral(true);
                press
                    .create_response(context, CreateInteractionResponse::Message(refusal))
                    .await?;
                return Ok(());
            }
            Reply::Act(action) => action,
        };
        press
            .create_response(context, CreateInteractionResponse::Acknowledge)
            .await?;
        let done = match action {
            Press::Grab(button) => {
                let message = press.message.id.to_string();
                let grabs = Arc::clone(&self.grabs);
                tokio::task::spawn_blocking(move || {
                    grabs.lock().unwrap_or_else(PoisonError::into_inner).press(
                        &message,
                        button,
                        Timestamp::now().as_second(),
                    )
                })
                .await?
            }
            Press::Trash(answer, target) => {
                let jellyfin = Arc::clone(&self.jellyfin);
                let done =
                    tokio::task::spawn_blocking(move || jellyfin.answer(answer, &target)).await?;
                if done.is_ok() {
                    let edit = EditInteractionResponse::new()
                        .content(noted(answer))
                        .components(vec![]);
                    press.edit_response(context, edit).await?;
                }
                done
            }
        };
        if done.is_err() {
            let failure = CreateInteractionResponseFollowup::new()
                .content(FAILED)
                .ephemeral(true);
            press.create_followup(context, failure).await?;
        }
        Ok(done?)
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, _: Context, ready: Ready) {
        println!("Connected to Discord as {}", ready.user.name);
    }

    async fn interaction_create(&self, context: Context, interaction: Interaction) {
        if let Interaction::Component(press) = interaction
            && let Err(error) = self.answer(&context, &press).await
        {
            println!("Cannot answer a button: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADMIN: UserId = UserId::new(1);
    const FRIEND: UserId = UserId::new(2);

    #[test]
    fn a_button_of_another_bot_is_left_to_it() {
        assert_eq!(Reply::Ignore, decide("mine", ADMIN, ADMIN));
        assert_eq!(Reply::Ignore, decide("mask", FRIEND, ADMIN));
    }

    #[test]
    fn only_the_admin_drives_the_grabs() {
        assert_eq!(Reply::Refuse, decide("launch", FRIEND, ADMIN));
        assert_eq!(
            Reply::Act(Press::Grab(Button::Launch)),
            decide("launch", ADMIN, ADMIN)
        );
    }

    #[test]
    fn only_the_admin_answers_a_trash_proposal() {
        let movie = "0123456789abcdef0123456789abcdef";
        for answer in [Answer::Approve, Answer::Decline] {
            let button = answer.button(movie);
            assert_eq!(Reply::Refuse, decide(&button, FRIEND, ADMIN));
            assert_eq!(
                Reply::Act(Press::Trash(answer, movie.into())),
                decide(&button, ADMIN, ADMIN)
            );
        }
    }
}
