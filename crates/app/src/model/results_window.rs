//! Where the window with a search's matches goes.
//!
//! It is docked by default: it sits in the lower right corner of the main
//! window and goes along when that window is moved or sized. Dragged away
//! it stays where it is put, and that place is kept for the next time.
//! Dragged back onto its corner it docks again. Its size is the person's
//! in both cases.

use bb_core::window_bounds::{Display, Minimum, Rect, overlap, resolve_window_bounds};
use serde_json::{Map, Value, json};

use super::thread_search::{RESULTS_MARGIN, RESULTS_MIN_SIZE, RESULTS_SIZE};

/// The settings key, the one the Electron app keeps its window under.
pub const KEY: &str = "searchResultsBounds";
/// How near its corner, in pixels, a window dropped by hand docks again.
pub const SNAP: i32 = 24;
/// A window this near where it was put is where it was put. Window
/// systems round, and move a window by a pixel or two.
const SAME: i32 = 2;

/// What is kept between runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub rect: Rect,
    /// Whether it goes with the main window. Then only the size counts.
    pub docked: bool,
}

impl Saved {
    /// Reads the setting. A value without the flag is the Electron app's,
    /// which had no docking: the window is where it was left.
    pub fn from_value(value: &Value) -> Option<Saved> {
        Some(Saved {
            rect: Rect::from_value(value)?,
            docked: value
                .get("docked")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    pub fn patch(self) -> Map<String, Value> {
        let mut value = self.rect.to_value();
        value["docked"] = json!(self.docked);
        let mut patch = Map::new();
        patch.insert(KEY.to_owned(), value);
        patch
    }
}

fn size_of(saved: Option<&Saved>) -> (i32, i32) {
    let (width, height) = saved
        .map(|saved| (saved.rect.width, saved.rect.height))
        .filter(|(width, height)| *width > 0 && *height > 0)
        .unwrap_or((RESULTS_SIZE.0 as i32, RESULTS_SIZE.1 as i32));
    (
        width.max(RESULTS_MIN_SIZE.0 as i32),
        height.max(RESULTS_MIN_SIZE.1 as i32),
    )
}

/// The docked place for a window of this size: inside the main window, in
/// its lower right corner. In a main window too small for it, it keeps to
/// the main window's upper left corner so that its title stays in reach.
pub fn docked_rect(main: &Rect, (width, height): (i32, i32)) -> Rect {
    let margin = RESULTS_MARGIN as i32;
    Rect {
        x: (main.x + main.width - width - margin).max(main.x),
        y: (main.y + main.height - height - margin).max(main.y),
        width,
        height,
    }
}

/// Where the window opens, and whether docked. A place of its own is used
/// when it is still on a display; otherwise the window docks.
pub fn opening(saved: Option<&Saved>, main: &Rect, displays: &[Display]) -> Saved {
    let size = size_of(saved);
    let docked = Saved {
        rect: docked_rect(main, size),
        docked: true,
    };
    let Some(saved) = saved.filter(|saved| !saved.docked) else {
        return docked;
    };
    let wanted = Rect {
        width: size.0,
        height: size.1,
        ..saved.rect
    };
    let on_a_display = displays.iter().any(|display| {
        let (width, height) = overlap(&wanted, &display.work_area);
        width > 0 && height > 0
    });
    // With no displays reported there is nothing to check against.
    if !on_a_display && !displays.is_empty() {
        return docked;
    }
    let minimum = Minimum {
        width: RESULTS_MIN_SIZE.0 as i32,
        height: RESULTS_MIN_SIZE.1 as i32,
    };
    match resolve_window_bounds(Some(&wanted.to_value()), displays, minimum) {
        Some(rect) if !displays.is_empty() => Saved {
            rect,
            docked: false,
        },
        _ => Saved {
            rect: wanted,
            docked: false,
        },
    }
}

fn near(a: i32, b: i32, by: i32) -> bool {
    (a - b).abs() <= by
}

/// The window is at `now` after a move or a change of size. `put` is where
/// the app last put it, if it did. Gives what to keep, and the place to
/// move it to when it should be somewhere else (docking it onto its
/// corner). Nothing when the window is only where the app put it.
pub fn after_move(now: &Rect, put: Option<&Rect>, was_docked: bool, main: &Rect) -> Option<Saved> {
    let same = |a: &Rect, b: &Rect| {
        near(a.x, b.x, SAME)
            && near(a.y, b.y, SAME)
            && near(a.width, b.width, SAME)
            && near(a.height, b.height, SAME)
    };
    if put.is_some_and(|put| same(now, put)) {
        return None;
    }
    let corner = docked_rect(main, (now.width, now.height));
    // The lower right corners are compared, so that a window sized from
    // its upper left edge while docked stays docked.
    let at_corner = |by: i32| {
        near(now.x + now.width, corner.x + corner.width, by)
            && near(now.y + now.height, corner.y + corner.height, by)
    };
    let moved = put.is_none_or(|put| !near(now.x, put.x, SAME) || !near(now.y, put.y, SAME));
    let docked = if was_docked && !moved {
        // Only its size changed.
        true
    } else {
        at_corner(SNAP)
    };
    Some(Saved {
        rect: if docked { corner } else { *now },
        docked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Rect = Rect {
        x: 100,
        y: 50,
        width: 1200,
        height: 800,
    };

    fn display(x: i32) -> Display {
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
            primary: x == 0,
        }
    }

    #[test]
    fn it_opens_docked_in_the_lower_right_corner_of_the_main_window() {
        let opened = opening(None, &MAIN, &[display(0)]);
        assert!(opened.docked);
        assert_eq!(
            opened.rect,
            Rect {
                x: 100 + 1200 - 420 - 16,
                y: 50 + 800 - 560 - 16,
                width: 420,
                height: 560
            }
        );
        // A main window smaller than it: its title stays inside.
        let small = Rect {
            width: 300,
            height: 300,
            ..MAIN
        };
        let opened = opening(None, &small, &[display(0)]);
        assert_eq!((opened.rect.x, opened.rect.y), (100, 50));
    }

    #[test]
    fn a_docked_window_keeps_the_size_it_was_given() {
        let saved = Saved {
            rect: Rect {
                x: 5,
                y: 5,
                width: 500,
                height: 300,
            },
            docked: true,
        };
        let opened = opening(Some(&saved), &MAIN, &[display(0)]);
        assert!(opened.docked);
        assert_eq!(
            opened.rect,
            Rect {
                x: 100 + 1200 - 500 - 16,
                y: 50 + 800 - 300 - 16,
                width: 500,
                height: 300
            }
        );
        // Never smaller than it can be used at.
        let tiny = Saved {
            rect: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            docked: true,
        };
        let opened = opening(Some(&tiny), &MAIN, &[display(0)]);
        assert_eq!((opened.rect.width, opened.rect.height), (320, 240));
    }

    #[test]
    fn a_window_that_was_pulled_off_opens_where_it_was_left() {
        let rect = Rect {
            x: 1400,
            y: 200,
            width: 400,
            height: 500,
        };
        let saved = Saved {
            rect,
            docked: false,
        };
        assert_eq!(opening(Some(&saved), &MAIN, &[display(0)]), saved);
        // On a second display too.
        let far = Saved {
            rect: Rect { x: 2500, ..rect },
            docked: false,
        };
        assert_eq!(
            opening(Some(&far), &MAIN, &[display(0), display(1920)]),
            far
        );
        // That display is gone: it docks, at the size it had.
        let opened = opening(Some(&far), &MAIN, &[display(0)]);
        assert!(opened.docked);
        assert_eq!((opened.rect.width, opened.rect.height), (400, 500));
    }

    #[test]
    fn the_setting_is_read_and_written_and_the_electron_apps_is_a_place_of_its_own() {
        let saved = Saved {
            rect: Rect {
                x: 1,
                y: 2,
                width: 400,
                height: 500,
            },
            docked: true,
        };
        let patch = saved.patch();
        assert_eq!(
            patch[KEY],
            json!({"x": 1, "y": 2, "width": 400, "height": 500, "docked": true})
        );
        assert_eq!(Saved::from_value(&patch[KEY]), Some(saved));
        let electron = json!({"x": 1, "y": 2, "width": 400, "height": 500});
        assert_eq!(
            Saved::from_value(&electron),
            Some(Saved {
                docked: false,
                ..saved
            })
        );
        assert_eq!(Saved::from_value(&json!("nonsense")), None);
    }

    #[test]
    fn moving_it_away_undocks_it_and_dropping_it_on_its_corner_docks_it() {
        let corner = docked_rect(&MAIN, (420, 560));
        // Where the app put it: nothing to keep.
        assert_eq!(after_move(&corner, Some(&corner), true, &MAIN), None);
        let nudged = Rect {
            x: corner.x + 1,
            y: corner.y - 2,
            ..corner
        };
        assert_eq!(after_move(&nudged, Some(&corner), true, &MAIN), None);
        // Pulled off.
        let away = Rect {
            x: 1500,
            y: 80,
            ..corner
        };
        assert_eq!(
            after_move(&away, Some(&corner), true, &MAIN),
            Some(Saved {
                rect: away,
                docked: false
            })
        );
        // Moved again while off: kept where it is.
        let elsewhere = Rect { x: 900, ..away };
        assert_eq!(
            after_move(&elsewhere, None, false, &MAIN),
            Some(Saved {
                rect: elsewhere,
                docked: false
            })
        );
        // Dropped near the corner: docked, and put exactly on it.
        let close = Rect {
            x: corner.x + 15,
            y: corner.y - 20,
            ..corner
        };
        assert_eq!(
            after_move(&close, None, false, &MAIN),
            Some(Saved {
                rect: corner,
                docked: true
            })
        );
        // Just outside the snap: not docked.
        let outside = Rect {
            x: corner.x + SNAP + 1,
            ..corner
        };
        assert!(!after_move(&outside, None, false, &MAIN).unwrap().docked);
    }

    #[test]
    fn sizing_a_docked_window_keeps_it_docked_at_the_new_size() {
        let corner = docked_rect(&MAIN, (420, 560));
        // Sized from its lower right edge: the origin stays, it grows
        // past the corner, and is put back onto it.
        let grown = Rect {
            width: 520,
            height: 600,
            ..corner
        };
        assert_eq!(
            after_move(&grown, Some(&corner), true, &MAIN),
            Some(Saved {
                rect: docked_rect(&MAIN, (520, 600)),
                docked: true
            })
        );
        // Sized from its upper left edge: the lower right corner stays.
        let wider = Rect {
            x: corner.x - 100,
            y: corner.y - 40,
            width: 520,
            height: 600,
        };
        assert_eq!(
            after_move(&wider, Some(&corner), true, &MAIN),
            Some(Saved {
                rect: wider,
                docked: true
            })
        );
    }
}
