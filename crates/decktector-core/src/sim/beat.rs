//! Beat arithmetic over a track's beat grid, with BPM as the fallback.
//!
//! Loops snap to beats, sync aligns beat phase and the deck display counts
//! beats within a bar; all three need the same answer to "which beat is the
//! playhead in?". [`BeatMap`] gives it, from the recorded grid where the
//! track has one and from a metronome built on the track's BPM where it does
//! not, or where the playhead is outside the grid.
//!
//! [`BeatReporter`] then turns the beats a deck goes through into the
//! engine's beat reports.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::engine::{DeckBeat, EngineHandle};
use crate::model::{BeatGridBeat, DeckId, DeckState, TrackInfo};

pub(super) const BEATS_PER_BAR: u8 = 4;

/// Slack when comparing a position with a grid offset, so a playhead sitting
/// exactly on a beat is not judged to be a rounding error before it.
const BEAT_EPSILON_MS: f64 = 1e-6;
const MS_PER_MINUTE: f64 = 60_000.0;

/// How far ahead of its speed a playhead may be before it counts as a jump:
/// more than the jitter of a simulation's ticks.
const JUMP_TOLERANCE_MS: f64 = 30.0;

/// One beat: where it starts, how long it lasts, and its place in the bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Beat {
    pub start_ms: f64,
    pub length_ms: f64,
    pub beat_in_measure: u8,
}

impl Beat {
    /// How far into the beat `position_ms` is, from 0 up to (excluding) 1.
    pub fn phase_at(&self, position_ms: f64) -> f64 {
        ((position_ms - self.start_ms) / self.length_ms).clamp(0.0, 1.0 - f64::EPSILON)
    }
}

/// Beat lookup for one track.
pub(super) struct BeatMap<'track> {
    grid: &'track [BeatGridBeat],
    /// Length of a beat where the grid has nothing to say, if the track has
    /// a BPM or a grid with at least two beats to measure one from.
    fallback_length_ms: Option<f64>,
}

impl<'track> BeatMap<'track> {
    pub fn of(track: &'track TrackInfo) -> Self {
        let grid = track.beat_grid.as_deref().unwrap_or(&[]);
        let fallback_length_ms = track
            .bpm
            .filter(|bpm| *bpm > 0.0)
            .map(|bpm| MS_PER_MINUTE / bpm)
            .or(match grid {
                [.., before_last, last] => Some(last.offset_ms - before_last.offset_ms),
                _ => None,
            })
            .filter(|length| *length > 0.0);
        Self {
            grid,
            fallback_length_ms,
        }
    }

    /// The beat `position_ms` falls in, or `None` when the track has neither
    /// a usable grid nor a BPM.
    pub fn beat_at(&self, position_ms: f64) -> Option<Beat> {
        let passed = self
            .grid
            .partition_point(|beat| beat.offset_ms <= position_ms + BEAT_EPSILON_MS);

        match (passed, self.grid.len()) {
            (0, 0) => self.extrapolate(0.0, 1, position_ms),
            (0, _) => {
                let first = self.grid[0];
                self.extrapolate(first.offset_ms, first.beat_in_measure, position_ms)
            }
            (passed, len) if passed == len => {
                let last = self.grid[len - 1];
                self.extrapolate(last.offset_ms, last.beat_in_measure, position_ms)
            }
            (passed, _) => {
                let beat = self.grid[passed - 1];
                Some(Beat {
                    start_ms: beat.offset_ms,
                    length_ms: self.grid[passed].offset_ms - beat.offset_ms,
                    beat_in_measure: beat.beat_in_measure,
                })
            }
        }
    }

    /// The start of the beat `count` beats after the one starting at
    /// `start_ms`.
    pub fn beat_start_after(&self, start_ms: f64, count: u32) -> Option<f64> {
        let mut beat = self.beat_at(start_ms)?;
        for _ in 0..count {
            beat = self.beat_at(beat.start_ms + beat.length_ms)?;
        }
        Some(beat.start_ms)
    }

    /// Continues the metronome from a known beat, forwards or backwards.
    fn extrapolate(&self, anchor_ms: f64, anchor_beat: u8, position_ms: f64) -> Option<Beat> {
        let length_ms = self.fallback_length_ms?;
        let beats_from_anchor = ((position_ms - anchor_ms + BEAT_EPSILON_MS) / length_ms).floor();
        let beat_in_measure = (i64::from(anchor_beat) - 1 + beats_from_anchor as i64)
            .rem_euclid(i64::from(BEATS_PER_BAR)) as u8
            + 1;
        Some(Beat {
            start_ms: anchor_ms + beats_from_anchor * length_ms,
            length_ms,
            beat_in_measure,
        })
    }
}

/// Reports each beat the playing decks reach, once, and again when a deck
/// jumps inside it or loops back over it: the beat then began at another time.
///
/// A simulation only looks at its decks once per tick, so a beat is noticed
/// late; it is dated back to when the playhead actually passed its start.
#[derive(Default)]
pub(super) struct BeatReporter {
    /// Where each playing deck was last seen.
    seen: HashMap<DeckId, Sighting>,
}

