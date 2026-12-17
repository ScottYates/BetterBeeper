//! The picture viewer: its own window, so the picture is limited by the
//! display and not by the main window. It has the system's frame: it is
//! moved by its title bar and sized by its edges, and it opens where it
//! was last left. In the Electron app it covers the display instead.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, FocusHandle, Global, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    PlatformDisplay, Render, ScrollEvent, StatefulInteractiveElement, Styled, StyledImage, Task,
    Window, WindowBounds, WindowHandle, WindowKind, WindowOptions, div, px,
};

use crate::model::viewer::{
    CLICK_SLOP, DOUBLE_CLICK_MS, ERROR_TEXT, HINT_TEXT, NEXT_TIP, PREVIOUS_TIP, View, ViewerKey,
    key,
};
use crate::ui::theme::tokens;

/// How many pixels one line of wheel movement counts for. Three lines,
/// the usual notch, then zoom as one notch does in the Electron viewer.
const WHEEL_LINE: f32 = 33.0;

/// How long after opening a press is ignored. The click that opened the
/// viewer may be the first half of a double click, and its second half
/// would land here and close it.
pub const GRACE_MS: u64 = 500;

/// The size a picture is drawn with, read from the file. The kind of
/// picture is taken from the file's content, not its name, and a photo
/// stored on its side is measured the way it is shown.
pub fn picture_size(path: &std::path::Path) -> Option<(u32, u32)> {
    use image::ImageDecoder;
    use image::metadata::Orientation;
    let mut decoder = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let (w, h) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    (w > 0 && h > 0).then_some(if turned { (h, w) } else { (w, h) })
}

/// The most one wheel event may ask for, in pixels. A system set to
/// scroll a screen at a time reports a huge distance for one notch.
const WHEEL_MOST: f32 = 300.0;

/// One picture of the chat the viewer can step to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: PathBuf,
    pub name: String,
    /// The size the message gave, used until the file has been read.
    pub pixels: Option<(u32, u32)>,
}

pub struct Viewer {
    /// The pictures of the chat around the one shown, in the chat's
    /// order, and which of them is shown. Empty for a picture opened by
    /// itself.
    gallery: Vec<Picture>,
    at: usize,
    /// Counts the pictures shown, so that the size of one that was left
    /// behind is not taken for the next one's.
    shown: u64,
    path: PathBuf,
    name: String,
    /// The picture's own size, once it is known.
    natural: Option<(f32, f32)>,
    failed: bool,
    view: View,
    stage: (f32, f32),
    /// A press in progress: where the pointer was, and how far it has moved.
    press: Option<((f32, f32), f32)>,
    /// A click waiting to see whether a second one follows.
    closing: Option<Task<()>>,
    hint_faded: bool,
    /// Whether presses count yet. See `GRACE_MS`.
    ready: bool,
    focus: FocusHandle,
    /// Keeps the window's place for the next picture.
    place: crate::ui::window::PlaceKeeper,
}

