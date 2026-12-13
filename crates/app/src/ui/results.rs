//! The results window: the matches of the search in the open conversation,
//! in a small window of their own that stays over the app. A click on a
//! match goes to it. It follows `search-results.js` and the results window
//! in the Electron app's `main.js`.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext, Bounds, Context, Entity, FontWeight, Global, HighlightStyle,
    InteractiveElement, IntoElement, ParentElement, PlatformDisplay, Render, ScrollHandle,
    StatefulInteractiveElement, Styled, StyledText, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, div, point, px, size,
};

use crate::model::thread_search::{
    RESULTS_MIN_SIZE, RESULTS_SIZE, RESULTS_TITLE, mark_ranges, results_origin,
};
use crate::store::thread_search::ThreadSearch;
use crate::ui::theme::{color, tokens};

pub struct ResultsView {
    search: Entity<ThreadSearch>,
    scroll: ScrollHandle,
    /// The match the list was last scrolled to.
    shown: Option<String>,
}

impl ResultsView {
    pub fn new(search: Entity<ThreadSearch>, cx: &mut Context<Self>) -> Self {
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        ResultsView {
            search,
            scroll: ScrollHandle::new(),
            shown: None,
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
            .flex()
            .flex_col()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .text_size(px(t.scaled(13.)));
        let Some(results) = self.search.read(cx).results(cx) else {
            return root;
        };
        window.set_window_title(&format!("{RESULTS_TITLE} in {}", results.heading));
        // The match the arrows are on is brought into view when it changes.
        if results.current != self.shown {
            self.shown = results.current.clone();
            if let Some(index) = results
                .lines
                .iter()
                .position(|line| Some(&line.id) == results.current.as_ref())
            {
                self.scroll.scroll_to_item(index);
            }
        }
        let header = div()
            .flex_none()
            .px(px(14.))
            .py(px(10.))
            .border_b_1()
            .border_color(color(t.border))
            .bg(color(t.bg_elev))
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
            div()
                .id("matches")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows),
        )
    }
}

/// The results window that is open, if one is.
#[derive(Default)]
struct Open(Option<WindowHandle<ResultsView>>);

impl Global for Open {}

/// Whether the results window is on screen.
pub fn is_open(cx: &mut App) -> bool {
    let Some(handle) = cx.default_global::<Open>().0 else {
        return false;
    };
    let open = handle.update(cx, |_, _, _| ()).is_ok();
    if !open {
        cx.default_global::<Open>().0 = None;
    }
    open
}

/// Closes the results window if it is open.
pub fn close(cx: &mut App) {
    if let Some(old) = cx.default_global::<Open>().0.take() {
        old.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Opens the results window at the top right of the display the app is on.
pub fn open(search: Entity<ThreadSearch>, display: Option<Rc<dyn PlatformDisplay>>, cx: &mut App) {
    close(cx);
    let bounds = display.as_ref().map(|display| {
        let area = display.visible_bounds();
        let (x, y) = results_origin((
            f32::from(area.origin.x),
            f32::from(area.origin.y),
            f32::from(area.size.width),
            f32::from(area.size.height),
        ));
        Bounds::new(
            point(px(x), px(y)),
            size(px(RESULTS_SIZE.0), px(RESULTS_SIZE.1)),
        )
    });
    let options = WindowOptions {
        display_id: display.as_ref().map(|display| display.id()),
        window_bounds: bounds.map(WindowBounds::Windowed),
        titlebar: Some(TitlebarOptions {
            title: Some(RESULTS_TITLE.into()),
            ..TitlebarOptions::default()
        }),
        // The app keeps the keyboard: the search box is being typed in.
        focus: false,
        show: true,
        kind: WindowKind::Floating,
        window_min_size: Some(size(px(RESULTS_MIN_SIZE.0), px(RESULTS_MIN_SIZE.1))),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |_, cx| {
        cx.new(|cx| ResultsView::new(search, cx))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(handle) => {
            cx.update(|cx| cx.default_global::<Open>().0 = Some(handle));
        }
        Err(error) => eprintln!(
            "{}: the results window could not be opened: {error:#}",
            crate::PRODUCT
        ),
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
        (
            search.results(cx).is_some(),
            search.runs(),
            !search.matches().is_empty(),
        )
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
        let handle = cx.update(|cx| cx.default_global::<Open>().0).unwrap();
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
        // Nothing asked any more: it goes.
        search.update(cx, |s, cx| s.close(cx));
        cx.update(|cx| sync(&search, &mut shown_for, None, cx));
        assert!(!cx.update(is_open));
    }
}
