//! What every tempo output reads: the decks and their beats, as one stream
//! of updates and one [`TempoReading`].
//!
//! Beats come from two places. A deck's ~5 Hz status mentions the beat it is
//! on, up to 200 ms after it began; the engine also reports each beat the
//! moment it happens. [`TempoFeed::reading`] prefers the latter while there
//! is a recent one, so a status sent just before a beat but read just after
//! it cannot bring the previous beat back.

use std::collections::BTreeMap;
use std::time::Duration;

use decktector_core::model::{DeckId, DeckState, NetworkState, PlayState};
use decktector_core::{DeckBeat, EngineEvent, EngineHandle};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::reading::{read_tempo, TempoReading};

/// How long a reported beat outranks the one in the deck's status. Beyond it
/// the deck no longer reports its beats, and its status is all there is. Two
/// seconds is one beat at 30 BPM, slower than anything a deck plays.
const BEAT_PACKET_FRESHNESS: Duration = Duration::from_secs(2);

/// What [`TempoFeed::next`] just took in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum FeedUpdate {
    /// Some deck's state changed, or a deck left.
    Decks,
    /// A deck reached a beat.
    Beat(DeckBeat),
    /// The engine started, stopped or changed its network state.
    Engine,
}

/// One output's view of the decks. Each output owns its own, so a slow one
/// never holds the others back.
pub(crate) struct TempoFeed {
    decks: BTreeMap<DeckId, DeckState>,
    /// The last beat each deck reported, forgotten when the deck stops.
    beats: BTreeMap<DeckId, DeckBeat>,
    network_state: NetworkState,
    events_rx: broadcast::Receiver<EngineEvent>,
    beats_rx: broadcast::Receiver<DeckBeat>,
}

impl TempoFeed {
    pub fn new(handle: &EngineHandle) -> Self {
        // Subscribed before the snapshot is taken: a change landing between
        // the two is then seen twice rather than never.
        let events_rx = handle.subscribe();
        let beats_rx = handle.subscribe_beats();
        let mut feed = Self {
            decks: BTreeMap::new(),
            beats: BTreeMap::new(),
            network_state: NetworkState::default(),
            events_rx,
            beats_rx,
        };
        feed.reload(handle);
        feed
    }

    /// Waits for the next change and takes it in. `None` once the engine is
    /// gone. Cancel-safe: nothing is taken off a channel without being
    /// applied, so it can be one branch of a `select!`.
    pub async fn next(&mut self, handle: &EngineHandle) -> Option<FeedUpdate> {
        loop {
            tokio::select! {
                // Beats first: they are the ones that cannot wait, and far
                // too few to starve the events. It also means a beat waiting
                // when its deck stops or leaves is forgotten with it.
                biased;
                beat = self.beats_rx.recv() => match beat {
                    Ok(beat) => {
                        self.beats.insert(beat.deck_id, beat);
                        return Some(FeedUpdate::Beat(beat));
                    }
                    // The beats missed are over; the next one is what counts.
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return None,
                },
                event = self.events_rx.recv() => match event {
                    Ok(EngineEvent::DeckState(deck)) => {
                        self.decks.insert(deck.deck_id, deck);
                    }
                    Ok(EngineEvent::DeviceDisconnected(device)) => {
                        self.decks.remove(&device.deck_id);
                    }
                    Ok(EngineEvent::NetworkState(state)) => {
                        self.network_state = state;
                        return Some(FeedUpdate::Engine);
                    }
                    Ok(_) => continue,
                    Err(RecvError::Lagged(_)) => self.reload(handle),
                    Err(RecvError::Closed) => return None,
                },
            }
            self.forget_stopped_beats();
            return Some(FeedUpdate::Decks);
        }
    }

    /// The decks' tempo right now, each playing deck on the last beat it
    /// reported or, without a recent one, on the beat its status mentions.
    pub fn reading(&self) -> TempoReading {
        let decks: Vec<DeckState> = self
            .decks
            .values()
            .map(|deck| DeckState {
                beat_in_measure: self.fresh_beat(deck.deck_id).or(deck.beat_in_measure),
                ..deck.clone()
            })
            .collect();
        read_tempo(&decks)
    }

