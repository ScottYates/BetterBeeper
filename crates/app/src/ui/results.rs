//! The results window: the matches of the search in the open conversation,
//! in a small window of their own that stays over the app. A click on a
//! match goes to it. It follows `search-results.js` and the results window
//! in the Electron app's `main.js`.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext, Bounds, Context, Entity, FontWeight, Global, HighlightStyle,
    InteractiveElement, IntoElement, ParentElement, PlatformDisplay, Render,
    StatefulInteractiveElement, Styled, StyledText, Window, WindowBounds, WindowHandle, WindowKind,
    WindowOptions, div, point, px, size,
};

use crate::model::thread_search::{
    RESULTS_MARGIN, RESULTS_SIZE, RESULTS_TITLE, mark_ranges, results_origin,
};
use crate::store::thread_search::ThreadSearch;
use crate::ui::theme::{color, tokens};

pub struct ResultsView {
    search: Entity<ThreadSearch>,
    scrolled: crate::ui::scroll::Scrolled,
    /// The match the list was last scrolled to.
    shown: Option<String>,
    /// The window's title as it was last set.
    title: String,
}

impl ResultsView {
    pub fn new(search: Entity<ThreadSearch>, cx: &mut Context<Self>) -> Self {
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        ResultsView {
            search,
            scrolled: crate::ui::scroll::Scrolled::default(),
            shown: None,
            title: String::new(),
        }
    }

    /// A match was clicked: the thread goes to it.
    pub fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| {
            search.reveal(id, cx);
        });
    }
}

impl Render for ResultsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let root = div()
            .size_full()
            .border_1()
            .border_color(color(t.border))
            .flex()
            .flex_col()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .text_size(px(t.scaled(13.)));
        let Some(results) = self.search.read(cx).results(cx) else {
            return root;
        };
        let title = format!("{RESULTS_TITLE} in {}", results.heading);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        // The match the arrows are on is brought into view when it changes.
        if results.current != self.shown {
            self.shown = results.current.clone();
            if let Some(index) = results
                .lines
                .iter()
                .position(|line| Some(&line.id) == results.current.as_ref())
            {
                self.scrolled.handle.scroll_to_item(index);
            }
        }
        // The window has no title bar of the system's: this row is what
        // it is moved by, and it has the button that closes it.
        let header = div()
            .id("results-header")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(color(t.border))
            .bg(color(t.bg_elev))
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.start_window_move();
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(results.heading.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(t.scaled(12.)))
                            .text_color(color(t.text_dim))
                            .child(results.summary.clone()),
                    ),
            )
            .child(
                div()
                    .id("results-close")
                    .flex_none()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_color(color(t.text_dim))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .child("\u{2715}")
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, cx| {
                        // This window is the one being drawn, so it is
                        // taken down directly.
                        let state = cx.default_global::<Open>();
                        state.generation += 1;
                        state.opening = false;
                        state.handle = None;
                        window.remove_window();
                    }),
            );
        let rows = results.lines.iter().enumerate().map(|(index, line)| {
            let current = results.current.as_deref() == Some(line.id.as_str());
            let marks = mark_ranges(&line.text, &results.terms)
                .into_iter()
                .map(|range| {
                    (
                        range,
                        HighlightStyle {
                            background_color: Some(color(t.warn).opacity(0.45)),
                            ..HighlightStyle::default()
                        },
                    )
                })
                .collect::<Vec<_>>();
            let id = line.id.clone();
            div()
                .id(("match", index))
                .px(px(14.))
                .py(px(8.))
                .border_b_1()
                .border_color(color(t.border_soft))
                .cursor_pointer()
                .hover(|style| style.bg(color(t.bg_hover)))
                .when(current, |row| row.bg(color(t.accent_soft)))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(t.scaled(12.5)))
                                .child(line.sender.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(t.scaled(11.5)))
                                .text_color(color(t.text_faint))
                                .child(line.time.clone()),
                        ),
                )
                .child(
                    div()
                        .pt(px(2.))
                        .child(StyledText::new(line.text.clone()).with_highlights(marks)),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose(&id, cx)))
        });
        root.child(header).child(
            self.scrolled.frame(
                "matches-frame",
                div()
                    .id("matches")
                    .track_scroll(&self.scrolled.handle)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
                cx,
            ),
        )
    }
}

/// The results window that is open or on its way, if one is.
#[derive(Default)]
struct Open {
    handle: Option<WindowHandle<ResultsView>>,
    /// A window was asked for and does not exist yet.
    opening: bool,
    /// Goes up with every open and close, so a window that arrives after
    /// it was closed, or after another was asked for, is taken down.
    generation: u64,
}

impl Global for Open {}

/// Whether the results window is on screen or on its way.
pub fn is_open(cx: &mut App) -> bool {
    let state = cx.default_global::<Open>();
    if state.opening {
        return true;
    }
    let Some(handle) = state.handle else {
        return false;
    };
    let open = handle.update(cx, |_, _, _| ()).is_ok();
    if !open {
        cx.default_global::<Open>().handle = None;
    }
    open
}

