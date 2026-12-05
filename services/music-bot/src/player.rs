use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Aurral { id: String, cover: String },
    YouTube(String),
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: Source,
}

impl Track {
    pub fn label(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} - {}", self.artist, self.title)
        }
    }
}

#[derive(Default)]
pub struct Player {
    rng: fastrand::Rng,
    pub queue: VecDeque<Track>,
    pub shuffle: bool,
    deck: Vec<Track>,
    pub current: Option<Track>,
}

impl Player {
    pub fn add(&mut self, mut tracks: Vec<Track>, shuffled: bool) {
        if shuffled {
            self.rng.shuffle(&mut tracks);
        }
        self.queue.extend(tracks);
    }

    pub fn start_shuffle(&mut self) -> bool {
        !std::mem::replace(&mut self.shuffle, true)
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        self.shuffle = !self.shuffle;
        self.shuffle
    }

    pub fn needs_library(&self) -> bool {
        self.shuffle && self.queue.is_empty() && self.deck.is_empty()
    }

    pub fn refill(&mut self, mut deck: Vec<Track>) {
        self.rng.shuffle(&mut deck);
        if deck.len() > 1 && deck.last() == self.current.as_ref() {
            let last = deck.len() - 1;
            deck.swap(0, last);
        }
        self.shuffle = self.shuffle && !deck.is_empty();
        self.deck = deck;
    }

    pub fn advance(&mut self) -> Option<Track> {
        self.current = self
            .queue
            .pop_front()
            .or_else(|| self.deck.pop().filter(|_| self.shuffle));
        self.current.clone()
    }

    pub fn next(&self) -> Option<&Track> {
        self.queue
            .front()
            .or_else(|| self.deck.last().filter(|_| self.shuffle))
    }

    pub fn stop(&mut self) {
        self.queue.clear();
        self.deck.clear();
        self.shuffle = false;
        self.current = None;
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn track(number: usize) -> Track {
        Track {
            title: format!("Song {number}"),
            artist: "Artist".into(),
            album: "Album".into(),
            source: Source::Aurral {
                id: format!("song:{number}"),
                cover: "album:1".into(),
            },
        }
    }

    fn library() -> Vec<Track> {
        (0..10).map(track).collect()
    }

    fn player() -> Player {
        Player {
            rng: fastrand::Rng::with_seed(4),
            ..Player::default()
        }
    }

    fn sorted(mut tracks: Vec<Track>) -> Vec<Track> {
        tracks.sort_by_key(|track| track.title.clone());
        tracks
    }

    #[test]
    fn the_queue_plays_in_order_then_stops() {
        let mut player = player();
        player.add(library()[..3].to_vec(), false);
        let played: Vec<Track> = (0..3).filter_map(|_| player.advance()).collect();
        assert_eq!(library()[..3], played);
        assert_eq!(None, player.advance());
    }

    #[test]
    fn the_shuffle_plays_every_track_once_before_a_repeat() {
        let mut player = player();
        player.start_shuffle();
        player.refill(library());
        let played: Vec<Track> = (0..10).filter_map(|_| player.advance()).collect();
        assert_eq!(library(), sorted(played));
        assert!(player.needs_library());
    }

    #[test]
    fn the_shuffle_never_plays_a_track_twice_in_a_row() {
        let mut player = player();
        player.start_shuffle();
        let mut previous = None;
        for _ in 0..200 {
            if player.needs_library() {
                player.refill(library());
            }
            let current = player.advance();
            assert_ne!(previous, current);
            previous = current;
        }
    }

    #[test]
    fn the_queue_comes_before_the_shuffle() {
        let mut player = player();
        player.start_shuffle();
        player.refill(library());
        player.advance();
        player.add(vec![track(99)], false);
        assert_eq!(Some(&track(99)), player.next());
        assert_eq!(Some(track(99)), player.advance());
        let next = player.next().cloned();
        assert!(library().contains(next.as_ref().unwrap()));
        assert_eq!(next, player.advance());
    }

    #[test]
    fn the_shuffle_is_not_started_twice() {
        let mut player = player();
        assert!(player.start_shuffle());
        assert!(!player.start_shuffle());
    }

    #[test]
    fn the_shuffle_turns_off_and_back_on() {
        let mut player = player();
        player.start_shuffle();
        player.refill(library());
        player.add(vec![track(99)], false);
        assert!(!player.toggle_shuffle());
        assert_eq!(Some(track(99)), player.advance());
        assert_eq!(None, player.next());
        assert!(player.toggle_shuffle());
        assert!(library().contains(player.next().unwrap()));
    }

    #[test]
    fn a_library_read_after_the_shuffle_turned_off_keeps_it_off() {
        let mut player = player();
        player.start_shuffle();
        player.toggle_shuffle();
        player.refill(library());
        assert!(!player.shuffle);
        assert_eq!(None, player.advance());
    }

    #[test]
    fn an_empty_library_turns_the_shuffle_off() {
        let mut player = player();
        player.start_shuffle();
        player.refill(vec![]);
        assert!(!player.shuffle);
        assert_eq!(None, player.advance());
    }

    #[test]
    fn an_artist_is_queued_in_random_order() {
        let mut player = player();
        player.add(library(), true);
        let queued: Vec<Track> = player.queue.iter().cloned().collect();
        assert_ne!(library(), queued);
        assert_eq!(library(), sorted(queued));
    }

    #[test]
    fn stop_clears_everything() {
        let mut player = player();
        player.add(library(), false);
        player.start_shuffle();
        player.advance();
        player.stop();
        assert_eq!(
            (0, false, None, None),
            (
                player.queue.len(),
                player.shuffle,
                player.current.as_ref(),
                player.next()
            )
        );
    }
}
