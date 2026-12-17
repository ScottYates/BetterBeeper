//! The picture viewer's arithmetic: fitting, zooming toward a point, and
//! panning. It follows `viewer.js` in the Electron app.

/// The smallest and largest zoom, relative to the fitted size.
pub const MIN_SCALE: f32 = 0.1;
pub const MAX_SCALE: f32 = 12.0;
/// One step of the plus and minus keys and buttons.
pub const STEP: f32 = 1.25;
/// What a double click zooms to from the fitted size.
pub const DOUBLE_CLICK_SCALE: f32 = 2.5;
/// A press that moved less than this is a click, not a drag.
pub const CLICK_SLOP: f32 = 5.0;
/// How long a click waits for a second one before it closes the viewer.
pub const DOUBLE_CLICK_MS: u64 = 300;

pub const HINT_TEXT: &str =
    "scroll to zoom \u{00B7} drag to pan \u{00B7} double-click to zoom \u{00B7} esc to close";
pub const ERROR_TEXT: &str = "That image could not be loaded.";
/// The setting the viewer's place is kept under.
pub const PLACE_KEY: &str = "viewerBounds";
/// The smallest the viewer's window gets.
pub const MIN_SIZE: (i32, i32) = (320, 240);
/// How much of the room on a display the viewer takes when it has no
/// place of its own yet.
pub const USUAL_SHARE: f32 = 0.85;

/// The zoom and the pan. The pan is the picture's offset from the centre
/// of the stage. It is not limited: Fit, the 0 key and a double click
/// all bring the picture back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
}

impl Default for View {
    fn default() -> Self {
        View {
            scale: 1.0,
            x: 0.0,
            y: 0.0,
        }
    }
}

/// The size a picture has when it is fitted to the stage. A picture
/// smaller than the stage keeps its own size.
pub fn fitted(natural: (f32, f32), stage: (f32, f32)) -> (f32, f32) {
    let (w, h) = natural;
    if w <= 0.0 || h <= 0.0 || stage.0 <= 0.0 || stage.1 <= 0.0 {
        return (stage.0.max(0.0), stage.1.max(0.0));
    }
    let k = (stage.0 / w).min(stage.1 / h).min(1.0);
    ((w * k).round(), (h * k).round())
}

impl View {
    /// Zooms to `next`, keeping the point under `anchor` where it is.
    /// The anchor is a position in the stage; without one the centre of
    /// the stage stays put.
    pub fn zoomed(self, next: f32, anchor: Option<(f32, f32)>, stage: (f32, f32)) -> View {
        let clamped = next.clamp(MIN_SCALE, MAX_SCALE);
        if clamped == self.scale {
            return self;
        }
        // The pan is measured from the centre of the stage, so the
        // anchor is too.
        let (cx, cy) = match anchor {
            Some((x, y)) => (x - stage.0 / 2.0, y - stage.1 / 2.0),
            None => (0.0, 0.0),
        };
        let ratio = clamped / self.scale;
        View {
            scale: clamped,
            x: cx - (cx - self.x) * ratio,
            y: cy - (cy - self.y) * ratio,
        }
    }

    /// One step in or out, about the centre.
    pub fn stepped(self, inward: bool, stage: (f32, f32)) -> View {
        let factor = if inward { STEP } else { 1.0 / STEP };
        self.zoomed(self.scale * factor, None, stage)
    }

    /// A turn of the wheel at a point. `down` is how far the wheel asked
    /// to scroll down, in pixels: down zooms out.
    pub fn wheeled(self, down: f32, at: (f32, f32), stage: (f32, f32)) -> View {
        self.zoomed(self.scale * (-down * 0.0016).exp(), Some(at), stage)
    }

    /// A double click: back to fitted when zoomed in, otherwise in.
    pub fn toggled(self, stage: (f32, f32)) -> View {
        let next = if self.scale > 1.05 {
            1.0
        } else {
            DOUBLE_CLICK_SCALE
        };
        self.zoomed(next, None, stage)
    }

    pub fn panned(self, by: (f32, f32)) -> View {
        View {
            x: self.x + by.0,
            y: self.y + by.1,
            ..self
        }
    }

