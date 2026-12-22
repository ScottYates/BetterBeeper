//! The settings dialog. Sections and wording follow `openSettings` in the
//! Electron app's `modals.js`.

use bb_core::service::HistoryStatus;
use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::model::settings::{
    COMPACT_LABEL, DELETED_HINT, DRAG_DIRECTIONS, DRAG_HINT, DRAG_SPEEDS, Draft, HISTORY_HINT,
    NOTIFY_PENDING_HINT, NOTIFY_PREVIEWS, THEMES, TRAY_HINT, TRAY_LABEL, UPDATES_HINT,
    connection_line, deleted_count_text, history_rows, restored_text, version_label,
};
use crate::model::theme::{TEXT_SCALES, Tokens, text_scale_label};
use crate::store::session::{DialogSave, Session, UpdateState};
use crate::ui::button::{Kind, button};
use crate::ui::theme::{color, tokens};

pub struct SettingsDialog {
    session: Entity<Session>,
    draft: Draft,
    /// The choices as they were when the dialog opened. Save writes
    /// only what differs from them.
    opened: Draft,
    /// The history figures, once they have been measured.
    history: Option<Option<HistoryStatus>>,
    /// What clearing the deleted list said.
    note: Option<String>,
    /// The choices are saved and the dialog is about to close.
    closing: bool,
}

/// How long "Saved" is shown before the dialog closes.
pub const SAVED_SHOWN: std::time::Duration = std::time::Duration::from_millis(600);

impl SettingsDialog {
    pub fn new(session: Entity<Session>, cx: &mut Context<Self>) -> Self {
        let draft = Draft::from_settings(session.read(cx).settings());
        cx.observe(&session, |this, session, cx| {
            // The text size can change under the open dialog (Ctrl with
            // plus or minus). The dialog follows unless a size was
            // picked in it.
            // Saved: said for a moment, then the dialog closes.
            if *session.read(cx).dialog_save() == DialogSave::Saved && !this.closing {
                this.closing = true;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SAVED_SHOWN).await;
                    this.update(cx, |this, cx| {
                        this.session
                            .update(cx, |session, cx| session.close_settings(cx));
                    })
                    .ok();
                })
                .detach();
            }
            let now = session.read(cx).text_scale();
            if now != this.opened.text_scale {
                if this.draft.text_scale == this.opened.text_scale {
                    this.draft.text_scale = now;
                }
                this.opened.text_scale = now;
            }
            cx.notify();
        })
        .detach();
        let work = session
            .read(cx)
            .backend()
            .run(|service| async move { service.history_status().ok() });
        cx.spawn(async move |this, cx| {
            let status = work.await.flatten();
            this.update(cx, |this, cx| {
                this.history = Some(status);
                cx.notify();
            })
            .ok();
        })
        .detach();
        SettingsDialog {
            session,
            opened: draft.clone(),
            draft,
            history: None,
            note: None,
            closing: false,
        }
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    pub fn draft_mut(&mut self, cx: &mut Context<Self>) -> &mut Draft {
        cx.notify();
        &mut self.draft
    }

    pub fn history(&self) -> Option<&Option<HistoryStatus>> {
        self.history.as_ref()
    }

    /// Saves the choices. The dialog closes when they are saved, a
    /// moment after saying so, and stays open when they could not be.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let patch = self.draft.patch_since(&self.opened);
        self.session
            .update(cx, |session, cx| session.save_from_dialog(patch, cx));
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.session
            .update(cx, |session, cx| session.close_settings(cx));
    }

    pub fn clear_deleted(&mut self, cx: &mut Context<Self>) {
        let restored = self
            .session
            .update(cx, |session, cx| session.clear_deleted_messages(cx));
        self.note = Some(restored_text(restored));
        cx.notify();
    }
}

