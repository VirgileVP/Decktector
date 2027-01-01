//! The Ableton Link output service: holds a session while the output is
//! enabled, and leads it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use decktector_core::{DeckBeat, Engine, EngineHandle};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, watch};
use tokio::task::spawn_blocking;
use tokio::time::{interval, timeout, MissedTickBehavior};
use ts_rs::TS;

use super::align::{beat_phase, phase_error, BeatAligner};
use super::session::{leave, LinkSession, NetworkSession};
use crate::config::TempoSource;
use crate::feed::{FeedUpdate, TempoFeed};
use crate::reading::DeckTempo;
use crate::service::{lock, STATUS_BUFFER};

/// How often the number of apps is read again.
const PEERS_PERIOD: Duration = Duration::from_secs(1);

/// How long to wait for a session to be left, normally a matter of
/// milliseconds, before going on without it.
const LEAVE_PATIENCE: Duration = Duration::from_secs(2);

/// The tempo of a session opened before any deck has one.
const INITIAL_BPM: f64 = 120.0;

/// The tempos Link can carry.
const LINK_BPM: std::ops::RangeInclusive<f64> = 20.0..=999.0;

/// How far the session's tempo may be from the deck's.
const BPM_TOLERANCE: f64 = 0.005;

/// Settings of the Ableton Link output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "LinkOutputConfig.ts")]
pub struct LinkOutputConfig {
    pub enabled: bool,
    /// The deck whose tempo and bar the session gets.
    pub source: TempoSource,
}

impl Default for LinkOutputConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source: TempoSource::Master,
        }
    }
}

/// What the settings panel renders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "LinkOutputStatus.ts")]
pub struct LinkOutputStatus {
    /// Whether the app is in a Link session.
    pub running: bool,
    /// How many other apps are in it.
    pub peers: u32,
    /// The last tempo given to the session, which keeps it when the deck
    /// stops. `None` until one is.
    pub bpm: Option<f64>,
}

/// Opens a session at a given tempo. May block.
type OpenSession = Arc<dyn Fn(f64) -> Box<dyn LinkSession> + Send + Sync>;

/// Leads an Ableton Link session with the decks' tempo and bar.
///
/// Same shape as [`crate::TempoOutputService`]: construction does no I/O,
/// [`Self::run`] is the async worker.
pub struct LinkOutputService {
    engine: Arc<dyn Engine>,
    open_session: OpenSession,
    config_tx: watch::Sender<LinkOutputConfig>,
    status_tx: broadcast::Sender<LinkOutputStatus>,
    last_status: Mutex<LinkOutputStatus>,
}

impl LinkOutputService {
    pub fn new(engine: Arc<dyn Engine>) -> Arc<Self> {
        Self::with_sessions(
            engine,
            Arc::new(|bpm| Box::new(NetworkSession::open(bpm)) as Box<dyn LinkSession>),
        )
    }

    fn with_sessions(engine: Arc<dyn Engine>, open_session: OpenSession) -> Arc<Self> {
        Arc::new(Self {
            engine,
            open_session,
            config_tx: watch::channel(LinkOutputConfig::default()).0,
            status_tx: broadcast::channel(STATUS_BUFFER).0,
            last_status: Mutex::new(LinkOutputStatus::default()),
        })
    }

    /// Applies `config`. Another source is followed within the same session;
    /// only disabling leaves it.
    pub fn set_config(&self, config: LinkOutputConfig) {
        self.config_tx.send_if_modified(|current| {
            let changed = *current != config;
            *current = config;
            changed
        });
    }

    /// Subscribes to status changes. Pair with [`Self::status`] to hydrate a
    /// fresh listener — changes emitted before this call are not replayed.
    pub fn subscribe(&self) -> broadcast::Receiver<LinkOutputStatus> {
        self.status_tx.subscribe()
    }

    pub fn status(&self) -> LinkOutputStatus {
        *lock(&self.last_status)
    }

