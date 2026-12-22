//! The list of the people in a chat, opened by the members button in the
//! chat's header. It follows `openParticipants` in the Electron app's
//! `modals.js`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::model::format::{hue_for, initials};
use crate::model::participants::{self, CLOSE, NOBODY};
use crate::store::avatars::Avatars;
use crate::store::session::Session;
use crate::ui::avatar::avatar;
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

/// The dialog, when the session says the list is open.
pub fn panel(
    session: &Entity<Session>,
    avatars: &Entity<Avatars>,
    scroll: &crate::ui::scroll::Scrolled,
    cx: &mut App,
) -> Option<AnyElement> {
    let t = tokens(cx);
    let (people, hidden, title, facts, chat_id) = {
        let session = session.read(cx);
        let members = session.members()?;
        let chat = session.state().chat(&members.chat_id)?;
        let (people, hidden) = participants::list(chat, &members.numbers);
        let title = participants::heading(&bb_core::state::chat_title(chat), people.len());
        let facts = crate::model::chat_info::facts(
            chat,
            session.state(),
            session.settings(),
            members.stored,
            chrono::Utc::now().timestamp_millis(),
            &chrono::Local,
        );
        (people, hidden, title, facts, members.chat_id.clone())
    };
    // What is known about the chat, above the people in it.
    let details = div()
        .px(px(18.))
        .pb(px(10.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .debug_selector(|| "chat-details".to_owned())
        .children(facts.into_iter().map(|(name, value)| {
            div()
                .flex()
                .gap(px(10.))
                .text_size(px(t.scaled(12.5)))
                .child(
                    div()
                        .w(px(t.scaled(104.)))
                        .flex_none()
                        .text_color(color(t.text_dim))
                        .child(name),
                )
                .child(div().flex_1().min_w_0().child(value))
        }));
    let copy_id = {
        let session = session.clone();
        let chat_id = chat_id.clone();
        button(
            "members-copy-id",
            crate::model::chat_info::COPY_ID,
            Kind::Ghost,
            false,
            &t,
        )
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(chat_id.clone()));
            session.update(cx, |session, cx| {
                session.say(crate::model::chat_info::ID_COPIED, false, cx)
            });
        })
    };
    let export = {
        let session = session.clone();
        let chat_id = chat_id.clone();
        button(
            "members-export",
            crate::model::export::LABEL,
            Kind::Ghost,
            false,
            &t,
        )
        .on_click(move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.close_members(cx);
                session.export_chat(&chat_id, cx);
            });
        })
    };
    let rows: Vec<AnyElement> = people
        .iter()
        .map(|person| {
            let picture = person
                .img_url
                .as_deref()
                .and_then(|url| avatars.update(cx, |avatars, cx| avatars.get(url, cx)));
            let id = person.id.clone();
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(6.))
                .debug_selector(move || format!("member-{id}"))
                .child(avatar(
                    &initials(&person.name),
                    hue_for(&person.id),
                    picture,
                    30.0,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(person.name.clone()),
                                )
                                .when(!person.phone.is_empty(), |line| {
                                    line.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(t.scaled(12.)))
                                            .text_color(color(t.text_dim))
                                            .child(person.phone.clone()),
                                    )
                                })
                                .when(!person.tags.is_empty(), |line| {
                                    line.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(t.scaled(11.)))
                                            .text_color(color(t.accent))
                                            .child(person.tags.join(" \u{00B7} ")),
                                    )
                                }),
                        )
                        .when(!person.detail.is_empty(), |body| {
                            body.child(
                                div()
                                    .truncate()
                                    .text_size(px(t.scaled(12.)))
                                    .text_color(color(t.text_dim))
                                    .child(person.detail.clone()),
                            )
                        }),
                )
                .into_any_element()
        })
        .collect();
    let note = |text: String| {
        div()
            .px(px(8.))
            .py(px(6.))
            .text_size(px(t.scaled(12.)))
            .text_color(color(t.text_dim))
            .child(text)
    };
    let pictures = {
        let session = session.clone();
        let chat_id = chat_id.clone();
        button(
            "members-pictures",
            crate::model::gallery::MENU_LABEL,
            Kind::Ghost,
            false,
            &t,
        )
        .on_click(move |_, _, cx| {
            session.update(cx, |session, cx| {
                session.close_members(cx);
                session.open_gallery(Some(chat_id.clone()), cx);
            });
        })
    };
    let close = {
        let session = session.clone();
        button("members-close", CLOSE, Kind::Ghost, false, &t)
            .debug_selector(|| "members-close".to_owned())
            .on_click(move |_, _, cx| session.update(cx, |session, cx| session.close_members(cx)))
    };
    Some(
        div()
            .w(px(t.scaled(440.)))
            .max_w(gpui::relative(0.92))
            .max_h(gpui::relative(0.86))
            .flex()
            .flex_col()
            .rounded(px(t.radius_lg))
            .bg(color(t.bg_elev))
            .border_1()
            .border_color(color(t.border))
            .text_color(color(t.text))
            .text_size(px(t.scaled(13.5)))
            .child(
                div()
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(t.scaled(15.)))
                    .child(title),
            )
            .child(details)
            .child(
                scroll.frame(
                    "members-frame",
                    div()
                        .id("members-list")
                        .track_scroll(&scroll.handle)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px(px(10.))
                        .when(rows.is_empty(), |list| list.child(note(NOBODY.to_owned())))
                        .children(rows)
                        .when(hidden > 0, |list| {
                            list.child(note(participants::hidden_note(hidden)))
                        }),
                    cx,
                ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .px(px(18.))
                    .py(px(12.))
                    .child(copy_id)
                    .child(pictures)
                    .child(export)
                    .child(close),
            )
            .into_any_element(),
    )
}
