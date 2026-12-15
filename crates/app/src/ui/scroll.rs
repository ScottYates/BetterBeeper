//! What every scrolling list has: a scroll bar at its right edge, and
//! scrolling by holding the right mouse button and dragging. The list
//! moves with the pointer, as a page does under a finger, unless the
//! settings turn it round. They also set how far it moves.
//!
//! A right press that does not travel is still a right click. Menus that
//! open at a right click open at its release and ask `Drag::clicked`
//! first.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, Styled, div, px,
};
use gpui_component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};

use crate::ui::theme::{color, tokens};

/// How far the pointer may travel with the right button down before the
/// press is a drag, in pixels.
pub const SLACK: f32 = 4.0;

/// The scroll bar's width, as in the Electron app: 10 pixels, of which
/// the thumb takes the middle 4.
const BAR: f32 = 10.0;
const INSET: f32 = 3.0;

/// How a drag moves a list: which way and how far. From the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// The list goes against the pointer, as under a scroll bar's thumb.
    pub reversed: bool,
    /// How far the list goes for the pointer's travel.
    pub speed: f32,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            reversed: false,
            speed: 1.0,
        }
    }
}

impl gpui::Global for Tuning {}

impl Tuning {
    pub fn from_settings(settings: &bb_core::settings::Settings) -> Tuning {
        Tuning {
            reversed: settings.drag_scroll_reversed,
            speed: crate::model::settings::drag_speed_from_setting(settings.drag_scroll_speed),
        }
    }

    /// How far the list goes when the pointer has travelled this far.
    pub fn applied(&self, travelled: Pixels) -> Pixels {
        let way = if self.reversed { -1.0 } else { 1.0 };
        travelled * (self.speed * way)
    }
}

/// Takes the drag's direction and speed from the settings.
pub fn sync(settings: &bb_core::settings::Settings, cx: &mut App) {
    let wanted = Tuning::from_settings(settings);
    if cx.try_global::<Tuning>() != Some(&wanted) {
        cx.set_global(wanted);
    }
}

struct Press {
    start: Point<Pixels>,
    /// The list's offset when the button went down.
    offset: Point<Pixels>,
    dragged: bool,
}

/// One list's right-button press. The view that draws the list owns it.
#[derive(Clone, Default)]
pub struct Drag(Rc<RefCell<Option<Press>>>);

impl Drag {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the right press that is ending was a click: it began on
    /// this list and did not travel. Asked by a menu at the release.
    pub fn clicked(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|press| !press.dragged)
    }

    /// The click was taken, by a menu inside another one's area. The
    /// outer one then finds no click. The press itself ends at the
    /// release like any other.
    pub fn spent(&self) {
        if let Some(press) = self.0.borrow_mut().as_mut() {
            press.dragged = true;
        }
    }

    fn pressed(&self) -> bool {
        self.0.borrow().is_some()
    }

    fn press(&self, start: Point<Pixels>, offset: Point<Pixels>) {
        *self.0.borrow_mut() = Some(Press {
            start,
            offset,
            dragged: false,
        });
    }

    fn release(&self) {
        *self.0.borrow_mut() = None;
    }

    /// The pointer moved with the right button down. Gives the offset the
    /// list should have, once the press is a drag.
    fn moved(
        &self,
        position: Point<Pixels>,
        content: Pixels,
        viewport: Pixels,
        tuning: Tuning,
    ) -> Option<Point<Pixels>> {
        let mut press = self.0.borrow_mut();
        let press = press.as_mut()?;
        let travelled = position.y - press.start.y;
        if !press.dragged && travelled.abs() <= px(SLACK) {
            return None;
        }
        press.dragged = true;
        Some(Point {
            x: press.offset.x,
            y: dragged_offset(press.offset.y, tuning.applied(travelled), content, viewport),
        })
    }
}

/// The offset of a list that was at `from` when the pointer has travelled
/// `travelled` down the screen. The list moves with the pointer and stops
/// at its ends. An offset is zero at the top and negative further down.
pub fn dragged_offset(
    from: Pixels,
    travelled: Pixels,
    content: Pixels,
    viewport: Pixels,
) -> Pixels {
    let furthest = (content - viewport).max(px(0.));
    (from + travelled).clamp(-furthest, px(0.))
}

/// What a plain scrolling list keeps between draws: where it stands and
/// its right-button press. The list itself tracks `handle`.
#[derive(Clone, Default)]
pub struct Scrolled {
    pub handle: gpui::ScrollHandle,
    pub drag: Drag,
}

impl Scrolled {
    /// The list in its frame. See `frame`.
    pub fn frame(&self, name: &'static str, list: impl IntoElement, cx: &App) -> gpui::Div {
        frame(name, &self.handle, &self.drag, list, cx)
    }
}

