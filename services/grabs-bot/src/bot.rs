use crate::Live;
use crate::grabs::Button;
use serenity::all::{
    ComponentInteraction, Context, CreateInteractionResponse, CreateInteractionResponseFollowup,
    CreateInteractionResponseMessage, EventHandler, Interaction, Ready, UserId,
};
use serenity::async_trait;
use std::sync::{Arc, PoisonError};

const REFUSED: &str = "Seul l'administrateur peut piloter les téléchargements.";
const FAILED: &str = "L'action n'a pas pu être appliquée, réessaie dans une minute.";

pub struct Handler {
    pub admin: UserId,
    pub grabs: Arc<Live>,
}

#[derive(Debug, PartialEq)]
enum Reply<T> {
    Ignore,
    Refuse,
    Act(T),
}

fn decide(id: &str, user: UserId, admin: UserId) -> Reply<Button> {
    match Button::from_id(id) {
        None => Reply::Ignore,
        Some(_) if user != admin => Reply::Refuse,
        Some(button) => Reply::Act(button),
    }
}

impl Handler {
    async fn answer(
        &self,
        context: &Context,
        press: &ComponentInteraction,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let button = match decide(&press.data.custom_id, press.user.id, self.admin) {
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
            Reply::Act(button) => button,
        };
        press
            .create_response(context, CreateInteractionResponse::Acknowledge)
            .await?;
        let message = press.message.id.to_string();
        let grabs = Arc::clone(&self.grabs);
        let done = tokio::task::spawn_blocking(move || {
            grabs
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .press(&message, button)
        })
        .await?;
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
        assert_eq!(Reply::Act(Button::Launch), decide("launch", ADMIN, ADMIN));
    }
}
