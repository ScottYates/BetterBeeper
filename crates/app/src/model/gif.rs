//! Playing an animated GIF so that it can be stopped. It follows
//! `gif-player.js` in the Electron app: a GIF plays three loops and then
//! rests on its last frame, the menu on the picture pauses it or plays it
//! without end, and a GIF that is not drawn does not run.

use std::time::Duration;

/// How many times a GIF plays before it stops on its own.
pub const DEFAULT_LOOPS: u32 = 3;

/// A GIF file larger than this is shown as its first frame only.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// A file larger than this is not read at all.
pub const MAX_READ: u64 = 64 * 1024 * 1024;

/// All frames of one GIF, unpacked, may take this much memory. A larger
/// one is shown as its first frame only.
pub const MAX_UNPACKED: u64 = 64 * 1024 * 1024;

/// A GIF of more frames than this is shown as its first frame only.
pub const MAX_FRAMES: usize = 1200;

/// The frames of all GIFs held at once may take this much memory. Past
/// it, the ones drawn longest ago give up their frames.
pub const BUDGET: u64 = 256 * 1024 * 1024;

/// A drawing this much later than the frame was due means the picture was
/// out of sight, or the window was held up. The time lost does not count.
const UNSEEN: Duration = Duration::from_millis(300);

pub const PLAY: &str = "Play animation";
pub const PAUSE: &str = "Pause animation";

/// The menu entry: it says what the press will do.
pub fn menu_label(paused: bool) -> &'static str {
    if paused { PLAY } else { PAUSE }
}

/// Which GIFs give up their frames so that `incoming` more bytes fit in
/// `budget`: the ones drawn longest ago first. `held` is each GIF's key,
/// the bytes its frames take and when it was last drawn.
pub fn evict<K: Clone>(held: &[(K, u64, Duration)], incoming: u64, budget: u64) -> Vec<K> {
    let mut order: Vec<&(K, u64, Duration)> = held.iter().collect();
    order.sort_by_key(|(_, _, drawn)| *drawn);
    let mut total: u64 = held.iter().map(|(_, bytes, _)| bytes).sum();
    let mut out = Vec::new();
    for (key, bytes, _) in order {
        if total + incoming <= budget {
            break;
        }
        total -= bytes;
        out.push(key.clone());
    }
    out
}

/// Where one GIF is in its animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    delays: Vec<Duration>,
    frame: usize,
    /// When the frame on show has been shown for long enough.
    due: Option<Duration>,
    /// What the reader asked for. A GIF plays unless told otherwise.
    wanted: bool,
    forever: bool,
    loops: u32,
    /// Stopped on its own, on the last frame.
    rested: bool,
}

impl Playback {
    /// `delays` is how long each frame is shown.
    pub fn new(delays: Vec<Duration>) -> Self {
        // A frame with next to no delay is shown for a tenth of a second,
        // as browsers do.
        let delays = delays
            .into_iter()
            .map(|delay| {
                if delay <= Duration::from_millis(10) {
                    Duration::from_millis(100)
                } else {
                    delay
                }
            })
            .collect();
        Self {
            delays,
            frame: 0,
            due: None,
            wanted: true,
            forever: false,
            loops: 0,
            rested: false,
        }
    }

    /// The frame to draw.
    pub fn frame(&self) -> usize {
        self.frame
    }

    pub fn paused(&self) -> bool {
        !self.wanted
    }

    /// How many times the animation has run through.
    pub fn loops(&self) -> u32 {
        self.loops
    }

    /// The menu entry: a playing GIF pauses, a paused one plays without
    /// end. Only the automatic start is held to three loops.
    pub fn toggle(&mut self) {
        if self.wanted {
            self.wanted = false;
        } else {
            self.wanted = true;
            self.forever = true;
            // After it stopped on its own it starts from the first frame.
            if std::mem::take(&mut self.rested) {
                self.frame = 0;
            }
        }
        // The frame on show gets its full time when it plays again.
        self.due = None;
    }

    /// The picture is being drawn at `now`, a clock that only moves
    /// forward. Moves to the frame that is due and says when the picture
    /// wants drawing again; nothing when it does not move.
    pub fn seen(&mut self, now: Duration) -> Option<Duration> {
        if self.delays.len() < 2 {
            return None;
        }
        if !self.wanted {
            self.due = None;
            return None;
        }
        let mut due = match self.due {
            // The first drawing, or the first after the menu: the frame on
            // show gets its full time.
            None => now + self.delays[self.frame],
            // Out of sight, or held up: one frame on, timed from now.
            Some(due) if now > due + UNSEEN => {
                if !self.step() {
                    return None;
                }
                now + self.delays[self.frame]
            }
            Some(due) => due,
        };
        // Timed against when each frame was due, so a late drawing does
        // not make the animation drift.
        while now >= due {
            if !self.step() {
                return None;
            }
            due += self.delays[self.frame];
        }
        self.due = Some(due);
        Some(due)
    }