/// A list with its scroll bar and its right-button drag. `name` is how
/// tests find it.
pub fn frame<H: ScrollbarHandle + Clone>(
    name: &'static str,
    handle: &H,
    drag: &Drag,
    list: impl IntoElement,
    cx: &App,
) -> gpui::Div {
    let t = tokens(cx);
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .debug_selector(move || name.to_owned())
        .on_mouse_down(MouseButton::Right, {
            let (drag, handle) = (drag.clone(), handle.clone());
            move |event: &MouseDownEvent, _, _| {
                handle.start_drag();
                drag.press(event.position, handle.offset());
            }
        })
        // The pointer is followed over the whole window, not only over the
        // list: a drag does not end at the list's edge. This comes before
        // the list, so that at the release the rows are asked first
        // whether it was a click.
        .child(
            gpui::canvas(|_, _, _| (), {
                let (drag, handle) = (drag.clone(), handle.clone());
                move |_, _, window, _| {
                    window.on_mouse_event({
                        let (drag, handle) = (drag.clone(), handle.clone());
                        move |event: &MouseMoveEvent, phase, window, cx| {
                            if !phase.bubble() || !drag.pressed() {
                                return;
                            }
                            if event.pressed_button != Some(MouseButton::Right) {
                                // The button came up outside the window.
                                drag.release();
                                handle.end_drag();
                                return;
                            }
                            let content = handle.content_size().height;
                            let viewport = handle.viewport_bounds().size.height;
                            let tuning = cx.try_global::<Tuning>().copied().unwrap_or_default();
                            if let Some(offset) =
                                drag.moved(event.position, content, viewport, tuning)
                            {
                                handle.set_offset(offset);
                                window.refresh();
                            }
                        }
                    });
                    window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, _| {
                        if phase.bubble() && event.button == MouseButton::Right && drag.pressed() {
                            drag.release();
                            handle.end_drag();
                        }
                    });
                }
            })
            .absolute()
            .size_0(),
        )
        .child(list)
        .child(
            Scrollbar::vertical(handle)
                .mode(ScrollbarMode::Always)
                .styles(|styles| {
                    styles
                        .track(|track| track.bg(gpui::transparent_black()).width(px(BAR)))
                        .thumb(|thumb| {
                            thumb
                                .bg(color(t.border))
                                .width(px(BAR - 2.0 * INSET))
                                .inset(px(INSET))
                                .radius(px(6.))
                        })
                        .thumb_hover(|thumb| thumb.bg(color(t.text_faint)))
                        .thumb_active(|thumb| thumb.bg(color(t.text_faint)))
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_list_follows_the_pointer_and_stops_at_its_ends() {
        let (content, viewport) = (px(1000.), px(400.));
        // Pointer up by 100: the list shows what is 100 further down.
        assert_eq!(
            dragged_offset(px(0.), px(-100.), content, viewport),
            px(-100.)
        );
        assert_eq!(
            dragged_offset(px(-100.), px(60.), content, viewport),
            px(-40.)
        );
        // Not past the top, not past the bottom.
        assert_eq!(
            dragged_offset(px(-100.), px(500.), content, viewport),
            px(0.)
        );
        assert_eq!(
            dragged_offset(px(-100.), px(-5000.), content, viewport),
            px(-600.)
        );
        // A list that fits does not move.
        assert_eq!(dragged_offset(px(0.), px(-50.), px(300.), viewport), px(0.));
    }

    #[test]
    fn direction_and_speed_change_how_far_and_which_way_a_drag_goes() {
        let usual = Tuning::default();
        assert_eq!(usual.applied(px(-100.)), px(-100.));
        let fast = Tuning {
            reversed: false,
            speed: 2.5,
        };
        assert_eq!(fast.applied(px(-100.)), px(-250.));
        // Against the pointer, as a scroll bar's thumb goes: the pointer
        // down shows what is further down.
        let against = Tuning {
            reversed: true,
            speed: 0.5,
        };
        assert_eq!(against.applied(px(100.)), px(-50.));
        // The press tells a drag from a click by the pointer's own
        // travel, whatever the speed.
        let drag = Drag::new();
        let at = |y: f32| Point {
            x: px(10.),
            y: px(y),
        };
        drag.press(at(100.), Point::default());
        assert_eq!(drag.moved(at(103.), px(1000.), px(400.), fast), None);
        assert!(drag.clicked());
        assert_eq!(
            drag.moved(at(80.), px(1000.), px(400.), fast),
            Some(Point {
                x: px(0.),
                y: px(-50.)
            })
        );
        let back = Drag::new();
        back.press(at(100.), Point::default());
        assert_eq!(
            back.moved(at(160.), px(1000.), px(400.), against),
            Some(Point {
                x: px(0.),
                y: px(-30.)
            })
        );
    }

    #[test]
    fn a_right_press_is_a_click_until_it_travels() {
        let drag = Drag::new();
        assert!(!drag.clicked());
        let at = |y: f32| Point {
            x: px(10.),
            y: px(y),
        };
        drag.press(at(100.), Point::default());
        assert!(drag.clicked());
        // Within the slack nothing moves and it is still a click.
        assert_eq!(
            drag.moved(at(103.), px(1000.), px(400.), Tuning::default()),
            None
        );
        assert!(drag.clicked());
        // Past it the list follows, and it is a drag from then on, also
        // back near where it started.
        assert_eq!(
            drag.moved(at(40.), px(1000.), px(400.), Tuning::default()),
            Some(Point {
                x: px(0.),
                y: px(-60.)
            })
        );
        assert!(!drag.clicked());
        assert_eq!(
            drag.moved(at(101.), px(1000.), px(400.), Tuning::default()),
            Some(Point {
                x: px(0.),
                y: px(0.)
            })
        );
        assert!(!drag.clicked());
        drag.release();
        assert!(!drag.clicked());
        assert_eq!(
            drag.moved(at(0.), px(1000.), px(400.), Tuning::default()),
            None
        );
        // The next press starts afresh.
        drag.press(at(5.), Point::default());
        assert!(drag.clicked());
    }
}
