use crate::message::{MASK, MINE};
use crate::offers::{Choice, Offers};
use jiff::Timestamp;
use serenity::all::{
    ComponentInteraction, Context, CreateInteractionResponse, CreateInteractionResponseFollowup,
    CreateInteractionResponseMessage, EventHandler, Interaction, Ready, UserId,
};
use serenity::async_trait;
use std::sync::{Arc, Mutex, PoisonError};

const REFUSED: &str = "Seul l'administrateur peut choisir les jeux.";
const FAILED: &str = "Le choix n'a pas pu être appliqué, réessaie dans une minute.";

pub struct Handler {
    pub admin: UserId,
    pub offers: Arc<Mutex<Offers>>,
}

fn choice(id: &str) -> Option<Choice> {
    match id {
        MINE => Some(Choice::Mined),
        MASK => Some(Choice::Masked),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
enum Reply<T> {
    Ignore,
    Refuse,
    Act(T),
}

fn decide(id: &str, user: UserId, admin: UserId) -> Reply<Choice> {
    match choice(id) {
        None => Reply::Ignore,
        Some(_) if user != admin => Reply::Refuse,
        Some(choice) => Reply::Act(choice),
    }
}

impl Handler {
    async fn answer(
        &self,
        context: &Context,
        press: &ComponentInteraction,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let choice = match decide(&press.data.custom_id, press.user.id, self.admin) {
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
            Reply::Act(choice) => choice,
        };
        press
            .create_response(context, CreateInteractionResponse::Acknowledge)
            .await?;
        let message = press.message.id.to_string();
        let offers = Arc::clone(&self.offers);
        let done = tokio::task::spawn_blocking(move || {
            offers.lock().unwrap_or_else(PoisonError::into_inner).press(
                &message,
                choice,
                Timestamp::now().as_second(),
            )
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
        assert_eq!(Reply::Ignore, decide("launch", ADMIN, ADMIN));
        assert_eq!(Reply::Ignore, decide("pause", FRIEND, ADMIN));
    }

    #[test]
    fn only_the_admin_chooses_the_games() {
        assert_eq!(Reply::Refuse, decide("mine", FRIEND, ADMIN));
        assert_eq!(Reply::Act(Choice::Mined), decide("mine", ADMIN, ADMIN));
    }

    #[test]
    fn each_button_makes_its_choice() {
        assert_eq!(Some(Choice::Mined), choice("mine"));
        assert_eq!(Some(Choice::Masked), choice("mask"));
        assert_eq!(None, choice("other"));
    }
}