    /// One frame on. False when that was the end of the last loop: the
    /// picture rests on its last frame.
    fn step(&mut self) -> bool {
        if self.frame + 1 < self.delays.len() {
            self.frame += 1;
            return true;
        }
        self.loops += 1;
        if !self.forever && self.loops >= DEFAULT_LOOPS {
            self.wanted = false;
            self.rested = true;
            self.due = None;
            return false;
        }
        self.frame = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// Draws every 10 ms from `from` up to `to`, as a window would.
    fn run(playback: &mut Playback, from: u64, to: u64) -> bool {
        let mut again = None;
        for now in (from..=to).step_by(10) {
            again = playback.seen(MS(now));
            // The next drawing is asked for no earlier than now.
            assert!(again.is_none_or(|due| due > MS(now)));
        }
        again.is_some()
    }

    #[test]
    fn a_gif_plays_three_loops_and_rests_on_its_last_frame() {
        let mut playback = Playback::new(vec![MS(100), MS(100)]);
        assert!(!playback.paused());
        assert!(run(&mut playback, 0, 50));
        assert_eq!((playback.frame(), playback.loops()), (0, 0));
        run(&mut playback, 60, 150);
        assert_eq!((playback.frame(), playback.loops()), (1, 0));
        run(&mut playback, 160, 250);
        assert_eq!((playback.frame(), playback.loops()), (0, 1));
        // The last frame of the third loop is shown for its full time.
        assert!(run(&mut playback, 260, 590));
        assert_eq!((playback.frame(), playback.loops()), (1, 2));
        assert!(!run(&mut playback, 600, 2000));
        assert_eq!((playback.frame(), playback.loops()), (1, 3));
        assert!(playback.paused());
    }

    #[test]
    fn the_menu_pauses_and_then_plays_without_end() {
        let mut playback = Playback::new(vec![MS(100), MS(100)]);
        run(&mut playback, 0, 120);
        assert_eq!(playback.frame(), 1);
        playback.toggle();
        assert!(playback.paused());
        // Paused: the frame stays, and nothing asks to be drawn again.
        assert!(!run(&mut playback, 130, 5000));
        assert_eq!((playback.frame(), playback.loops()), (1, 0));
        playback.toggle();
        assert!(!playback.paused());
        // The frame on show gets its full time again, then it goes on,
        // past three loops.
        assert!(run(&mut playback, 5010, 5100));
        assert_eq!(playback.frame(), 1);
        assert!(run(&mut playback, 5110, 7000));
        assert!(playback.loops() > DEFAULT_LOOPS);
        assert!(!playback.paused());
    }

    #[test]
    fn a_gif_that_stopped_on_its_own_can_be_played_again() {
        let mut playback = Playback::new(vec![MS(100), MS(100)]);
        run(&mut playback, 0, 1000);
        assert!(playback.paused());
        playback.toggle();
        // It starts again from its first frame, as a fresh run does.
        assert_eq!(playback.seen(MS(1010)), Some(MS(1110)));
        assert_eq!(playback.frame(), 0);
        assert!(run(&mut playback, 1020, 3000));
        assert!(!playback.paused());
    }

    #[test]
    fn time_out_of_sight_does_not_count() {
        let mut playback = Playback::new(vec![MS(100), MS(100), MS(100)]);
        run(&mut playback, 0, 50);
        // Not drawn for a minute: one frame went by at most, and no loop.
        assert_eq!(playback.seen(MS(60_000)), Some(MS(60_100)));
        assert_eq!((playback.frame(), playback.loops()), (1, 0));
        playback.seen(MS(60_090));
        assert_eq!(playback.frame(), 1);
        playback.seen(MS(60_100));
        assert_eq!(playback.frame(), 2);
    }

    #[test]
    fn drawings_far_apart_still_move_the_picture_on() {
        // A window that is held up draws every 450 ms. Each drawing moves
        // one frame on, so the three loops do come to an end.
        let mut playback = Playback::new(vec![MS(100), MS(100)]);
        let mut now = 0;
        while playback.seen(MS(now)).is_some() {
            now += 450;
            assert!(now < 10_000, "it never stopped");
        }
        assert_eq!((playback.frame(), playback.loops()), (1, 3));
    }

    #[test]
    fn the_next_drawing_is_asked_for_when_the_frame_is_due() {
        let mut playback = Playback::new(vec![MS(400), MS(250)]);
        assert_eq!(playback.seen(MS(0)), Some(MS(400)));
        assert_eq!(playback.seen(MS(100)), Some(MS(400)));
        assert_eq!(playback.seen(MS(400)), Some(MS(650)));
        // A little late: the schedule does not drift.
        assert_eq!(playback.seen(MS(660)), Some(MS(1050)));
    }

    #[test]
    fn the_frames_held_longest_without_a_drawing_go_first() {
        let held = [("a", 100, MS(30)), ("b", 100, MS(10)), ("c", 100, MS(20))];
        assert_eq!(evict(&held, 50, 400), Vec::<&str>::new());
        assert_eq!(evict(&held, 150, 400), vec!["b"]);
        assert_eq!(evict(&held, 250, 400), vec!["b", "c"]);
        // More than everything: all go, and the newcomer is on its own.
        assert_eq!(evict(&held, 900, 400), vec!["b", "c", "a"]);
    }

    #[test]
    fn a_frame_with_next_to_no_delay_is_shown_for_a_tenth_of_a_second() {
        // What browsers do with such files, which are common.
        let mut playback = Playback::new(vec![MS(0), MS(10), MS(20)]);
        run(&mut playback, 0, 90);
        assert_eq!(playback.frame(), 0);
        run(&mut playback, 100, 190);
        assert_eq!(playback.frame(), 1);
        run(&mut playback, 200, 210);
        assert_eq!(playback.frame(), 2);
        run(&mut playback, 220, 230);
        assert_eq!(playback.frame(), 0);
    }

    #[test]
    fn a_single_frame_never_asks_to_be_drawn_again() {
        let mut playback = Playback::new(vec![MS(100)]);
        assert_eq!(playback.seen(MS(0)), None);
        let mut empty = Playback::new(Vec::new());
        assert_eq!(empty.seen(MS(0)), None);
        assert_eq!(empty.frame(), 0);
    }

    #[test]
    fn the_menu_entry_says_what_the_press_will_do() {
        assert_eq!(menu_label(false), "Pause animation");
        assert_eq!(menu_label(true), "Play animation");
    }
}