    /// Whether no deck is playing or on air, a stopped deck with its fader
    /// open included.
    pub fn is_idle(&self) -> bool {
        !self
            .decks
            .values()
            .any(|deck| deck.is_on_air || deck.play_state == PlayState::Playing)
    }

    /// Whether the engine runs. Stopping it does not end the feed: the
    /// engine can be started again.
    pub fn engine_running(&self) -> bool {
        self.network_state != NetworkState::Offline
    }

    fn fresh_beat(&self, deck_id: DeckId) -> Option<u8> {
        self.beats
            .get(&deck_id)
            .filter(|beat| beat.at.elapsed() < BEAT_PACKET_FRESHNESS)
            .map(|beat| beat.beat_in_measure)
    }

    fn reload(&mut self, handle: &EngineHandle) {
        let snapshot = handle.snapshot();
        self.network_state = snapshot.network_state;
        self.decks = snapshot
            .decks
            .into_iter()
            .map(|deck| (deck.deck_id, deck))
            .collect();
    }

    /// Drops the beats of decks that are not playing or no longer there. A
    /// deck that stops and soon plays again (another track, say) starts from
    /// its status, not from the beat it stopped on.
    fn forget_stopped_beats(&mut self) {
        let decks = &self.decks;
        self.beats.retain(|deck_id, _| {
            decks
                .get(deck_id)
                .is_some_and(|deck| deck.play_state == PlayState::Playing)
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use decktector_core::model::DeviceInfo;

    use super::*;
    use crate::config::TempoSource;

    /// More than any of the engine's channels buffers.
    const MORE_THAN_BUFFERED: usize = 1_000;

    fn deck(deck_id: DeckId, beat: Option<u8>) -> DeckState {
        DeckState {
            deck_id,
            play_state: PlayState::Playing,
            is_master: deck_id == 1,
            is_synced: false,
            is_on_air: false,
            pitch: 0.0,
            track_bpm: Some(128.0),
            effective_bpm: Some(128.0),
            beat_in_measure: beat,
            track_id: None,
            playhead_ms: None,
            reported_at: 0.0,
            active_loop: None,
        }
    }

    fn stopped(deck_id: DeckId) -> DeckState {
        DeckState {
            play_state: PlayState::Paused,
            ..deck(deck_id, None)
        }
    }

    fn device(deck_id: DeckId) -> DeviceInfo {
        DeviceInfo {
            deck_id,
            name: format!("CDJ-{deck_id}"),
            ip: format!("192.168.1.{deck_id}"),
        }
    }

    fn beat(deck_id: DeckId, beat_in_measure: u8) -> DeckBeat {
        DeckBeat {
            deck_id,
            beat_in_measure,
            at: Instant::now(),
        }
    }

    fn beat_of(feed: &TempoFeed, deck_id: DeckId) -> Option<u8> {
        feed.reading()
            .source(TempoSource::Deck { deck_id })
            .and_then(|deck| deck.beat_in_measure)
    }

    /// Takes in everything already waiting. Each poll that finds nothing is
    /// dropped mid-wait, as a `select!` would.
    async fn drain(feed: &mut TempoFeed, handle: &EngineHandle) -> Vec<FeedUpdate> {
        let mut updates = Vec::new();
        loop {
            tokio::select! {
                biased;
                update = feed.next(handle) => updates.push(update.expect("a live engine")),
                () = std::future::ready(()) => return updates,
            }
        }
    }

    #[tokio::test]
    async fn a_new_feed_knows_the_decks_already_there() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(3)));

        let feed = TempoFeed::new(&handle);

        assert_eq!(beat_of(&feed, 1), Some(3));
        assert_eq!(feed.reading().master.and_then(|deck| deck.bpm), Some(128.0));
    }

    #[tokio::test]
    async fn a_beat_update_carries_the_reported_beat() {
        let handle = EngineHandle::new();
        let mut feed = TempoFeed::new(&handle);
        assert_eq!(drain(&mut feed, &handle).await, []);

        let reported = beat(1, 2);
        handle.report_beat(reported);
        handle.update_deck_state(deck(1, Some(2)));

        assert_eq!(
            drain(&mut feed, &handle).await,
            [FeedUpdate::Beat(reported), FeedUpdate::Decks]
        );
    }

