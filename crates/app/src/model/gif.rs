//! Playing an animated GIF so that it can be stopped. It follows
//! `gif-player.js` in the Electron app: a GIF plays three loops and then
//! rests on its last frame, the menu on the picture pauses it or plays it
//! without end, and a GIF that is not drawn does not run.

use std::time::Duration;

/// How many times a GIF plays before it stops on its own.
pub const DEFAULT_LOOPS: u32 = 3;

/// A GIF file larger than this is left to the plain picture element.
pub const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// All frames of one GIF, unpacked, may take this much memory. A larger
/// one is left to the plain picture element.
pub const MAX_UNPACKED: u64 = 192 * 1024 * 1024;

/// A drawing later than this after the one before means the picture was
/// out of sight in between. The time out of sight does not count.
const UNSEEN: Duration = Duration::from_millis(300);

pub const PLAY: &str = "Play animation";
pub const PAUSE: &str = "Pause animation";

/// The menu entry: it says what the press will do.
pub fn menu_label(paused: bool) -> &'static str {
    if paused { PLAY } else { PAUSE }
}

/// Whether the file is called a GIF. What it is, the decoding decides.
pub fn named_gif(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| ending.eq_ignore_ascii_case("gif"))
}

/// Whether a GIF of this many frames of this size is played here.
pub fn fits(frames: usize, width: u32, height: u32) -> bool {
    let unpacked = frames as u64 * u64::from(width) * u64::from(height) * 4;
    frames > 1 && unpacked <= MAX_UNPACKED
}

/// Where one GIF is in its animation.
#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    delays: Vec<Duration>,
    frame: usize,
    /// When the frame on show has been shown for long enough.
    due: Option<Duration>,
    last_seen: Option<Duration>,
    /// What the reader asked for. A GIF plays unless told otherwise.
    wanted: bool,
    forever: bool,
    loops: u32,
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
            last_seen: None,
            wanted: true,
            forever: false,
            loops: 0,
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
        }
        // The frame on show gets its full time when it plays again.
        self.last_seen = None;
    }

    /// The picture is being drawn at `now`, a clock that only moves
    /// forward. Moves to the frame that is due and says whether the
    /// picture wants drawing again.
    pub fn seen(&mut self, now: Duration) -> bool {
        if self.delays.len() < 2 {
            return false;
        }
        if !self.wanted {
            self.last_seen = None;
            return false;
        }
        let resumed = self
            .last_seen
            .is_none_or(|last| now.saturating_sub(last) > UNSEEN);
        self.last_seen = Some(now);
        let mut due = match self.due {
            Some(due) if !resumed => due,
            _ => now + self.delays[self.frame],
        };
        // Timed against when each frame was due, so a late drawing does
        // not make the animation drift.
        while now >= due {
            if self.frame + 1 == self.delays.len() {
                self.loops += 1;
                if !self.forever && self.loops >= DEFAULT_LOOPS {
                    self.wanted = false;
                    self.last_seen = None;
                    self.due = None;
                    return false;
                }
                self.frame = 0;
            } else {
                self.frame += 1;
            }
            due += self.delays[self.frame];
        }
        self.due = Some(due);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    /// Draws every 10 ms from `from` up to `to`, as a window would.
    fn run(playback: &mut Playback, from: u64, to: u64) -> bool {
        let mut again = false;
        for now in (from..=to).step_by(10) {
            again = playback.seen(MS(now));
        }
        again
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
        assert!(run(&mut playback, 1010, 3000));
        assert!(!playback.paused());
    }

    #[test]
    fn time_out_of_sight_does_not_count() {
        let mut playback = Playback::new(vec![MS(100), MS(100)]);
        run(&mut playback, 0, 50);
        // Not drawn for a minute: no frames and no loops went by.
        assert!(playback.seen(MS(60_000)));
        assert_eq!((playback.frame(), playback.loops()), (0, 0));
        assert!(playback.seen(MS(60_090)));
        assert_eq!(playback.frame(), 0);
        playback.seen(MS(60_100));
        assert_eq!(playback.frame(), 1);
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
        assert!(!playback.seen(MS(0)));
        let mut empty = Playback::new(Vec::new());
        assert!(!empty.seen(MS(0)));
        assert_eq!(empty.frame(), 0);
    }

    #[test]
    fn the_menu_entry_says_what_the_press_will_do() {
        assert_eq!(menu_label(false), "Pause animation");
        assert_eq!(menu_label(true), "Play animation");
    }

    #[test]
    fn a_gif_is_known_by_its_ending_and_played_when_it_fits() {
        assert!(named_gif(std::path::Path::new("/m/a.GIF")));
        assert!(!named_gif(std::path::Path::new("/m/a.png")));
        assert!(!named_gif(std::path::Path::new("/m/gif")));
        assert!(fits(60, 480, 270));
        assert!(!fits(2000, 1920, 1080));
        assert!(!fits(1, 480, 270), "one frame is a still picture");
        assert!(!fits(0, 480, 270));
    }
}
