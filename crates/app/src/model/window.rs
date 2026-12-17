//! Where the main window opens, and what is kept about it for next time.
//! The geometry is the core's `window_bounds`; this joins it to the saved
//! settings. It follows `restoreBounds` and `saveBounds` in the Electron
//! app's `main.js`.

use bb_core::window_bounds::{
    Display, Minimum, Rect, WindowState, bounds_to_remember, overlap, resolve_window_bounds,
};
use serde_json::{Map, Value};

/// How long the window has to stay still before its place is saved.
pub const SAVE_DELAY_MS: u64 = 400;

/// The size the window opens at when nothing is saved.
pub const DEFAULT_WIDTH: f32 = 1360.0;
pub const DEFAULT_HEIGHT: f32 = 900.0;

/// Where the window opens: the rectangle, and which of the displays it
/// is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub rect: Rect,
    /// An index into the displays that were given.
    pub display: usize,
}

fn middle(rect: &Rect) -> (i32, i32) {
    (rect.x + rect.width / 2, rect.y + rect.height / 2)
}

fn holds(display: &Display, (x, y): (i32, i32)) -> bool {
    let b = display.bounds;
    x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height
}

/// Where to open the window and whether to maximize it, from what was
/// saved. No placement means the default size, centred.
///
/// The rectangle is the core's: where the window was left, or the middle
/// of the primary display when its own display is gone. One thing is
/// added. The window system opens a window at a size and place of its own
/// when the middle of the rectangle asked for is not on the display asked
/// for. So the display is the one the middle is on, and a rectangle whose
/// middle is on none is moved just far enough to put it on one.
pub fn opening(
    saved: Option<&Value>,
    maximized: bool,
    displays: &[Display],
) -> (Option<Placement>, bool) {
    opening_with(saved, maximized, displays, Minimum::default())
}

/// `opening`, for a window with a smallest size of its own.
pub fn opening_with(
    saved: Option<&Value>,
    maximized: bool,
    displays: &[Display],
    minimum: Minimum,
) -> (Option<Placement>, bool) {
    let Some(mut rect) = resolve_window_bounds(saved, displays, minimum) else {
        return (None, maximized);
    };
    let covered = |display: &Display| {
        let (width, height) = overlap(&rect, &display.bounds);
        i64::from(width) * i64::from(height)
    };
    let centre = middle(&rect);
    let on = displays
        .iter()
        .enumerate()
        .filter(|(_, display)| holds(display, centre))
        .max_by_key(|(_, display)| covered(display))
        .map(|(index, _)| index);
    let display = match on {
        Some(index) => index,
        None => {
            let Some((index, home)) = displays
                .iter()
                .enumerate()
                .max_by_key(|(_, display)| covered(display))
            else {
                return (None, maximized);
            };
            let b = home.bounds;
            let x = centre.0.clamp(b.x, b.x + b.width - 1);
            let y = centre.1.clamp(b.y, b.y + b.height - 1);
            rect.x += x - centre.0;
            rect.y += y - centre.1;
            index
        }
    };
    (Some(Placement { rect, display }), maximized)
}

/// What to keep about the window as it is now: its rectangle and whether
/// it is maximized. Nothing when it is minimized or full screen.
///
/// A maximized window is kept with the place it goes back to. Not every
/// window system reports that place, so it is the last one the window had
/// while it was not maximized, or else the place already saved.
pub fn place(
    state: &WindowState,
    last_windowed: Option<Rect>,
    saved: Option<&Value>,
) -> Option<(Rect, bool)> {
    let (rect, maximized) = bounds_to_remember(Some(state))?;
    if !maximized {
        return Some((rect, false));
    }
    let before = last_windowed
        .or_else(|| saved.and_then(Rect::from_value))
        .unwrap_or(rect);
    Some((before, true))
}

/// The rectangle to keep for a window that is neither maximized nor
/// minimized. `normal` is the one the window system says the window goes
/// back to, and `now` is where the window is seen.
///
/// They are of one size unless the window is snapped to a side or a
/// corner of the screen. Windows then still gives the rectangle from
/// before the snap, and a window kept by that opens at another size than
/// it was closed at. A snapped window is kept as it is seen.
///
/// A window that is not snapped is kept as it is seen as well. The two
/// rectangles are then the same but for the terms they are in: Windows
/// gives its own without the room a taskbar at the top or the left
/// takes. The window is put back in the screen's terms when it opens
/// (`off_place`), so those are the ones to keep. Only a window that
/// reports no room is kept by the rectangle the window system gives.
pub fn windowed_rect(normal: Rect, now: Rect) -> Rect {
    if now.width > 0 && now.height > 0 {
        now
    } else {
        normal
    }
}