    #[tokio::test]
    async fn a_fresh_beat_overrides_a_stale_status() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(1)));
        let mut feed = TempoFeed::new(&handle);

        handle.report_beat(beat(1, 2));
        drain(&mut feed, &handle).await;
        handle.update_deck_state(deck(1, Some(1)));
        drain(&mut feed, &handle).await;

        assert_eq!(beat_of(&feed, 1), Some(2));
        assert_eq!(
            feed.reading()
                .master
                .and_then(|master| master.beat_in_measure),
            Some(2)
        );
    }

    #[tokio::test]
    async fn status_beat_is_used_when_no_beat_packet_is_fresh() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(3)));
        let mut feed = TempoFeed::new(&handle);
        assert_eq!(beat_of(&feed, 1), Some(3));

        handle.report_beat(DeckBeat {
            at: Instant::now()
                .checked_sub(BEAT_PACKET_FRESHNESS)
                .expect("a clock past its first seconds"),
            ..beat(1, 2)
        });
        drain(&mut feed, &handle).await;

        assert_eq!(beat_of(&feed, 1), Some(3));
    }

    #[tokio::test]
    async fn a_disconnected_deck_leaves_the_reading() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(1)));
        let mut feed = TempoFeed::new(&handle);
        handle.report_beat(beat(1, 2));

        handle.device_disconnected(device(1));
        drain(&mut feed, &handle).await;
        assert_eq!(feed.reading(), TempoReading::default());

        // Back at once: its old beat is not.
        handle.update_deck_state(deck(1, Some(4)));
        drain(&mut feed, &handle).await;
        assert_eq!(beat_of(&feed, 1), Some(4));
    }

    #[tokio::test]
    async fn a_deck_that_stopped_does_not_resume_on_its_old_beat() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(3)));
        let mut feed = TempoFeed::new(&handle);
        handle.report_beat(beat(1, 3));

        handle.update_deck_state(stopped(1));
        drain(&mut feed, &handle).await;
        assert_eq!(beat_of(&feed, 1), None);

        handle.update_deck_state(deck(1, Some(1)));
        drain(&mut feed, &handle).await;
        assert_eq!(beat_of(&feed, 1), Some(1));
    }

    #[tokio::test]
    async fn a_beat_does_not_make_a_stopped_deck_play() {
        let handle = EngineHandle::new();
        handle.update_deck_state(stopped(1));
        let mut feed = TempoFeed::new(&handle);

        handle.report_beat(beat(1, 2));
        drain(&mut feed, &handle).await;

        assert_eq!(beat_of(&feed, 1), None);
    }

    #[tokio::test]
    async fn the_feed_knows_whether_the_engine_runs() {
        let handle = EngineHandle::new();
        let mut feed = TempoFeed::new(&handle);
        assert!(!feed.engine_running());

        handle.set_network_state(NetworkState::Searching);
        assert_eq!(drain(&mut feed, &handle).await, [FeedUpdate::Engine]);
        assert!(feed.engine_running());
        assert!(TempoFeed::new(&handle).engine_running());

        handle.set_network_state(NetworkState::Offline);
        drain(&mut feed, &handle).await;
        assert!(!feed.engine_running());
    }

    #[tokio::test]
    async fn missed_events_reload_the_decks() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(2, Some(1)));
        let mut feed = TempoFeed::new(&handle);

        handle.device_disconnected(device(2));
        for _ in 0..MORE_THAN_BUFFERED {
            handle.update_deck_state(deck(1, Some(4)));
        }
        // One update is enough: it catches up with everything at once.
        assert_eq!(feed.next(&handle).await, Some(FeedUpdate::Decks));

        assert_eq!(beat_of(&feed, 1), Some(4));
        assert_eq!(feed.reading().decks.len(), 1, "deck 2 left meanwhile");
    }

    #[tokio::test]
    async fn missed_beats_leave_the_latest_one() {
        let handle = EngineHandle::new();
        handle.update_deck_state(deck(1, Some(1)));
        let mut feed = TempoFeed::new(&handle);

        for _ in 0..MORE_THAN_BUFFERED {
            handle.report_beat(beat(1, 2));
        }
        handle.report_beat(beat(1, 3));
        drain(&mut feed, &handle).await;

        assert_eq!(beat_of(&feed, 1), Some(3));
    }
}
