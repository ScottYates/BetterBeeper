//! The main window's place on the desktop: where it opens, and reading
//! where it is now so that it can be saved. The rules are in
//! `model::window`.

use bb_core::settings::Settings;
use bb_core::window_bounds::{Display, Rect, WindowState};
use gpui::{App, Bounds, DisplayId, Pixels, Window, WindowBounds, point, px, size};

use crate::model::window::{DEFAULT_HEIGHT, DEFAULT_WIDTH, looks_minimized, opening};

pub fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    let whole = |value: Pixels| f32::from(value).round() as i32;
    Rect {
        x: whole(bounds.origin.x),
        y: whole(bounds.origin.y),
        width: whole(bounds.size.width),
        height: whole(bounds.size.height),
    }
}

pub fn bounds_of(rect: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(rect.x as f32), px(rect.y as f32)),
        size(px(rect.width as f32), px(rect.height as f32)),
    )
}

/// The displays as they are now.
pub fn displays(cx: &App) -> Vec<Display> {
    let primary = cx.primary_display().map(|display| display.id());
    cx.displays()
        .iter()
        .map(|display| Display {
            bounds: rect_of(display.bounds()),
            work_area: rect_of(display.visible_bounds()),
            primary: Some(display.id()) == primary,
        })
        .collect()
}

/// Where the main window opens: where it was left, or the default size in
/// the middle of the screen. With it, the display to open on; the window
/// system needs to be told, or it takes the place for one on the primary
/// display.
pub fn opening_bounds(settings: &Settings, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let all = cx.displays();
    let (placement, maximized) = opening(
        settings.window_bounds.as_ref(),
        settings.window_maximized,
        &displays(cx),
    );
    let (bounds, display) = match placement {
        Some(placement) => (
            bounds_of(placement.rect),
            all.get(placement.display).map(|display| display.id()),
        ),
        None => (
            Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx),
            None,
        ),
    };
    let bounds = if maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    (bounds, display)
}

/// Sees to it that a window that was opened at a place has the size
/// that was asked for: see `wrong_size`. It looks now and at the next
/// few frames, since the window system sizes the window after it is
/// made. After that the size is the user's.
pub fn hold_size(window: &mut Window, asked: Rect, frames: u8) {
    let now = rect_of(window.bounds());
    if crate::model::window::wrong_size(asked, now) {
        window.resize(size(px(asked.width as f32), px(asked.height as f32)));
    }
    if frames > 0 {
        window.on_next_frame(move |window, _| hold_size(window, asked, frames - 1));
    }
}

/// How many frames `hold_size` looks at after the window is made.
pub const HOLD_FRAMES: u8 = 3;

/// What the window says about itself. A maximized or full-screen window
/// gives the rectangle it goes back to, where the window system knows it.
pub fn state_of(window: &Window) -> WindowState {
    let (bounds, maximized, fullscreen) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (bounds, false, false),
        WindowBounds::Maximized(bounds) => (bounds, true, false),
        WindowBounds::Fullscreen(bounds) => (bounds, false, true),
    };
    // The window does not say that it is minimized. On Windows it reads as
    // a plain window then, also when it was maximized before.
    let now = window.bounds();
    let room = window.viewport_size();
    let minimized = looks_minimized(
        f32::from(now.origin.x),
        f32::from(now.origin.y),
        f32::from(room.width),
        f32::from(room.height),
    );
    // A snapped window is kept as it is seen: see `windowed_rect`.
    let kept = if maximized || fullscreen || minimized {
        rect_of(bounds)
    } else {
        crate::model::window::windowed_rect(
            rect_of(bounds),
            rect_of(gpui::Bounds {
                origin: now.origin,
                size: room,
            }),
        )
    };
    WindowState {
        normal_bounds: kept,
        maximized,
        minimized,
        fullscreen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn the_window_opens_on_a_display_that_is_there(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let first = cx.displays()[0].clone();
            let on = first.bounds();
            let mut settings = Settings::default();
            // Nothing saved: the default size, on no display in particular.
            let (bounds, display) = opening_bounds(&settings, cx);
            let WindowBounds::Windowed(bounds) = bounds else {
                panic!("not windowed");
            };
            assert_eq!(bounds.size, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)));
            assert_eq!(display, None);
            // A saved place: that place, maximized, on its display.
            let x = f32::from(on.origin.x).round() as i32 + 40;
            let y = f32::from(on.origin.y).round() as i32 + 60;
            settings.window_bounds = Some(
                Rect {
                    x,
                    y,
                    width: 900,
                    height: 700,
                }
                .to_value(),
            );
            settings.window_maximized = true;
            let (bounds, display) = opening_bounds(&settings, cx);
            let WindowBounds::Maximized(bounds) = bounds else {
                panic!("not maximized");
            };
            assert_eq!(
                rect_of(bounds),
                Rect {
                    x,
                    y,
                    width: 900,
                    height: 700
                }
            );
            assert_eq!(display, Some(first.id()));
        });
    }
}
