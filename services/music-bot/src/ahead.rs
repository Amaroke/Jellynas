use crate::player::Track;
use std::future::Future;
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

const FRESH: Duration = Duration::from_secs(4 * 60 * 60);

pub struct Ahead<T> {
    track: Track,
    since: Instant,
    load: JoinHandle<Result<T, String>>,
}

impl<T: Send + 'static> Ahead<T> {
    pub fn start(
        track: Track,
        load: impl Future<Output = Result<T, String>> + Send + 'static,
    ) -> Ahead<T> {
        Ahead {
            track,
            since: Instant::now(),
            load: tokio::spawn(load),
        }
    }

    pub fn is_for(&self, track: &Track) -> bool {
        self.track == *track && self.since.elapsed() < FRESH
    }

    pub async fn finish(mut self) -> Option<T> {
        (&mut self.load).await.ok()?.ok()
    }
}

impl<T> Drop for Ahead<T> {
    fn drop(&mut self) {
        self.load.abort();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::track;
    use std::future::pending;
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn the_next_track_is_ready_before_its_turn() {
        let ahead = Ahead::start(track(1), async { Ok("audio") });
        assert!(ahead.is_for(&track(1)));
        assert!(!ahead.is_for(&track(2)));
        assert_eq!(Some("audio"), ahead.finish().await);
    }

    #[tokio::test]
    async fn a_failed_load_gives_nothing() {
        let ahead: Ahead<()> = Ahead::start(track(1), async { Err("gone".into()) });
        assert_eq!(None, ahead.finish().await);
    }

    #[tokio::test]
    async fn an_old_load_is_not_used() {
        let mut ahead = Ahead::start(track(1), async { Ok(()) });
        ahead.since = Instant::now().checked_sub(FRESH).unwrap();
        assert!(!ahead.is_for(&track(1)));
    }

    #[tokio::test]
    async fn a_track_no_longer_next_stops_loading() {
        let (held, stopped) = oneshot::channel::<()>();
        let ahead: Ahead<()> = Ahead::start(track(1), async move {
            let _held = held;
            pending().await
        });
        drop(ahead);
        assert!(stopped.await.is_err());
    }
}
