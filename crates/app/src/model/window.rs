//! Where the main window opens, and what is kept about it for next time.
//! The geometry is the core's `window_bounds`; this joins it to the saved
//! settings. It follows `restoreBounds` and `saveBounds` in the Electron
//! app's `main.js`.

use bb_core::window_bounds::{
    Display, Minimum, Rect, WindowState, bounds_to_remember, resolve_window_bounds,
};
use serde_json::{Map, Value};

/// How long the window has to stay still before its place is saved.
pub const SAVE_DELAY_MS: u64 = 400;

/// The size the window opens at when nothing is saved.
pub const DEFAULT_WIDTH: f32 = 1100.0;
pub const DEFAULT_HEIGHT: f32 = 720.0;

/// Where to open the window and whether to maximize it, from what was
/// saved. No rectangle means the default size, centred.
pub fn opening(
    saved: Option<&Value>,
    maximized: bool,
    displays: &[Display],
) -> (Option<Rect>, bool) {
    (
        resolve_window_bounds(saved, displays, Minimum::default()),
        maximized,
    )
}

/// What to write about the window as it is now. Nothing when it is
/// minimized or full screen, or when this is what is saved already.
pub fn remember(
    state: &WindowState,
    saved: Option<&Value>,
    saved_maximized: bool,
) -> Option<Map<String, Value>> {
    let (rect, maximized) = bounds_to_remember(Some(state))?;
    if saved.and_then(Rect::from_value) == Some(rect) && saved_maximized == maximized {
        return None;
    }
    let mut patch = Map::new();
    patch.insert("windowBounds".to_owned(), rect.to_value());
    patch.insert("windowMaximized".to_owned(), Value::Bool(maximized));
    Some(patch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn display() -> Display {
        let bounds = Rect {
            x: 0,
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
            primary: true,
        }
    }

    const PLACE: fn() -> Value = || json!({"x": 40, "y": 60, "width": 900, "height": 700});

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
        let saved = PLACE();
        let rect = Rect {
            x: 40,
            y: 60,
            width: 900,
            height: 700,
        };
        assert_eq!(
            opening(Some(&saved), true, &[display()]),
            (Some(rect), true)
        );
        // Its display is gone: it comes onto the primary one.
        let gone = json!({"x": 5000, "y": 60, "width": 900, "height": 700});
        let (placed, maximized) = opening(Some(&gone), false, &[display()]);
        assert_eq!(
            placed,
            Some(Rect {
                x: 510,
                y: 170,
                width: 900,
                height: 700
            })
        );
        assert!(!maximized);
    }

    #[test]
    fn a_moved_window_is_remembered_and_an_unmoved_one_is_not_written() {
        let rect = Rect {
            x: 40,
            y: 60,
            width: 900,
            height: 700,
        };
        let patch = remember(&windowed(rect), None, false).unwrap();
        assert_eq!(
            Value::Object(patch.clone()),
            json!({
                "windowBounds": {"x": 40, "y": 60, "width": 900, "height": 700},
                "windowMaximized": false,
            })
        );
        // The same again: nothing to write.
        let saved = PLACE();
        assert!(remember(&windowed(rect), Some(&saved), false).is_none());
        // Maximized: the place from before is kept with the flag.
        let maximized = WindowState {
            maximized: true,
            ..windowed(rect)
        };
        let patch = remember(&maximized, Some(&saved), false).unwrap();
        assert_eq!(patch["windowMaximized"], json!(true));
        // Full screen or minimized: what is saved stays.
        let full = WindowState {
            fullscreen: true,
            ..windowed(Rect::default())
        };
        assert!(remember(&full, Some(&saved), false).is_none());
        let small = WindowState {
            minimized: true,
            ..windowed(Rect::default())
        };
        assert!(remember(&small, Some(&saved), false).is_none());
    }
}
