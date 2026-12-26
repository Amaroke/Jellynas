use crate::player::Track;

pub const ROLE: &str = "MusicDJ";
pub const NICKNAME: &str = "BigG du RJ";
const ALONE_SECONDS: u64 = 60;
const IDLE_SECONDS: u64 = 300;
const LOST_SECONDS: u64 = 30;
const VOICE_STATUS_SIZE: usize = 500;
const ACTIVITY_SIZE: usize = 128;

pub fn dj_refusal(dj: bool) -> Option<String> {
    (!dj).then(|| format!("Il faut le rôle {ROLE} pour commander le bot musique."))
}

pub fn play_refusal(dj: bool, user: Option<u64>, bot: Option<u64>, busy: bool) -> Option<String> {
    dj_refusal(dj).or_else(|| match (user, bot) {
        (None, _) => Some("Rejoins d'abord un salon vocal.".into()),
        (Some(user), Some(bot)) if user != bot && busy => {
            Some("Le bot musique joue déjà dans un autre salon vocal.".into())
        }
        _ => None,
    })
}

pub fn control_refusal(dj: bool, user: Option<u64>, bot: Option<u64>) -> Option<String> {
    dj_refusal(dj).or_else(|| match bot {
        None => Some("Le bot musique n'est dans aucun salon vocal.".into()),
        _ if user != bot => Some("Rejoins d'abord le salon vocal du bot musique.".into()),
        _ => None,
    })
}

pub fn should_leave(
    now: u64,
    alone_since: Option<u64>,
    idle_since: Option<u64>,
    lost_since: Option<u64>,
) -> bool {
    let over = |since: Option<u64>, limit| since.is_some_and(|since| now - since >= limit);
    over(alone_since, ALONE_SECONDS)
        || over(idle_since, IDLE_SECONDS)
        || over(lost_since, LOST_SECONDS)
}

pub fn activity(track: Option<&Track>) -> Option<String> {
    track
        .map(|track| cut(track.title.trim(), ACTIVITY_SIZE))
        .filter(|title| !title.is_empty())
}

pub fn voice_status(track: Option<&Track>) -> String {
    track.map_or(String::new(), |track| {
        cut(&track.label(), VOICE_STATUS_SIZE)
    })
}

pub fn cut(text: &str, size: usize) -> String {
    if text.chars().count() <= size {
        return text.into();
    }
    text.chars().take(size - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::track;

    #[test]
    fn only_a_dj_commands() {
        assert!(play_refusal(false, Some(1), None, false).is_some());
        assert!(control_refusal(false, Some(1), Some(1)).is_some());
    }

    #[test]
    fn play_needs_a_voice_channel() {
        assert_eq!(
            Some("Rejoins d'abord un salon vocal.".into()),
            play_refusal(true, None, None, false)
        );
    }

    #[test]
    fn play_is_refused_while_busy_elsewhere() {
        assert!(play_refusal(true, Some(1), Some(2), true).is_some());
        assert_eq!(None, play_refusal(true, Some(1), Some(2), false));
        assert_eq!(None, play_refusal(true, Some(1), Some(1), true));
        assert_eq!(None, play_refusal(true, Some(1), None, false));
    }

    #[test]
    fn controls_need_the_same_channel() {
        assert!(control_refusal(true, Some(1), None).is_some());
        assert!(control_refusal(true, Some(2), Some(1)).is_some());
        assert!(control_refusal(true, None, Some(1)).is_some());
        assert_eq!(None, control_refusal(true, Some(1), Some(1)));
    }

    #[test]
    fn it_leaves_after_a_minute_alone() {
        assert!(!should_leave(100, Some(101 - ALONE_SECONDS), None, None));
        assert!(should_leave(100, Some(100 - ALONE_SECONDS), None, None));
    }

    #[test]
    fn it_leaves_after_five_minutes_idle() {
        assert!(!should_leave(1000, None, Some(1001 - IDLE_SECONDS), None));
        assert!(should_leave(1000, None, Some(1000 - IDLE_SECONDS), None));
    }

    #[test]
    fn it_leaves_when_the_voice_connection_stays_down() {
        assert!(!should_leave(100, None, None, Some(101 - LOST_SECONDS)));
        assert!(should_leave(100, None, None, Some(100 - LOST_SECONDS)));
    }

    #[test]
    fn the_activity_is_the_title_of_the_track() {
        assert_eq!(Some("Song 1".into()), activity(Some(&track(1))));
    }

    #[test]
    fn the_activity_is_cut_to_the_discord_limit() {
        let mut long = track(1);
        long.title = "É".repeat(200);
        let found = activity(Some(&long)).unwrap();
        assert_eq!(ACTIVITY_SIZE, found.chars().count());
        assert!(found.ends_with('…'));
    }

    #[test]
    fn the_voice_channel_shows_the_artist_and_the_title() {
        assert_eq!("Artist - Song 1", voice_status(Some(&track(1))));
        assert_eq!("", voice_status(None));
    }

    #[test]
    fn the_voice_status_is_cut_to_the_discord_limit() {
        let mut long = track(1);
        long.title = "a".repeat(600);
        assert_eq!(500, voice_status(Some(&long)).chars().count());
    }

    #[test]
    fn the_activity_clears_without_a_track() {
        let mut blank = track(1);
        blank.title = " ".into();
        assert_eq!(None, activity(None));
        assert_eq!(None, activity(Some(&blank)));
    }
}