    /// Runs until the engine's event stream closes. The session only exists
    /// while the output is enabled and the engine runs.
    pub async fn run(self: Arc<Self>) {
        let mut inputs = Inputs::new(self.engine.handle(), self.config_tx.subscribe());
        loop {
            while !inputs.session_wanted() {
                if inputs.next().await.is_none() {
                    return;
                }
            }

            let Some(mut session) = self.open(&inputs).await else {
                // Not tried again by itself: nothing says it would do better.
                loop {
                    match inputs.next().await {
                        Some(Input::Config) => break,
                        Some(Input::Decks(_)) => {}
                        None => return,
                    }
                }
                continue;
            };
            let end = self.lead(session.as_mut(), &mut inputs).await;
            match timeout(LEAVE_PATIENCE, leave(session)).await {
                Ok(_) => tracing::info!("left the Ableton Link session"),
                Err(_) => tracing::warn!("Ableton Link is stuck: going on without waiting for it"),
            }
            self.publish_status(LinkOutputStatus::default());
            if end == LeadEnd::EngineGone {
                return;
            }
        }
    }

    /// Opens a session, off the runtime's threads: Link starts its own ones.
    async fn open(&self, inputs: &Inputs<'_>) -> Option<Box<dyn LinkSession>> {
        let bpm = inputs
            .source()
            .and_then(|deck| sendable_bpm(&deck))
            .unwrap_or(INITIAL_BPM);
        let open_session = Arc::clone(&self.open_session);
        match spawn_blocking(move || open_session(bpm)).await {
            Ok(session) => {
                tracing::info!("joined an Ableton Link session");
                Some(session)
            }
            Err(error) => {
                tracing::error!(%error, "failed to open an Ableton Link session");
                None
            }
        }
    }

    /// Keeps `session` on the source deck until it is no longer wanted.
    async fn lead(&self, session: &mut dyn LinkSession, inputs: &mut Inputs<'_>) -> LeadEnd {
        let mut aligner = BeatAligner::default();
        let mut status = LinkOutputStatus {
            running: true,
            peers: session.peers(),
            bpm: None,
        };
        let mut refresh = interval(PEERS_PERIOD);
        refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            // Without a source, or one that is stopped or whose tempo is
            // unknown, the session goes on as it is.
            if let Some(deck) = inputs.source() {
                aligner.follow(deck.deck_id);
                if let Some(bpm) = sendable_bpm(&deck) {
                    if (session.tempo() - bpm).abs() > BPM_TOLERANCE {
                        session.set_tempo(bpm);
                        status.bpm = Some(bpm);
                    } else {
                        // Close enough; shown as it is in the session.
                        status.bpm = Some(session.tempo());
                    }
                }
            }
            self.publish_status(status);

            tokio::select! {
                input = inputs.next() => match input {
                    Some(Input::Decks(FeedUpdate::Beat(beat))) => {
                        align(session, &mut aligner, inputs.source(), beat);
                    }
                    Some(_) => {}
                    None => return LeadEnd::EngineGone,
                },
                _ = refresh.tick() => status.peers = session.peers(),
            }
            if !inputs.session_wanted() {
                return LeadEnd::NotWanted;
            }
        }
    }

    /// Stores `status` and broadcasts it, only if it differs from the last.
    fn publish_status(&self, status: LinkOutputStatus) {
        {
            let mut last = lock(&self.last_status);
            if *last == status {
                return;
            }
            *last = status;
        }
        // No subscribers yet (window still opening) is not an error.
        let _ = self.status_tx.send(status);
    }
}

/// Why a session is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeadEnd {
    /// The output was disabled or the engine stopped.
    NotWanted,
    /// The engine, or the service, was dropped.
    EngineGone,
}

/// What the output reacts to.
enum Input {
    Config,
    Decks(FeedUpdate),
}

/// The config and the decks.
struct Inputs<'a> {
    handle: &'a EngineHandle,
    feed: TempoFeed,
    config_rx: watch::Receiver<LinkOutputConfig>,
}

impl<'a> Inputs<'a> {
    fn new(handle: &'a EngineHandle, config_rx: watch::Receiver<LinkOutputConfig>) -> Self {
        Self {
            handle,
            feed: TempoFeed::new(handle),
            config_rx,
        }
    }

