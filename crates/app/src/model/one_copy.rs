//! One copy of the app at a time. A copy that is started while another
//! runs asks that one to show its window, and leaves. What it does when
//! the other does not answer is decided here.
//!
//! The first copy holds a name for as long as it runs. The second finds
//! the name taken. The first may be starting and have no window to ask
//! yet, or be ending and about to let the name go, so the second tries
//! for a while.

/// What a copy that found the name taken does in the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The other copy was asked to show its window: this one leaves.
    Leave,
    /// This copy runs: the other one went away, or never answered. A
    /// copy that hangs must not keep the app from being started.
    Run,
}

/// How often the other copy is tried, and how long between tries, in
/// thousandths of a second. Three seconds in all.
pub const TRIES: u32 = 30;
pub const PAUSE_MS: u64 = 100;

/// Tries until the other copy has been asked (`ask` gives true) or the
/// name could be taken after all (`claim` gives true). `pause` waits
/// between tries.
pub fn settle(
    tries: u32,
    mut ask: impl FnMut() -> bool,
    mut claim: impl FnMut() -> bool,
    mut pause: impl FnMut(),
) -> Outcome {
    for attempt in 0..tries {
        if attempt > 0 {
            pause();
        }
        if ask() {
            return Outcome::Leave;
        }
        if claim() {
            return Outcome::Run;
        }
    }
    Outcome::Run
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn a_copy_that_reaches_the_other_one_leaves_at_once() {
        let pauses = Cell::new(0);
        let outcome = settle(
            5,
            || true,
            || panic!("the name is not tried"),
            || pauses.set(pauses.get() + 1),
        );
        assert_eq!((outcome, pauses.get()), (Outcome::Leave, 0));
    }

    #[test]
    fn the_other_copy_is_tried_again_while_it_starts() {
        // The other copy has its window at the third try.
        let (asked, pauses) = (Cell::new(0), Cell::new(0));
        let outcome = settle(
            5,
            || {
                asked.set(asked.get() + 1);
                asked.get() == 3
            },
            || false,
            || pauses.set(pauses.get() + 1),
        );
        assert_eq!((outcome, asked.get(), pauses.get()), (Outcome::Leave, 3, 2));
    }

    #[test]
    fn a_copy_runs_when_the_other_one_has_gone() {
        // The other copy was ending: at the second try the name is free.
        let claimed = Cell::new(0);
        let outcome = settle(
            5,
            || false,
            || {
                claimed.set(claimed.get() + 1);
                claimed.get() == 2
            },
            || {},
        );
        assert_eq!((outcome, claimed.get()), (Outcome::Run, 2));
    }

    #[test]
    fn a_copy_runs_when_the_other_one_never_answers() {
        let (asked, pauses) = (Cell::new(0), Cell::new(0));
        let outcome = settle(
            4,
            || {
                asked.set(asked.get() + 1);
                false
            },
            || false,
            || pauses.set(pauses.get() + 1),
        );
        assert_eq!((outcome, asked.get(), pauses.get()), (Outcome::Run, 4, 3));
    }
}