impl Viewer {
    pub fn new(
        path: PathBuf,
        name: String,
        pixels: Option<(u32, u32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self::read_size(path.clone(), 0, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(GRACE_MS))
                .await;
            this.update(cx, |this, _| this.ready = true).ok();
        })
        .detach();
        let size = window.viewport_size();
        Viewer {
            gallery: Vec::new(),
            at: 0,
            shown: 0,
            path,
            name,
            natural: pixels
                .filter(|(w, h)| *w > 0 && *h > 0)
                .map(|(w, h)| (w as f32, h as f32)),
            failed: false,
            view: View::default(),
            stage: (f32::from(size.width), f32::from(size.height)),
            press: None,
            closing: None,
            hint_faded: false,
            ready: false,
            focus,
            place: Default::default(),
        }
    }

    /// The file says how big the picture is. What the message said is
    /// used until the file has been read. `shown` is the count of the
    /// picture it is read for.
    fn read_size(path: PathBuf, shown: u64, cx: &mut Context<Self>) {
        let read = cx.background_spawn(async move { picture_size(&path) });
        cx.spawn(async move |this, cx| {
            let size = read.await;
            this.update(cx, |this, cx| {
                // Another picture is shown by now.
                if this.shown != shown {
                    return;
                }
                match size {
                    Some((w, h)) if w > 0 && h > 0 => this.natural = Some((w as f32, h as f32)),
                    _ => this.failed = true,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Gives the viewer the pictures of the chat to step through. `at`
    /// is the one it is showing.
    pub fn set_gallery(&mut self, pictures: Vec<Picture>, at: usize, cx: &mut Context<Self>) {
        if at < pictures.len() {
            self.gallery = pictures;
            self.at = at;
            cx.notify();
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Which picture of how many: "3 of 12".
    pub fn place(&self) -> Option<String> {
        crate::model::viewer::place_text(self.at, self.gallery.len())
    }

    /// Goes to the picture before or after the one shown, fitted to the
    /// window. Nothing at the ends.
    pub fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = crate::model::viewer::step(self.at, self.gallery.len(), back) else {
            return;
        };
        let picture = self.gallery[to].clone();
        self.at = to;
        self.shown += 1;
        self.natural = picture
            .pixels
            .filter(|(w, h)| *w > 0 && *h > 0)
            .map(|(w, h)| (w as f32, h as f32));
        self.failed = false;
        self.view = View::default();
        self.press = None;
        self.closing = None;
        window.set_window_title(&picture.name);
        self.path = picture.path.clone();
        self.name = picture.name;
        Self::read_size(picture.path, self.shown, cx);
        cx.notify();
    }

    /// Has the window's place kept: see `PlaceKeeper`.
    pub fn keep_place(
        &mut self,
        keep: crate::ui::window::Keep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.place
            .watch(|view: &mut Self| &mut view.place, keep, window, cx);
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn natural(&self) -> Option<(f32, f32)> {
        self.natural
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn hint_faded(&self) -> bool {
        self.hint_faded
    }

    fn set(&mut self, view: View, cx: &mut Context<Self>) {
        if view != self.view {
            self.view = view;
            cx.notify();
        }
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.set(self.view.stepped(true, self.stage), cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.set(self.view.stepped(false, self.stage), cx);
    }

    pub fn fit(&mut self, cx: &mut Context<Self>) {
        self.set(View::default(), cx);
    }

    /// The wheel turned at a point of the stage. `down` is in pixels.
    pub fn wheel(&mut self, down: f32, at: (f32, f32), cx: &mut Context<Self>) {
        self.hint_faded = true;
        let down = down.clamp(-WHEEL_MOST, WHEEL_MOST);
        self.set(self.view.wheeled(down, at, self.stage), cx);
        cx.notify();
    }

    pub fn press(&mut self, at: (f32, f32)) {
        if !self.ready {
            return;
        }
        // A press calls off a close that was waiting: this may be the
        // second click of a slow double click. Its release decides anew.
        self.closing = None;
        self.press = Some((at, 0.0));
    }

    pub fn drag(&mut self, to: (f32, f32), cx: &mut Context<Self>) {
        let Some((from, moved)) = self.press else {
            return;
        };
        let by = (to.0 - from.0, to.1 - from.1);
        self.press = Some((to, moved + by.0.abs() + by.1.abs()));
        self.set(self.view.panned(by), cx);
    }

    /// The button came up. A press that did not move is a click: one
    /// click closes the viewer, two zoom. The close waits a moment so
    /// that the second click of a double click still has a window to
    /// land in.
    pub fn release(&mut self, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, moved)) = self.press.take() else {
            return;
        };
        if moved >= CLICK_SLOP {
            return;
        }
        if clicks >= 2 {
            self.closing = None;
            self.set(self.view.toggled(self.stage), cx);
            return;
        }
        self.closing = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(DOUBLE_CLICK_MS))
                .await;
            this.update_in(cx, |this, window, _| {
                this.closing = None;
                window.remove_window();
            })
            .ok();
        }));
    }

    pub fn key(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key(name) {
            Some(ViewerKey::Close) => window.remove_window(),
            Some(ViewerKey::In) => self.zoom_in(cx),
            Some(ViewerKey::Out) => self.zoom_out(cx),
            Some(ViewerKey::Fit) => self.fit(cx),
            Some(ViewerKey::Previous) => self.step(true, window, cx),
            Some(ViewerKey::Next) => self.step(false, window, cx),
            None => return false,
        }
        true
    }
}

fn spot(position: gpui::Point<Pixels>) -> (f32, f32) {
    (f32::from(position.x), f32::from(position.y))
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let size = window.viewport_size();
        self.stage = (f32::from(size.width), f32::from(size.height));

        let picture = match (self.failed, self.natural) {
            (false, Some(natural)) => {
                let (left, top, w, h) = self.view.frame(natural, self.stage);
                let faint = gpui::white().opacity(0.8);
                let text_size = px(t.scaled(15.));
                Some(
                    // The id lets an animated picture play. Contain means a
                    // wrong size can leave bars but never stretch.
                    gpui::img(self.path.clone())
                        .id("viewer-picture")
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .w(px(w))
                        .h(px(h))
                        .object_fit(gpui::ObjectFit::Contain)
                        .with_fallback(move || {
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(faint)
                                .text_size(text_size)
                                .child(ERROR_TEXT)
                                .into_any_element()
                        }),
                )
            }
            _ => None,
        };

        let pill = || {
            div()
                .px(px(12.))
                .py(px(5.))
                .rounded(px(999.))
                .bg(gpui::black().opacity(0.6))
                .text_color(gpui::white().opacity(0.85))
                .text_size(px(t.scaled(12.)))
        };
        let tool = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .min_w(px(t.scaled(34.)))
                .h(px(t.scaled(30.)))
                .px(px(9.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(gpui::white())
                .text_size(px(t.scaled(14.)))
                .hover(|style| style.bg(gpui::white().opacity(0.16)))
                .child(label)
        };
        let toolbar = div()
            .absolute()
            .top(px(14.))
            .right(px(14.))
            .flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(10.))
            .bg(gpui::black().opacity(0.6))
            .occlude()
            .child(
                tool("zoom-out", "\u{2212}")
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_out(cx))),
            )
            .child(tool("zoom-in", "+").on_click(cx.listener(|this, _, _, cx| this.zoom_in(cx))))
            .child(tool("zoom-fit", "Fit").on_click(cx.listener(|this, _, _, cx| this.fit(cx))))
            .child(
                tool("close", "\u{2715}")
                    .on_click(cx.listener(|_, _, window, _| window.remove_window())),
            );

        let zoomed = self.view.scale > 1.01;
        div()
            .id("viewer-stage")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(gpui::black().opacity(0.92))
            .track_focus(&self.focus)
            .cursor(if self.press.is_some() {
                gpui::CursorStyle::ClosedHand
            } else if zoomed {
                gpui::CursorStyle::OpenHand
            } else {
                gpui::CursorStyle::Arrow
            })
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.key(&event.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                // The wheel reports how far the content would move, so
                // scrolling down is a negative y.
                let moved = event.delta.pixel_delta(px(WHEEL_LINE));
                this.wheel(-f32::from(moved.y), spot(event.position), cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.press(spot(event.position));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag(spot(event.position), cx);
                } else if this.press.take().is_some() {
                    // The button came up somewhere this window did not see.
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, window, cx| {
                    this.release(event.click_count, window, cx);
                    cx.notify();
                }),
            )
            .children(picture)
            .children(self.failed.then(|| {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(gpui::white().opacity(0.8))
                    .text_size(px(t.scaled(15.)))
                    .child(ERROR_TEXT)
            }))
            .child(
                div()
                    .absolute()
                    .top(px(18.))
                    .left(px(18.))
                    .flex()
                    .gap_2()
                    .child(pill().child(self.view.label()))
                    .children(self.place().map(|place| pill().child(place)))
                    .children((!self.name.is_empty()).then(|| pill().child(self.name.clone()))),
            )
            .children((!self.hint_faded).then(|| {
                div()
                    .absolute()
                    .bottom(px(22.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(pill().child(HINT_TEXT))
            }))
            .child(toolbar)
            // The pictures before and after, at the sides. A press on
            // one of these is not a press on the picture, which closes.
            .children(
                [
                    (true, "\u{2039}", PREVIOUS_TIP),
                    (false, "\u{203A}", NEXT_TIP),
                ]
                .into_iter()
                .filter(|(back, _, _)| {
                    crate::model::viewer::step(self.at, self.gallery.len(), *back).is_some()
                })
                .map(|(back, glyph, tip)| {
                    let side = div()
                        .id(if back {
                            "viewer-previous"
                        } else {
                            "viewer-next"
                        })
                        .absolute()
                        .top(gpui::relative(0.5))
                        .mt(px(-24.))
                        .w(px(t.scaled(40.)))
                        .h(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(10.))
                        .bg(gpui::black().opacity(0.5))
                        .text_color(gpui::white())
                        .text_size(px(t.scaled(24.)))
                        .cursor_pointer()
                        .occlude()
                        .hover(|style| style.bg(gpui::black().opacity(0.75)))
                        .tooltip(move |window, cx| {
                            gpui_component::tooltip::Tooltip::new(tip).build(window, cx)
                        })
                        .child(glyph)
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.step(back, window, cx);
                        }));
                    if back {
                        side.left(px(14.))
                    } else {
                        side.right(px(14.))
                    }
                }),
            )
    }
}

