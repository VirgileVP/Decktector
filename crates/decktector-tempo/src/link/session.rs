//! The Link session itself, behind a trait so the service can be tested
//! without the network.

use std::time::Instant;

use rusty_link::{AblLink, SessionState};
use tokio::sync::oneshot;

use super::align::BEATS_PER_BAR;

/// A Link session this app takes part in, left when dropped.
///
/// Opening one may block, and dropping one for good: see [`leave`]. The
/// methods only take locks held for an instant.
pub(crate) trait LinkSession: Send {
    fn tempo(&self) -> f64;
    /// From now on.
    fn set_tempo(&mut self, bpm: f64);
    /// Where in the bar the session is at `at`: 0 to 4.
    fn phase_at(&self, at: Instant) -> f64;
    /// Moves the bar, for every app of the session, so that it is at `phase`
    /// at `at`.
    fn force_phase_at(&mut self, phase: f64, at: Instant);
    /// How many other apps are in the session.
    fn peers(&self) -> u32;
}

/// Drops `session` on a thread of its own; the receiver ends once done.
///
/// Dropping waits for Link's network thread, which waits for as long as the
/// system does not let it send: a firewall asking the user what to do, for
/// one. Not on Tokio's blocking threads, which the runtime waits for when it
/// shuts down.
pub(super) fn leave(session: Box<dyn LinkSession>) -> oneshot::Receiver<()> {
    let (left_tx, left_rx) = oneshot::channel();
    let spawned = std::thread::Builder::new()
        .name("link-leave".to_string())
        .spawn(move || {
            drop(session);
            // Nobody waiting any more is fine.
            let _ = left_tx.send(());
        });
    if let Err(error) = spawned {
        // The closure, and the session with it, were dropped right here.
        tracing::warn!(%error, "no thread to leave the Ableton Link session on");
    }
    left_rx
}

/// A real session on the local network.
///
/// Goes through the calls Link has for application threads. Those for the
/// audio thread are for one real-time thread, which a Tokio task is not.
pub(super) struct NetworkSession {
    link: AblLink,
}

impl NetworkSession {
    /// Joins the session on the network, whose tempo then wins over
    /// `initial_bpm`, or starts one. Starts Link's own threads.
    /// A C++ exception thrown meanwhile cannot be caught from Rust and aborts the app.
    pub fn open(initial_bpm: f64) -> Self {
        let link = AblLink::new(initial_bpm);
        link.enable(true);
        Self { link }
    }

    fn state(&self) -> SessionState {
        let mut state = SessionState::new();
        self.link.capture_app_session_state(&mut state);
        state
    }

    /// `at` on Link's clock, which has its own origin.
    fn micros_at(&self, at: Instant) -> i64 {
        let elapsed = i64::try_from(at.elapsed().as_micros()).unwrap_or(i64::MAX);
        self.link.clock_micros().saturating_sub(elapsed)
    }
}

impl LinkSession for NetworkSession {
    fn tempo(&self) -> f64 {
        self.state().tempo()
    }

    fn set_tempo(&mut self, bpm: f64) {
        let mut state = self.state();
        state.set_tempo(bpm, self.link.clock_micros());
        self.link.commit_app_session_state(&state);
    }

    fn phase_at(&self, at: Instant) -> f64 {
        self.state()
            .phase_at_time(self.micros_at(at), BEATS_PER_BAR)
    }

    fn force_phase_at(&mut self, phase: f64, at: Instant) {
        let mut state = self.state();
        // Not `request_beat_at_time`, which waits for the other apps' bar.
        state.force_beat_at_time(phase, self.micros_at(at), BEATS_PER_BAR);
        self.link.commit_app_session_state(&state);
    }

    fn peers(&self) -> u32 {
        u32::try_from(self.link.num_peers()).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::{Deref, DerefMut};
    use std::thread::sleep;
    use std::time::Duration;

    use super::*;
    use crate::link::align::phase_error;

    /// Enough for apps already there to show up: they announce themselves
    /// several times a second.
    const LISTENING: Duration = Duration::from_secs(2);
    const PATIENCE: Duration = Duration::from_secs(10);

    /// Leaves its session without waiting for it, so that a stuck one does
    /// not hide why the test failed.
    struct Leaving(Option<NetworkSession>);

    impl Leaving {
        fn open(bpm: f64) -> Self {
            Self(Some(NetworkSession::open(bpm)))
        }
    }

    impl Deref for Leaving {
        type Target = NetworkSession;

        fn deref(&self) -> &NetworkSession {
            self.0.as_ref().expect("a session until dropped")
        }
    }

    impl DerefMut for Leaving {
        fn deref_mut(&mut self) -> &mut NetworkSession {
            self.0.as_mut().expect("a session until dropped")
        }
    }

    impl Drop for Leaving {
        fn drop(&mut self) {
            if let Some(session) = self.0.take() {
                leave(Box::new(session));
            }
        }
    }

    fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(start.elapsed() < PATIENCE, "never happened: {what}");
            sleep(Duration::from_millis(20));
        }
    }

    /// Changes nothing if there are other Link apps on the network, and fails.
    #[test]
    #[ignore = "opens Link on the local network: needs multicast and no other Link app"]
    fn two_real_sessions_share_the_tempo() {
        let mut leader = Leaving::open(120.0);
        sleep(LISTENING);
        assert_eq!(leader.peers(), 0, "other Link apps are on this network");

        let follower = Leaving::open(90.0);
        wait_until("the sessions meet", || {
            leader.peers() > 0 && follower.peers() > 0
        });
        assert_eq!((leader.peers(), follower.peers()), (1, 1));

        leader.set_tempo(128.0);
        wait_until("the tempo is shared", || {
            (follower.tempo() - 128.0).abs() < 0.005
        });

        // A beat 100 ms ago, half a bar away from where the session is.
        let beat = Instant::now() - Duration::from_millis(100);
        let phase = (leader.phase_at(beat) + 2.0) % BEATS_PER_BAR;
        leader.force_phase_at(phase, beat);
        assert!(phase_error(leader.phase_at(beat), phase).abs() < 0.01);
        wait_until("the bar is shared", || {
            phase_error(follower.phase_at(beat), phase).abs() < 0.02
        });

        drop(leader);
        wait_until("the leader is gone", || follower.peers() == 0);
    }
}
