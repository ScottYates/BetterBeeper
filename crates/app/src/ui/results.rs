//! The results window: the matches of the search in the open conversation,
//! in a small window of their own that stays over the app. A click on a
//! match goes to it. It follows `search-results.js` and the results window
//! in the Electron app's `main.js`.
//!
//! The window has the system's own frame, so it is moved and sized like
//! any window. Where it goes is in `model::results_window`: docked in the
//! main window's lower right corner until it is pulled off, and kept.

use bb_core::window_bounds::Rect;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext, Context, Entity, FontWeight, Global, HighlightStyle, InteractiveElement,
    IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, StyledText, Window,
    WindowBounds, WindowHandle, WindowKind, WindowOptions, div, px, size,
};

use crate::model::results_window::{self, Saved};
use crate::model::thread_search::{RESULTS_MIN_SIZE, RESULTS_TITLE, mark_ranges};
use crate::store::session::Session;
use crate::store::thread_search::ThreadSearch;
use crate::ui::theme::{color, tokens};
use crate::ui::window::{bounds_of, rect_of};

pub struct ResultsView {
    search: Entity<ThreadSearch>,
    scrolled: crate::ui::scroll::Scrolled,
    /// The match the list was last scrolled to.
    shown: Option<String>,
    /// The window's title as it was last set.
    title: String,
}