/// Whether a window that was asked to open at a place is somewhere
/// else, or of another size, by more than the rounding between two
/// scales. On Windows a window that opens on a display scaled otherwise
/// than the primary one comes up resized, and shifted by what the frame
/// measures on the other display. A window with no room is minimized or
/// not yet there.
pub fn off_place(asked: Rect, now: Rect) -> bool {
    const SLACK: i32 = 1;
    let off = |a: i32, b: i32| (a - b).abs() > SLACK;
    asked.width > 0
        && asked.height > 0
        && now.width > 0
        && now.height > 0
        && (off(asked.x, now.x)
            || off(asked.y, now.y)
            || off(asked.width, now.width)
            || off(asked.height, now.height))
}

/// What size to ask of a window so that it ends at the size wanted.
/// `now` is the size it has. `last` is the size asked the time before
/// and the size the window had then. Nothing when the window is as
/// wanted, or has not yet taken the size last asked.
///
/// A window does not always take the size it is asked to. The window
/// system adds what it holds the frame to measure, and on a display
/// scaled otherwise than the one the window was made on that measure
/// is off. So what the window added the last time is taken off the
/// next asking.
pub fn next_request(
    wanted: (i32, i32),
    last: Option<((i32, i32), (i32, i32))>,
    now: (i32, i32),
) -> Option<(i32, i32)> {
    /// What the rounding between two scales may cost.
    const SLACK: i32 = 1;
    if wanted.0 <= 0 || wanted.1 <= 0 || now.0 <= 0 || now.1 <= 0 {
        return None;
    }
    if (wanted.0 - now.0).abs() <= SLACK && (wanted.1 - now.1).abs() <= SLACK {
        return None;
    }
    match last {
        None => Some(wanted),
        // Still as it was when it was asked: the asking has not been
        // carried out yet.
        Some((_, then)) if then == now => None,
        Some((asked, _)) => Some((
            (wanted.0 - (now.0 - asked.0)).max(1),
            (wanted.1 - (now.1 - asked.1)).max(1),
        )),
    }
}

/// Whether this place is what the settings hold already.
pub fn is_saved(place: (Rect, bool), saved: Option<&Value>, saved_maximized: bool) -> bool {
    saved.and_then(Rect::from_value) == Some(place.0) && saved_maximized == place.1
}

/// The settings to write for a place.
pub fn patch((rect, maximized): (Rect, bool)) -> Map<String, Value> {
    let mut patch = Map::new();
    patch.insert("windowBounds".to_owned(), rect.to_value());
    patch.insert("windowMaximized".to_owned(), Value::Bool(maximized));
    patch
}