    /// Where the picture is drawn: left, top, width, height in the stage.
    pub fn frame(self, natural: (f32, f32), stage: (f32, f32)) -> (f32, f32, f32, f32) {
        let (w, h) = fitted(natural, stage);
        let (w, h) = (w * self.scale, h * self.scale);
        (
            stage.0 / 2.0 + self.x - w / 2.0,
            stage.1 / 2.0 + self.y - h / 2.0,
            w,
            h,
        )
    }

    pub fn label(self) -> String {
        format!("{}%", (self.scale * 100.0).round() as i64)
    }
}

/// What a key does in the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewerKey {
    Close,
    In,
    Out,
    Fit,
    /// To the picture before this one in the chat, or after it.
    Previous,
    Next,
}

pub const PREVIOUS_TIP: &str = "Previous picture (Left)";
pub const NEXT_TIP: &str = "Next picture (Right)";

/// The picture a step goes to among `count`, from the one at `at`.
/// Nothing at either end: the pictures do not go round.
pub fn step(at: usize, count: usize, back: bool) -> Option<usize> {
    if back {
        at.checked_sub(1).filter(|to| *to < count)
    } else {
        Some(at + 1).filter(|to| *to < count)
    }
}

/// Which picture of how many, for the pill: "3 of 12". Nothing for a
/// picture that is the only one.
pub fn place_text(at: usize, count: usize) -> Option<String> {
    (count > 1 && at < count).then(|| format!("{} of {count}", at + 1))
}

/// The pictures around the one that was clicked, and where it is among
/// them. A chat can hold thousands; the viewer is given the nearest
/// `MOST`, with the clicked one as near the middle as the ends allow.
pub fn nearby(count: usize, clicked: usize) -> (std::ops::Range<usize>, usize) {
    if count == 0 {
        return (0..0, 0);
    }
    let clicked = clicked.min(count - 1);
    let start = clicked
        .saturating_sub(MOST / 2)
        .min(count.saturating_sub(MOST));
    let end = (start + MOST).min(count);
    (start..end, clicked - start)
}

/// The most pictures the viewer is given to step through.
pub const MOST: usize = 400;