impl ResultsView {
    pub fn new(search: Entity<ThreadSearch>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        // Moved or sized, by hand or by the app.
        cx.observe_window_bounds(window, |_, window, cx| {
            moved(rect_of(window.bounds()), cx);
        })
        .detach();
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
        // Under the system's title bar, which moves and closes the window:
        // whose matches these are, and how many.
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

/// What the results window needs to know of the main window.
#[derive(Clone)]
pub struct Main {
    /// Where the main window is.
    pub rect: Rect,
    /// Where the window's place is kept.
    pub session: Entity<Session>,
    /// The main window to the window system, where it has such a thing.
    /// The results window is made its own, so that it stays over it.
    pub native: Option<isize>,
}

impl Main {
    pub fn of(window: &Window, session: &Entity<Session>) -> Main {
        Main {
            rect: rect_of(window.bounds()),
            session: session.clone(),
            native: crate::platform::window::native(window),
        }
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
    /// Whether the window goes along with the main window.
    docked: bool,
    /// Where the app last put the window or last found it. A report of
    /// this place is not a move by hand.
    put: Option<Rect>,
    /// Where the window last said it was.
    latest: Option<Rect>,
    /// Until when a report is the answer to a move by the app. The window
    /// system puts a window a few pixels from where it was asked to, and
    /// that is not the person moving it.
    expecting: Option<std::time::Instant>,
    /// Where the main window was last seen.
    main: Option<Rect>,
    session: Option<Entity<Session>>,
    /// Counts moves, so that only the place the window comes to rest at
    /// is written down.
    moves: u64,
}

impl Global for Open {}

/// How long the window has to rest before it is decided where it is:
/// docked or not, and what to save. Not while it is being dragged.
const REST: std::time::Duration = std::time::Duration::from_millis(400);
/// How long after a move by the app a report is taken for its answer.
const ANSWER: std::time::Duration = std::time::Duration::from_millis(1000);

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

/// Where the window is taken to be, and whether it is docked. Nothing
/// while there is no window.
pub fn place(cx: &mut App) -> Option<(Rect, bool)> {
    let state = cx.default_global::<Open>();
    state.handle?;
    Some((state.put?, state.docked))
}

/// Where the window system has the window.
pub fn window_rect(cx: &mut App) -> Option<Rect> {
    let handle = cx.default_global::<Open>().handle?;
    handle
        .update(cx, |_, window, _| rect_of(window.bounds()))
        .ok()
}

/// The results window says it is at `now`, moved or sized by hand or by
/// the app. What that means is decided once it rests.
pub fn moved(now: Rect, cx: &mut App) {
    let state = cx.default_global::<Open>();
    state.latest = Some(now);
    state.moves += 1;
    let mine = state.moves;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(REST).await;
        cx.update(|cx| {
            if cx.default_global::<Open>().moves == mine {
                rested(cx);
            }
        });
    })
    .detach();
}

/// How long after it is made the window is looked at again.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// A move by the app is on its way: the next report is its answer.
fn expect(cx: &mut App) {
    let until = cx.background_executor().now() + ANSWER;
    cx.default_global::<Open>().expecting = Some(until);
}

/// As after a move by the app, for tests: the test window does not move.
#[cfg(test)]
pub fn expect_report(cx: &mut App) {
    expect(cx);
}

/// Moves the window, where the window system lets the app.
fn put_at(rect: Rect, cx: &mut App) {
    let Some(handle) = cx.default_global::<Open>().handle else {
        return;
    };
    if crate::platform::window::CAN_MOVE {
        expect(cx);
    }
    handle
        .update(cx, |_, window, _| {
            crate::platform::window::move_to(window, rect)
        })
        .ok();
}

/// The window has come to rest. Decides whether it is docked, puts it
/// onto its corner if it was dropped near it, and saves what it is.
fn rested(cx: &mut App) {
    let now = cx.background_executor().now();
    let state = cx.default_global::<Open>();
    let (Some(at), Some(main)) = (state.latest, state.main) else {
        return;
    };
    if state.expecting.take().is_some_and(|until| now <= until) {
        // The answer to a move by the app: this is where the window is.
        state.put = Some(at);
        return;
    }
    let Some(kept) = results_window::after_move(&at, state.put.as_ref(), state.docked, &main)
    else {
        return;
    };
    state.docked = kept.docked;
    state.put = Some(kept.rect);
    let session = state.session.clone();
    if kept.rect != at {
        put_at(kept.rect, cx);
    }
    if let Some(session) = session {
        session.update(cx, |session, cx| session.save_settings(kept.patch(), cx));
    }
}

/// The main window is at `main` now. Gives the place a docked results
/// window goes to, and moves it there.
pub fn main_moved(main: Rect, cx: &mut App) -> Option<Rect> {
    // A minimized window reports a place far off the screen.
    if crate::model::window::looks_minimized(
        main.x as f32,
        main.y as f32,
        main.width as f32,
        main.height as f32,
    ) {
        return None;
    }
    let state = cx.default_global::<Open>();
    state.main = Some(main);
    if !state.docked {
        return None;
    }
    state.handle?;
    let was = state.put?;
    let rect = results_window::docked_rect(&main, (was.width, was.height));
    if rect == was {
        return None;
    }
    state.put = Some(rect);
    put_at(rect, cx);
    Some(rect)
}

/// Opens the results window: docked in the main window's lower right
/// corner, or where it was last left.
pub fn open(search: Entity<ThreadSearch>, main: Main, cx: &mut App) {
    close(cx);
    let generation = {
        let state = cx.default_global::<Open>();
        state.opening = true;
        state.generation
    };
    let saved = main
        .session
        .read(cx)
        .settings()
        .search_results_bounds
        .as_ref()
        .and_then(Saved::from_value);
    let place =
        results_window::opening(saved.as_ref(), &main.rect, &crate::ui::window::displays(cx));
    // Always its own size. Without bounds a window takes the size and
    // state of the active one, which can be the whole screen.
    let bounds = bounds_of(place.rect);
    // The window system has to be told the display, or it takes the place
    // for one on the primary display.
    let display_id = cx
        .displays()
        .iter()
        .find(|display| display.bounds().contains(&bounds.center()))
        .map(|display| display.id());
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // The system's own frame: the title bar moves it and the edges
        // size it.
        titlebar: Some(gpui::TitlebarOptions {
            title: Some(RESULTS_TITLE.into()),
            ..Default::default()
        }),
        // The app keeps the keyboard: the search box is being typed in.
        focus: false,
        show: true,
        kind: WindowKind::Normal,
        is_resizable: true,
        is_minimizable: false,
        window_min_size: Some(size(px(RESULTS_MIN_SIZE.0), px(RESULTS_MIN_SIZE.1))),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| ResultsView::new(search, window, cx))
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
                    state.docked = place.docked;
                    state.put = Some(place.rect);
                    state.latest = None;
                    state.expecting = None;
                    state.main = Some(main.rect);
                    state.session = Some(main.session.clone());
                    // It stays over the main window and has no button of
                    // its own on the taskbar. It is put where it belongs
                    // once more: the window system opens a framed window
                    // a little off from where it was asked to.
                    if crate::platform::window::CAN_MOVE {
                        expect(cx);
                    }
                    handle
                        .update(cx, |_, window, _| {
                            crate::platform::window::adopt(window, main.native, place.rect)
                        })
                        .ok(); // On a display scaled otherwise than the one the
                    // window was made on it comes up at another size.
                    // Looked at once it has settled, and put right.
                    let asked = place.rect;
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(SETTLE).await;
                        cx.update(|cx| {
                            let state = cx.default_global::<Open>();
                            if state.generation != generation || state.put != Some(asked) {
                                return;
                            }
                            let Some(handle) = state.handle else {
                                return;
                            };
                            let now = handle
                                .update(cx, |_, window, _| {
                                    crate::ui::window::rect_of(window.bounds())
                                })
                                .ok();
                            if now.is_some_and(|now| crate::model::window::off_place(asked, now)) {
                                put_at(asked, cx);
                            }
                        });
                    })
                    .detach();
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
pub fn sync(search: &Entity<ThreadSearch>, shown_for: &mut u64, main: Main, cx: &mut App) {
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
            open(search.clone(), main, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::TestAppContext;

    use super::*;
    use crate::store::live;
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
        until(cx, &session, |s| {
            s.phase() == crate::store::session::Phase::Main && s.state().chat_list().len() == 2
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        settle(cx, Duration::from_millis(400));
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        let mut shown_for = 0;
        let main = Main {
            rect: Rect {
                x: 0,
                y: 0,
                width: 1200,
                height: 800,
            },
            session: session.clone(),
            native: None,
        };
        // Nothing asked: no window.
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| {
            s.open(cx);
            s.ask("message 23", cx);
        });
        // Still searching: no window yet.
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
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
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| s.ask("message 24", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // An answer with no matches does not close it, and says so.
        search.update(cx, |s, cx| s.ask("zzzz", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // But it does not open one: closed by hand, it stays closed.
        cx.update(close);
        search.update(cx, |s, cx| s.ask("yyyy", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        search.update(cx, |s, cx| s.ask("message 24", cx));
        until(cx, &search, |s| !s.searching());
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        cx.run_until_parked();
        assert!(cx.update(is_open));
        // Nothing asked any more: it goes.
        search.update(cx, |s, cx| s.close(cx));
        cx.update(|cx| sync(&search, &mut shown_for, main.clone(), cx));
        assert!(!cx.update(is_open));
    }

    #[gpui::test]
    fn a_window_that_is_closed_while_it_opens_does_not_stay(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        let main = Main {
            rect: Rect {
                x: 0,
                y: 0,
                width: 1200,
                height: 800,
            },
            session: session.clone(),
            native: None,
        };
        let before = cx.update(|cx| cx.windows().len());
        // Opened twice and closed before either window exists.
        cx.update(|cx| {
            open(search.clone(), main.clone(), cx);
            assert!(is_open(cx));
            open(search.clone(), main.clone(), cx);
            close(cx);
            assert!(!is_open(cx));
        });
        cx.run_until_parked();
        assert!(!cx.update(is_open));
        assert_eq!(cx.update(|cx| cx.windows().len()), before);
        // Opened twice: one window.
        cx.update(|cx| {
            open(search.clone(), main.clone(), cx);
            open(search.clone(), main.clone(), cx);
        });
        cx.run_until_parked();
        assert!(cx.update(is_open));
        assert_eq!(cx.update(|cx| cx.windows().len()), before + 1);
    }
}
