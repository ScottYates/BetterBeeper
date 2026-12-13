//! The open chat: a header and the messages. Read-only in this stage.

use bb_core::media_kind::MediaKind;
use bb_core::send_status::SendState;
use bb_core::state::chat_title;
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement,
    IntoElement, ListAlignment, ListState, ParentElement, Render, StatefulInteractiveElement,
    Styled, StyledImage, Window, div, list, px,
};

use crate::model::format::{hue_for, initials};
use crate::model::thread::{
    Body, DELETED_TEXT, EMPTY_TEXT, FAILED_TEXT, LOADING_TEXT, MISSING_TEXT, MessageRow, MetaBit,
    ThreadItem, picture_box, shown_in_viewer, subtitle,
};
use crate::store::avatars::Avatars;
use crate::store::session::Session;
use crate::store::thread::{ThreadStatus, ThreadStore};
use crate::ui::avatar::avatar;
use crate::ui::rich_text;
use crate::ui::theme::{color, tokens};

/// A bubble is never wider than this, however wide the window.
pub const BUBBLE_MAX_WIDTH: f32 = 880.0;

pub struct ThreadView {
    store: Entity<ThreadStore>,
    session: Entity<Session>,
    avatars: Entity<Avatars>,
    list: ListState,
    /// The chat and the items the list was last told about.
    listed_chat: Option<String>,
    listed: Vec<(String, u64)>,
    focus: FocusHandle,
}

/// The stretch of a list that changed between two drawings: the old range
/// to replace and how many new items go there. `None` when nothing changed.
pub fn changed_range(
    old: &[(String, u64)],
    new: &[(String, u64)],
) -> Option<(std::ops::Range<usize>, usize)> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    if prefix == old.len() && prefix == new.len() {
        return None;
    }
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    Some((prefix..old.len() - suffix, new.len() - prefix - suffix))
}

/// How many items were put in front of the ones already listed. A reader
/// part way up a thread must stay on the message they were reading when
/// older messages are added above it.
pub fn added_in_front(old: &[(String, u64)], new: &[(String, u64)]) -> usize {
    // The first message that was listed, and where it is now.
    let Some((was, key)) = old
        .iter()
        .enumerate()
        .find(|(_, (key, _))| key.starts_with("msg:"))
        .map(|(ix, (key, _))| (ix, key))
    else {
        return 0;
    };
    new.iter()
        .position(|(candidate, _)| candidate == key)
        .map_or(0, |now| now.saturating_sub(was))
}

/// The longest side of a picture in a thread, before the text size scales it.
pub const PICTURE_MAX: f32 = 320.0;

impl ThreadView {
    pub fn new(
        store: Entity<ThreadStore>,
        session: Entity<Session>,
        avatars: Entity<Avatars>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let list = ListState::new(0, ListAlignment::Bottom, px(600.));
        let weak = cx.weak_entity();
        list.set_scroll_handler(move |event, _, cx| {
            let first = event.visible_range.start;
            weak.update(cx, |this, cx| this.scrolled_to(first, cx)).ok();
        });
        cx.observe_in(&store, window, |this, _, window, cx| {
            this.follow_store(Some(window), cx)
        })
        .detach();
        cx.observe(&avatars, |_, _, cx| cx.notify()).detach();
        let mut view = ThreadView {
            store,
            session,
            avatars,
            list,
            listed_chat: None,
            listed: Vec::new(),
            focus: cx.focus_handle(),
        };
        view.follow_store(None, cx);
        view
    }

    /// How many items the list has been told about.
    pub fn listed_count(&self) -> usize {
        self.list.item_count()
    }