pub fn key(key: &str) -> Option<ViewerKey> {
    match key {
        "escape" => Some(ViewerKey::Close),
        "+" | "=" => Some(ViewerKey::In),
        "-" | "_" => Some(ViewerKey::Out),
        "0" => Some(ViewerKey::Fit),
        "left" | "pageup" => Some(ViewerKey::Previous),
        "right" | "pagedown" => Some(ViewerKey::Next),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAGE: (f32, f32) = (1000.0, 600.0);

    #[test]
    fn the_arrows_step_through_the_pictures_and_stop_at_the_ends() {
        assert_eq!(key("left"), Some(ViewerKey::Previous));
        assert_eq!(key("right"), Some(ViewerKey::Next));
        assert_eq!(step(1, 3, false), Some(2));
        assert_eq!(step(2, 3, false), None);
        assert_eq!(step(1, 3, true), Some(0));
        assert_eq!(step(0, 3, true), None);
        assert_eq!(step(0, 1, false), None);
        assert_eq!(step(0, 0, false), None);
        assert_eq!(step(5, 3, true), None);
        assert_eq!(place_text(2, 12), Some("3 of 12".to_owned()));
        assert_eq!(place_text(0, 1), None);
        assert_eq!(place_text(0, 0), None);
    }

    #[test]
    fn the_viewer_is_given_the_pictures_nearest_the_clicked_one() {
        assert_eq!(nearby(0, 0), (0..0, 0));
        assert_eq!(nearby(3, 1), (0..3, 1));
        assert_eq!(nearby(MOST, MOST - 1), (0..MOST, MOST - 1));
        // More than it takes: a window around the clicked one.
        assert_eq!(nearby(1000, 500), (300..700, 200));
        // Held inside at both ends.
        assert_eq!(nearby(1000, 10), (0..400, 10));
        assert_eq!(nearby(1000, 999), (600..1000, 399));
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_picture_is_fitted_inside_the_stage_and_never_enlarged() {
        assert_eq!(fitted((2000.0, 600.0), STAGE), (1000.0, 300.0));
        // The tall case the Electron viewer once got wrong.
        assert_eq!(fitted((986.0, 3287.0), (986.0, 637.0)), (191.0, 637.0));
        assert_eq!(fitted((200.0, 100.0), STAGE), (200.0, 100.0));
        assert_eq!(fitted((0.0, 0.0), STAGE), STAGE);
    }

    #[test]
    fn a_fitted_picture_is_drawn_centred() {
        let (left, top, w, h) = View::default().frame((2000.0, 600.0), STAGE);
        assert_eq!((left, top, w, h), (0.0, 150.0, 1000.0, 300.0));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_where_it_is() {
        let natural = (1000.0, 600.0);
        let at = (750.0, 150.0);
        let before = View::default();
        // Which point of the picture, as a share of its size, is under
        // the pointer.
        let share = |view: View| {
            let (left, top, w, h) = view.frame(natural, STAGE);
            ((at.0 - left) / w, (at.1 - top) / h)
        };
        let after = before.wheeled(-300.0, at, STAGE);
        assert!(after.scale > 1.5);
        let (a, b) = (share(before), share(after));
        assert!(near(a.0, b.0) && near(a.1, b.1), "{a:?} {b:?}");
        // And again from there, at another point, after a pan.
        let moved = after.panned((40.0, -25.0));
        let again = moved.wheeled(200.0, at, STAGE);
        let (a, b) = (share(moved), share(again));
        assert!(near(a.0, b.0) && near(a.1, b.1), "{a:?} {b:?}");
    }

    #[test]
    fn steps_zoom_about_the_centre_and_stop_at_the_limits() {
        let view = View::default().stepped(true, STAGE);
        assert_eq!(
            view,
            View {
                scale: 1.25,
                x: 0.0,
                y: 0.0
            }
        );
        assert!(near(view.stepped(false, STAGE).scale, 1.0));
        let mut far = View::default();
        for _ in 0..40 {
            far = far.stepped(true, STAGE);
        }
        assert_eq!(far.scale, MAX_SCALE);
        for _ in 0..80 {
            far = far.stepped(false, STAGE);
        }
        assert_eq!(far.scale, MIN_SCALE);
        // At a limit nothing moves.
        let stuck = View {
            scale: MAX_SCALE,
            x: 30.0,
            y: 4.0,
        };
        assert_eq!(stuck.wheeled(-500.0, (10.0, 10.0), STAGE), stuck);
    }

    #[test]
    fn the_wheel_zooms_out_when_it_scrolls_down() {
        let view = View::default();
        assert!(view.wheeled(100.0, (500.0, 300.0), STAGE).scale < 1.0);
        assert!(view.wheeled(-100.0, (500.0, 300.0), STAGE).scale > 1.0);
        assert!(near(
            view.wheeled(-100.0, (500.0, 300.0), STAGE).scale,
            0.16_f32.exp()
        ));
    }

    #[test]
    fn a_double_click_goes_in_and_then_back_to_fitted() {
        let zoomed = View::default().toggled(STAGE);
        assert_eq!(zoomed.scale, DOUBLE_CLICK_SCALE);
        assert_eq!(zoomed.toggled(STAGE).scale, 1.0);
        // From zoomed out it goes in.
        let small = View {
            scale: 0.5,
            x: 0.0,
            y: 0.0,
        };
        assert_eq!(small.toggled(STAGE).scale, DOUBLE_CLICK_SCALE);
    }

    #[test]
    fn the_pan_is_not_limited() {
        let view = View {
            scale: 4.0,
            x: 0.0,
            y: 0.0,
        }
        .panned((0.0, -5000.0));
        assert_eq!(view.y, -5000.0);
        let (_, top, _, h) = view.frame((1200.0, 4000.0), (2226.0, 939.0));
        // The bottom of a tall picture can be brought into view.
        assert!(top + h < 939.0);
    }

    #[test]
    fn the_label_and_the_keys() {
        assert_eq!(View::default().label(), "100%");
        assert_eq!(
            View {
                scale: 1.25,
                x: 0.0,
                y: 0.0
            }
            .label(),
            "125%"
        );
        assert_eq!(
            View {
                scale: 0.1,
                x: 0.0,
                y: 0.0
            }
            .label(),
            "10%"
        );
        assert_eq!(key("escape"), Some(ViewerKey::Close));
        assert_eq!(key("+"), Some(ViewerKey::In));
        assert_eq!(key("="), Some(ViewerKey::In));
        assert_eq!(key("-"), Some(ViewerKey::Out));
        assert_eq!(key("_"), Some(ViewerKey::Out));
        assert_eq!(key("0"), Some(ViewerKey::Fit));
        assert_eq!(key("a"), None);
    }
}
