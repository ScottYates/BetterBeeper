//! The main window's place on the desktop: where it opens, and reading
//! where it is now so that it can be saved. The rules are in
//! `model::window`.

use bb_core::settings::Settings;
use bb_core::window_bounds::{Display, Rect, WindowState};
use gpui::{App, Bounds, Pixels, Window, WindowBounds, point, px, size};

use crate::model::window::{DEFAULT_HEIGHT, DEFAULT_WIDTH, opening};

fn rect_of(bounds: Bounds<Pixels>) -> Rect {
    let whole = |value: Pixels| f32::from(value).round() as i32;
    Rect {
        x: whole(bounds.origin.x),
        y: whole(bounds.origin.y),
        width: whole(bounds.size.width),
        height: whole(bounds.size.height),
    }
}

fn bounds_of(rect: Rect) -> Bounds<Pixels> {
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
/// the middle of the screen.
pub fn opening_bounds(settings: &Settings, cx: &App) -> WindowBounds {
    let (rect, maximized) = opening(
        settings.window_bounds.as_ref(),
        settings.window_maximized,
        &displays(cx),
    );
    let bounds = match rect {
        Some(rect) => bounds_of(rect),
        None => Bounds::centered(None, size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)), cx),
    };
    if maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// What the window says about itself. A maximized or full-screen window
/// gives the rectangle it goes back to.
pub fn state_of(window: &Window) -> WindowState {
    let (bounds, maximized, fullscreen) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (bounds, false, false),
        WindowBounds::Maximized(bounds) => (bounds, true, false),
        WindowBounds::Fullscreen(bounds) => (bounds, false, true),
    };
    WindowState {
        normal_bounds: rect_of(bounds),
        maximized,
        // The window does not say. A minimized window on Windows still
        // gives the rectangle it goes back to, so nothing wrong is saved.
        minimized: false,
        fullscreen,
    }
}