/// Where a playing deck stood, and when.
#[derive(Clone, Copy)]
struct Sighting {
    beat_start_ms: f64,
    playhead_ms: f64,
    at: Instant,
}

impl Sighting {
    /// Whether the deck, moving at `rate`, got from here to `next` without
    /// leaving the beat or jumping.
    ///
    /// Being behind its speed is not a jump: after a late tick, the scripted
    /// simulation moves its playheads by one normal tick all the same.
    fn leads_to(&self, next: &Sighting, rate: f64) -> bool {
        let elapsed_ms = next.at.saturating_duration_since(self.at).as_secs_f64() * 1000.0;
        let furthest_ms = self.playhead_ms + elapsed_ms * rate + JUMP_TOLERANCE_MS;
        self.beat_start_ms == next.beat_start_ms
            && (self.playhead_ms..=furthest_ms).contains(&next.playhead_ms)
    }
}

impl BeatReporter {
    /// Reports the beat `deck` is in unless it already was. `beat_start_ms`
    /// is where that beat starts in the track, and `now` the instant at which
    /// the deck stood at its `playhead_ms`.
    pub fn report(
        &mut self,
        handle: &EngineHandle,
        deck: &DeckState,
        beat_start_ms: Option<f64>,
        now: Instant,
    ) {
        // `beat_in_measure` is only there while the deck plays.
        let (Some(beat_in_measure), Some(start_ms), Some(playhead_ms)) =
            (deck.beat_in_measure, beat_start_ms, deck.playhead_ms)
        else {
            self.seen.remove(&deck.deck_id);
            return;
        };
        let rate = 1.0 + deck.pitch / 100.0;
        let sighting = Sighting {
            beat_start_ms: start_ms,
            playhead_ms,
            at: now,
        };
        let previous = self.seen.insert(deck.deck_id, sighting);
        if previous.is_some_and(|previous| previous.leads_to(&sighting, rate)) {
            return;
        }

        // A deck slowed to a standstill gives no usable duration.
        let since_beat = Duration::try_from_secs_f64((playhead_ms - start_ms) / rate / 1000.0)
            .unwrap_or_default();
        handle.report_beat(DeckBeat {
            deck_id: deck.deck_id,
            beat_in_measure,
            at: now.checked_sub(since_beat).unwrap_or(now),
        });
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::broadcast;

    use super::*;
    use crate::model::PlayState;
    use crate::sim::test_support::{track_with_grid, track_without_grid};

    #[test]
    fn a_position_inside_the_grid_belongs_to_the_beat_it_follows() {
        let track = track_with_grid(120.0, 16);
        let beat = BeatMap::of(&track).beat_at(1_250.0).expect("a beat");

        assert_eq!(beat.start_ms, 1_000.0);
        assert_eq!(beat.length_ms, 500.0);
        assert_eq!(beat.beat_in_measure, 3);
        assert_eq!(beat.phase_at(1_250.0), 0.5);
    }

    #[test]
    fn a_position_exactly_on_a_beat_belongs_to_that_beat() {
        let track = track_with_grid(120.0, 16);

        assert_eq!(
            BeatMap::of(&track).beat_at(1_500.0).unwrap().start_ms,
            1_500.0
        );
    }

    #[test]
    fn the_metronome_continues_past_the_end_of_the_grid() {
        let track = track_with_grid(120.0, 4);
        let beat = BeatMap::of(&track).beat_at(2_600.0).expect("a beat");

        assert_eq!(beat.start_ms, 2_500.0);
        assert_eq!(beat.beat_in_measure, 2);
    }

    #[test]
    fn a_track_without_a_grid_falls_back_to_its_bpm() {
        let track = track_without_grid(120.0);
        let beat = BeatMap::of(&track).beat_at(1_200.0).expect("a beat");

        assert_eq!(beat.start_ms, 1_000.0);
        assert_eq!(beat.beat_in_measure, 3);
    }

    #[test]
    fn a_track_with_neither_grid_nor_bpm_has_no_beats() {
        let mut track = track_without_grid(120.0);
        track.bpm = None;

        assert_eq!(BeatMap::of(&track).beat_at(1_000.0), None);
    }

    /// A deck of a 120 BPM track (500 ms a beat), `position_ms` into it.
    fn deck_at(position_ms: f64, play_state: PlayState, pitch: f64) -> DeckState {
        let playing = play_state == PlayState::Playing;
        DeckState {
            deck_id: 1,
            play_state,
            is_master: true,
            is_synced: false,
            is_on_air: true,
            pitch,
            track_bpm: Some(120.0),
            effective_bpm: Some(120.0 * (1.0 + pitch / 100.0)),
            beat_in_measure: playing.then_some((position_ms / 500.0) as u8 % BEATS_PER_BAR + 1),
            track_id: Some(1),
            playhead_ms: Some(position_ms),
            reported_at: 0.0,
            active_loop: None,
        }
    }

    struct Reports {
        reporter: BeatReporter,
        handle: EngineHandle,
        beats: broadcast::Receiver<DeckBeat>,
        now: Instant,
    }

    impl Reports {
        fn new() -> Self {
            let handle = EngineHandle::new();
            Self {
                reporter: BeatReporter::default(),
                beats: handle.subscribe_beats(),
                handle,
                now: Instant::now(),
            }
        }

        /// What gets reported once `deck` is seen: the beat, and how long
        /// ago it began.
        fn see(&mut self, deck: &DeckState) -> Option<(u8, Duration)> {
            let beat_start_ms = deck.playhead_ms.map(|ms| (ms / 500.0).floor() * 500.0);
            self.reporter
                .report(&self.handle, deck, beat_start_ms, self.now);
            let beat = self.beats.try_recv().ok()?;
            Some((beat.beat_in_measure, self.now - beat.at))
        }

        /// The same, `elapsed_ms` after the previous look.
        fn see_after(&mut self, elapsed_ms: u64, deck: &DeckState) -> Option<(u8, Duration)> {
            self.now += Duration::from_millis(elapsed_ms);
            self.see(deck)
        }
    }

    #[test]
    fn a_beat_is_reported_once_backdated_to_when_it_began() {
        let mut reports = Reports::new();

        assert_eq!(
            reports.see(&deck_at(620.0, PlayState::Playing, 0.0)),
            Some((2, Duration::from_millis(120)))
        );
        assert_eq!(
            reports.see_after(200, &deck_at(820.0, PlayState::Playing, 0.0)),
            None
        );
        assert_eq!(
            reports.see_after(200, &deck_at(1_020.0, PlayState::Playing, 0.0)),
            Some((3, Duration::from_millis(20)))
        );
    }

    #[test]
    fn a_one_beat_loop_reports_its_beat_every_time_round() {
        let mut reports = Reports::new();
        reports.see(&deck_at(980.0, PlayState::Playing, 0.0));

        for _ in 0..3 {
            assert_eq!(
                reports.see_after(30, &deck_at(510.0, PlayState::Playing, 0.0)),
                Some((2, Duration::from_millis(10)))
            );
            assert_eq!(
                reports.see_after(470, &deck_at(980.0, PlayState::Playing, 0.0)),
                None
            );
        }
    }

    #[test]
    fn a_jump_inside_a_beat_reports_it_again() {
        let mut reports = Reports::new();
        reports.see(&deck_at(700.0, PlayState::Playing, 0.0));

        // Back, then forward, both on the spot.
        assert_eq!(
            reports.see(&deck_at(550.0, PlayState::Playing, 0.0)),
            Some((2, Duration::from_millis(50)))
        );
        assert_eq!(
            reports.see(&deck_at(900.0, PlayState::Playing, 0.0)),
            Some((2, Duration::from_millis(400)))
        );
    }

    #[test]
    fn uneven_ticks_are_not_jumps() {
        let mut reports = Reports::new();
        reports.see(&deck_at(510.0, PlayState::Playing, 0.0));

        // Seen a little early, very late, then not moving at all.
        for (elapsed_ms, position_ms) in [(20, 543.0), (200, 576.0), (0, 576.0)] {
            assert_eq!(
                reports.see_after(elapsed_ms, &deck_at(position_ms, PlayState::Playing, 0.0)),
                None
            );
        }
    }

    #[test]
    fn a_pitched_deck_moving_on_is_not_a_jump() {
        let mut reports = Reports::new();
        reports.see(&deck_at(510.0, PlayState::Playing, 100.0));

        assert_eq!(
            reports.see_after(200, &deck_at(910.0, PlayState::Playing, 100.0)),
            None
        );
    }

    #[test]
    fn a_pitched_deck_covers_a_beat_in_less_time() {
        let mut reports = Reports::new();

        assert_eq!(
            reports.see(&deck_at(650.0, PlayState::Playing, 50.0)),
            Some((2, Duration::from_millis(100)))
        );
    }

    #[test]
    fn a_stopped_deck_reports_no_beat() {
        let mut reports = Reports::new();

        for state in [PlayState::Cued, PlayState::Paused, PlayState::Searching] {
            assert_eq!(reports.see(&deck_at(620.0, state, 0.0)), None);
        }
    }

    #[test]
    fn a_deck_at_a_standstill_does_not_break_the_report() {
        let mut reports = Reports::new();

        assert_eq!(
            reports.see(&deck_at(620.0, PlayState::Playing, -100.0)),
            Some((2, Duration::ZERO))
        );
    }

    #[test]
    fn counting_beats_follows_the_grid() {
        let track = track_with_grid(120.0, 32);

        assert_eq!(
            BeatMap::of(&track).beat_start_after(500.0, 4),
            Some(2_500.0)
        );
    }
}