/// The viewer window that is open, if one is. There is only ever one.
#[derive(Default)]
struct Open(Option<WindowHandle<Viewer>>);

impl Global for Open {}

/// Closes the viewer if one is open.
pub fn close(cx: &mut App) {
    if let Some(old) = cx.default_global::<Open>().0.take() {
        old.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Whether the viewer shows this file: its name ends like a picture's,
/// or its bytes are a picture's. A file this app sent is kept under a
/// name with no ending.
pub fn can_show(path: &std::path::Path) -> bool {
    crate::model::thread::shown_in_viewer(path) || crate::store::avatars::is_picture_file(path)
}

/// Has pictures that are opened from a row, and not from a picture in
/// the chat, shown in the viewer too.
pub fn install(cx: &mut App) {
    cx.set_global(crate::store::avatars::ViewHere(Rc::new(|path, cx| {
        if !can_show(path) {
            return false;
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        // On the display the app's window is on. This is asked of the
        // app and not of the window: the window may be the one a click
        // is being handled in, which cannot be asked just then.
        let display = cx.active_display().or_else(|| cx.primary_display());
        open(path.to_owned(), name, None, display, cx);
        true
    })));
}

/// Opens the viewer on a picture, over the work area of a display (the
/// one the app is on). A viewer that is already open is closed first.
/// Only pictures the viewer can draw are opened.
pub fn open(
    path: PathBuf,
    name: String,
    pixels: Option<(u32, u32)>,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &mut App,
) {
    if !can_show(&path) {
        return;
    }
    open_vetted(path, name, pixels, display, cx);
}

/// Where the viewer's window opens: where it was left, if that is still
/// on a display, with that display. Otherwise over most of the room on
/// the display given, in its middle.
pub fn opening_bounds(
    kept: Option<&serde_json::Value>,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &App,
) -> (Option<WindowBounds>, Option<gpui::DisplayId>) {
    use crate::model::viewer::USUAL_SHARE;
    crate::ui::window::opening_at(
        kept,
        crate::model::viewer::MIN_SIZE,
        |room| gpui::size(room.width * USUAL_SHARE, room.height * USUAL_SHARE),
        display,
        cx,
    )
}

/// Opens the viewer on one picture of a chat, with the others to step
/// through. The caller knows the viewer can draw them.
pub fn open_gallery(
    pictures: Vec<Picture>,
    at: usize,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &mut App,
) {
    let Some(first) = pictures.get(at).cloned() else {
        return;
    };
    open_with(first, Some((pictures, at)), display, cx);
}

/// Opens the viewer on a file the caller knows it can draw: a whole GIF
/// the chat is playing, for one, which `open` does not take by its
/// bytes.
pub fn open_vetted(
    path: PathBuf,
    name: String,
    pixels: Option<(u32, u32)>,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &mut App,
) {
    open_with(Picture { path, name, pixels }, None, display, cx);
}

fn open_with(
    picture: Picture,
    gallery: Option<(Vec<Picture>, usize)>,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &mut App,
) {
    let Picture { path, name, pixels } = picture;
    close(cx);
    let (kept, keep) = crate::ui::window::place_of(crate::model::viewer::PLACE_KEY, cx);
    let (bounds, display_id) = opening_bounds(kept.as_ref(), display, cx);
    let options = WindowOptions {
        // Without the display's id the bounds are checked against the
        // primary display, and a viewer for an app on another monitor
        // opens small on the wrong one.
        display_id,
        window_bounds: bounds,
        // The system's own frame: the title bar moves it and the edges
        // size it.
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(name.clone().into()),
            ..Default::default()
        }),
        focus: true,
        show: true,
        kind: WindowKind::Normal,
        window_min_size: Some(gpui::size(
            px(crate::model::viewer::MIN_SIZE.0 as f32),
            px(crate::model::viewer::MIN_SIZE.1 as f32),
        )),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        if let Some(WindowBounds::Windowed(asked)) = bounds {
            crate::ui::window::hold_size(
                window,
                crate::ui::window::rect_of(asked),
                crate::ui::window::HOLD_FRAMES,
            );
        }
        cx.new(|cx| {
            let mut viewer = Viewer::new(path, name, pixels, window, cx);
            if let Some(keep) = keep {
                viewer.keep_place(keep, window, cx);
            }
            if let Some((pictures, at)) = gallery {
                viewer.set_gallery(pictures, at, cx);
            }
            viewer
        })
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => {
            cx.update(|cx| cx.default_global::<Open>().0 = Some(handle));
        }
        Err(error) => eprintln!(
            "{}: the viewer could not be opened: {error:#}",
            crate::PRODUCT
        ),
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::model::viewer::DOUBLE_CLICK_SCALE;

    #[gpui::test]
    fn the_viewer_opens_where_it_was_left(cx: &mut TestAppContext) {
        use bb_core::window_bounds::Rect;
        cx.update(|cx| {
            let first = cx.displays()[0].clone();
            let on = first.bounds();
            let x = f32::from(on.origin.x).round() as i32 + 30;
            let y = f32::from(on.origin.y).round() as i32 + 50;
            let saved = serde_json::json!({"x": x, "y": y, "width": 640, "height": 480});
            let (bounds, display) = opening_bounds(Some(&saved), Some(first.clone()), cx);
            let Some(WindowBounds::Windowed(bounds)) = bounds else {
                panic!("not a plain window");
            };
            assert_eq!(
                crate::ui::window::rect_of(bounds),
                Rect::from_value(&saved).unwrap()
            );
            assert_eq!(display, Some(first.id()));
            // Nothing kept: most of the room on the display the app is
            // on, in its middle, and not all of it.
            let (bounds, display) = opening_bounds(None, Some(first.clone()), cx);
            let Some(WindowBounds::Windowed(bounds)) = bounds else {
                panic!("not a plain window");
            };
            let room = first.visible_bounds();
            assert_eq!(bounds.center(), room.center());
            assert!(bounds.size.width < room.size.width);
            assert!(bounds.size.height < room.size.height);
            assert_eq!(display, Some(first.id()));
        });
    }

    #[gpui::test]
    fn the_viewer_keeps_its_place_once_it_rests_and_when_it_closes(cx: &mut TestAppContext) {
        use bb_core::window_bounds::Rect;
        let dir = tempfile::tempdir().unwrap();
        let path = picture(dir.path(), 40, 30);
        let kept = Rc::new(std::cell::RefCell::new(Vec::<Rect>::new()));
        let window = cx.add_window({
            let kept = kept.clone();
            move |window, cx| {
                let mut viewer = Viewer::new(path, "p.png".into(), None, window, cx);
                viewer.keep_place(
                    Rc::new(move |rect, _: &mut App| kept.borrow_mut().push(rect)),
                    window,
                    cx,
                );
                viewer
            }
        });
        cx.run_until_parked();
        assert!(kept.borrow().is_empty());
        cx.simulate_window_resize(window.into(), gpui::size(px(640.), px(400.)));
        cx.run_until_parked();
        assert!(kept.borrow().is_empty());
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        assert_eq!(kept.borrow().len(), 1);
        assert_eq!(
            (kept.borrow()[0].width, kept.borrow()[0].height),
            (640, 400)
        );
        // Sized and closed at once: kept as it closes.
        cx.simulate_window_resize(window.into(), gpui::size(px(520.), px(330.)));
        cx.run_until_parked();
        window
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        let last = *kept.borrow().last().unwrap();
        assert_eq!((last.width, last.height), (520, 330));
    }

    #[gpui::test]
    fn the_arrows_go_to_the_pictures_before_and_after(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, w: u32, h: u32| {
            let path = dir.path().join(name);
            image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200]))
                .save(&path)
                .unwrap();
            Picture {
                path,
                name: name.to_owned(),
                pixels: None,
            }
        };
        let pictures = vec![
            file("a.png", 40, 30),
            file("b.png", 50, 20),
            file("c.png", 60, 60),
        ];
        let paths: Vec<PathBuf> = pictures
            .iter()
            .map(|picture| picture.path.clone())
            .collect();
        let window = opened(cx, paths[1].clone(), None);
        window
            .update(cx, |viewer, _, cx| viewer.set_gallery(pictures, 1, cx))
            .unwrap();
        wait(cx, window, |viewer| viewer.natural() == Some((50.0, 20.0)));
        let shown = |cx: &mut TestAppContext| {
            window
                .read_with(cx, |viewer, _| (viewer.path().to_owned(), viewer.place()))
                .unwrap()
        };
        assert_eq!(shown(cx), (paths[1].clone(), Some("2 of 3".to_owned())));
        // Right: the next one, read anew and fitted.
        window
            .update(cx, |viewer, window, cx| {
                viewer.zoom_in(cx);
                assert!(viewer.key("right", window, cx));
            })
            .unwrap();
        wait(cx, window, |viewer| viewer.natural() == Some((60.0, 60.0)));
        assert_eq!(shown(cx), (paths[2].clone(), Some("3 of 3".to_owned())));
        assert_eq!(
            window.read_with(cx, |viewer, _| viewer.view()).unwrap(),
            View::default()
        );
        // At the end the key is taken and nothing changes.
        window
            .update(cx, |viewer, window, cx| {
                assert!(viewer.key("right", window, cx))
            })
            .unwrap();
        assert_eq!(shown(cx).0, paths[2]);
        // Left twice: the first one.
        window
            .update(cx, |viewer, window, cx| {
                viewer.key("left", window, cx);
                viewer.key("left", window, cx);
            })
            .unwrap();
        wait(cx, window, |viewer| viewer.natural() == Some((40.0, 30.0)));
        assert_eq!(shown(cx), (paths[0].clone(), Some("1 of 3".to_owned())));
        window
            .update(cx, |viewer, window, cx| viewer.key("left", window, cx))
            .unwrap();
        assert_eq!(shown(cx).0, paths[0]);
    }

    fn picture(dir: &std::path::Path, w: u32, h: u32) -> PathBuf {
        let path = dir.join("p.png");
        image::RgbImage::from_pixel(w, h, image::Rgb([10, 120, 200]))
            .save(&path)
            .unwrap();
        path
    }

    fn opened(
        cx: &mut TestAppContext,
        path: PathBuf,
        pixels: Option<(u32, u32)>,
    ) -> WindowHandle<Viewer> {
        let window = just_opened(cx, path, pixels);
        // Past the moment in which presses are ignored.
        cx.executor()
            .advance_clock(Duration::from_millis(GRACE_MS + 50));
        window
    }

    fn just_opened(
        cx: &mut TestAppContext,
        path: PathBuf,
        pixels: Option<(u32, u32)>,
    ) -> WindowHandle<Viewer> {
        cx.update(gpui_component::init);
        cx.executor().allow_parking();
        cx.add_window(move |window, cx| Viewer::new(path, "p.png".into(), pixels, window, cx))
    }

    fn wait(cx: &mut TestAppContext, window: WindowHandle<Viewer>, done: impl Fn(&Viewer) -> bool) {
        let started = std::time::Instant::now();
        loop {
            cx.run_until_parked();
            if window.read_with(cx, |viewer, _| done(viewer)).unwrap() {
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(8), "timed out");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_picture_is_shown_whatever_its_file_is_called() {
        let folder = tempfile::tempdir().unwrap();
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        let file = |name: &str, bytes: &[u8]| {
            let file = folder.path().join(name);
            std::fs::write(&file, bytes).unwrap();
            file
        };
        // By its bytes, with no ending or an unknown one.
        assert!(can_show(&file("3f9a", &png)));
        assert!(can_show(&file("photo.jfif", &png)));
        // By its name, as before, whatever is in it.
        assert!(can_show(&file("photo.png", b"not yet written")));
        // Neither: words under a name with no ending, and no file.
        assert!(!can_show(&file("77aa", b"these are words, no picture")));
        assert!(!can_show(&folder.path().join("gone")));
    }

    #[gpui::test]
    fn the_file_says_how_big_the_picture_is(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        // The message was wrong about the size.
        let window = just_opened(cx, picture(dir.path(), 64, 40), Some((999, 999)));
        assert_eq!(
            window.read_with(cx, |v, _| v.natural()).unwrap(),
            Some((999.0, 999.0))
        );
        wait(cx, window, |v| v.natural() == Some((64.0, 40.0)));
        assert!(!window.read_with(cx, |v, _| v.failed()).unwrap());
    }

    #[gpui::test]
    fn a_file_that_is_not_a_picture_shows_the_error(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.png");
        std::fs::write(&path, b"not a picture").unwrap();
        let window = opened(cx, path, None);
        wait(cx, window, |v| v.failed());
    }

    #[gpui::test]
    fn keys_buttons_and_the_wheel_zoom_and_a_drag_pans(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = opened(cx, picture(dir.path(), 64, 40), None);
        window
            .update(cx, |v, window, cx| {
                assert!(v.key("+", window, cx));
                assert_eq!(v.view().scale, 1.25);
                assert!(v.key("-", window, cx));
                assert!(v.key("=", window, cx));
                assert!(v.key("0", window, cx));
                assert_eq!(v.view(), View::default());
                assert!(!v.key("a", window, cx));
                assert!(!v.hint_faded());
                v.wheel(-200.0, (10.0, 10.0), cx);
                assert!(v.view().scale > 1.0);
                assert!(v.hint_faded());
                v.fit(cx);
                // A drag moves the picture and is not a click.
                v.press((100.0, 100.0));
                v.drag((130.0, 90.0), cx);
                v.drag((160.0, 80.0), cx);
                assert_eq!((v.view().x, v.view().y), (60.0, -20.0));
                v.release(1, window, cx);
                // A move with no press does nothing.
                v.drag((500.0, 500.0), cx);
                assert_eq!((v.view().x, v.view().y), (60.0, -20.0));
            })
            .unwrap();
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS * 3));
        cx.run_until_parked();
        // The drag did not close the viewer.
        assert!(window.read_with(cx, |_, _| ()).is_ok());
    }

    #[gpui::test]
    fn one_click_closes_and_two_zoom(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = opened(cx, picture(dir.path(), 64, 40), None);
        // Two clicks: the first one's close is called off.
        window
            .update(cx, |v, window, cx| {
                v.press((50.0, 50.0));
                v.release(1, window, cx);
                v.press((50.0, 50.0));
                v.release(2, window, cx);
                assert_eq!(v.view().scale, DOUBLE_CLICK_SCALE);
            })
            .unwrap();
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS * 3));
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_ok());
        // One click, left alone, closes it.
        window
            .update(cx, |v, window, cx| {
                v.press((50.0, 50.0));
                v.release(1, window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_ok());
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS * 3));
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_err());
    }

    #[gpui::test]
    fn escape_closes_the_viewer(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = opened(cx, picture(dir.path(), 64, 40), None);
        window
            .update(cx, |v, window, cx| assert!(v.key("escape", window, cx)))
            .unwrap();
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_err());
    }

    #[test]
    fn the_size_is_read_from_what_the_file_is_not_what_it_is_called() {
        let dir = tempfile::tempdir().unwrap();
        let png = picture(dir.path(), 64, 40);
        let misnamed = dir.path().join("really-a-png.jpg");
        std::fs::copy(&png, &misnamed).unwrap();
        assert_eq!(picture_size(&misnamed), Some((64, 40)));
        assert_eq!(picture_size(&png), Some((64, 40)));
        let text = dir.path().join("text.png");
        std::fs::write(&text, b"hello").unwrap();
        assert_eq!(picture_size(&text), None);
        assert_eq!(picture_size(&dir.path().join("missing.png")), None);
    }

    #[test]
    fn a_photo_stored_on_its_side_is_measured_the_way_it_is_shown() {
        let dir = tempfile::tempdir().unwrap();
        let mut jpeg = Vec::new();
        image::RgbImage::from_pixel(80, 60, image::Rgb([200, 120, 10]))
            .write_to(
                &mut std::io::Cursor::new(&mut jpeg),
                image::ImageFormat::Jpeg,
            )
            .unwrap();
        // An EXIF block that says: turn a quarter to show (orientation 6).
        let tiff: [u8; 26] = [
            0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00, 0x01, 0x00, 0x12, 0x01, 0x03, 0x00,
            0x01, 0x00, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend(((2 + 6 + tiff.len()) as u16).to_be_bytes());
        app1.extend(b"Exif\0\0");
        app1.extend(tiff);
        let mut turned = jpeg[..2].to_vec();
        turned.extend(app1);
        turned.extend(&jpeg[2..]);
        let upright = dir.path().join("upright.jpg");
        let sideways = dir.path().join("sideways.jpg");
        std::fs::write(&upright, &jpeg).unwrap();
        std::fs::write(&sideways, &turned).unwrap();
        assert_eq!(picture_size(&upright), Some((80, 60)));
        assert_eq!(picture_size(&sideways), Some((60, 80)));
    }

    #[gpui::test]
    fn a_press_right_after_opening_is_ignored(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = just_opened(cx, picture(dir.path(), 64, 40), None);
        window
            .update(cx, |v, window, cx| {
                v.press((50.0, 50.0));
                v.release(1, window, cx);
            })
            .unwrap();
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS * 3));
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_ok());
    }

    #[gpui::test]
    fn a_slow_double_click_does_not_lose_its_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = opened(cx, picture(dir.path(), 64, 40), None);
        window
            .update(cx, |v, window, cx| {
                v.press((50.0, 50.0));
                v.release(1, window, cx);
            })
            .unwrap();
        // The second press comes before the close, its release after.
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS - 50));
        cx.run_until_parked();
        window.update(cx, |v, _, _| v.press((50.0, 50.0))).unwrap();
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_ok());
        window
            .update(cx, |v, window, cx| {
                v.release(2, window, cx);
                assert_eq!(v.view().scale, DOUBLE_CLICK_SCALE);
            })
            .unwrap();
        cx.executor()
            .advance_clock(Duration::from_millis(DOUBLE_CLICK_MS * 3));
        cx.run_until_parked();
        assert!(window.read_with(cx, |_, _| ()).is_ok());
    }

    #[gpui::test]
    fn one_wheel_event_cannot_jump_to_a_limit(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let window = opened(cx, picture(dir.path(), 64, 40), None);
        window
            .update(cx, |v, _, cx| {
                v.wheel(-1.0e9, (10.0, 10.0), cx);
                assert!(v.view().scale < 2.0, "{}", v.view().scale);
                v.fit(cx);
                v.wheel(1.0e9, (10.0, 10.0), cx);
                assert!(v.view().scale > 0.5, "{}", v.view().scale);
            })
            .unwrap();
    }
}
