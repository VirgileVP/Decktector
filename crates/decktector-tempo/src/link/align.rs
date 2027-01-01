//! When to move the session's bar onto the deck's.

use decktector_core::model::DeckId;

/// Beats in a bar, and the quantum of the session.
pub(super) const BEATS_PER_BAR: f64 = 4.0;

/// How far off a beat may be, in beats: 23 ms at 128 BPM. Also how much two
/// errors may differ and still be the same one.
const TOLERANCE: f64 = 0.05;

/// Where in the bar beat `beat_in_measure` (1-4) falls, from 0 to 3. `None`
/// for a beat that has no place in a bar.
pub(super) fn beat_phase(beat_in_measure: u8) -> Option<f64> {
    (1..=4)
        .contains(&beat_in_measure)
        .then(|| f64::from(beat_in_measure - 1))
}

/// How far ahead of `expected` the phase `actual` is, the short way round
/// the bar: in `[-2, 2)`.
pub(super) fn phase_error(actual: f64, expected: f64) -> f64 {
    let half_bar = BEATS_PER_BAR / 2.0;
    (actual - expected + half_bar).rem_euclid(BEATS_PER_BAR) - half_bar
}

/// Decides when the session is off the source deck's beats for good: when two
/// beats in a row are off by the same amount.
///
/// One late packet must not shake every app of the session. Nor must a
/// one-beat loop, where the deck says the same beat again and again: the
/// error then changes with each beat, and no move of the bar would settle it.
#[derive(Debug, Default)]
pub(super) struct BeatAligner {
    /// The deck whose beats are compared.
    deck: Option<DeckId>,
    /// How far off its last beat was, if it was.
    last_error: Option<f64>,
}

impl BeatAligner {
    /// Says which deck the coming beats are from. Another one than before
    /// starts over; the same one, even back from a while without any source,
    /// changes nothing.
    pub fn follow(&mut self, deck_id: DeckId) {
        if self.deck != Some(deck_id) {
            *self = Self {
                deck: Some(deck_id),
                last_error: None,
            };
        }
    }

    /// Takes in how far off a beat was. `true` when the bar must be moved.
    pub fn is_off(&mut self, phase_error: f64) -> bool {
        if phase_error.abs() <= TOLERANCE {
            self.last_error = None;
            return false;
        }
        let confirmed = self
            .last_error
            .is_some_and(|last| self::phase_error(phase_error, last).abs() <= TOLERANCE);
        // Once the bar has moved, the next beats are compared afresh.
        self.last_error = (!confirmed).then_some(phase_error);
        confirmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn following(deck_id: DeckId) -> BeatAligner {
        let mut aligner = BeatAligner::default();
        aligner.follow(deck_id);
        aligner
    }

    #[test]
    fn the_first_beat_is_at_the_start_of_the_bar() {
        assert_eq!(beat_phase(1), Some(0.0));
        assert_eq!(beat_phase(4), Some(3.0));
    }

    #[test]
    fn a_beat_outside_the_bar_has_no_phase() {
        assert_eq!(beat_phase(0), None);
        assert_eq!(beat_phase(5), None);
    }

    #[test]
    fn the_phase_error_takes_the_short_way_round() {
        for (actual, expected, error) in [
            (3.9, 0.0, -0.1),
            (0.1, 0.0, 0.1),
            (0.1, 3.0, 1.1),
            (1.0, 1.0, 0.0),
            (2.0, 0.0, -2.0),
            (0.0, 2.0, -2.0),
            (1.99, 0.0, 1.99),
            // Link may say 4 for the very end of a bar.
            (4.0, 0.0, 0.0),
        ] {
            let found = phase_error(actual, expected);
            assert!(
                (found - error).abs() < 1e-9,
                "{actual} against {expected}: {found}"
            );
        }
    }

    #[test]
    fn two_off_beats_in_a_row_realign() {
        let mut aligner = following(1);

        assert!(!aligner.is_off(0.06));
        assert!(aligner.is_off(0.06));
        // Starts over once moved.
        assert!(!aligner.is_off(0.06));
    }

    #[test]
    fn one_late_beat_changes_nothing() {
        let mut aligner = following(1);

        for error in [0.0, 0.3, 0.0, 0.3, 0.05, 0.3] {
            assert!(!aligner.is_off(error), "{error}");
        }
    }

    #[test]
    fn beats_off_by_different_amounts_do_not_realign() {
        let mut aligner = following(1);

        assert!(!aligner.is_off(-0.06));
        assert!(!aligner.is_off(0.06));
        assert!(!aligner.is_off(0.5));
        // The last one is the first of a new pair.
        assert!(aligner.is_off(0.54));
    }

    #[test]
    fn an_on_time_beat_between_two_off_ones_starts_over() {
        let mut aligner = following(1);

        for error in [0.5, 0.0, 0.5] {
            assert!(!aligner.is_off(error), "{error}");
        }
    }

    #[test]
    fn errors_are_compared_the_short_way_round() {
        for (first, second) in [(-2.0, 1.99), (1.99, -2.0)] {
            let mut aligner = following(1);
            assert!(!aligner.is_off(first));
            assert!(aligner.is_off(second), "{first} then {second}");
        }
    }

    /// The deck says the same beat again while the session moves on.
    #[test]
    fn a_one_beat_loop_never_realigns() {
        let mut aligner = following(1);

        for error in [0.0, 1.0, -2.0, -1.0].repeat(4) {
            assert!(!aligner.is_off(error), "{error}");
        }
    }

    #[test]
    fn leaving_a_one_beat_loop_realigns_once_two_beats_agree() {
        let mut aligner = following(1);
        for error in [0.0, 1.0, -2.0, -1.0, 0.0, 1.0] {
            assert!(!aligner.is_off(error), "{error}");
        }

        // The beat after the loop is as far off as the loop's last one.
        assert!(aligner.is_off(1.0));
    }

    #[test]
    fn a_jump_realigns_on_its_second_beat() {
        let mut aligner = following(1);
        for error in [0.0, 0.01, 0.0, -1.5] {
            assert!(!aligner.is_off(error), "{error}");
        }

        assert!(aligner.is_off(-1.48));
    }

    #[test]
    fn another_deck_starts_over() {
        let mut aligner = following(1);
        assert!(!aligner.is_off(0.5));

        aligner.follow(2);

        assert!(!aligner.is_off(0.5));
        assert!(aligner.is_off(0.5));
    }

    #[test]
    fn the_same_deck_again_does_not_start_over() {
        let mut aligner = following(1);
        assert!(!aligner.is_off(0.5));

        aligner.follow(1);

        assert!(aligner.is_off(0.5));
    }
}
