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

impl Handler {
    async fn answer(
        &self,
        context: &Context,
        press: &ComponentInteraction,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if press.user.id != self.admin {
            let refusal = CreateInteractionResponseMessage::new()
                .content(REFUSED)
                .ephemeral(true);
            press
                .create_response(context, CreateInteractionResponse::Message(refusal))
                .await?;
            return Ok(());
        }
        press
            .create_response(context, CreateInteractionResponse::Acknowledge)
            .await?;
        let button = Button::from_id(&press.data.custom_id).ok_or("unknown button")?;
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
