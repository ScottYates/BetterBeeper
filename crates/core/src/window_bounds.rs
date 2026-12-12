//! Where a window opens.
//!
//! The window opens exactly where it was closed, at exactly the size it was
//! closed at. Saved bounds used to be clamped into the work area of the
//! display that owned them, so a window closed over a screen edge came back
//! moved by the overhang, and one closed over the taskbar came back above
//! it. The clamp now applies to one case only, the one it was written for:
//! the display has been unplugged and the saved rectangle touches no display
//! at all.

use serde_json::Value;

/// The smallest the main window is allowed to be.
pub const MIN_WIDTH: i32 = 720;
pub const MIN_HEIGHT: i32 = 520;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    /// Reads `{ x, y, width, height }`. A missing or unreadable size is 0.
    pub fn from_value(value: &Value) -> Option<Rect> {
        let number = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
        };
        Some(Rect {
            x: number("x")?.round() as i32,
            y: number("y")?.round() as i32,
            width: number("width").unwrap_or(0.0) as i32,
            height: number("height").unwrap_or(0.0) as i32,
        })
    }

    pub fn to_value(self) -> Value {
        serde_json::json!({"x": self.x, "y": self.y, "width": self.width, "height": self.height})
    }
}

/// One monitor: its whole rectangle and the part not covered by a taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Display {
    pub bounds: Rect,
    pub work_area: Rect,
    pub primary: bool,
}

/// The width and height of the part of `a` that lies over `b`.
pub fn overlap(a: &Rect, b: &Rect) -> (i32, i32) {
    let width = ((a.x + a.width).min(b.x + b.width) - a.x.max(b.x)).max(0);
    let height = ((a.y + a.height).min(b.y + b.height) - a.y.max(b.y)).max(0);
    (width, height)
}

/// The display most of the rectangle is on.
fn display_under<'a>(displays: &'a [Display], rect: &Rect) -> Option<&'a Display> {
    let mut best = None;
    let mut best_area = 0_i64;
    for display in displays {
        let (width, height) = overlap(rect, &display.bounds);
        let area = i64::from(width) * i64::from(height);
        if area > best_area {
            best_area = area;
            best = Some(display);
        }
    }
    best
}

fn primary_of(displays: &[Display]) -> Option<&Display> {
    displays.iter().find(|d| d.primary).or(displays.first())
}

fn touches_a_display(displays: &[Display], rect: &Rect) -> bool {
    displays.iter().any(|display| {
        let (width, height) = overlap(rect, &display.bounds);
        width > 0 && height > 0
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Minimum {
    pub width: i32,
    pub height: i32,
}

impl Default for Minimum {
    fn default() -> Self {
        Minimum {
            width: MIN_WIDTH,
            height: MIN_HEIGHT,
        }
    }
}

/// The rectangle to open a window at, from the bounds saved when it closed.
///
/// Nothing when there is nothing usable saved, so the caller opens at its
/// default. A saved rectangle that still touches a display is returned as it
/// is, never moved to fit. One that touches none is centred on the primary
/// display, shrunk to its work area if need be.
pub fn resolve_window_bounds(
    saved: Option<&Value>,
    displays: &[Display],
    minimum: Minimum,
) -> Option<Rect> {
    let saved = Rect::from_value(saved?)?;
    let home = display_under(displays, &saved).or_else(|| primary_of(displays))?;
    let rect = Rect {
        x: saved.x,
        y: saved.y,
        width: if saved.width > 0 {
            saved.width.max(minimum.width)
        } else {
            home.work_area.width
        },
        height: if saved.height > 0 {
            saved.height.max(minimum.height)
        } else {
            home.work_area.height
        },
    };
    if touches_a_display(displays, &rect) {
        return Some(rect);
    }

    let area = primary_of(displays)?.work_area;
    let width = rect.width.min(area.width).max(minimum.width);
    let height = rect.height.min(area.height).max(minimum.height);
    let centred = |start: i32, room: i32, size: i32| {
        (f64::from(start) + (f64::from(room - size) / 2.0).max(0.0)).round() as i32
    };
    Some(Rect {
        x: centred(area.x, area.width, width),
        y: centred(area.y, area.height, height),
        width,
        height,
    })
}

/// What a window reports about itself when it closes.
#[derive(Clone, Copy, Debug)]
pub struct WindowState {
    /// The rectangle the window has when it is neither maximized nor
    /// minimized.
    pub normal_bounds: Rect,
    pub maximized: bool,
    pub minimized: bool,
    pub fullscreen: bool,
}

/// What to save about a window: the rectangle from before it was maximized,
/// and whether it was maximized. A minimized or full-screen window is not
/// remembered; what is already saved stays.
pub fn bounds_to_remember(window: Option<&WindowState>) -> Option<(Rect, bool)> {
    let window = window?;
    (!window.minimized && !window.fullscreen).then_some((window.normal_bounds, window.maximized))
}

#[cfg(test)]
#[path = "rules_tests/window_bounds.rs"]
mod tests;