    /// Waits for the next change; `None` once there will be no more.
    /// Cancel-safe, like [`TempoFeed::next`].
    async fn next(&mut self) -> Option<Input> {
        tokio::select! {
            biased;
            changed = self.config_rx.changed() => changed.ok().map(|()| Input::Config),
            update = self.feed.next(self.handle) => update.map(Input::Decks),
        }
    }

    fn session_wanted(&self) -> bool {
        self.config_rx.borrow().enabled && self.feed.engine_running()
    }

    /// The deck to follow, `None` while there is no such deck.
    fn source(&self) -> Option<DeckTempo> {
        let source = self.config_rx.borrow().source;
        self.feed.reading().source(source).copied()
    }
}

/// The deck's tempo, if it plays and Link can carry it.
fn sendable_bpm(deck: &DeckTempo) -> Option<f64> {
    deck.bpm.filter(|bpm| LINK_BPM.contains(bpm))
}

/// Checks the session against a beat, and moves its bar if it is off for
/// good. Only the source deck's beats count.
fn align(
    session: &mut dyn LinkSession,
    aligner: &mut BeatAligner,
    source: Option<DeckTempo>,
    beat: DeckBeat,
) {
    let on_source =
        source.is_some_and(|deck| deck.deck_id == beat.deck_id && sendable_bpm(&deck).is_some());
    let Some(expected) = beat_phase(beat.beat_in_measure).filter(|_| on_source) else {
        return;
    };
    // At the beat's own instant: it is a little in the past already.
    if aligner.is_off(phase_error(session.phase_at(beat.at), expected)) {
        session.force_phase_at(expected, beat.at);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use async_trait::async_trait;
    use decktector_core::model::{DeckId, DeckState, NetworkState, PlayState};
    use tokio::time::sleep;

    use super::*;

    /// Bounds what must happen. On a paused clock, no one waits for it.
    const PATIENCE: Duration = Duration::from_secs(60);
    /// Long enough for everything under way to be done, less than
    /// [`PEERS_PERIOD`].
    const SETTLE: Duration = Duration::from_millis(10);

    struct FakeEngine {
        handle: EngineHandle,
    }

    #[async_trait]
    impl Engine for FakeEngine {
        async fn start(&self) -> anyhow::Result<()> {
            self.handle.set_network_state(NetworkState::Connected);
            Ok(())
        }

        async fn stop(&self) -> anyhow::Result<()> {
            self.handle.set_network_state(NetworkState::Offline);
            Ok(())
        }

        fn handle(&self) -> &EngineHandle {
            &self.handle
        }
    }

    /// A Link session as every app in it sees it.
    struct FakeLink {
        tempo: f64,
        /// An instant and the phase there.
        anchor: (Instant, f64),
        peers: u32,
        /// How many sessions were opened, and how many still are.
        opened: u32,
        open: u32,
        tempos_set: Vec<f64>,
        phases_forced: Vec<(f64, Instant)>,
        /// Whether leaving never ends.
        stuck: bool,
    }

    struct FakeSession(Arc<Mutex<FakeLink>>);

    impl Drop for FakeSession {
        fn drop(&mut self) {
            while lock(&self.0).stuck {
                std::thread::sleep(Duration::from_millis(1));
            }
            lock(&self.0).open -= 1;
        }
    }

    impl LinkSession for FakeSession {
        fn tempo(&self) -> f64 {
            lock(&self.0).tempo
        }

        fn set_tempo(&mut self, bpm: f64) {
            let mut link = lock(&self.0);
            link.tempo = bpm;
            link.tempos_set.push(bpm);
        }

        fn phase_at(&self, at: Instant) -> f64 {
            let link = lock(&self.0);
            let (instant, phase) = link.anchor;
            let seconds = if at >= instant {
                (at - instant).as_secs_f64()
            } else {
                -(instant - at).as_secs_f64()
            };
            (phase + seconds * link.tempo / 60.0).rem_euclid(4.0)
        }

        fn force_phase_at(&mut self, phase: f64, at: Instant) {
            let mut link = lock(&self.0);
            link.anchor = (at, phase);
            link.phases_forced.push((phase, at));
        }

        fn peers(&self) -> u32 {
            lock(&self.0).peers
        }
    }

    struct Rig {
        engine: Arc<FakeEngine>,
        service: Arc<LinkOutputService>,
        link: Arc<Mutex<FakeLink>>,
        /// When the session is at the start of a bar.
        origin: Instant,
    }

    impl Rig {
        /// A service following `source`, already in a session.
        async fn start(source: TempoSource) -> Self {
            let origin = Instant::now();
            let link = Arc::new(Mutex::new(FakeLink {
                tempo: 0.0,
                anchor: (origin, 0.0),
                peers: 0,
                opened: 0,
                open: 0,
                tempos_set: Vec::new(),
                phases_forced: Vec::new(),
                stuck: false,
            }));
            let engine = Arc::new(FakeEngine {
                handle: EngineHandle::new(),
            });
            engine.start().await.unwrap();
            let service = LinkOutputService::with_sessions(engine.clone(), {
                let link = Arc::clone(&link);
                Arc::new(move |bpm| {
                    let mut state = lock(&link);
                    state.tempo = bpm;
                    state.opened += 1;
                    state.open += 1;
                    Box::new(FakeSession(Arc::clone(&link))) as Box<dyn LinkSession>
                })
            });
            tokio::spawn(service.clone().run());
            let rig = Self {
                engine,
                service,
                link,
                origin,
            };
            rig.set_config(true, source);
            rig.wait_until_running(true).await;
            rig
        }

        fn set_config(&self, enabled: bool, source: TempoSource) {
            self.service
                .set_config(LinkOutputConfig { enabled, source });
        }

        async fn wait_until_running(&self, running: bool) {
            timeout(PATIENCE, async {
                while self.service.status().running != running {
                    sleep(Duration::from_millis(1)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("still {:?}", self.service.status()));
        }

        /// Sessions are left on a real thread, which the paused clock does
        /// not wait for.
        async fn wait_until_left(&self) {
            let start = Instant::now();
            while self.link().open > 0 {
                assert!(start.elapsed() < PATIENCE, "still in the session");
                sleep(Duration::from_millis(1)).await;
            }
        }

        async fn update_deck(&self, deck: DeckState) {
            self.engine.handle.update_deck_state(deck);
            sleep(SETTLE).await;
        }

        /// Deck `deck_id` reaches beat `beat_in_measure`, `beats` after the
        /// session's origin at 120 BPM.
        async fn beat(&self, deck_id: DeckId, beat_in_measure: u8, beats: f64) {
            self.engine.handle.report_beat(DeckBeat {
                deck_id,
                beat_in_measure,
                at: self.at(beats),
            });
            sleep(SETTLE).await;
        }

        fn at(&self, beats: f64) -> Instant {
            self.origin + Duration::from_secs_f64(beats * 0.5)
        }

        fn link(&self) -> std::sync::MutexGuard<'_, FakeLink> {
            lock(&self.link)
        }
    }

    fn deck(deck_id: DeckId, is_master: bool, bpm: f64) -> DeckState {
        DeckState {
            deck_id,
            play_state: PlayState::Playing,
            is_master,
            is_synced: false,
            is_on_air: false,
            pitch: 0.0,
            track_bpm: Some(bpm),
            effective_bpm: Some(bpm),
            beat_in_measure: None,
            track_id: None,
            playhead_ms: None,
            reported_at: 0.0,
            active_loop: None,
        }
    }

    fn paused(deck: DeckState) -> DeckState {
        DeckState {
            play_state: PlayState::Paused,
            ..deck
        }
    }

    #[test]
    fn off_and_on_the_master_by_default() {
        assert_eq!(
            LinkOutputConfig::default(),
            LinkOutputConfig {
                enabled: false,
                source: TempoSource::Master
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn follows_the_master_tempo() {
        let rig = Rig::start(TempoSource::Master).await;
        assert_eq!(rig.service.status().bpm, None);

        rig.update_deck(deck(2, false, 90.0)).await;
        assert_eq!(rig.link().tempos_set, [0.0; 0]);

        rig.update_deck(deck(1, true, 128.0)).await;
        rig.update_deck(deck(1, true, 128.004)).await;
        rig.update_deck(deck(1, true, 128.02)).await;

        assert_eq!(rig.link().tempos_set, [128.0, 128.02]);
        assert_eq!(rig.service.status().bpm, Some(128.02));
    }

    #[tokio::test(start_paused = true)]
    async fn follows_the_chosen_deck() {
        let rig = Rig::start(TempoSource::Deck { deck_id: 2 }).await;

        rig.update_deck(deck(1, true, 128.0)).await;
        rig.update_deck(deck(2, false, 90.0)).await;
        assert_eq!(rig.link().tempos_set, [90.0]);

        // Another source does not leave the session.
        rig.set_config(true, TempoSource::Deck { deck_id: 1 });
        sleep(SETTLE).await;
        assert_eq!(rig.link().tempos_set, [90.0, 128.0]);
        assert_eq!(rig.link().opened, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_tempo_link_cannot_carry_is_not_sent() {
        let rig = Rig::start(TempoSource::Master).await;

        for bpm in [0.0, 19.9, 999.1, f64::NAN] {
            rig.update_deck(deck(1, true, bpm)).await;
        }
        rig.update_deck(DeckState {
            effective_bpm: None,
            ..deck(1, true, 128.0)
        })
        .await;
        // Nor is the bar of a deck whose tempo is unknown.
        for beats in [0.5, 1.5, 2.5] {
            rig.beat(1, 1, beats).await;
        }

        assert_eq!(rig.link().tempos_set, [0.0; 0]);
        assert_eq!(rig.link().phases_forced, []);
        assert_eq!(rig.service.status().bpm, None);
    }

    #[tokio::test(start_paused = true)]
    async fn takes_back_a_tempo_changed_by_a_peer() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 128.0)).await;

        rig.link().tempo = 100.0;
        // Even if nothing comes from the decks.
        sleep(PEERS_PERIOD).await;

        assert_eq!(rig.link().tempo, 128.0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_paused_master_keeps_the_last_tempo() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 128.0)).await;

        rig.update_deck(paused(deck(1, true, 130.0))).await;
        for beats in [0.5, 1.5, 2.5] {
            rig.beat(1, 1, beats).await;
        }
        sleep(PEERS_PERIOD * 3).await;

        assert_eq!(rig.link().tempos_set, [128.0]);
        assert_eq!(rig.link().phases_forced, []);
        assert_eq!(
            rig.service.status(),
            LinkOutputStatus {
                running: true,
                peers: 0,
                bpm: Some(128.0)
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_bar_is_moved_to_where_the_deck_was_at_the_beat() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;

        // On the session's beats, at most a little late.
        rig.beat(1, 1, 0.0).await;
        rig.beat(1, 2, 1.04).await;
        // One late beat is not enough.
        rig.beat(1, 3, 2.3).await;
        rig.beat(1, 4, 3.0).await;
        assert_eq!(rig.link().phases_forced, []);

        rig.beat(1, 1, 4.5).await;
        rig.beat(1, 2, 5.5).await;
        rig.beat(1, 3, 6.5).await;
        assert_eq!(rig.link().phases_forced, [(1.0, rig.at(5.5))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_one_beat_loop_leaves_the_bar_alone_until_it_ends() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;

        for beats in 0..10 {
            rig.beat(1, 1, f64::from(beats)).await;
        }
        assert_eq!(rig.link().phases_forced, []);

        rig.beat(1, 2, 10.0).await;
        rig.beat(1, 3, 11.0).await;
        assert_eq!(rig.link().phases_forced, [(1.0, rig.at(10.0))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_beat_without_a_place_in_the_bar_is_ignored() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;

        for (beat, beats) in [(0, 0.5), (0, 1.5), (5, 2.5), (5, 3.5)] {
            rig.beat(1, beat, beats).await;
        }

        assert_eq!(rig.link().phases_forced, []);
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_master_realigns_the_bar() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;
        rig.update_deck(deck(2, false, 120.0)).await;
        // Deck 1's last beat is off: it must not count against deck 2.
        rig.beat(1, 1, 0.5).await;

        rig.update_deck(deck(1, false, 120.0)).await;
        rig.update_deck(deck(2, true, 120.0)).await;
        rig.beat(2, 1, 2.0).await;
        assert_eq!(rig.link().phases_forced, []);

        rig.beat(2, 2, 3.0).await;
        assert_eq!(rig.link().phases_forced, [(1.0, rig.at(3.0))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_gap_without_a_master_moves_nothing() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;
        rig.beat(1, 1, 0.5).await;

        rig.update_deck(deck(1, false, 120.0)).await;
        for beats in [1.5, 2.5, 3.5] {
            rig.beat(1, 1, beats).await;
        }
        assert_eq!(rig.link().phases_forced, []);
        assert_eq!(rig.link().tempos_set, [0.0; 0]);
        assert_eq!(rig.link().open, 1);
        assert_eq!(rig.service.status().bpm, Some(120.0));

        // The same master again: its beat before the gap still counts.
        rig.update_deck(deck(1, true, 120.0)).await;
        rig.beat(1, 1, 4.5).await;
        assert_eq!(rig.link().phases_forced, [(0.0, rig.at(4.5))]);
    }

    #[tokio::test(start_paused = true)]
    async fn beats_of_other_decks_are_ignored() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 120.0)).await;
        rig.update_deck(deck(2, false, 120.0)).await;

        rig.beat(1, 1, 0.0).await;
        for beats in [0.5, 1.5, 2.5] {
            rig.beat(2, 1, beats).await;
        }

        assert_eq!(rig.link().phases_forced, []);
    }

    #[tokio::test(start_paused = true)]
    async fn counts_the_other_apps_every_second() {
        let rig = Rig::start(TempoSource::Master).await;
        assert_eq!(rig.service.status().peers, 0);

        rig.link().peers = 2;
        sleep(PEERS_PERIOD).await;

        assert_eq!(rig.service.status().peers, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn disabling_leaves_the_session() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.update_deck(deck(1, true, 128.0)).await;

        rig.set_config(false, TempoSource::Master);
        rig.wait_until_running(false).await;
        rig.wait_until_left().await;
        assert_eq!(rig.service.status(), LinkOutputStatus::default());

        // Decks are followed meanwhile: the next session starts right.
        rig.update_deck(deck(1, true, 90.0)).await;
        rig.set_config(true, TempoSource::Master);
        rig.wait_until_running(true).await;
        assert_eq!(rig.link().opened, 2);
        assert_eq!(rig.link().tempo, 90.0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_cannot_be_left_does_not_hold_the_output() {
        let rig = Rig::start(TempoSource::Master).await;
        rig.link().stuck = true;

        rig.set_config(false, TempoSource::Master);
        rig.wait_until_running(false).await;
        rig.set_config(true, TempoSource::Master);
        rig.wait_until_running(true).await;
        assert_eq!(rig.link().opened, 2);

        rig.link().stuck = false;
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_the_engine_leaves_the_session() {
        let rig = Rig::start(TempoSource::Master).await;

        rig.engine.stop().await.unwrap();
        rig.wait_until_running(false).await;
        rig.wait_until_left().await;

        rig.engine.start().await.unwrap();
        rig.wait_until_running(true).await;
        assert_eq!(rig.link().open, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_cannot_open_is_tried_again_when_reconfigured() {
        let engine = Arc::new(FakeEngine {
            handle: EngineHandle::new(),
        });
        engine.start().await.unwrap();
        let attempts = Arc::new(Mutex::new(0));
        let service = LinkOutputService::with_sessions(engine.clone(), {
            let attempts = Arc::clone(&attempts);
            Arc::new(move |_| {
                *lock(&attempts) += 1;
                panic!("no session today")
            })
        });
        let run = tokio::spawn(service.clone().run());

        for (enabled, expected) in [(true, 1), (false, 1), (true, 2)] {
            service.set_config(LinkOutputConfig {
                enabled,
                source: TempoSource::Master,
            });
            sleep(PEERS_PERIOD * 3).await;
            assert_eq!(*lock(&attempts), expected);
        }
        assert_eq!(service.status(), LinkOutputStatus::default());
        assert!(!run.is_finished());
    }
}