fn heading(text: &'static str, t: &Tokens) -> gpui::Div {
    div()
        .pt(px(14.))
        .pb(px(6.))
        .text_size(px(t.scaled(13.5)))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn hint(text: impl Into<gpui::SharedString>, t: &Tokens) -> gpui::Div {
    div()
        .pb(px(6.))
        .text_size(px(t.scaled(12.)))
        .text_color(color(t.text_dim))
        .child(text.into())
}

fn row(label: &'static str, value: impl IntoElement, t: &Tokens) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .py(px(4.))
        .child(
            div()
                .w(px(t.scaled(150.)))
                .flex_none()
                .text_color(color(t.text_dim))
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(value))
}

/// A row of choices, one of which is the current one.
fn choices(
    id: &'static str,
    options: Vec<(String, String)>,
    current: &str,
    disabled: bool,
    t: &Tokens,
    cx: &mut Context<SettingsDialog>,
    pick: fn(&mut Draft, &str),
) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(5.))
        .children(options.into_iter().enumerate().map(|(ix, (value, label))| {
            let active = value == current;
            let chip = div()
                .id((id, ix))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(999.))
                .border_1()
                .text_size(px(t.scaled(12.5)))
                .border_color(color(if active { t.accent } else { t.border }))
                .text_color(color(if active { t.accent } else { t.text_dim }))
                .child(label);
            let chip = if active {
                chip.bg(color(t.accent_soft))
            } else {
                chip
            };
            if disabled {
                chip.opacity(0.5)
            } else {
                chip.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        pick(this.draft_mut(cx), &value);
                    }))
            }
        }))
}

/// A time of day with a button on each side that moves it by half an
/// hour.
fn time_steps(
    id: &'static str,
    value: &str,
    t: &Tokens,
    cx: &mut Context<SettingsDialog>,
    step: fn(&mut Draft, i32),
) -> gpui::Div {
    let knob = |n: usize, label: &'static str, by: i32, cx: &mut Context<SettingsDialog>| {
        div()
            .id((id, n))
            .size(px(t.scaled(24.)))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(color(t.border))
            .cursor_pointer()
            .hover(|style| style.bg(color(t.bg_hover)))
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| step(this.draft_mut(cx), by)))
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(knob(0, "\u{2212}", -30, cx))
        .child(
            div()
                .w(px(t.scaled(48.)))
                .flex()
                .justify_center()
                .child(value.to_owned()),
        )
        .child(knob(1, "+", 30, cx))
}

/// A box that is ticked or not, with its label.
fn check(
    id: &'static str,
    checked: bool,
    label: &'static str,
    disabled: bool,
    t: &Tokens,
    cx: &mut Context<SettingsDialog>,
    toggle: fn(&mut Draft),
) -> AnyElement {
    let mark = div()
        .size(px(t.scaled(16.)))
        .flex_none()
        .rounded(px(4.))
        .border_1()
        .border_color(color(if checked { t.accent } else { t.border }))
        .bg(color(if checked { t.accent } else { t.bg_elev_2 }))
        .text_color(gpui::white())
        .text_size(px(t.scaled(11.)))
        .flex()
        .items_center()
        .justify_center()
        .child(if checked { "\u{2713}" } else { "" });
    let line = div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(9.))
        .py(px(4.))
        .child(mark)
        .child(label);
    if disabled {
        line.opacity(0.5).into_any_element()
    } else {
        line.cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| toggle(this.draft_mut(cx))))
            .into_any_element()
    }
}