/// Whether a window with this origin and this much room to draw in is
/// minimized. Windows moves a minimized window to -32000, -32000, which
/// is still below -10000 on a display scaled to 300%.
pub fn looks_minimized(x: f32, y: f32, width: f32, height: f32) -> bool {
    (x < -10000.0 && y < -10000.0) || width <= 0.0 || height <= 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_small_window_of_its_own_minimum_opens_where_it_was_left() {
        // The video player may be smaller than the main window may be.
        let displays = [display_at(0, true), display_at(1920, false)];
        let saved = json!({"x": 2100, "y": 80, "width": 400, "height": 260});
        let small = Minimum {
            width: 320,
            height: 220,
        };
        assert_eq!(
            opening_with(Some(&saved), false, &displays, small).0,
            Some(Placement {
                rect: Rect {
                    x: 2100,
                    y: 80,
                    width: 400,
                    height: 260,
                },
                display: 1,
            })
        );
        // The main window's own minimum makes the same place larger.
        let (main, _) = opening(Some(&saved), false, &displays);
        assert!(main.unwrap().rect.width > 400);
        // Nothing saved: no place.
        assert_eq!(opening_with(None, false, &displays, small).0, None);
    }

    /// Plays a window that comes out larger than it is asked to be by a
    /// fixed amount, as one whose frame the window system has measured
    /// on another display.
    #[test]
    fn the_size_asked_of_a_window_allows_for_what_the_window_adds() {
        let asked = (972, 746);
        let adds = (16, 9);
        // It came up at two thirds the size.
        let mut now = (648, 497);
        let mut last = None;
        let mut requests = Vec::new();
        for _ in 0..6 {
            let Some(request) = next_request(asked, last, now) else {
                break;
            };
            requests.push(request);
            last = Some((request, now));
            now = (request.0 + adds.0, request.1 + adds.1);
        }
        // First the size itself, then that size less what was added.
        assert_eq!(requests, vec![(972, 746), (956, 737)]);
        assert_eq!(now, asked);
        assert_eq!(next_request(asked, last, now), None);
    }

    #[test]
    fn a_window_is_off_its_place_when_it_is_moved_or_sized_by_more_than_a_point() {
        let asked = Rect {
            x: 631,
            y: -749,
            width: 972,
            height: 746,
        };
        assert!(!off_place(asked, asked));
        assert!(!off_place(
            asked,
            Rect {
                x: 632,
                height: 745,
                ..asked
            }
        ));
        // Three points to the left, as a frame measured on another
        // display puts it.
        assert!(off_place(asked, Rect { x: 628, ..asked }));
        assert!(off_place(asked, Rect { y: -751, ..asked }));
        assert!(off_place(
            asked,
            Rect {
                width: 978,
                ..asked
            }
        ));
        assert!(off_place(
            asked,
            Rect {
                height: 767,
                ..asked
            }
        ));
        // A window with no room is not there or minimized.
        assert!(!off_place(
            asked,
            Rect {
                width: 0,
                height: 0,
                ..asked
            }
        ));
        assert!(!off_place(Rect { width: 0, ..asked }, asked));
    }

    #[test]
    fn a_window_that_has_not_taken_its_new_size_yet_is_waited_for() {
        let asked = (972, 746);
        // Asked when it was 648 by 497, and it still is: nothing new is
        // asked until it has moved.
        let last = Some(((972, 746), (648, 497)));
        assert_eq!(next_request(asked, last, (648, 497)), None);
        // One point off is the rounding between scales: left alone.
        assert_eq!(next_request(asked, None, (973, 745)), None);
        // A window with no room is not there or minimized.
        assert_eq!(next_request(asked, None, (0, 0)), None);
        assert_eq!(next_request((0, 0), None, (648, 497)), None);
        // What is asked never goes below one point.
        assert_eq!(
            next_request((10, 10), Some(((10, 10), (5, 5))), (400, 400)),
            Some((1, 1))
        );
    }

    #[test]
    fn a_snapped_window_is_kept_where_it_is_and_not_where_it_goes_back_to() {
        let normal = Rect {
            x: 200,
            y: 120,
            width: 1360,
            height: 900,
        };
        // Snapped to the left half of a 1920 by 1080 display. Windows
        // still gives the rectangle from before as the one it goes back
        // to. The window is kept as it is seen.
        let snapped = Rect {
            x: 0,
            y: 0,
            width: 960,
            height: 1040,
        };
        assert_eq!(windowed_rect(normal, snapped), snapped);
        // Not snapped: kept as it is seen too. Windows gives its
        // rectangle in other terms than the screen's when the taskbar is
        // at the top or the left, and the window is put back in the
        // screen's.
        let seen = Rect {
            x: 200,
            y: 168,
            ..normal
        };
        assert_eq!(windowed_rect(normal, seen), seen);
        // A window that reports no room (it is being made, or is out of
        // sight) is kept by the rectangle Windows gives.
        let none = Rect {
            width: 0,
            height: 0,
            ..seen
        };
        assert_eq!(windowed_rect(normal, none), normal);
    }

    fn display_at(x: i32, primary: bool) -> Display {
        let bounds = Rect {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        };
        Display {
            bounds,
            work_area: Rect {
                height: 1040,
                ..bounds
            },
            primary,
        }
    }

    fn display() -> Display {
        display_at(0, true)
    }

    fn rect(x: i32, y: i32) -> Rect {
        Rect {
            x,
            y,
            width: 900,
            height: 700,
        }
    }

    fn saved(x: i32, y: i32) -> Value {
        rect(x, y).to_value()
    }

    fn windowed(rect: Rect) -> WindowState {
        WindowState {
            normal_bounds: rect,
            maximized: false,
            minimized: false,
            fullscreen: false,
        }
    }

    #[test]
    fn a_first_run_opens_at_the_default() {
        assert_eq!(opening(None, false, &[display()]), (None, false));
    }

    #[test]
    fn the_window_opens_where_it_was_left() {
        let place = Placement {
            rect: rect(40, 60),
            display: 0,
        };
        assert_eq!(
            opening(Some(&saved(40, 60)), true, &[display()]),
            (Some(place), true)
        );
        // Its display is gone: it comes onto the primary one.
        let (placed, maximized) = opening(Some(&saved(5000, 60)), false, &[display()]);
        assert_eq!(placed.unwrap().rect, rect(510, 170));
        assert!(!maximized);
    }

    #[test]
    fn the_window_opens_on_the_display_it_was_left_on() {
        let two = [display_at(0, true), display_at(1920, false)];
        let (placed, _) = opening(Some(&saved(2100, 60)), false, &two);
        assert_eq!(
            placed,
            Some(Placement {
                rect: rect(2100, 60),
                display: 1
            })
        );
        // Over the seam: the display its middle is on.
        let (placed, _) = opening(Some(&saved(1400, 60)), false, &two);
        assert_eq!(placed.unwrap().display, 0);
        let (placed, _) = opening(Some(&saved(1500, 60)), false, &two);
        assert_eq!(placed.unwrap().display, 1);
    }

    #[test]
    fn a_window_mostly_off_the_screen_is_brought_in_until_its_middle_shows() {
        // The window would be opened at another size and place otherwise.
        let (placed, _) = opening(Some(&saved(-600, 800)), false, &[display()]);
        let placed = placed.unwrap();
        assert_eq!(placed.display, 0);
        assert_eq!(placed.rect, rect(-450, 729));
        // Half or less over the edge: left where it was.
        let (placed, _) = opening(Some(&saved(-300, 500)), false, &[display()]);
        assert_eq!(placed.unwrap().rect, rect(-300, 500));
    }

    #[test]
    fn what_is_kept_about_a_window() {
        let here = rect(40, 60);
        assert_eq!(place(&windowed(here), None, None), Some((here, false)));
        // Maximized: the place it had before, which is the last one it
        // reported while it was not maximized.
        let big = WindowState {
            maximized: true,
            ..windowed(rect(0, 0))
        };
        assert_eq!(place(&big, Some(here), None), Some((here, true)));
        // None reported in this run: the place that is saved.
        assert_eq!(
            place(&big, None, Some(&saved(7, 8))),
            Some((rect(7, 8), true))
        );
        // Nothing known: what the window says.
        assert_eq!(place(&big, None, None), Some((rect(0, 0), true)));
        // Full screen or minimized: what is saved stays.
        let full = WindowState {
            fullscreen: true,
            ..windowed(here)
        };
        assert_eq!(place(&full, None, None), None);
        let small = WindowState {
            minimized: true,
            ..windowed(here)
        };
        assert_eq!(place(&small, None, None), None);
    }

    #[test]
    fn a_place_is_written_as_the_electron_app_writes_it() {
        assert_eq!(
            Value::Object(patch((rect(40, 60), true))),
            json!({
                "windowBounds": {"x": 40, "y": 60, "width": 900, "height": 700},
                "windowMaximized": true,
            })
        );
        assert!(is_saved((rect(40, 60), true), Some(&saved(40, 60)), true));
        assert!(!is_saved((rect(40, 60), true), Some(&saved(40, 60)), false));
        assert!(!is_saved((rect(41, 60), true), Some(&saved(40, 60)), true));
        assert!(!is_saved((rect(40, 60), false), None, false));
    }

    #[test]
    fn a_minimized_window_is_known_by_where_windows_puts_it() {
        // Windows parks a minimized window far off the screen; at 300% the
        // -32000 it uses comes out as -10667.
        assert!(looks_minimized(-32000.0, -32000.0, 160.0, 28.0));
        assert!(looks_minimized(-10667.0, -10667.0, 160.0, 28.0));
        assert!(looks_minimized(0.0, 0.0, 0.0, 0.0));
        assert!(!looks_minimized(-600.0, 40.0, 900.0, 700.0));
        assert!(!looks_minimized(-3840.0, -2160.0, 900.0, 700.0));
    }
}
