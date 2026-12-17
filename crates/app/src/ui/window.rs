//! The main window's place on the desktop: where it opens, and reading
//! where it is now so that it can be saved. The rules are in
//! `model::window`.

use bb_core::settings::Settings;
use bb_core::window_bounds::{Display, Rect, WindowState};
use std::rc::Rc;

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

/// Sees to it that a window that was opened at a place is there, at the
/// size that was asked for: see `off_place`. It looks now and at the
/// next frames, since the window system places and sizes the window
/// after it is made and carries out a change later. After that the
/// place is the user's.
///
/// Where the app can place a window itself (Windows) it does, with the
/// frame measured as it is. Elsewhere only the size is asked of gpui:
/// see `next_request`.
pub fn hold_size(window: &mut Window, asked: Rect, frames: u8) {
    hold(window, asked, None, frames);
}

fn hold(window: &mut Window, asked: Rect, last: Option<((i32, i32), (i32, i32))>, frames: u8) {
    let now = rect_of(window.bounds());
    let mut last = last;
    if crate::platform::window::CAN_MOVE {
        if crate::model::window::off_place(asked, now) {
            crate::platform::window::move_to(window, asked);
        }
    } else {
        let size_now = (now.width, now.height);
        let request =
            crate::model::window::next_request((asked.width, asked.height), last, size_now);
        if let Some((width, height)) = request {
            window.resize(size(px(width as f32), px(height as f32)));
            last = Some(((width, height), size_now));
        }
    }
    if frames > 0 {
        window.on_next_frame(move |window, _| hold(window, asked, last, frames - 1));
    }
}

/// How many frames `hold_size` looks at after the window is made.
pub const HOLD_FRAMES: u8 = 8;

/// Takes the place a window is at, to keep it for the next time.
pub type Keep = Rc<dyn Fn(Rect, &mut App)>;

/// How the windows beside the main one keep their places from one
/// opening to the next, each under the name of its setting: what reads
/// a kept place, and what keeps a new one.
pub struct Places {
    pub kept: ReadPlace,
    pub keep: KeepUnder,
}

/// Reads the place kept under a setting.
pub type ReadPlace = Rc<dyn Fn(&str, &App) -> Option<serde_json::Value>>;
/// Keeps a place under a setting.
pub type KeepUnder = Rc<dyn Fn(&str, Rect, &mut App)>;

impl gpui::Global for Places {}

/// The place kept under a setting, and what keeps a new one there.
/// Nothing of either when the app keeps no places (in tests).
pub fn place_of(key: &'static str, cx: &App) -> (Option<serde_json::Value>, Option<Keep>) {
    let Some(places) = cx.try_global::<Places>() else {
        return (None, None);
    };
    let kept = (places.kept)(key, cx);
    let keep = places.keep.clone();
    (
        kept,
        Some(Rc::new(move |rect, cx: &mut App| keep(key, rect, cx))),
    )
}

/// Where a window beside the main one opens: where it was left, if that
/// is still on a display, with that display. Otherwise at its usual
/// size, which `usual` gives for the room on the display, in the middle
/// of the display given.
pub fn opening_at(
    kept: Option<&serde_json::Value>,
    smallest: (i32, i32),
    usual: impl Fn(gpui::Size<Pixels>) -> gpui::Size<Pixels>,
    display: Option<Rc<dyn gpui::PlatformDisplay>>,
    cx: &App,
) -> (Option<WindowBounds>, Option<DisplayId>) {
    let minimum = bb_core::window_bounds::Minimum {
        width: smallest.0,
        height: smallest.1,
    };
    let (placement, _) = crate::model::window::opening_with(kept, false, &displays(cx), minimum);
    if let Some(placement) = placement {
        return (
            Some(WindowBounds::Windowed(bounds_of(placement.rect))),
            cx.displays()
                .get(placement.display)
                .map(|display| display.id()),
        );
    }
    let bounds = display.as_ref().map(|display| {
        let area = display.visible_bounds();
        WindowBounds::Windowed(Bounds::centered_at(area.center(), usual(area.size)))
    });
    (bounds, display.map(|display| display.id()))
}

/// Has a window's place kept: once it has stayed still after a move or
/// a change of size, and when the window closes. A window that fills
/// the screen, or is maximized or minimized, is not kept.
#[derive(Default)]
pub struct PlaceKeeper {
    /// Where the window was last seen as a plain window, and whether
    /// that is still to be kept.
    place: Option<(Rect, bool)>,
    change: u64,
    keep: Option<Keep>,
}

/// How long a window has to stay still before its place is kept.
pub const KEEP_DELAY_MS: u64 = 400;

impl PlaceKeeper {
    /// Starts keeping. `of` finds this keeper in the window's view.
    pub fn watch<V: 'static>(
        &mut self,
        of: fn(&mut V) -> &mut PlaceKeeper,
        keep: Keep,
        window: &mut Window,
        cx: &mut gpui::Context<V>,
    ) {
        self.keep = Some(keep);
        cx.observe_window_bounds(window, move |view, window, cx| {
            let state = state_of(window);
            if state.maximized || state.minimized || state.fullscreen {
                return;
            }
            let keeper = of(view);
            if keeper.place.map(|(rect, _)| rect) == Some(state.normal_bounds) {
                return;
            }
            keeper.place = Some((state.normal_bounds, true));
            keeper.change += 1;
            let change = keeper.change;
            cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(KEEP_DELAY_MS))
                    .await;
                view.update(cx, |view, cx| {
                    let keeper = of(view);
                    if keeper.change == change {
                        keeper.now(cx);
                    }
                })
                .ok();
            })
            .detach();
        })
        .detach();
        // Closed straight after a move: kept as it goes.
        cx.on_release(move |view, cx| of(view).now(cx)).detach();
    }

    /// Hands on the place, if it has not been since it changed.
    fn now(&mut self, cx: &mut App) {
        if let (Some((rect, true)), Some(keep)) = (self.place, self.keep.clone()) {
            self.place = Some((rect, false));
            keep(rect, cx);
        }
    }
}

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