impl Render for SettingsDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let draft = self.draft.clone();
        let session = self.session.read(cx);
        let deleted = session.state().deleted_list().len();
        let connection = connection_line(
            &session.backend().service().endpoints().base_url,
            session.beeper_version().as_deref(),
            session.live_status(),
            session.live_detail(),
        );
        let update = session.update().clone();
        let (can_download, ready) = (session.can_install_update(), session.update_ready());
        let percent = session.update_percent();
        let checking = update == UpdateState::Checking;
        let release_page = match &update {
            UpdateState::Available(release) => Some(release.page_url.clone()),
            _ => None,
        };

        let history: AnyElement = match &self.history {
            None => hint("Measuring\u{2026}", &t).into_any_element(),
            Some(None) => hint("History is not available yet.", &t).into_any_element(),
            Some(Some(status)) => div()
                .children(
                    history_rows(status)
                        .into_iter()
                        .map(|(label, value)| row(label, value, &t)),
                )
                .into_any_element(),
        };

        let mut clear = button("clear-deleted", "Clear list", Kind::Ghost, deleted == 0, &t);
        if deleted > 0 {
            clear = clear.on_click(cx.listener(|this, _, _, cx| this.clear_deleted(cx)));
        }
        let deleted_row = row(
            "Deleted on this device",
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div().text_color(color(t.text_dim)).child(
                        self.note
                            .clone()
                            .unwrap_or_else(|| deleted_count_text(deleted)),
                    ),
                )
                .child(clear),
            &t,
        );

        let theme = choices(
            "theme",
            THEMES
                .iter()
                .map(|v| ((*v).to_owned(), (*v).to_owned()))
                .collect(),
            &draft.theme,
            false,
            &t,
            cx,
            |draft, value| draft.theme = value.to_owned(),
        );
        let mut sizes: Vec<(String, String)> = TEXT_SCALES
            .iter()
            .map(|(value, label)| (value.to_string(), (*label).to_owned()))
            .collect();
        if !TEXT_SCALES
            .iter()
            .any(|(value, _)| (value - draft.text_scale).abs() < 0.001)
        {
            sizes.push((
                draft.text_scale.to_string(),
                text_scale_label(draft.text_scale),
            ));
        }
        let drag_direction = choices(
            "drag-direction",
            DRAG_DIRECTIONS
                .iter()
                .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                .collect(),
            if draft.drag_reversed {
                "reverse"
            } else {
                "follow"
            },
            false,
            &t,
            cx,
            |draft, value| draft.drag_reversed = value == "reverse",
        );
        let mut speeds: Vec<(String, String)> = DRAG_SPEEDS
            .iter()
            .map(|(value, label)| (value.to_string(), (*label).to_owned()))
            .collect();
        // A speed set by hand in the file is shown as what it is.
        if !DRAG_SPEEDS
            .iter()
            .any(|(value, _)| (value - draft.drag_speed).abs() < 0.001)
        {
            speeds.push((
                draft.drag_speed.to_string(),
                format!("{} times", draft.drag_speed),
            ));
        }
        let drag_speed = choices(
            "drag-speed",
            speeds,
            &draft.drag_speed.to_string(),
            false,
            &t,
            cx,
            |draft, value| {
                if let Ok(speed) = value.parse() {
                    draft.drag_speed = speed;
                }
            },
        );
        let text_size = choices(
            "text-size",
            sizes,
            &draft.text_scale.to_string(),
            false,
            &t,
            cx,
            |draft, value| {
                if let Ok(scale) = value.parse() {
                    draft.text_scale = scale;
                }
            },
        );
        let quiet = !draft.notify_enabled;
        let preview = choices(
            "notify-preview",
            NOTIFY_PREVIEWS
                .iter()
                .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
                .collect(),
            &draft.notify_preview,
            quiet,
            &t,
            cx,
            |draft, value| draft.notify_preview = value.to_owned(),
        );

        let mut check_now = button(
            "check-updates",
            if checking {
                "Checking..."
            } else {
                "Check for updates"
            },
            Kind::Ghost,
            checking,
            &t,
        );
        if !checking {
            check_now = check_now.on_click(cx.listener(|this, _, _, cx| {
                this.session
                    .update(cx, |session, cx| session.check_for_updates(cx));
            }));
        }
        let update_step = if can_download {
            Some(
                button(
                    "settings-update-download",
                    "Download and install",
                    Kind::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.download_update(cx));
                })),
            )
        } else if ready {
            Some(
                button(
                    "settings-update-install",
                    "Restart and install",
                    Kind::Primary,
                    false,
                    &t,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.install_update(cx));
                })),
            )
        } else {
            None
        };
        let about = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .py(px(4.))
            .child(
                div()
                    .text_color(color(t.text_dim))
                    .child(version_label(env!("CARGO_PKG_VERSION"))),
            )
            .child(check_now)
            .children(update_step)
            .child(
                div()
                    .id("releases-link")
                    .cursor_pointer()
                    .text_color(color(t.accent))
                    .child("Get the most recent release")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let url = release_page
                            .clone()
                            .unwrap_or_else(|| bb_core::update::RELEASES_PAGE.to_owned());
                        this.session
                            .update(cx, |session, cx| session.open_external(&url, cx));
                    })),
            );
        let mut update_text = update.text();
        if let Some(percent) = percent {
            update_text = format!("{update_text} {percent}%");
        }

        let body = div()
            .id("settings-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.))
            .pb(px(12.))
            .child(heading("History", &t))
            .child(history)
            .child(hint(HISTORY_HINT, &t))
            .child(heading("Messages", &t))
            .child(deleted_row)
            .child(hint(DELETED_HINT, &t))
            .child(
                div().pb(px(14.)).flex().child(
                    button(
                        "mcp-tools",
                        crate::model::mcp_tools::BUTTON,
                        Kind::Ghost,
                        false,
                        &t,
                    )
                    .debug_selector(|| "settings-mcp-tools".to_owned())
                    // The list takes the place of this dialog. What was
                    // changed here and not saved is let go, as when the
                    // dialog is closed.
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session
                            .update(cx, |session, cx| session.open_tools(cx));
                    })),
                ),
            )
            .child(heading("Behaviour", &t))
            .child(row("Theme", theme, &t))
            .child(row("Text size", text_size, &t))
            .child(check(
                "compact-rows",
                draft.compact,
                COMPACT_LABEL,
                false,
                &t,
                cx,
                |draft| draft.compact = !draft.compact,
            ))
            .child(check(
                "send-on-enter",
                draft.send_on_enter,
                "Press Enter to send (Shift+Enter for a new line)",
                false,
                &t,
                cx,
                |draft| draft.send_on_enter = !draft.send_on_enter,
            ))
            .child(check(
                "mark-read",
                draft.mark_read_on_open,
                "Mark a chat as read when I open it",
                false,
                &t,
                cx,
                |draft| draft.mark_read_on_open = !draft.mark_read_on_open,
            ))
            .child(heading("Scrolling by dragging", &t))
            .child(hint(DRAG_HINT, &t))
            .child(row("Direction", drag_direction, &t))
            .child(row("Speed", drag_speed, &t))
            .child(heading("Notifications", &t))
            .child(hint(NOTIFY_PENDING_HINT, &t))
            .child(check(
                "notify-enabled",
                draft.notify_enabled,
                "Show desktop notifications",
                false,
                &t,
                cx,
                |draft| draft.notify_enabled = !draft.notify_enabled,
            ))
            .child(row("Show in the notification", preview, &t))
            .child(check(
                "notify-muted",
                draft.notify_muted_chats,
                "Also notify for muted chats",
                quiet,
                &t,
                cx,
                |draft| draft.notify_muted_chats = !draft.notify_muted_chats,
            ))
            .child(check(
                "notify-sound",
                draft.notify_sound,
                "Play a sound",
                quiet,
                &t,
                cx,
                |draft| draft.notify_sound = !draft.notify_sound,
            ))
            .child(check(
                "notify-focused",
                draft.notify_when_focused,
                "Notify even while this window is focused",
                quiet,
                &t,
                cx,
                |draft| draft.notify_when_focused = !draft.notify_when_focused,
            ))
            .child(check(
                "minimize-to-tray",
                draft.tray,
                TRAY_LABEL,
                false,
                &t,
                cx,
                |draft| draft.tray = !draft.tray,
            ))
            .child(hint(TRAY_HINT, &t))
            // Only Windows has this here.
            .children(cfg!(windows).then(|| {
                check(
                    "start-with-windows",
                    draft.autostart,
                    crate::model::autostart::LABEL,
                    false,
                    &t,
                    cx,
                    |draft| draft.autostart = !draft.autostart,
                )
            }))
            .children(cfg!(windows).then(|| hint(crate::model::autostart::HINT, &t)))
            .child(check(
                "export-pictures-inline",
                draft.export_inline,
                crate::model::export::INLINE_LABEL,
                false,
                &t,
                cx,
                |draft| draft.export_inline = !draft.export_inline,
            ))
            .child(hint(crate::model::export::INLINE_HINT, &t))
            .child(check(
                "quiet-hours",
                draft.quiet_enabled,
                crate::model::quiet::LABEL,
                false,
                &t,
                cx,
                |draft| draft.quiet_enabled = !draft.quiet_enabled,
            ))
            .child(row(
                crate::model::quiet::FROM_LABEL,
                time_steps("quiet-from", &draft.quiet_from, &t, cx, |draft, by| {
                    draft.quiet_from = crate::model::quiet::stepped(&draft.quiet_from, by)
                }),
                &t,
            ))
            .child(row(
                crate::model::quiet::TO_LABEL,
                time_steps("quiet-to", &draft.quiet_to, &t, cx, |draft, by| {
                    draft.quiet_to = crate::model::quiet::stepped(&draft.quiet_to, by)
                }),
                &t,
            ))
            .child(hint(crate::model::quiet::HINT, &t))
            .child(heading(crate::model::quick_reactions::EDITOR_HEADING, &t))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .debug_selector(|| "favourite-reactions".to_owned())
                    .children(draft.favourites.iter().enumerate().map(|(n, emoji)| {
                        let gone = emoji.clone();
                        div()
                            .id(("favourite", n))
                            .debug_selector(move || format!("favourite-{n}"))
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(color(t.border))
                            .cursor_pointer()
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .child(
                                div()
                                    .text_size(px(t.scaled(11.)))
                                    .text_color(color(t.accent))
                                    .child(format!("Alt+{}", n + 1)),
                            )
                            .child(div().text_size(px(t.scaled(17.))).child(emoji.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let draft = this.draft_mut(cx);
                                draft.favourites = crate::model::quick_reactions::removed(
                                    &draft.favourites,
                                    &gone,
                                );
                            }))
                    })),
            )
            .child(hint(crate::model::quick_reactions::EDITOR_HINT, &t))
            .child(
                div()
                    .id("favourite-choices")
                    .debug_selector(|| "favourite-choices".to_owned())
                    // All of it is shown. The dialog scrolls; a small box
                    // that scrolls inside it looked cut off.
                    .flex()
                    .flex_wrap()
                    .children(
                        crate::model::emoji_catalog::CATALOG
                            .iter()
                            .enumerate()
                            .filter(|(_, (emoji, _))| !draft.favourites.iter().any(|f| f == emoji))
                            .map(|(n, (emoji, _))| {
                                div()
                                    .id(("favourite-add", n))
                                    .debug_selector(move || format!("favourite-add-{n}"))
                                    .size(px(t.scaled(30.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .text_size(px(t.scaled(17.)))
                                    .hover(|style| style.bg(color(t.bg_hover)))
                                    .child(*emoji)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let draft = this.draft_mut(cx);
                                        if let Some(list) = crate::model::quick_reactions::added(
                                            &draft.favourites,
                                            emoji,
                                        ) {
                                            draft.favourites = list;
                                        }
                                    }))
                            }),
                    ),
            )
            .child(
                div().flex().child(
                    button(
                        "favourite-paste",
                        crate::model::quick_reactions::PASTE_LABEL,
                        Kind::Ghost,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let pasted = cx
                            .read_from_clipboard()
                            .and_then(|item| item.text())
                            .unwrap_or_default();
                        let draft = this.draft_mut(cx);
                        if let Some(list) =
                            crate::model::quick_reactions::added(&draft.favourites, &pasted)
                        {
                            draft.favourites = list;
                        }
                    })),
                ),
            )
            .child(heading("Connection", &t))
            .child(hint(connection, &t))
            .child(
                div().flex().child(
                    button(
                        "disconnect",
                        "Disconnect from Beeper",
                        Kind::Ghost,
                        false,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session.update(cx, |session, cx| {
                            session.close_settings(cx);
                            session.sign_out(cx);
                        });
                    })),
                ),
            )
            .child(heading("About", &t))
            .child(check(
                "auto-updates",
                draft.auto_updates,
                "Check for updates automatically",
                false,
                &t,
                cx,
                |draft| draft.auto_updates = !draft.auto_updates,
            ))
            .child(hint(UPDATES_HINT, &t))
            .child(about)
            .child(hint(crate::model::settings::MPV_NOTE, &t))
            .children((!update_text.is_empty()).then(|| hint(update_text, &t)));

        let saving = self.session.read(cx).dialog_save().clone();
        let busy = matches!(saving, DialogSave::Saving | DialogSave::Saved);
        let footer = div()
            .flex()
            .justify_end()
            .gap_2()
            .px(px(20.))
            .py(px(12.))
            .border_t_1()
            .border_color(color(t.border_soft))
            .items_center()
            // How the save went, beside the buttons.
            .children(match &saving {
                DialogSave::Idle => None,
                DialogSave::Saving => Some(
                    div()
                        .flex_1()
                        .text_color(color(t.text_dim))
                        .child("Saving\u{2026}"),
                ),
                DialogSave::Saved => Some(
                    div()
                        .flex_1()
                        .debug_selector(|| "settings-saved".to_owned())
                        .text_color(color(t.success))
                        .child("\u{2713} Saved"),
                ),
                DialogSave::Failed(why) => Some(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(color(t.danger))
                        .child(format!("Could not save: {why}")),
                ),
            })
            .child(
                button("settings-cancel", "Cancel", Kind::Ghost, false, &t)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .child({
                let save = button("settings-save", "Save", Kind::Primary, busy, &t);
                if busy {
                    save
                } else {
                    save.on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                }
            });

        div()
            .w(px(t.scaled(560.).min(760.)))
            .max_w(gpui::relative(0.96))
            .max_h(gpui::relative(0.9))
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
                    .px(px(20.))
                    .pt(px(16.))
                    .pb(px(4.))
                    .text_size(px(t.scaled(17.)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(body)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};

    use super::*;
    use crate::store::testing::{Fixture, until, until_true};

    #[gpui::test]
    fn saving_writes_the_choices_and_closes_the_dialog(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.open_settings(cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| SettingsDialog::new(session, cx)
        });
        cx.run_until_parked();
        window
            .update(cx, |dialog, _, cx| {
                assert_eq!(dialog.draft().theme, "system");
                let draft = dialog.draft_mut(cx);
                draft.theme = "light".into();
                draft.text_scale = 1.3;
                draft.mark_read_on_open = false;
                dialog.save(cx);
            })
            .unwrap();
        // The dialog stays until the choices are saved, says so, and then
        // closes by itself.
        assert!(session.read_with(cx, |s, _| s.settings_open()));
        assert_eq!(
            session.read_with(cx, |s, _| s.dialog_save().clone()),
            DialogSave::Saving
        );
        until(cx, &session, |s| *s.dialog_save() == DialogSave::Saved);
        assert!(session.read_with(cx, |s, _| s.settings_open()));
        cx.executor()
            .advance_clock(SAVED_SHOWN + std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
        assert_eq!(
            session.read_with(cx, |s, _| s.dialog_save().clone()),
            DialogSave::Idle
        );
        let service = f.backend.service().clone();
        until_true(cx, "the settings saved", || {
            let saved = service.settings_get();
            saved.theme == "light" && saved.text_scale == 1.3 && !saved.mark_read_on_open
        });
        until(cx, &session, |s| s.text_scale() == 1.3);
    }

    #[gpui::test]
    fn a_save_that_fails_leaves_the_dialog_open_and_says_why(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.open_settings(cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| SettingsDialog::new(session, cx)
        });
        cx.run_until_parked();
        // A folder where the settings file should be: no write can succeed.
        let file = f.backend.service().dirs().data.join("settings.json");
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir_all(&file).unwrap();
        window
            .update(cx, |dialog, _, cx| {
                dialog.draft_mut(cx).theme = "light".into();
                dialog.save(cx);
            })
            .unwrap();
        until(cx, &session, |s| {
            matches!(s.dialog_save(), DialogSave::Failed(_))
        });
        cx.executor().advance_clock(SAVED_SHOWN * 4);
        cx.run_until_parked();
        assert!(session.read_with(cx, |s, _| s.settings_open()));
        // What was chosen is still in the dialog, and Save can be tried
        // again once the trouble is gone.
        std::fs::remove_dir_all(&file).unwrap();
        window
            .update(cx, |dialog, _, cx| {
                assert_eq!(dialog.draft().theme, "light");
                dialog.save(cx);
            })
            .unwrap();
        until(cx, &session, |s| *s.dialog_save() == DialogSave::Saved);
        cx.executor()
            .advance_clock(SAVED_SHOWN + std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
        assert_eq!(f.backend.service().settings_get().theme, "light");
    }

    #[gpui::test]
    fn saving_with_nothing_changed_closes_at_once(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.open_settings(cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| SettingsDialog::new(session, cx)
        });
        cx.run_until_parked();
        window.update(cx, |dialog, _, cx| dialog.save(cx)).unwrap();
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
    }

    #[gpui::test]
    fn cancelling_saves_nothing(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.open_settings(cx));
        let window = cx.add_window({
            let session = session.clone();
            move |_, cx| SettingsDialog::new(session, cx)
        });
        window
            .update(cx, |dialog, _, cx| {
                dialog.draft_mut(cx).theme = "light".into();
                dialog.cancel(cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(!session.read_with(cx, |s, _| s.settings_open()));
        assert_eq!(f.backend.service().settings_get().theme, "system");
    }

    #[gpui::test]
    fn the_history_figures_arrive_after_the_dialog_opens(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let dialog = cx.new(|cx| SettingsDialog::new(session.clone(), cx));
        assert!(dialog.read_with(cx, |d, _| d.history().is_none()));
        until(cx, &dialog, |d| d.history().is_some());
        assert!(dialog.read_with(cx, |d, _| d.history().unwrap().is_some()));
    }
}