    /// Tells the list what changed. Only the changed stretch is replaced,
    /// so rows that stayed the same keep their place on screen.
    fn follow_store(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let chat = store.chat_id().map(str::to_owned);
        let fresh: Vec<(String, u64)> = store
            .items()
            .iter()
            .map(|item| (item.key(), item.signature()))
            .collect();
        if chat != self.listed_chat {
            // Another chat: start again from its newest message.
            self.list.reset(fresh.len());
            self.listed_chat = chat.clone();
            if chat.is_some()
                && let Some(window) = window
            {
                self.focus.focus(window, cx);
            }
        } else if let Some((old, count)) = changed_range(&self.listed, &fresh) {
            let added = added_in_front(&self.listed, &fresh);
            let top = self.list.logical_scroll_top();
            self.list.splice(old, count);
            // The list moves its place itself when the change is wholly
            // above it. Older messages under a day label that stays first
            // are not, so there the place is put back by hand.
            if added > 0 && self.list.logical_scroll_top().item_ix == top.item_ix {
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: top.item_ix + added,
                    offset_in_item: top.offset_in_item,
                });
            }
        }
        self.listed = fresh;
        cx.notify();
    }

    /// The list was scrolled so that item `first` is the first one visible.
    /// Reaching the top asks for older messages.
    pub fn scrolled_to(&mut self, first: usize, cx: &mut Context<Self>) {
        if first == 0 {
            self.store.update(cx, |store, cx| store.load_older(cx));
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.store.update(cx, |store, cx| store.close(cx));
    }

    fn render_item(&self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.store.read(cx).items().get(ix).cloned() else {
            return div().into_any_element();
        };
        match item {
            ThreadItem::Day(label) => self.render_day(&label, cx),
            ThreadItem::Message(row) => self.render_message(&row, cx),
        }
    }

    fn render_day(&self, label: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let rule = || div().flex_1().h(px(1.)).bg(color(t.border_soft));
        div()
            .flex()
            .items_center()
            .gap_3()
            .px(px(20.))
            .pt(px(18.))
            .pb(px(14.))
            .text_size(px(t.scaled(11.5)))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color(t.text_faint))
            .child(rule())
            .child(label.to_owned())
            .child(rule())
            .into_any_element()
    }

    fn render_message(&self, row: &MessageRow, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let out = row.outgoing;
        let (bubble_bg, bubble_text, time_color, link_color) = if out {
            let text = color(t.bubble_out_text);
            (color(t.bubble_out), text, text.opacity(0.72), text)
        } else {
            (
                color(t.bubble_in),
                color(t.text),
                color(t.text_faint),
                color(t.accent),
            )
        };
        let session = self.session.clone();
        let open = move |url: &str, cx: &mut gpui::App| {
            session.update(cx, |session, cx| session.open_external(url, cx));
        };

        let body: Option<AnyElement> = match &row.body {
            Body::Text(text) => Some(rich_text::element(
                &row.id,
                text,
                &t,
                link_color,
                open.clone(),
            )),
            Body::TextWithMissing(text) => Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .min_w_0()
                    .child(missing_note(cx))
                    .child(rich_text::element(
                        &row.id,
                        text,
                        &t,
                        link_color,
                        open.clone(),
                    ))
                    .into_any_element(),
            ),
            Body::Missing => Some(missing_note(cx).into_any_element()),
            Body::Deleted => Some(div().opacity(0.7).child(DELETED_TEXT).into_any_element()),
            Body::Kind(kind) => Some(div().opacity(0.7).child(kind.clone()).into_any_element()),
            Body::Collapsed(_) | Body::None => None,
        };

        let attachments: Vec<AnyElement> = row
            .attachments
            .iter()
            .enumerate()
            .map(|(n, attachment)| {
                let source = attachment.source.clone();
                let action = attachment.open;
                let open = cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    this.avatars
                        .update(cx, |avatars, cx| avatars.open(&source, action, cx));
                });
                let id = gpui::SharedString::from(format!("att-{}-{n}", row.id));
                // A picture is shown once its file is known. Until then,
                // and for every other kind, a row names the file.
                let picture = (attachment.kind == MediaKind::Image)
                    .then(|| {
                        self.avatars
                            .update(cx, |avatars, cx| avatars.attachment(&attachment.source, cx))
                    })
                    .flatten();
                if let Some(path) = picture {
                    // A picture the viewer can draw opens there. Any
                    // other goes to the system's app, as before.
                    let view = shown_in_viewer(&path).then(|| {
                        let (path, name, pixels) =
                            (path.clone(), attachment.name.clone(), attachment.pixels);
                        cx.listener(move |_, _: &gpui::ClickEvent, window, cx| {
                            let display = window.display(cx).map(|display| display.bounds());
                            crate::ui::viewer::open(
                                path.clone(),
                                name.clone(),
                                pixels,
                                display,
                                cx,
                            );
                        })
                    });
                    let (w, h) = picture_box(attachment.pixels, t.scaled(PICTURE_MAX));
                    let picture = div()
                        .id(id)
                        .w(px(w))
                        .h(px(h))
                        .max_w_full()
                        .rounded(px(11.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .bg(color(t.bg_hover))
                        .child({
                            // A file that cannot be drawn is named instead.
                            let name = attachment.name.clone();
                            let dim = color(t.text_dim);
                            gpui::img(path)
                                .w(px(w))
                                .h(px(h))
                                .object_fit(gpui::ObjectFit::Cover)
                                .with_fallback(move || {
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .p_2()
                                        .text_color(dim)
                                        .child(name.clone())
                                        .into_any_element()
                                })
                        });
                    return match view {
                        Some(view) => picture.on_click(view),
                        None => picture.on_click(open),
                    }
                    .into_any_element();
                }
                let glyph = match attachment.kind {
                    MediaKind::Image => "\u{1F5BC}",
                    MediaKind::Video => "\u{1F3AC}",
                    MediaKind::File => "\u{1F4CE}",
                };
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(11.))
                    .cursor_pointer()
                    .bg(color(t.bg_hover))
                    .hover(|style| style.bg(color(t.bg_elev_2)))
                    .border_1()
                    .border_color(color(t.border))
                    .text_color(color(t.text))
                    .text_size(px(t.scaled(12.5)))
                    .child(div().flex_none().child(glyph))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(attachment.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(t.scaled(11.5)))
                            .text_color(color(t.text_dim))
                            .child(attachment.size.clone()),
                    )
                    .on_click(open)
                    .into_any_element()
            })
            .collect();

        let reactions = (!row.reactions.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .pt_1()
                .children(row.reactions.iter().map(|chip| {
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(999.))
                        .border_1()
                        .text_size(px(t.scaled(11.5)))
                        .text_color(color(t.text))
                        .bg(color(if chip.mine { t.accent_soft } else { t.bg_hover }))
                        .border_color(color(if chip.mine { t.accent } else { t.border }))
                        .child(chip.label.clone())
                }))
        });

        let bubble: AnyElement = if let Body::Collapsed(summary) = &row.body {
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .min_w_0()
                .max_w_full()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(11.))
                .bg(color(t.bg_hover))
                .border_1()
                .border_color(color(t.border))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(
                    div()
                        .flex_none()
                        .text_color(color(t.accent))
                        .child("\u{25B8}"),
                )
                .child(div().min_w_0().truncate().child(summary.clone()))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                // Never wider than the column, so a long word wraps inside
                // the bubble and does not push it off the window.
                .max_w_full()
                .overflow_hidden()
                .px(px(12.))
                .py(px(7.))
                .rounded(px(18.))
                .bg(bubble_bg)
                .text_color(bubble_text)
                .text_size(px(t.scaled(14.)))
                .children(attachments)
                .child(
                    div()
                        .flex()
                        .items_end()
                        .gap(px(9.))
                        .min_w_0()
                        .child(div().flex_1().min_w_0().children(body))
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(t.scaled(10.5)))
                                .text_color(time_color)
                                .child(row.time.clone()),
                        ),
                )
                .children(reactions)
                .into_any_element()
        };

        let meta = (!row.meta.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .px(px(4.))
                .pt(px(3.))
                .text_size(px(t.scaled(10.5)))
                .text_color(color(t.text_faint))
                .children(row.meta.iter().map(|bit| {
                    match bit {
                        MetaBit::Edited => div().child("edited").into_any_element(),
                        MetaBit::Status { state, label } => div()
                            .text_color(color(match state {
                                SendState::Pending => t.warn,
                                SendState::Sent => t.success,
                                SendState::Failed => t.danger,
                            }))
                            .child(*label)
                            .into_any_element(),
                        MetaBit::Seen { text, .. } => div().child(text.clone()).into_any_element(),
                        MetaBit::Links { first_url, .. } => {
                            let url = first_url.clone();
                            let open = open.clone();
                            div()
                                .id(gpui::SharedString::from(format!("links-{}", row.id)))
                                .cursor_pointer()
                                .child("\u{1F517}")
                                .on_click(move |_, _, cx| {
                                    if let Some(url) = &url {
                                        open(url, cx);
                                    }
                                })
                                .into_any_element()
                        }
                    }
                }))
        });

        let mut column = div()
            .flex()
            .flex_col()
            .flex_shrink(1.0)
            .min_w_0()
            .max_w(px(BUBBLE_MAX_WIDTH))
            .children(row.author.clone().map(|author| {
                div()
                    .pl(px(12.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .text_size(px(t.scaled(12.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(t.text_dim))
                    .child(author)
            }))
            .children(row.reply.clone().map(|reply| {
                div()
                    .border_l_2()
                    .border_color(color(t.accent))
                    .pl(px(9.))
                    .py(px(3.))
                    .mb(px(5.))
                    .ml(px(12.))
                    .min_w_0()
                    .max_w_full()
                    .truncate()
                    .text_size(px(t.scaled(12.5)))
                    .text_color(color(t.text_dim))
                    .child(reply.text)
            }))
            .child(bubble)
            .children(meta);
        column = if out {
            column.items_end()
        } else {
            column.items_start()
        };

        let mut line = div()
            .flex()
            .items_end()
            .gap_2()
            .w_full()
            .min_w_0()
            .px(px(20.))
            .pb(px(5.));
        if out {
            line = line.justify_end();
        } else if row.first_of_run {
            line = line.child(avatar(&row.initials, row.hue, None, 28.0));
        } else {
            line = line.child(div().w(px(28.)).flex_none());
        }
        line.child(column).into_any_element()
    }
}

fn missing_note(cx: &gpui::App) -> gpui::Div {
    let t = tokens(cx);
    div()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(7.))
        .border_1()
        .border_dashed()
        .border_color(color(t.border))
        .text_size(px(t.scaled(12.)))
        .child(MISSING_TEXT)
}

impl Focusable for ThreadView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ThreadView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let store = self.store.read(cx);
        let status = store.status();
        let has_more = store.has_more();
        let empty = store.items().is_empty();
        let chat = store.chat(cx);

        let header = chat.as_ref().map(|chat| {
            let name = chat_title(chat);
            let label = if name.is_empty() {
                "?".to_owned()
            } else {
                name.clone()
            };
            let seed = if chat.id.is_empty() {
                label.clone()
            } else {
                chat.id.clone()
            };
            let picture = chat
                .extra
                .get("imgURL")
                .and_then(|v| v.as_str())
                .and_then(|url| self.avatars.update(cx, |avatars, cx| avatars.get(url, cx)));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .px(px(14.))
                .py(px(10.))
                .bg(color(t.bg_elev))
                .border_b_1()
                .border_color(color(t.border))
                .child(avatar(&initials(&label), hue_for(&seed), picture, 38.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(
                            if name.is_empty() {
                                "Untitled chat".to_owned()
                            } else {
                                name
                            },
                        ))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(t.scaled(12.)))
                                .text_color(color(t.text_dim))
                                .child(subtitle(chat)),
                        ),
                )
                .child(
                    div()
                        .id("close-thread")
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_color(color(t.text_dim))
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .child("\u{2715}")
                        .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                )
        });

        let note = |text: &'static str| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .text_color(color(t.text_dim))
                .child(text)
                .into_any_element()
        };
        let body: AnyElement = match (status, empty) {
            (ThreadStatus::Loading, _) => note(LOADING_TEXT),
            (ThreadStatus::Failed, _) => note(FAILED_TEXT),
            (ThreadStatus::Empty, _) => div().flex_1().into_any_element(),
            (ThreadStatus::Ready, true) => note(EMPTY_TEXT),
            (ThreadStatus::Ready, false) => list(
                self.list.clone(),
                cx.processor(|this, ix: usize, _, cx| this.render_item(ix, cx)),
            )
            .flex_1()
            .py(px(10.))
            .into_any_element(),
        };

        // What went wrong with the last attachment that was clicked.
        let problem = self.avatars.read(cx).problem().map(str::to_owned);

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .track_focus(&self.focus)
            .children(header)
            .children((has_more && !empty).then(|| {
                div()
                    .flex_none()
                    .py_1()
                    .text_size(px(t.scaled(11.5)))
                    .text_color(color(t.text_faint))
                    .flex()
                    .justify_center()
                    .child(crate::model::thread::EARLIER_TEXT)
            }))
            .child(body)
            .children(problem.map(|text| {
                div()
                    .id("attachment-problem")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px(px(14.))
                    .py(px(7.))
                    .bg(color(t.bg_elev))
                    .border_t_1()
                    .border_color(color(t.border_soft))
                    .text_size(px(t.scaled(12.5)))
                    .text_color(color(t.text_dim))
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().child(text))
                    .child("\u{2715}")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.avatars
                            .update(cx, |avatars, cx| avatars.clear_problem(cx));
                    }))
            }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn older_messages_are_counted_as_added_in_front() {
        let item = |key: &str| (key.to_owned(), 1_u64);
        let old = vec![item("day:Today"), item("msg:5"), item("msg:6")];
        // The same day continues upward: the day label stays first.
        let same_day = vec![
            item("day:Today"),
            item("msg:3"),
            item("msg:4"),
            item("msg:5"),
            item("msg:6"),
        ];
        assert_eq!(added_in_front(&old, &same_day), 2);
        // An earlier day is added above.
        let other_day = vec![
            item("day:Yesterday"),
            item("msg:4"),
            item("day:Today"),
            item("msg:5"),
            item("msg:6"),
        ];
        assert_eq!(added_in_front(&old, &other_day), 2);
        // A new message at the end adds nothing in front.
        let newer = vec![
            item("day:Today"),
            item("msg:5"),
            item("msg:6"),
            item("msg:7"),
        ];
        assert_eq!(added_in_front(&old, &newer), 0);
        assert_eq!(added_in_front(&old, &old), 0);
        assert_eq!(added_in_front(&[], &old), 0);
        // The message that was first is gone: nothing can be said.
        assert_eq!(added_in_front(&old, &[item("day:Today"), item("msg:9")]), 0);
    }

    use gpui::{AppContext, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::store::testing::until;
    use crate::store::thread::tests::opened_app;

    fn pair(key: &str, sig: u64) -> (String, u64) {
        (key.to_owned(), sig)
    }

    #[test]
    fn only_the_changed_stretch_of_a_list_is_replaced() {
        let old = [pair("a", 1), pair("b", 1), pair("c", 1)];
        assert_eq!(changed_range(&old, &old), None);
        // One added at the end.
        let grown = [pair("a", 1), pair("b", 1), pair("c", 1), pair("d", 1)];
        assert_eq!(changed_range(&old, &grown), Some((3..3, 1)));
        // Older ones added at the start.
        let older = [
            pair("y", 1),
            pair("z", 1),
            pair("a", 1),
            pair("b", 1),
            pair("c", 1),
        ];
        assert_eq!(changed_range(&old, &older), Some((0..0, 2)));
        // One row drawn differently.
        let edited = [pair("a", 1), pair("b", 2), pair("c", 1)];
        assert_eq!(changed_range(&old, &edited), Some((1..2, 1)));
        // One removed.
        let fewer = [pair("a", 1), pair("c", 1)];
        assert_eq!(changed_range(&old, &fewer), Some((1..2, 0)));
        assert_eq!(changed_range(&[], &old), Some((0..0, 3)));
        assert_eq!(changed_range(&old, &[]), Some((0..3, 0)));
        // Repeated rows do not confuse the two ends.
        let same = [pair("a", 1), pair("a", 1)];
        let more = [pair("a", 1), pair("a", 1), pair("a", 1)];
        assert_eq!(changed_range(&same, &more), Some((2..2, 1)));
    }

    #[gpui::test]
    fn the_list_follows_the_thread(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        assert_eq!(
            window.read_with(cx, |view, _| view.listed_count()).unwrap(),
            0
        );
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        cx.run_until_parked();
        let items = thread.read_with(cx, |t, _| t.items().len());
        assert_eq!(
            window.read_with(cx, |view, _| view.listed_count()).unwrap(),
            items
        );

        f.deliver("c2", json!({"id": "new-1", "senderID": "x", "text": "fresh", "timestamp": 1_797_000_000_000_i64 + 600_000}));
        until(cx, &thread, |t| t.items().len() == items + 1);
        cx.run_until_parked();
        assert_eq!(
            window.read_with(cx, |view, _| view.listed_count()).unwrap(),
            items + 1
        );

        window.update(cx, |view, _, cx| view.close(cx)).unwrap();
        cx.run_until_parked();
        assert_eq!(
            window.read_with(cx, |view, _| view.listed_count()).unwrap(),
            0
        );
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
    }

    #[gpui::test]
    fn reaching_the_top_asks_for_older_messages(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let service = f.backend.service().clone();
        f.block_on(service.history_drain());
        until(cx, &thread, |t| t.has_more());
        let before = thread.read_with(cx, |t, _| t.items().len());
        window
            .update(cx, |view, _, cx| view.scrolled_to(5, cx))
            .unwrap();
        assert!(!thread.read_with(cx, |t, _| t.loading_older()));
        window
            .update(cx, |view, _, cx| view.scrolled_to(0, cx))
            .unwrap();
        assert!(thread.read_with(cx, |t, _| t.loading_older()));
        until(cx, &thread, |t| {
            !t.loading_older() && t.items().len() > before
        });
        cx.run_until_parked();
        let after = thread.read_with(cx, |t, _| t.items().len());
        assert_eq!(
            window.read_with(cx, |view, _| view.listed_count()).unwrap(),
            after
        );
    }
}