/// Closes the results window if it is open or on its way.
pub fn close(cx: &mut App) {
    let state = cx.default_global::<Open>();
    state.generation += 1;
    state.opening = false;
    if let Some(old) = state.handle.take() {
        old.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Opens the results window at the top right of the display the app is on.
pub fn open(search: Entity<ThreadSearch>, display: Option<Rc<dyn PlatformDisplay>>, cx: &mut App) {
    close(cx);
    let generation = {
        let state = cx.default_global::<Open>();
        state.opening = true;
        state.generation
    };
    // Always its own size. Without bounds a window takes the size and
    // state of the active one, which can be the whole screen.
    let (x, y) = match display.as_ref() {
        Some(display) => {
            let area = display.visible_bounds();
            results_origin((
                f32::from(area.origin.x),
                f32::from(area.origin.y),
                f32::from(area.size.width),
                f32::from(area.size.height),
            ))
        }
        None => (RESULTS_MARGIN, RESULTS_MARGIN),
    };
    let bounds = Bounds::new(
        point(px(x), px(y)),
        size(px(RESULTS_SIZE.0), px(RESULTS_SIZE.1)),
    );
    let options = WindowOptions {
        display_id: display.as_ref().map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // A pop-up is the kind that stays over the app on every system. It
        // has no title bar, so the view draws its own row to move it by
        // and to close it.
        titlebar: None,
        // The app keeps the keyboard: the search box is being typed in.
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    };
    let opening = cx.open_window(options, move |_, cx| {
        cx.new(|cx| ResultsView::new(search, cx))
    });
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| {
            let current = cx.default_global::<Open>().generation == generation;
            match opened {
                // Closed, or asked for again, while it was being made.
                Ok(handle) if !current => {
                    handle
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
                Ok(handle) => {
                    let state = cx.default_global::<Open>();
                    state.opening = false;
                    state.handle = Some(handle);
                }
                Err(error) => {
                    if current {
                        cx.default_global::<Open>().opening = false;
                    }
                    eprintln!(
                        "{}: the results window could not be opened: {error:#}",
                        crate::PRODUCT
                    );
                }
            }
        });
    })
    .detach();
}

/// Brings the window in line with the search. It opens when an answer
/// brings matches and it is not there, and it closes when nothing is asked.
/// `shown_for` is the answer it was last opened or kept for, so a window
/// the user closed stays closed until the next answer.
pub fn sync(
    search: &Entity<ThreadSearch>,
    shown_for: &mut u64,
    display: Option<Rc<dyn PlatformDisplay>>,
    cx: &mut App,
) {
    let (asked, runs, any) = {
        let search = search.read(cx);
        (search.asked(), search.runs(), !search.matches().is_empty())
    };
    if !asked {
        close(cx);
        return;
    }
    if runs != *shown_for {
        *shown_for = runs;
        if any && !is_open(cx) {
            open(search.clone(), display, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;

    use super::*;
    use crate::store::live;
    use crate::store::session::Session;
    use crate::store::testing::{Fixture, settle, until};
    use crate::store::thread::{ThreadStatus, ThreadStore};

    #[gpui::test]
    fn the_window_follows_the_search_and_a_click_goes_to_the_match(cx: &mut TestAppContext) {
        let mut f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let thread = cx.new(|cx| ThreadStore::new(session.clone(), cx));
        let events = f.events.take().unwrap();
        cx.update(|cx| live::pump(events, session.clone(), thread.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(400));
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        let mut shown_for = 0;
        // Nothing asked: no window.
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message 23", cx);
        });
        // Still searching: no window yet.
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // A click on a line goes to that match.
        let handle = cx.update(|cx| cx.default_global::<Open>().handle).unwrap();
        handle
            .update(cx, |view, _, cx| view.choose("m0123", cx))
            .unwrap();
        assert_eq!(
            search
                .read_with(cx, |s, cx| s.results(cx))
                .unwrap()
                .current
                .as_deref(),
            Some("m0123")
        );
        // Closed by hand: it stays closed until the next answer.
        cx.update(close);
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| s.ask("message 24", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // An answer with no matches does not close it, and says so.
        search.update(cx, |s, cx| s.ask("zzzz", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // But it does not open one: closed by hand, it stays closed.
        cx.update(close);
        search.update(cx, |s, cx| s.ask("yyyy", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| s.ask("message 24", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // Nothing asked any more: it goes.
        search.update(cx, |s, cx| s.close(cx));
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        assert!(!cx.update(is_open));
    }

    #[gpui::test]
    fn a_window_that_is_closed_while_it_opens_does_not_stay(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        let before = cx.update(|cx| cx.windows().len());
        // Opened twice and closed before either window exists.
        cx.update(|cx| {
            open(search.clone(), None, cx);
            assert!(is_open(cx));
            open(search.clone(), None, cx);
            close(cx);
            assert!(!is_open(cx));
        });
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        assert_eq!(cx.update(|cx| cx.windows().len()), before);
        // Opened twice: one window.
        cx.update(|cx| {
            open(search.clone(), None, cx);
            open(search.clone(), None, cx);
        });
        cx.run_until_parked();
        assert!(cx.update(is_open));
        assert_eq!(cx.update(|cx| cx.windows().len()), before + 1);
    }
}
