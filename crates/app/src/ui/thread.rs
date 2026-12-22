//! The open chat: a header, the messages, and the message box.

use bb_core::media_kind::MediaKind;
use bb_core::send_status::SendState;
use bb_core::state::chat_title;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, AppContext, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, ListAlignment, ListState,
    ParentElement, Render, StatefulInteractiveElement, Styled, StyledImage, Window, div, list, px,
};

use std::collections::HashMap;

use crate::model::download;
use crate::model::thread_search;
use crate::store::thread_search::ThreadSearch;
use gpui_base::ElementExt as _;
use gpui_base::TextSelection;
use gpui_component::input::{Enter as InputEnter, Input, InputState, SelectAll};
use gpui_component::input::{
    InputEvent, MoveDown, MoveUp, Paste, Position, Textarea, TextareaState,
};
use gpui_component::tooltip::Tooltip;

use crate::model::chat_actions::{
    HeaderButton, UNREAD_TIP, archive_button, mute_button, pin_button,
};
use crate::model::composer::{
    DROP_LIMIT, PASTE_LIMIT, PLACEHOLDER, SEND_LABEL, UPLOADING_CHIP, enter_sends, pasted_name,
    web_picture,
};
use crate::model::format::{hue_for, initials};
use crate::model::message_menu::{
    Action, CANCEL_EDIT_TIP, CANCEL_REPLY_TIP, DELETE_CONFIRM, DELETE_TEXT, DELETE_TITLE, EMOJI,
    EditStep, Hover, Item, Mark, SAVE_LABEL, SHOW_TIP, hover_buttons, mark as mark_of, menu_items,
    plain_text, selection_items,
};
use crate::model::picture_menu::{self, PictureAction};
use crate::model::thread::{
    Body, DELETED_TEXT, DISCARD_LABEL, EMPTY_TEXT, FAILED_TEXT, JUMP_TIP, LOADING_TEXT,
    MISSING_TEXT, MessageRow, MetaBit, OWN_NAME, RETRY_LABEL, ThreadItem, UNKNOWN_NAME,
    UNREAD_LINE, picture_box, subtitle, unseen_after, unseen_label,
};
use crate::store::avatars::Avatars;
use crate::store::session::Session;
use crate::store::thread::{ThreadStatus, ThreadStore};
use crate::ui::avatar::avatar;
use crate::ui::button::{Kind, button};
use crate::ui::rich_text;
use crate::ui::theme::{color, tokens};

/// A bubble is never wider than this, however wide the window.
pub const BUBBLE_MAX_WIDTH: f32 = 880.0;

pub struct ThreadView {
    store: Entity<ThreadStore>,
    session: Entity<Session>,
    avatars: Entity<Avatars>,
    list: ListState,
    /// The list's right-button press: a drag scrolls, a click is a menu.
    drag: crate::ui::scroll::Drag,
    /// The text selected in the messages.
    selection: crate::ui::message_selection::Selection,
    /// The first row that showed at the last draw, to see the top being
    /// reached by the scroll bar or a drag. gpui only tells of the wheel.
    first_shown: Option<usize>,
    /// The last row of the chat when its end was last in view.
    seen_last: Option<String>,
    /// The message the "New messages" line was last drawn above.
    shown_unread: Option<String>,
    /// The chat and the making of its rows that the selection last went
    /// over.
    selection_rows: Option<(Option<String>, u64)>,
    /// The chat and the items the list was last told about.
    listed_chat: Option<String>,
    listed: Vec<(String, u64)>,
    focus: FocusHandle,
    /// The message box.
    composer: Entity<TextareaState>,
    /// The text the app last put in the box itself, as opposed to typed.
    composer_set: Option<String>,
    /// What was typed in each chat and not sent, while the app runs.
    drafts: HashMap<String, String>,
    /// The sendOnEnter setting as the box was last told.
    by_setting: bool,
    /// The menu or the reaction picker that is open on a message.
    popup: Option<Popup>,
    /// The picker of emoji for the message box is open.
    emoji_open: bool,
    /// The pointer is over the picker's button. A press there is the
    /// button's to handle, not a press outside the picker.
    emoji_button_hovered: bool,
    /// The messages picked to be copied, forwarded or exported
    /// together. Nothing while messages are not being picked.
    picked: Option<Vec<String>>,
    /// The menu of times to send the text at is open.
    later_open: bool,
    later_button_hovered: bool,
    picture_menu: Option<PictureMenu>,
    gifs: Entity<crate::ui::gif::GifPlayers>,
    /// Pictures of kinds the app has no decoder for, read through
    /// libmpv.
    stills: Entity<crate::ui::stills::Stills>,
    /// The message whose deletion is being asked about.
    asking_delete: Option<String>,
    /// Whether the question's Delete button counts yet, and which asking
    /// the wait belongs to.
    delete_armed: bool,
    /// A message was just folded or deleted here. The rows moved, so the
    /// next press of those buttons waits a moment: it may be the second
    /// click of a double click, on another message.
    removal_rest: bool,
    removals: u64,
    asked: u64,
    /// The search inside the conversation, and its box while it is open.
    search: Entity<ThreadSearch>,
    search_input: Option<Entity<InputState>>,
    search_events: Option<gpui::Subscription>,
    /// Counts changes to the search box, so only the last is searched for.
    typed: u64,
    last_typed: String,
    /// The answer of the search the results window was last opened for.
    results_for: u64,
    /// Whether the box held an edit when the store was last followed.
    was_editing: bool,
}

/// What is open on a message, and where the pointer was.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub message_id: String,
    pub at: (f32, f32),
    pub picker: bool,
}

/// The menu open on a picture, and where the pointer was.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureMenu {
    pub message_id: String,
    /// The attachment as Beeper sent it.
    pub source: String,
    /// The picture's file, as the thread draws it.
    pub path: std::path::PathBuf,
    pub name: String,
    pub pixels: Option<(u32, u32)>,
    /// What a click on a picture the viewer cannot draw does.
    pub open: crate::model::thread::OpenAction,
    pub at: (f32, f32),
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

/// How far below the list's lower edge the last row may end while the
/// newest message still counts as in view.
const NEAR_END: f32 = 24.;

impl ThreadView {
    pub fn new(
        store: Entity<ThreadStore>,
        session: Entity<Session>,
        avatars: Entity<Avatars>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| ThreadSearch::new(session.clone(), cx));
        // The marks in the bubbles and the row follow the search.
        cx.observe_in(&search, window, |this, search, window, cx| {
            // The results window follows the search too.
            let main = crate::ui::results::Main::of(window, &this.session);
            crate::ui::results::sync(&search, &mut this.results_for, main, cx);
            cx.notify();
        })
        .detach();
        let list = ListState::new(0, ListAlignment::Bottom, px(600.));
        let drag = crate::ui::scroll::Drag::new();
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
        let gifs = cx.new(|_| crate::ui::gif::GifPlayers::new());
        cx.observe(&gifs, |_, _, cx| cx.notify()).detach();
        let stills =
            cx.new(|cx| crate::ui::stills::Stills::new(crate::ui::player::library_loader(cx)));
        cx.observe(&stills, |_, _, cx| cx.notify()).detach();
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .placeholder(PLACEHOLDER)
        });
        // Misspelled words are underlined, and the box's menu offers what
        // the system's checker suggests for one. The checker answers from
        // a thread of its own; each answer has the box drawn again.
        #[cfg(windows)]
        {
            use crate::store::spelling::SpellCache;
            use gpui_component::input::SpellChecker;
            let (answers, mut answered) = tokio::sync::mpsc::unbounded_channel();
            let engine = crate::platform::spell_windows::WindowsSpelling::start(answers);
            let cache = std::rc::Rc::new(SpellCache::new(Box::new(engine)));
            let checker: std::rc::Rc<dyn SpellChecker> = cache.clone();
            composer.update(cx, |input, cx| {
                input.set_spell_checker(Some(checker.clone()), cx)
            });
            let composer = composer.downgrade();
            cx.spawn(async move |_, cx| {
                while let Some(checked) = answered.recv().await {
                    if !cache.store(checked) {
                        continue;
                    }
                    // Set again, which is how the box is told to ask again.
                    let set = composer.update(cx, |input, cx| {
                        input.set_spell_checker(Some(checker.clone()), cx)
                    });
                    if set.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // With the setting on, the box keeps a plain Enter for sending and
        // does not add a line for it.
        let by_setting = session.read(cx).settings().send_on_enter;
        composer.update(cx, |input, cx| input.set_submit_on_enter(by_setting, cx));
        cx.observe(&session, |this, session, cx| {
            this.drop_drafts_when_signed_out(cx);
            // A dialog or a menu over the thread: the emoji picker closes.
            if session.read(cx).covered() {
                this.close_emoji(cx);
            }
            let by_setting = session.read(cx).settings().send_on_enter;
            if this.by_setting != by_setting {
                this.by_setting = by_setting;
                this.composer
                    .update(cx, |input, cx| input.set_submit_on_enter(by_setting, cx));
            }
        })
        .detach();
        // The message box does not take the keyboard while a dialog or a
        // menu is over the chat, however it is offered it: by Tab, or by a
        // chat that opens underneath.
        {
            use gpui::Focusable as _;
            let handle = composer.read(cx).focus_handle(cx);
            cx.on_focus(&handle, window, |this, window, cx| {
                this.refuse_keyboard_when_covered(window, cx)
            })
            .detach();
        }
        cx.subscribe_in(
            &composer,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { secondary, shift } = event {
                    this.enter(*shift, *secondary, window, cx);
                }
                if matches!(event, InputEvent::Change) {
                    this.composer_changed(cx);
                }
            },
        )
        .detach();
        let mut view = ThreadView {
            store,
            session,
            avatars,
            list,
            drag,
            selection: crate::ui::message_selection::Selection::new(window, cx),
            first_shown: None,
            seen_last: None,
            shown_unread: None,
            selection_rows: None,
            listed_chat: None,
            listed: Vec::new(),
            focus: cx.focus_handle(),
            composer,
            composer_set: None,
            drafts: HashMap::new(),
            by_setting,
            popup: None,
            emoji_open: false,
            emoji_button_hovered: false,
            picked: None,
            later_open: false,
            later_button_hovered: false,
            picture_menu: None,
            gifs,
            stills,
            asking_delete: None,
            delete_armed: false,
            removal_rest: false,
            removals: 0,
            asked: 0,
            search,
            search_input: None,
            search_events: None,
            typed: 0,
            last_typed: String::new(),
            results_for: 0,
            was_editing: false,
        };
        view.follow_store(None, cx);
        view
    }

    pub fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    pub fn asking_delete(&self) -> Option<&str> {
        self.asking_delete.as_deref()
    }

    /// Opens the menu for a message, where the pointer is.
    pub fn open_menu(&mut self, message_id: &str, at: (f32, f32), cx: &mut Context<Self>) {
        if self.store.read(cx).message(message_id, cx).is_none() {
            return;
        }
        self.picture_menu = None;
        self.emoji_open = false;
        self.popup = Some(Popup {
            message_id: message_id.to_owned(),
            at,
            picker: false,
        });
        cx.notify();
    }

    /// Whether the GIF at `path` is played here, and if so whether it is
    /// paused.
    pub fn animation(&self, path: &std::path::Path, cx: &gpui::App) -> Option<bool> {
        self.gifs
            .read(cx)
            .player(path)
            .map(|player| player.playback.borrow().paused())
    }

    pub fn picture_menu(&self) -> Option<&PictureMenu> {
        self.picture_menu.as_ref()
    }

    /// The pictures of the open chat that the viewer can show and whose
    /// files are known, oldest first, and where the one with this source
    /// is among them. The nearest ones when there are very many. Nothing
    /// when that picture is not among them.
    pub fn gallery(
        &self,
        source: &str,
        cx: &gpui::App,
    ) -> Option<(Vec<crate::ui::viewer::Picture>, usize)> {
        let avatars = self.avatars.read(cx);
        let gifs = self.gifs.read(cx);
        let mut clicked = None;
        let mut pictures = Vec::new();
        for item in self.store.read(cx).items() {
            let ThreadItem::Message(row) = item else {
                continue;
            };
            for attachment in &row.attachments {
                if attachment.kind != MediaKind::Image {
                    continue;
                }
                let Some(path) = avatars.known(&attachment.source) else {
                    continue;
                };
                let mine = attachment.source == source;
                // The clicked one was vetted by the click. The others
                // are taken by their names: no file is read for them.
                let showable = mine
                    || ((crate::model::thread::shown_in_viewer(path) || gifs.whole_gif(path))
                        && gifs.safe_for_viewer(path));
                if !showable {
                    continue;
                }
                if mine {
                    clicked = Some(pictures.len());
                }
                pictures.push(crate::ui::viewer::Picture {
                    path: path.to_owned(),
                    name: attachment.name.clone(),
                    pixels: attachment.pixels,
                });
            }
        }
        let (range, at) = crate::model::viewer::nearby(pictures.len(), clicked?);
        Some((pictures[range].to_vec(), at))
    }

    /// The pictures of the open list of pictures and videos that the
    /// viewer can show and whose files are known, in the list's order,
    /// and where the one with this source is among them.
    fn listed_pictures(
        &self,
        entries: &[crate::model::gallery::Entry],
        source: &str,
        cx: &gpui::App,
    ) -> Option<(Vec<crate::ui::viewer::Picture>, usize)> {
        let avatars = self.avatars.read(cx);
        let gifs = self.gifs.read(cx);
        let mut clicked = None;
        let mut pictures = Vec::new();
        for entry in entries {
            if entry.file.kind != MediaKind::Image {
                continue;
            }
            let Some(path) = avatars.known(&entry.file.source) else {
                continue;
            };
            let mine = entry.file.source == source;
            // The clicked one was vetted by the click. The others are
            // taken by their names: no file is read for them.
            let showable = mine
                || ((crate::model::thread::shown_in_viewer(path) || gifs.whole_gif(path))
                    && gifs.safe_for_viewer(path));
            if !showable {
                continue;
            }
            if mine {
                clicked = Some(pictures.len());
            }
            pictures.push(crate::ui::viewer::Picture {
                path: path.to_owned(),
                name: entry.file.name.clone(),
                pixels: entry.file.pixels,
            });
        }
        let (range, at) = crate::model::viewer::nearby(pictures.len(), clicked?);
        Some((pictures[range].to_vec(), at))
    }

    /// The list of pictures and videos, while the session says it is
    /// open: of every chat, or of one. The shell draws it over the
    /// window.
    pub fn gallery_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use crate::model::gallery;
        const TILE: f32 = 132.0;
        let t = tokens(cx);
        let open = self.session.read(cx).gallery().cloned()?;
        let title_of = |chat_id: &str, cx: &gpui::App| {
            self.session
                .read(cx)
                .state()
                .chat(chat_id)
                .map(bb_core::state::chat_title)
                .unwrap_or_default()
        };
        // The chat the list can be held to: the one it is held to, or
        // the one that is open.
        let one_chat = open
            .chat_id
            .clone()
            .or_else(|| self.session.read(cx).active_chat().map(str::to_owned));
        let chip = |id: &'static str, label: String, active: bool| {
            let chip = div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .px(px(10.))
                .py(px(4.))
                .rounded(px(999.))
                .border_1()
                .max_w(px(t.scaled(260.)))
                .truncate()
                .cursor_pointer()
                .text_size(px(t.scaled(12.5)))
                .border_color(color(if active { t.accent } else { t.border }))
                .text_color(color(if active { t.accent } else { t.text_dim }))
                .child(label);
            if active {
                chip.bg(color(t.accent_soft))
            } else {
                chip
            }
        };
        let chips = div()
            .flex()
            .gap(px(6.))
            .child(
                chip(
                    "gallery-all",
                    gallery::ALL_CHATS.to_owned(),
                    open.chat_id.is_none(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.session
                        .update(cx, |session, cx| session.open_gallery(None, cx));
                })),
            )
            .children(one_chat.map(|chat_id| {
                let label = match title_of(&chat_id, cx) {
                    title if title.trim().is_empty() => "This chat".to_owned(),
                    title => title,
                };
                chip("gallery-one", label, open.chat_id.is_some()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let chat_id = chat_id.clone();
                        this.session
                            .update(cx, |session, cx| session.open_gallery(Some(chat_id), cx));
                    },
                ))
            }));
        let tiles: Vec<AnyElement> = open
            .entries
            .iter()
            .enumerate()
            .map(|(n, entry)| {
                let caption = gallery::caption(
                    entry,
                    open.chat_id
                        .is_none()
                        .then(|| title_of(&entry.chat_id, cx))
                        .as_deref(),
                    &chrono::Local,
                );
                let name = gpui::SharedString::from(entry.file.name.clone());
                let dim = color(t.text_dim);
                let named = {
                    let name = name.clone();
                    let glyph = if entry.file.kind == MediaKind::Video {
                        "\u{1F3AC}"
                    } else {
                        "\u{1F5BC}"
                    };
                    move || {
                        div()
                            .size_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(4.))
                            .p_2()
                            .text_color(dim)
                            .child(glyph)
                            .child(div().max_w_full().truncate().child(name.clone()))
                            .into_any_element()
                    }
                };
                // A picture is drawn once its file is known, by the same
                // rules as in the thread. A video is named.
                let path = (entry.file.kind == MediaKind::Image)
                    .then(|| {
                        self.avatars
                            .update(cx, |avatars, cx| avatars.attachment(&entry.file.source, cx))
                    })
                    .flatten();
                let drawn = match &path {
                    None => named(),
                    Some(path) => {
                        use crate::ui::gif::State;
                        match self.gifs.update(cx, |gifs, cx| gifs.get(path, cx)) {
                            State::Playing { player, .. } => {
                                crate::ui::gif::element(player, self.gifs.clone(), 8.)
                                    .into_any_element()
                            }
                            State::Single { image, .. } => {
                                crate::ui::gif::still(image, 8.).into_any_element()
                            }
                            State::Loading => div().into_any_element(),
                            State::Refused => named(),
                            State::NotGif => {
                                use crate::ui::stills::Still;
                                let still = self.stills.update(cx, |stills, cx| {
                                    stills.get(path, entry.file.pixels, cx)
                                });
                                match still {
                                    Still::Ready(image, _) => {
                                        crate::ui::gif::still(image, 8.).into_any_element()
                                    }
                                    Still::Loading => div().into_any_element(),
                                    Still::Failed => named(),
                                    Still::NotOurs => gpui::img(path.clone())
                                        .w(px(t.scaled(TILE)))
                                        .h(px(t.scaled(TILE)))
                                        .object_fit(gpui::ObjectFit::Cover)
                                        .with_fallback(named)
                                        .into_any_element(),
                                }
                            }
                        }
                    }
                };
                let click = {
                    let entries = open.entries.clone();
                    let (source, action) = (entry.file.source.clone(), entry.file.open);
                    let path = path.clone();
                    cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                        // A picture the viewer can show safely opens
                        // there, with the others of the list. Anything
                        // else goes the way a click in the thread does.
                        let shown = path.as_ref().is_some_and(|path| {
                            let gifs = this.gifs.read(cx);
                            (crate::ui::viewer::can_show(path) || gifs.whole_gif(path))
                                && gifs.safe_for_viewer(path)
                        });
                        let pictures = shown
                            .then(|| this.listed_pictures(&entries, &source, cx))
                            .flatten();
                        match pictures {
                            Some((pictures, at)) => {
                                let display = window.display(cx);
                                crate::ui::viewer::open_gallery(pictures, at, display, cx)
                            }
                            None => this
                                .avatars
                                .update(cx, |avatars, cx| avatars.open(&source, action, cx)),
                        }
                    })
                };
                let go = {
                    let (chat_id, message_id) = (entry.chat_id.clone(), entry.message_id.clone());
                    cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        this.session.update(cx, |session, cx| {
                            session.go_to_message(&chat_id, &message_id, cx)
                        });
                    })
                };
                div()
                    .w(px(t.scaled(TILE)))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .id(("gallery-tile", n))
                            .debug_selector(move || format!("gallery-tile-{n}"))
                            .w(px(t.scaled(TILE)))
                            .h(px(t.scaled(TILE)))
                            .rounded(px(8.))
                            .overflow_hidden()
                            .cursor_pointer()
                            .bg(color(t.bg_hover))
                            .text_size(px(t.scaled(11.5)))
                            .child(drawn)
                            .on_click(click),
                    )
                    .child(
                        div()
                            .id(("gallery-go", n))
                            .truncate()
                            .cursor_pointer()
                            .text_size(px(t.scaled(11.)))
                            .text_color(color(t.text_dim))
                            .hover(|style| style.text_color(color(t.accent)))
                            .child(caption)
                            .on_click(go),
                    )
                    .into_any_element()
            })
            .collect();
        let note = |text: &'static str| {
            div()
                .py(px(10.))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(text)
        };
        let nothing = open.entries.is_empty();
        Some(
            div()
                .debug_selector(|| "gallery".to_owned())
                .w(px(t.scaled(900.)))
                .max_w(gpui::relative(0.94))
                .h(gpui::relative(0.88))
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(18.))
                .rounded(px(t.radius_lg))
                .bg(color(t.bg_elev))
                .border_1()
                .border_color(color(t.border))
                .text_color(color(t.text))
                .text_size(px(t.scaled(13.5)))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(px(t.scaled(15.)))
                        .child(gallery::heading(
                            open.chat_id
                                .as_deref()
                                .map(|id| title_of(id, cx))
                                .as_deref(),
                        )),
                )
                .child(chips)
                .child(
                    div()
                        .id("gallery-list")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(div().flex().flex_wrap().gap(px(10.)).children(tiles))
                        .children((nothing && open.loading).then(|| note(gallery::LOADING)))
                        .children((nothing && !open.loading).then(|| note(gallery::NONE)))
                        .children((open.more && !nothing).then(|| {
                            div().py(px(10.)).flex().child(
                                button(
                                    "gallery-more",
                                    if open.loading {
                                        gallery::LOADING
                                    } else {
                                        gallery::MORE
                                    },
                                    Kind::Ghost,
                                    open.loading,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.session
                                            .update(cx, |session, cx| session.gallery_more(cx));
                                    },
                                )),
                            )
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(t.scaled(12.)))
                                .text_color(color(t.text_dim))
                                .child(gallery::HINT),
                        )
                        .child(
                            button("gallery-close", gallery::CLOSE, Kind::Ghost, false, &t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.session
                                        .update(cx, |session, cx| session.close_gallery(cx));
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    /// A right click on a picture: its own menu, in place of the message's.
    pub fn open_picture_menu(&mut self, menu: PictureMenu, cx: &mut Context<Self>) {
        self.popup = None;
        self.emoji_open = false;
        self.picture_menu = Some(menu);
        cx.notify();
    }

    /// One entry of the picture menu.
    pub fn choose_picture(
        &mut self,
        action: PictureAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.picture_menu.take() else {
            return;
        };
        cx.notify();
        match action {
            PictureAction::Open => {
                let gifs = self.gifs.read(cx);
                if (crate::ui::viewer::can_show(&menu.path) || gifs.whole_gif(&menu.path))
                    && gifs.safe_for_viewer(&menu.path)
                {
                    let display = window.display(cx);
                    crate::ui::viewer::open_vetted(menu.path, menu.name, menu.pixels, display, cx);
                } else {
                    self.avatars
                        .update(cx, |avatars, cx| avatars.open(&menu.source, menu.open, cx));
                }
            }
            PictureAction::ToggleAnimation => {
                self.gifs.update(cx, |gifs, cx| gifs.toggle(&menu.path, cx))
            }
            PictureAction::Save => self.save_attachment(&menu.source, cx),
            PictureAction::CopyAddress => cx.write_to_clipboard(ClipboardItem::new_string(
                picture_menu::address(&menu.source, &menu.path),
            )),
            PictureAction::CopyName => cx.write_to_clipboard(ClipboardItem::new_string(
                picture_menu::file_name(&menu.name, &menu.path),
            )),
            PictureAction::Copy => {
                // The file is the one the thread already draws. What kind
                // of picture it is comes from its bytes, not its name.
                let work = cx.background_spawn(async move {
                    std::fs::read(&menu.path).map(|bytes| picture_menu::clipboard_png(&bytes))
                });
                let session = self.session.clone();
                cx.spawn(async move |_, cx| {
                    let outcome = work.await;
                    cx.update(|cx| {
                        let (text, error) = match outcome {
                            Ok(Some(png)) => {
                                let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png);
                                cx.write_to_clipboard(ClipboardItem::new_image(&image));
                                (picture_menu::COPIED, false)
                            }
                            Ok(None) => (picture_menu::NOT_AN_IMAGE, true),
                            Err(_) => (picture_menu::COPY_FAILED, true),
                        };
                        session.update(cx, |session, cx| session.say(text, error, cx));
                    });
                })
                .detach();
            }
        }
    }

    /// Whether a menu is open over the thread.
    fn menu_open(&self) -> bool {
        self.popup.is_some() || self.picture_menu.is_some()
    }

    fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() | self.picture_menu.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn focus_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One selection at a time: text selected in a bubble is let go
        // when the keyboard goes to the box, or Ctrl+C there would copy it.
        TextSelection::clear(window, cx);
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Does a menu entry for the message the menu is open on.
    pub fn choose(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.take() else {
            return;
        };
        cx.notify();
        let id = popup.message_id.clone();
        match action {
            Action::Reply => {
                // A reply takes the place of an edit: the edit's text
                // leaves the box with it.
                if self.store.read(cx).editing().is_some() {
                    self.set_composer_text("", window, cx);
                    self.was_editing = false;
                }
                self.store
                    .update(cx, |store, cx| store.start_reply(&id, cx));
                self.focus_box(window, cx);
            }
            Action::React => {
                self.emoji_open = false;
                self.popup = Some(Popup {
                    picker: true,
                    ..popup
                });
            }
            Action::CopyText => {
                if let Some(message) = self.store.read(cx).message(&id, cx) {
                    cx.write_to_clipboard(ClipboardItem::new_string(plain_text(&message)));
                }
            }
            Action::CopyId => cx.write_to_clipboard(ClipboardItem::new_string(id)),
            Action::Remind(when) => {
                let store = self.store.read(cx);
                if let (Some(message), Some(chat)) = (store.message(&id, cx), store.chat(cx)) {
                    self.session.update(cx, |session, cx| {
                        session.remind(&chat.id, &message, when, cx)
                    });
                }
            }
            Action::CancelReminder => self
                .session
                .update(cx, |session, cx| session.cancel_reminder(&id, cx)),
            Action::Pick => self.pick(&id, cx),
            Action::Star => {
                let store = self.store.read(cx);
                if let (Some(message), Some(chat)) = (store.message(&id, cx), store.chat(cx)) {
                    self.session.update(cx, |session, cx| {
                        session.toggle_star(&chat.id, &message, cx)
                    });
                }
            }
            Action::SelectAll => {
                // A chat with no text has nothing to select.
                let any = self.store.read(cx).items().iter().any(|item| {
                    matches!(item, ThreadItem::Message(row)
                        if matches!(row.body, Body::Text(_) | Body::TextWithMissing(_)))
                });
                if any {
                    self.selection.select_all(window, cx);
                }
            }
            Action::CopyWithNames => {
                let text = self.selected_with_names(cx);
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            Action::Download => {
                if let Some(message) = self.store.read(cx).message(&id, cx) {
                    self.session.update(cx, |session, cx| {
                        session.save_attachments(message.attachments, cx)
                    });
                }
            }
            Action::Share => {
                let store = self.store.read(cx);
                if let Some(message) = store.message(&id, cx) {
                    let source = store.chat(cx);
                    self.session
                        .update(cx, |session, cx| session.open_share(message, source, cx));
                }
            }
            Action::Edit => {
                let original = self.store.update(cx, |store, cx| store.start_edit(&id, cx));
                if let Some(original) = original {
                    self.was_editing = true;
                    self.set_composer_text(&original, window, cx);
                    self.focus_box(window, cx);
                }
            }
            Action::DeleteForEveryone => {
                self.asking_delete = Some(id);
                self.delete_armed = false;
                self.asked += 1;
                let asked = self.asked;
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(400))
                        .await;
                    this.update(cx, |this, _| {
                        if this.asked == asked {
                            this.delete_armed = true;
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// A reaction was picked in the picker.
    pub fn pick_reaction(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(popup) = self.popup.take() else {
            return;
        };
        cx.notify();
        self.store.update(cx, |store, cx| {
            store.toggle_reaction(&popup.message_id, key, cx)
        });
    }

    /// A click on the question's Delete button. It counts only once the
    /// question has been on screen a moment: the second click of a double
    /// click on the menu entry can land on the button.
    pub fn confirm_delete_click(&mut self, cx: &mut Context<Self>) {
        if self.delete_armed {
            self.answer_delete(true, cx);
        }
    }

    /// The answer to "Delete message?".
    pub fn answer_delete(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Some(id) = self.asking_delete.take() else {
            return;
        };
        cx.notify();
        if yes {
            self.store
                .update(cx, |store, cx| store.delete_message(&id, cx));
        }
    }

    /// Stops the reply or the edit that is pending.
    pub fn cancel_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.store.read(cx).editing().is_some() {
            self.store.update(cx, |store, cx| store.cancel_edit(cx));
            self.was_editing = false;
            self.set_composer_text("", window, cx);
        } else {
            self.store.update(cx, |store, cx| store.cancel_reply(cx));
        }
        self.focus_box(window, cx);
    }

    /// Escape: closes what is open on top, one thing per press. False
    /// when there was nothing, so the key can close the chat.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The key belongs to the dialog or menu that covers the chat.
        if self.session.read(cx).covered() {
            return false;
        }
        if self.menu_open() {
            self.close_popup(cx);
            return true;
        }
        if std::mem::take(&mut self.emoji_open) {
            cx.notify();
            return true;
        }
        if self.picked.take().is_some() {
            cx.notify();
            return true;
        }
        if self.asking_delete.is_some() {
            self.answer_delete(false, cx);
            return true;
        }
        if self.search.read(cx).is_open() {
            self.close_search(window, cx);
            return true;
        }
        if TextSelection::has_selection(window, cx) {
            TextSelection::clear(window, cx);
            return true;
        }
        let store = self.store.read(cx);
        if store.editing().is_some() || store.reply_to().is_some() {
            self.cancel_pending(window, cx);
            return true;
        }
        false
    }

    /// Ctrl+V: a picture or files on the clipboard are attached. False
    /// when the clipboard holds neither, so the text is pasted as usual.
    pub fn paste(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut paths = Vec::new();
        let mut pictures = Vec::new();
        for entry in item.into_entries() {
            match entry {
                ClipboardEntry::ExternalPaths(files) => paths.extend(files.paths().iter().cloned()),
                ClipboardEntry::Image(image) => pictures.push(image),
                ClipboardEntry::String(_) => {}
            }
        }
        if paths.is_empty() && pictures.is_empty() {
            return false;
        }
        // An edit changes text only: nothing is attached, and the box is
        // left to paste whatever text there is.
        if self.store.read(cx).editing().is_some() {
            return false;
        }
        // Some apps offer the same picture as a file and as a bitmap. The
        // file is the one that is attached.
        if !paths.is_empty() {
            self.store.update(cx, |store, cx| {
                store.attach_paths(paths, Some(PASTE_LIMIT), true, cx)
            });
            return true;
        }
        for picture in pictures {
            let (extension, mime) = (picture.format.extension(), picture.format.mime_type());
            // A bitmap is turned into a PNG first, off the main thread: a
            // screenshot as a bitmap is many megabytes.
            let ready =
                cx.background_spawn(async move { web_picture(picture.bytes, extension, mime) });
            cx.spawn(async move |this, cx| {
                let (bytes, extension, mime) = ready.await;
                this.update(cx, |this, cx| {
                    this.store.update(cx, |store, cx| {
                        store.attach_bytes(bytes, &pasted_name(&extension), &mime, PASTE_LIMIT, cx);
                    });
                })
                .ok();
            })
            .detach();
        }
        true
    }

    /// Ctrl+V while the thread has the focus and the message box does
    /// not: a picture or files are attached; text goes into the box.
    pub fn paste_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.paste(cx) {
            self.focus_box(window, cx);
            window.dispatch_action(Box::new(Paste), cx);
        }
    }

    /// Files were dropped on the thread.
    pub fn drop_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() || self.store.read(cx).editing().is_some() {
            return;
        }
        self.store.update(cx, |store, cx| {
            store.attach_paths(paths, Some(DROP_LIMIT), true, cx)
        });
    }

    /// The emoji button was pressed: the picker opens, or closes. Another
    /// popup of the thread closes: one at a time.
    fn toggle_emoji(&mut self, cx: &mut Context<Self>) {
        self.emoji_open = !self.emoji_open;
        if self.emoji_open {
            self.popup = None;
            self.picture_menu = None;
        }
        cx.notify();
    }

    /// The messages that are picked, while messages are being picked.
    pub fn picked(&self) -> Option<&[String]> {
        self.picked.as_deref()
    }

    /// Starts picking messages, with this one, or picks or unpicks one
    /// more.
    pub fn pick(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let now = self.picked.take().unwrap_or_default();
        self.picked = Some(crate::model::picked::toggled(&now, message_id));
        cx.notify();
    }

    /// Stops picking.
    pub fn stop_picking(&mut self, cx: &mut Context<Self>) {
        if self.picked.take().is_some() {
            cx.notify();
        }
    }

    /// The picked messages as they are stored, in the chat's order.
    fn picked_messages(&self, cx: &gpui::App) -> Vec<bb_core::model::Message> {
        let Some(picked) = self.picked.as_deref() else {
            return Vec::new();
        };
        let Some(chat) = self.store.read(cx).chat(cx) else {
            return Vec::new();
        };
        crate::model::picked::in_order(self.session.read(cx).state().messages(&chat.id), picked)
            .into_iter()
            .cloned()
            .collect()
    }

    /// Copies the picked messages, with who wrote each and when.
    pub fn copy_picked(&mut self, cx: &mut Context<Self>) {
        let messages = self.picked_messages(cx);
        if messages.is_empty() {
            return;
        }
        let text =
            crate::model::picked::copy_text(&messages.iter().collect::<Vec<_>>(), &chrono::Local);
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.picked = None;
        self.session.update(cx, |session, cx| {
            session.say(crate::model::picked::COPIED_TEXT, false, cx)
        });
        cx.notify();
    }

    /// Opens the share dialog on the picked messages' texts, as one
    /// message.
    pub fn forward_picked(&mut self, cx: &mut Context<Self>) {
        let messages = self.picked_messages(cx);
        let text = crate::model::picked::forward_text(&messages.iter().collect::<Vec<_>>());
        let Some(text) = text else {
            self.session.update(cx, |session, cx| {
                session.say(crate::model::picked::NOTHING_TO_FORWARD, true, cx)
            });
            return;
        };
        let source = self.store.read(cx).chat(cx);
        let together = bb_core::model::Message {
            text: Some(text),
            ..bb_core::model::Message::default()
        };
        self.picked = None;
        self.session.update(cx, |session, cx| {
            session.open_share(together, source, cx);
            session.say(crate::model::picked::FORWARD_NOTE, false, cx);
        });
        cx.notify();
    }

    /// Exports the picked messages to a file.
    pub fn export_picked(&mut self, cx: &mut Context<Self>) {
        let Some(picked) = self.picked.take().filter(|picked| !picked.is_empty()) else {
            return;
        };
        if let Some(chat) = self.store.read(cx).chat(cx) {
            self.session.update(cx, |session, cx| {
                session.export_messages(&chat.id, picked, cx)
            });
        }
        cx.notify();
    }

    /// The send-later button was pressed: its menu opens, or closes.
    fn toggle_later(&mut self, cx: &mut Context<Self>) {
        self.later_open = !self.later_open;
        if self.later_open {
            self.emoji_open = false;
            self.popup = None;
            self.picture_menu = None;
        }
        cx.notify();
    }

    /// Sets what is in the message box to be sent at a later time, and
    /// empties the box when it was taken.
    pub fn send_later(
        &mut self,
        when: crate::model::reminders::When,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.later_open = false;
        cx.notify();
        let store = self.store.read(cx);
        // An edit is not a new message, and files are not kept to be
        // sent later.
        if store.editing().is_some() {
            return;
        }
        let Some(chat) = store.chat(cx) else {
            return;
        };
        // What waits is text alone. A reply or files would be left
        // behind in the box and go out with the next message.
        if store.reply_to().is_some() || !store.attachments().is_empty() {
            self.session.update(cx, |session, cx| {
                session.say(crate::model::send_later::PLAIN_ONLY_TEXT, true, cx)
            });
            return;
        }
        let text = self.composer_text(cx);
        let taken = self.session.update(cx, |session, cx| {
            session.send_later(&chat.id, &text, when, cx)
        });
        if taken {
            self.set_composer_text("", window, cx);
            self.focus_box(window, cx);
        }
    }

    /// Closes the emoji picker if it is open.
    fn close_emoji(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.emoji_open) {
            cx.notify();
        }
    }

    /// Puts an emoji in the message box where the caret is, in place of
    /// what is selected, and leaves the keyboard in the box.
    pub fn insert_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji_open = false;
        let emoji = emoji.to_owned();
        self.composer.update(cx, |input, cx| {
            input.replace(emoji, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Asks which files to attach, then uploads them.
    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        // An edit changes text only.
        if self.store.read(cx).editing().is_some() {
            return;
        }
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(crate::model::composer::ATTACH_PROMPT.into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.store.update(cx, |store, cx| {
                    store.attach_paths(paths, Some(DROP_LIMIT), false, cx)
                });
            })
            .ok();
        })
        .detach();
    }

    /// An Up or Down arrow in the message box. True when the key was
    /// used to open or change an edit.
    pub fn arrow_key(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Only in the message box, and not from behind a dialog, a menu or
        // a question.
        if !self.composer_focused(window, cx)
            || self.session.read(cx).covered()
            || self.menu_open()
            || self.asking_delete.is_some()
        {
            return false;
        }
        let typed = self.composer_text(cx);
        let Some(text) = self
            .store
            .update(cx, |store, cx| store.arrow_edit(up, &typed, cx))
        else {
            return false;
        };
        self.set_composer_text(&text, window, cx);
        self.focus_box(window, cx);
        true
    }

    /// A button beside a message was pressed, with the pointer at `at`.
    pub fn hover(
        &mut self,
        action: Hover,
        message_id: &str,
        at: (f32, f32),
        cx: &mut Context<Self>,
    ) {
        // Not from behind a dialog or a question.
        if self.session.read(cx).covered() || self.asking_delete.is_some() {
            return;
        }
        match action {
            Hover::React => {
                self.emoji_open = false;
                self.popup = Some(Popup {
                    message_id: message_id.to_owned(),
                    at,
                    picker: true,
                });
                cx.notify();
            }
            Hover::More => self.open_menu(message_id, at, cx),
            Hover::Hide | Hover::DeleteHere if self.removal_rest => {}
            Hover::Hide => {
                self.rest_removals(cx);
                self.close_popup(cx);
                self.session.update(cx, |session, cx| {
                    session.set_message_hidden(message_id, true, cx)
                });
            }
            Hover::DeleteHere => {
                self.rest_removals(cx);
                self.close_popup(cx);
                self.session.update(cx, |session, cx| {
                    session.delete_message_here(message_id, cx)
                });
            }
        }
    }

    fn rest_removals(&mut self, cx: &mut Context<Self>) {
        self.removal_rest = true;
        self.removals += 1;
        let mine = self.removals;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            this.update(cx, |this, _| {
                if this.removals == mine {
                    this.removal_rest = false;
                }
            })
            .ok();
        })
        .detach();
    }

    /// A folded message was clicked: it opens again.
    pub fn show_message(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if self.session.read(cx).covered() || self.asking_delete.is_some() {
            return;
        }
        self.session.update(cx, |session, cx| {
            session.set_message_hidden(message_id, false, cx)
        });
    }

    pub fn search(&self) -> &Entity<ThreadSearch> {
        &self.search
    }

    /// Shows the search row of the conversation and puts the keyboard in
    /// its box, with what is in it selected.
    pub fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.open(cx));
        if !self.search.read(cx).is_open() {
            return;
        }
        let input = match self.search_input.clone() {
            Some(input) => input,
            None => {
                let input = cx
                    .new(|cx| InputState::new(window, cx).placeholder(thread_search::PLACEHOLDER));
                self.search_events =
                    Some(cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change) {
                            let text = input.read(cx).value().to_string();
                            // A change that changes nothing is not typing.
                            if text != this.last_typed {
                                this.search_typed(&text, cx);
                            }
                        }
                    }));
                {
                    use gpui::Focusable as _;
                    let handle = input.read(cx).focus_handle(cx);
                    cx.on_focus(&handle, window, |this, window, cx| {
                        this.refuse_keyboard_when_covered(window, cx)
                    })
                    .detach();
                }
                self.search_input = Some(input.clone());
                input
            }
        };
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            window.dispatch_action(Box::new(SelectAll), cx);
        });
        cx.notify();
    }

    /// Opens the conversation's search with `text` and asks for it at once.
    pub fn search_for(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_search(window, cx);
        if let Some(input) = self.search_input.clone() {
            input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
            self.typed += 1;
            self.last_typed = text.to_owned();
            self.search.update(cx, |search, cx| search.ask(text, cx));
        }
    }

    /// Takes the conversation's search off and gives the keyboard back to
    /// the message box.
    pub fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_search_box();
        self.search.update(cx, |search, cx| search.close(cx));
        self.focus_box(window, cx);
        cx.notify();
    }

    pub fn search_box_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.search_input
            .as_ref()
            .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Takes the conversation's search off without moving the keyboard.
    /// True when it was open.
    pub fn dismiss_search(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.search.read(cx).is_open() {
            return false;
        }
        self.drop_search_box();
        self.search.update(cx, |search, cx| search.close(cx));
        cx.notify();
        true
    }

    fn drop_search_box(&mut self) {
        self.typed += 1;
        self.last_typed.clear();
        self.search_events = None;
        self.search_input = None;
    }

    /// The text in the search box changed. It is searched for when no key
    /// has followed for a moment.
    pub fn search_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        self.last_typed = text.to_owned();
        self.typed += 1;
        let (typed, text) = (self.typed, text.to_owned());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(thread_search::DEBOUNCE_MS))
                .await;
            this.update(cx, |this, cx| {
                if this.typed == typed {
                    this.search.update(cx, |search, cx| search.ask(&text, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Asks the conversation's search for `text` at once.
    pub fn search_enter_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.typed += 1;
        self.last_typed = text.to_owned();
        self.search.update(cx, |search, cx| search.ask(text, cx));
    }

    /// Enter in the search box: a text that was not searched for yet is
    /// searched for at once; otherwise the next match, or the previous
    /// one with Shift.
    pub fn search_enter(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(input) = self.search_input.clone() else {
            return;
        };
        let text = input.read(cx).value().to_string();
        self.typed += 1;
        self.last_typed = text.clone();
        self.search.update(cx, |search, cx| {
            if text.trim() != search.query() {
                search.ask(&text, cx);
            } else {
                search.step(back, cx);
            }
        });
    }

    /// The save button of one attachment, given as Beeper sent it.
    pub fn save_attachment(&mut self, source: &str, cx: &mut Context<Self>) {
        if let Ok(attachment) = serde_json::from_str::<bb_core::model::Attachment>(source) {
            self.session.update(cx, |session, cx| {
                session.save_attachments(vec![attachment], cx)
            });
        }
    }

    /// Whether the newest message is in view: the list follows the end of
    /// the chat, or its last row ends inside it or just below. The row has
    /// some room under its bubble, and a nudge of the wheel is not leaving.
    fn at_newest(&self) -> bool {
        let count = self.list.item_count();
        let viewport = self.list.viewport_bounds();
        if count == 0 || viewport.size.height <= px(0.) {
            return true;
        }
        self.list.logical_scroll_top().item_ix >= count
            || self
                .list
                .bounds_for_item(count - 1)
                .is_some_and(|last| last.bottom() <= viewport.bottom() + px(NEAR_END))
    }

    /// How many messages of others came in below what is in view.
    pub fn unseen(&self, cx: &gpui::App) -> usize {
        if self.at_newest() {
            return 0;
        }
        unseen_after(self.store.read(cx).items(), self.seen_last.as_deref())
    }

    /// Goes to the newest message, as the button over the list does.
    pub fn go_to_newest(&mut self, cx: &mut Context<Self>) {
        self.list.scroll_to_end();
        cx.notify();
    }

    /// The menu's entries about selected text.
    pub fn selection_entries(&self) -> Vec<Item> {
        selection_items(self.selection.is_any())
    }

    /// The selected text with, for each message, when it was written and
    /// by whom.
    fn selected_with_names(&self, cx: &gpui::App) -> String {
        let store = self.store.read(cx);
        let names: HashMap<String, String> = store
            .chat_id()
            .map(|chat| {
                self.session
                    .read(cx)
                    .state()
                    .messages(chat)
                    .iter()
                    .filter_map(|message| {
                        // As over a bubble: the name, else the sender's id.
                        let name = [&message.sender_name, &message.sender_id]
                            .into_iter()
                            .flatten()
                            .find(|name| !name.is_empty())?;
                        Some((message.id.clone(), name.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let said: Vec<(String, String, String)> = self
            .selection
            .parts(cx)
            .into_iter()
            .filter_map(|(index, text)| match store.items().get(index)? {
                ThreadItem::Message(row) => {
                    let who = if row.outgoing {
                        OWN_NAME.to_owned()
                    } else {
                        names
                            .get(&row.id)
                            .cloned()
                            .unwrap_or_else(|| UNKNOWN_NAME.to_owned())
                    };
                    Some((who, row.full_time.clone(), text))
                }
                ThreadItem::Day(_) => None,
            })
            .collect();
        crate::model::message_selection::with_names(
            said.iter()
                .map(|(who, when, text)| (who.as_str(), when.as_str(), text.as_str())),
        )
    }

    /// A click on a reply quote: go to the message it answers.
    pub fn open_quote(&mut self, message_id: &str, cx: &mut Context<Self>) {
        self.store
            .update(cx, |store, cx| store.go_to(message_id, cx));
    }

    /// Gives the keyboard up again when a dialog or a menu is over the
    /// chat. The window then hands it to the shell.
    fn refuse_keyboard_when_covered(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.read(cx).covered() {
            window.blur(cx);
        }
    }

    /// Whether the message box has the keyboard.
    pub fn composer_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        use gpui::Focusable as _;
        self.composer.read(cx).focus_handle(cx).is_focused(window)
    }

    /// What is in the message box.
    pub fn composer_text(&self, cx: &gpui::App) -> String {
        self.composer.read(cx).value().to_string()
    }

    /// The text in the box changed. When the user typed it, the open chat
    /// counts as read; text the app put there itself is not typing.
    fn composer_changed(&mut self, cx: &mut Context<Self>) {
        self.close_emoji(cx);
        let text = self.composer_text(cx);
        if self.composer_set.as_deref() == Some(text.as_str()) {
            return;
        }
        self.composer_set = None;
        self.session
            .update(cx, |session, cx| session.mark_read_on_typing(cx));
    }

    pub fn set_composer_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Remembered, so a change this makes is not taken for typing. The
        // box reports no change for text set this way today; this holds
        // if it ever does.
        self.composer_set = Some(text.to_owned());
        self.composer.update(cx, |input, cx| {
            input.set_value(text.to_owned(), window, cx);
            // The end, not the start: typing goes on after a draft.
            if !text.is_empty() {
                let lines: Vec<&str> = text.split('\n').collect();
                let end = Position::new(
                    (lines.len() - 1) as u32,
                    lines[lines.len() - 1].encode_utf16().count() as u32,
                );
                // Placing the cursor focuses the box, which is not always
                // wanted here, so the focus is put back.
                let focused = window.focused(cx);
                input.set_cursor_position(end, window, cx);
                if let Some(focused) = focused {
                    focused.focus(window, cx);
                }
            }
        });
    }

    /// Sends what is in the message box.
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // An Enter or a click meant for the settings dialog, a menu or
        // the delete question does not send what is in the box behind it.
        if self.session.read(cx).covered() || self.menu_open() || self.asking_delete.is_some() {
            return;
        }
        let text = self.composer_text(cx);
        if self.store.read(cx).editing().is_some() {
            // An open edit is a send that changes a message. The box is
            // emptied when the edit ends, in `follow_store`.
            let step = self
                .store
                .update(cx, |store, cx| store.save_edit(&text, cx));
            if step == EditStep::Unchanged {
                self.was_editing = false;
                self.set_composer_text("", window, cx);
            }
            self.focus_box(window, cx);
            return;
        }
        if self
            .store
            .update(cx, |store, cx| store.send_text(&text, cx))
        {
            self.set_composer_text("", window, cx);
        }
        // A click on Send took the focus; typing goes on in the box.
        self.composer
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Enter was pressed in the message box.
    pub fn enter(
        &mut self,
        shift: bool,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let by_setting = self.session.read(cx).settings().send_on_enter;
        if enter_sends(by_setting, shift, secondary) {
            self.send(window, cx);
        }
    }

    /// How many items the list has been told about.
    pub fn listed_count(&self) -> usize {
        self.list.item_count()
    }

    /// Tells the list what changed. Only the changed stretch is replaced,
    /// so rows that stayed the same keep their place on screen.
    /// Signed out: what was typed belongs to the account that was left
    /// and does not wait for the next one.
    fn drop_drafts_when_signed_out(&mut self, cx: &mut Context<Self>) {
        if self.session.read(cx).phase() == crate::store::session::Phase::Connect {
            self.drafts.clear();
        }
        self.tell_drafts(cx);
    }

    /// Tells the list of chats which chats have text waiting, when
    /// that has changed. The Drafts view and the rows read it there.
    fn tell_drafts(&mut self, cx: &mut Context<Self>) {
        let same = {
            let state = self.session.read(cx).state();
            let waiting = self
                .drafts
                .iter()
                .filter(|(_, text)| !text.trim().is_empty());
            let mut count = 0;
            let all = waiting
                .inspect(|_| count += 1)
                .all(|(chat, text)| state.local_draft(chat) == Some(text.as_str()));
            all && count == state.local_draft_count()
        };
        if same {
            return;
        }
        let drafts = self.drafts.clone();
        self.session.update(cx, |session, cx| {
            if session.state_mut_quiet().set_local_drafts(drafts) {
                cx.notify();
            }
        });
    }

    fn follow_store(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let store = self.store.read(cx);
        let chat = store.chat_id().map(str::to_owned);
        let fresh: Vec<(String, u64)> = store
            .items()
            .iter()
            .map(|item| (item.key(), item.signature()))
            .collect();
        let restored = self.store.update(cx, |store, _| store.take_restored());
        let mut window = window;
        // An edit that ended (saved, or left behind with its chat) takes
        // its text out of the box, so it is not sent or kept as a draft.
        let editing = self.store.read(cx).editing().is_some();
        if self.was_editing
            && !editing
            && let Some(window) = window.as_mut()
        {
            self.set_composer_text("", window, cx);
        }
        self.was_editing = editing;
        if chat != self.listed_chat {
            self.selection.forget();
            self.selection_rows = None;
            self.first_shown = None;
            self.seen_last = None;
            self.popup = None;
            self.picture_menu = None;
            self.emoji_open = false;
            // The frames of the chat that was left are let go.
            self.gifs.update(cx, |gifs, cx| gifs.clear(cx));
            self.asking_delete = None;
            // Picked messages and the send-later menu are the old chat's.
            self.picked = None;
            self.later_open = false;
            self.drop_search_box();
        }
        // A menu or a question about a message that is gone closes.
        let gone = |id: &str| self.store.read(cx).message(id, cx).is_none();
        if self
            .popup
            .as_ref()
            .is_some_and(|popup| gone(&popup.message_id))
        {
            self.popup = None;
        }
        if self
            .picture_menu
            .as_ref()
            .is_some_and(|menu| gone(&menu.message_id))
        {
            self.picture_menu = None;
        }
        if self.asking_delete.as_deref().is_some_and(gone) {
            self.asking_delete = None;
        }
        // Words that came back to the box from a failed send and were sent
        // again from its bubble: the box, or the chat's unsent text, lets
        // go of them.
        if let Some((for_chat, words)) = self.store.update(cx, |store, _| store.take_withdrawn()) {
            if self.drafts.get(&for_chat).map(|text| text.trim()) == Some(words.as_str()) {
                self.drafts.remove(&for_chat);
            }
            if self.listed_chat.as_ref() == Some(&for_chat)
                && self.composer_text(cx).trim() == words
                && let Some(window) = window.as_mut()
            {
                self.set_composer_text("", window, cx);
            }
        }
        // A send that surely failed gets its text back, in the chat it
        // was written in. The box shows the listed chat's text: if that is
        // the chat and nothing else was typed, the text goes there.
        // Otherwise it waits as that chat's unsent text.
        if let Some((for_chat, text)) = restored {
            if self.listed_chat.as_ref() != Some(&for_chat) {
                self.drafts.entry(for_chat).or_insert(text);
            } else if self.composer_text(cx).trim().is_empty() {
                match window.as_mut() {
                    Some(window) => self.set_composer_text(&text, window, cx),
                    None => {
                        self.drafts.entry(for_chat).or_insert(text);
                    }
                }
            }
        }
        // A send that surely failed gets its text back, unless something
        // else has been typed since.
        if chat != self.listed_chat {
            // Another chat: start again from its newest message.
            self.list.reset(fresh.len());
            let left = std::mem::replace(&mut self.listed_chat, chat.clone());
            if let Some(window) = window {
                // What was typed stays with the chat it was typed in.
                let typed = self.composer_text(cx);
                if let Some(left) = left {
                    if typed.trim().is_empty() {
                        self.drafts.remove(&left);
                    } else {
                        self.drafts.insert(left, typed);
                    }
                }
                let draft = chat
                    .as_ref()
                    .and_then(|chat| self.drafts.get(chat).cloned())
                    .unwrap_or_default();
                self.set_composer_text(&draft, window, cx);
                if chat.is_some() {
                    self.composer
                        .update(cx, |input, cx| input.focus(window, cx));
                }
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
        // A message the store asks to be shown: an arrow pointed at it, or
        // a quote of it was clicked.
        if let Some(id) = self.store.update(cx, |store, _| store.take_jump()) {
            let key = format!("msg:{id}");
            if let Some(ix) = fresh.iter().position(|(item, _)| *item == key) {
                // The message goes to the top. Revealing it adds up the
                // heights of the rows on the way, and rows that were never
                // drawn have none, so a jump down would land short.
                self.list.scroll_to(gpui::ListOffset {
                    item_ix: ix,
                    offset_in_item: px(0.),
                });
            }
        }
        // The row under the "New messages" line is taller with it. The
        // list keeps a row's height until it is told the row changed.
        let unread = self.store.read(cx).unread_from().map(str::to_owned);
        if unread != self.shown_unread {
            for id in [&unread, &self.shown_unread].into_iter().flatten() {
                let key = format!("msg:{id}");
                if let Some(ix) = fresh.iter().position(|(item, _)| *item == key) {
                    self.list.remeasure_items(ix..ix + 1);
                }
            }
            self.shown_unread = unread;
        }
        self.drop_drafts_when_signed_out(cx);
        self.listed = fresh;
        cx.notify();
    }

    /// Looks at where the list stands at a draw. Moving it by the scroll bar
    /// or by a drag does not call the scroll handler, so reaching the top
    /// that way is seen here.
    fn watch_top(&mut self, cx: &mut Context<Self>) {
        if self.at_newest() {
            self.seen_last = self.store.read(cx).items().last().map(ThreadItem::key);
        }
        let first = self.list.logical_scroll_top().item_ix;
        let was = self.first_shown.replace(first);
        if first == 0 && was.is_some_and(|was| was > 0) {
            self.scrolled_to(0, cx);
        }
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
            ThreadItem::Message(row) => {
                let message = self.render_message(&row, cx);
                if self.store.read(cx).unread_from() != Some(row.id.as_str()) {
                    return message;
                }
                // What was not read when the chat was opened begins here.
                let t = tokens(cx);
                let rule = || div().flex_1().h(px(1.)).bg(color(t.accent));
                div()
                    .child(
                        div()
                            .debug_selector(|| "unread-line".to_owned())
                            .flex()
                            .items_center()
                            .gap_3()
                            .px(px(20.))
                            .pt(px(10.))
                            .pb(px(6.))
                            .text_size(px(t.scaled(11.5)))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color(t.accent))
                            .child(rule())
                            .child(UNREAD_LINE)
                            .child(rule()),
                    )
                    .child(message)
                    .into_any_element()
            }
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
        let mark = {
            let store = self.store.read(cx);
            mark_of(
                &row.id,
                store.editing().map(|e| e.message_id.as_str()),
                store.not_editable(),
            )
        };
        // The message that is being edited is grey, so the accent line
        // round it shows.
        let (bubble_bg, bubble_text, time_color, link_color) = if out && !mark.grey_bubble() {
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
        // Behind selected text: dark on the own bubble, where the text is
        // light or the bubble pale, and the accent on the others.
        let selection_color = if out && !mark.grey_bubble() {
            gpui::black().opacity(0.3)
        } else {
            color(t.accent).opacity(0.5)
        };
        let terms = self.search.read(cx).terms();
        let session = self.session.clone();
        let open = move |url: &str, cx: &mut gpui::App| {
            session.update(cx, |session, cx| session.open_external(url, cx));
        };

        let body: Option<AnyElement> = match &row.body {
            Body::Text(text) => Some(rich_text::element(
                &row.id,
                text,
                &t,
                rich_text::Look {
                    link: link_color,
                    selection: selection_color,
                    terms: &terms,
                    lines: &self.selection,
                },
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
                        rich_text::Look {
                            link: link_color,
                            selection: selection_color,
                            terms: &terms,
                            lines: &self.selection,
                        },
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
                    // other goes to the system's app. Which it is shows
                    // at the click, when the file is looked at: a file
                    // may have no ending to its name.
                    let view = {
                        let (path, name, pixels) =
                            (path.clone(), attachment.name.clone(), attachment.pixels);
                        let (source, action) = (attachment.source.clone(), attachment.open);
                        cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                            // A GIF that was refused or cut short goes to
                            // the system's app: the viewer would unpack
                            // it without a limit.
                            let gifs = this.gifs.read(cx);
                            if !(crate::ui::viewer::can_show(&path) || gifs.whole_gif(&path))
                                || !gifs.safe_for_viewer(&path)
                            {
                                this.avatars
                                    .update(cx, |avatars, cx| avatars.open(&source, action, cx));
                                return;
                            }
                            let display = window.display(cx);
                            // With the chat's other pictures, to step
                            // through with the arrows.
                            match this.gallery(&source, cx) {
                                Some((pictures, at)) => {
                                    crate::ui::viewer::open_gallery(pictures, at, display, cx)
                                }
                                None => crate::ui::viewer::open_vetted(
                                    path.clone(),
                                    name.clone(),
                                    pixels,
                                    display,
                                    cx,
                                ),
                            }
                        })
                    };
                    let shown = path.clone();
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
                            // Every picture file is asked about first. A
                            // GIF is drawn by the app itself, within its
                            // limits: it stops after three loops and can
                            // be paused. While a file is read the box is
                            // empty.
                            use crate::ui::gif::State;
                            // With the file's own name, which says what
                            // kind it is. The picture's menu copies it.
                            let name = gpui::SharedString::from(picture_menu::file_name(
                                &attachment.name,
                                &path,
                            ));
                            let dim = color(t.text_dim);
                            // A file that cannot be drawn is named instead.
                            let named = move || {
                                div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .p_2()
                                    .text_color(dim)
                                    .child(name.clone())
                                    .into_any_element()
                            };
                            match self.gifs.update(cx, |gifs, cx| gifs.get(&path, cx)) {
                                State::Playing { player, .. } => {
                                    crate::ui::gif::element(player, self.gifs.clone(), 11.)
                                        .into_any_element()
                                }
                                State::Single { image, .. } => {
                                    crate::ui::gif::still(image, 11.).into_any_element()
                                }
                                State::Loading => div().into_any_element(),
                                State::Refused => named(),
                                // A kind the app has no decoder for
                                // (HEIC, AVIF) is read through libmpv.
                                // Any other is drawn by the window.
                                State::NotGif => {
                                    use crate::ui::stills::Still;
                                    let still = self.stills.update(cx, |stills, cx| {
                                        stills.get(&path, attachment.pixels, cx)
                                    });
                                    match still {
                                        Still::Ready(image, _) => {
                                            crate::ui::gif::still(image, 11.).into_any_element()
                                        }
                                        Still::Loading => div().into_any_element(),
                                        Still::Failed => named(),
                                        Still::NotOurs => gpui::img(path)
                                            .w(px(w))
                                            .h(px(h))
                                            .object_fit(gpui::ObjectFit::Cover)
                                            .with_fallback(named)
                                            .into_any_element(),
                                    }
                                }
                            }
                        });
                    let menu = PictureMenu {
                        message_id: row.id.clone(),
                        source: attachment.source.clone(),
                        path: shown.clone(),
                        name: attachment.name.clone(),
                        pixels: attachment.pixels,
                        open: attachment.open,
                        at: (0.0, 0.0),
                    };
                    // At the release, and only when the press did not
                    // travel: holding the right button and dragging
                    // scrolls the list.
                    let picture = picture
                        .debug_selector(|| format!("picture-{}-{n}", row.id))
                        .on_mouse_up(
                            gpui::MouseButton::Right,
                            cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                                if !this.drag.clicked() {
                                    return;
                                }
                                let at = (f32::from(event.position.x), f32::from(event.position.y));
                                this.open_picture_menu(PictureMenu { at, ..menu.clone() }, cx);
                                // The message's own menu stays shut.
                                this.drag.spent();
                            }),
                        );
                    return picture.on_click(view).into_any_element();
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
                    // Saves the file to a place the user chooses. The row
                    // itself opens it or shows it in its folder.
                    .child({
                        let (source, tip) = (
                            attachment.source.clone(),
                            download::save_tip(&attachment.name),
                        );
                        div()
                            .id(gpui::SharedString::from(format!("save-{}-{n}", row.id)))
                            .flex_none()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .text_color(color(t.text_dim))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                            .debug_selector(|| format!("save-{}-{n}", row.id))
                            .child(download::SAVE_GLYPH)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.save_attachment(&source, cx);
                                cx.stop_propagation();
                            }))
                    })
                    .on_click(open)
                    .into_any_element()
            })
            .collect();

        let reactions =
            (!row.reactions.is_empty()).then(|| {
                div().flex().flex_wrap().gap_1().pt_1().children(
                    row.reactions.iter().enumerate().map(|(n, chip)| {
                        let (id, key) = (row.id.clone(), chip.key.clone());
                        div()
                            .id(gpui::SharedString::from(format!("chip-{}-{n}", row.id)))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !key.is_empty() {
                                    this.store.update(cx, |store, cx| {
                                        store.toggle_reaction(&id, &key, cx)
                                    });
                                }
                            }))
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(999.))
                            .border_1()
                            .text_size(px(t.scaled(11.5)))
                            .text_color(color(t.text))
                            .bg(color(if chip.mine { t.accent_soft } else { t.bg_hover }))
                            .border_color(color(if chip.mine { t.accent } else { t.border }))
                            .child(chip.label.clone())
                    }),
                )
            });

        let bubble: AnyElement = if let Body::Collapsed(summary) = &row.body {
            let folded = row.id.clone();
            div()
                .id(gpui::SharedString::from(format!("folded-{}", row.id)))
                .cursor_pointer()
                .tooltip(|window, cx| Tooltip::new(SHOW_TIP).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.show_message(&folded, cx)))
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
                                .child(if row.starred {
                                    format!("{} {}", crate::model::stars::GLYPH, row.time)
                                } else {
                                    row.time.clone()
                                }),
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
                        MetaBit::Failed { retry } => {
                            let link = |name: &'static str, label: &'static str| {
                                let id = row.id.clone();
                                div()
                                    .id(gpui::SharedString::from(format!("{name}-{}", row.id)))
                                    .debug_selector(move || format!("{name}-{id}"))
                                    .cursor_pointer()
                                    .text_color(color(t.accent))
                                    .hover(|style| style.underline())
                                    .child(label)
                            };
                            let (again, away) = (row.id.clone(), row.id.clone());
                            div()
                                .flex()
                                .gap(px(8.))
                                .children(retry.then(|| {
                                    link("retry-send", RETRY_LABEL).on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.store.update(cx, |store, cx| {
                                                store.retry_send(&again, cx)
                                            });
                                        },
                                    ))
                                }))
                                .child(link("discard-send", DISCARD_LABEL).on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.store.update(cx, |store, cx| {
                                            store.discard_failed(&away, cx)
                                        });
                                    },
                                )))
                                .into_any_element()
                        }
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
                let target = reply.message_id.clone();
                div()
                    .id(gpui::SharedString::from(format!("quote-{}", row.id)))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| this.open_quote(&target, cx)))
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
            .child({
                let frame = div()
                    .debug_selector(|| format!("bubble-{}", row.id))
                    .min_w_0()
                    .max_w_full()
                    .rounded(px(19.))
                    .border_1()
                    .border_color(gpui::transparent_black());
                match mark {
                    Mark::None => frame,
                    Mark::Editing => frame.border_color(color(t.accent)),
                    Mark::NotEditable => frame.border_dashed().border_color(color(t.text_faint)),
                }
                .child(bubble)
            })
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
            .pb(px(t.dense(5., 1.)))
            // A message that was jumped to is lit across its row.
            .when(self.store.read(cx).lit() == Some(row.id.as_str()), |line| {
                line.bg(color(t.accent_soft))
            });
        // While messages are picked, each row has a box to tick, and a
        // picked one is tinted.
        if let Some(picked) = self.picked.as_deref() {
            let on = picked.contains(&row.id);
            let id = row.id.clone();
            line = line.when(on, |line| line.bg(color(t.accent_soft))).child(
                div()
                    .id(gpui::SharedString::from(format!("pick-{}", row.id)))
                    .debug_selector({
                        let id = row.id.clone();
                        move || format!("pick-{id}")
                    })
                    .flex_none()
                    .size(px(t.scaled(18.)))
                    .mb(px(6.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(color(if on { t.accent } else { t.border }))
                    .bg(color(if on { t.accent } else { t.bg_elev_2 }))
                    .text_color(gpui::white())
                    .text_size(px(t.scaled(12.)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(if on { "\u{2713}" } else { "" })
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(&id, cx))),
            );
        }
        if out {
            line = line.justify_end();
        } else if row.first_of_run {
            let picture = avatar(&row.initials, row.hue, None, 28.0);
            line = match &row.network {
                Some(network) => line.child(
                    div().relative().flex_none().child(picture).child(
                        div()
                            .absolute()
                            .left(px(-2.))
                            .bottom(px(-2.))
                            .debug_selector({
                                let id = row.id.clone();
                                move || format!("msg-net-badge-{id}")
                            })
                            .child(crate::ui::network_badge::network_badge(
                                gpui::SharedString::from(format!("msg-net-{}", row.id)).into(),
                                &network.name,
                                &network.abbr,
                                &network.color,
                                9.0,
                                cx,
                            )),
                    ),
                ),
                None => line.child(picture),
            };
        } else {
            line = line.child(div().w(px(28.)).flex_none());
        }
        // The buttons beside the bubble. They are not drawn until the
        // pointer is on the row, and take no clicks until then: one of
        // them deletes.
        let folded = matches!(row.body, Body::Collapsed(_));
        let buttons = div()
            .flex()
            .flex_none()
            .gap(px(1.))
            .self_center()
            .invisible()
            .group_hover("msg-row", |style| style.visible())
            .children(hover_buttons(folded).into_iter().map(|button| {
                let id = row.id.clone();
                div()
                    .id(gpui::SharedString::from(format!(
                        "hover-{:?}-{}",
                        button.action, row.id
                    )))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(t.scaled(24.)))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(t.scaled(12.5)))
                    .text_color(color(t.text_dim))
                    .hover(|style| style.bg(color(t.bg_hover)))
                    .tooltip(move |window, cx| Tooltip::new(button.tip).build(window, cx))
                    .debug_selector(|| format!("hover-{:?}-{}", button.action, row.id))
                    .child(button.glyph)
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        let at = event.position();
                        this.hover(button.action, &id, (f32::from(at.x), f32::from(at.y)), cx);
                        cx.stop_propagation();
                    }))
            }));
        let id = row.id.clone();
        let line = if out {
            line.child(buttons).child(column)
        } else {
            line.child(column).child(buttons)
        };
        line.group("msg-row")
            .debug_selector(|| format!("row-{}", row.id))
            .on_mouse_up(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                    if !this.drag.clicked() {
                        return;
                    }
                    let at = (f32::from(event.position.x), f32::from(event.position.y));
                    this.open_menu(&id, at, cx);
                }),
            )
            .into_any_element()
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.watch_top(cx);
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
            let network = self
                .session
                .read(cx)
                .state()
                .network_meta(chat.network.as_deref(), chat.account_id.as_deref());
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
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(avatar(&initials(&label), hue_for(&seed), picture, 38.0))
                        // Which network the chat is on.
                        .child(
                            div()
                                .absolute()
                                .left(px(-2.))
                                .bottom(px(-2.))
                                .debug_selector(|| "thread-net-badge".to_owned())
                                .child(crate::ui::network_badge::network_badge(
                                    "thread-net-badge".into(),
                                    &network.name,
                                    &network.abbr,
                                    &network.color,
                                    12.0,
                                    cx,
                                )),
                        ),
                )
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
                .children({
                    let session = self.session.read(cx);
                    let state = session.state();
                    let buttons = [
                        (
                            "members",
                            HeaderButton {
                                glyph: crate::model::participants::MEMBERS_GLYPH,
                                tip: crate::model::participants::MEMBERS_TIP,
                                on: false,
                            },
                        ),
                        (
                            "refresh",
                            crate::model::chat_actions::refresh_button(
                                session.chat_syncing(&chat.id)
                                    || self.store.read(cx).refreshing(&chat.id),
                            ),
                        ),
                        ("mute", mute_button(chat.is_muted)),
                        ("pin", pin_button(state.is_pinned(chat))),
                        ("archive", archive_button(state.is_archived(chat))),
                        (
                            "unread",
                            HeaderButton {
                                glyph: "\u{25CF}",
                                tip: UNREAD_TIP,
                                on: false,
                            },
                        ),
                        (
                            "search",
                            HeaderButton {
                                glyph: "\u{2315}",
                                tip: thread_search::OPEN_TIP,
                                on: self.search.read(cx).is_open(),
                            },
                        ),
                    ];
                    let archived = state.is_archived(chat);
                    let buttons: Vec<_> = buttons
                        .into_iter()
                        .map(|(what, button)| {
                            let id = chat.id.clone();
                            div()
                                .id(what)
                                .flex_none()
                                .px(px(7.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(t.scaled(14.)))
                                .text_color(color(if button.on { t.accent } else { t.text_dim }))
                                .when(button.on, |this| this.bg(color(t.accent_soft)))
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .tooltip(move |window, cx| {
                                    Tooltip::new(button.tip).build(window, cx)
                                })
                                .debug_selector(move || format!("header-{what}"))
                                .child(button.glyph)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if what == "members" {
                                        this.session.update(cx, |session, cx| {
                                            session.open_members(&id, cx)
                                        });
                                        return;
                                    }
                                    if what == "search" {
                                        this.open_search(window, cx);
                                        return;
                                    }
                                    if what == "refresh" {
                                        this.store.update(cx, |store, cx| store.refresh_chat(cx));
                                        return;
                                    }
                                    this.session.update(cx, |session, cx| match what {
                                        "mute" => session.toggle_mute(&id, cx),
                                        "pin" => session.toggle_pin(&id, cx),
                                        "archive" => session.set_archived(&id, !archived, cx),
                                        _ => session.mark_unread(&id, cx),
                                    });
                                }))
                        })
                        .collect();
                    buttons
                })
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

        let search_row = self
            .search_input
            .clone()
            .filter(|_| chat.is_some())
            .map(|input| {
                let small = |id: &'static str, glyph: &'static str, tip: &'static str| {
                    div()
                        .id(id)
                        .flex_none()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .text_size(px(t.scaled(11.)))
                        .text_color(color(t.text_dim))
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                        .child(glyph)
                };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .px(px(14.))
                    .py(px(7.))
                    .bg(color(t.bg_elev))
                    .border_b_1()
                    .border_color(color(t.border_soft))
                    // Enter is taken here, once for each press.
                    .capture_action(cx.listener(|this, enter: &InputEnter, _, cx| {
                        this.search_enter(enter.shift, cx);
                        cx.stop_propagation();
                    }))
                    .child(div().flex_1().min_w_0().child(Input::new(&input)))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(t.scaled(12.5)))
                            .text_color(color(t.text_dim))
                            .child(self.search.read(cx).count_text()),
                    )
                    .child(
                        small(
                            "thread-search-prev",
                            "\u{25B2}",
                            thread_search::PREVIOUS_TIP,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.search.update(cx, |search, cx| search.step(true, cx));
                        })),
                    )
                    .child(
                        small("thread-search-next", "\u{25BC}", thread_search::NEXT_TIP).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.search.update(cx, |search, cx| search.step(false, cx));
                            }),
                        ),
                    )
                    .child(
                        small("thread-search-close", "\u{2715}", thread_search::CLOSE_TIP)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.close_search(window, cx)),
                            ),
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
            (ThreadStatus::Failed, true) => note(FAILED_TEXT),
            (ThreadStatus::Empty, _) => div().flex_1().into_any_element(),
            (ThreadStatus::Ready, true) => note(EMPTY_TEXT),
            (ThreadStatus::Ready | ThreadStatus::Failed, false) => {
                // The selection is told the chat as it stands now, and how
                // to read a message's lines when they are copied.
                // The rows are gone over only when they have changed.
                let rows_as_of = (
                    self.store.read(cx).chat_id().map(str::to_owned),
                    self.store.read(cx).rebuilds(),
                );
                let order: Option<Vec<(String, usize)>> =
                    (self.selection_rows.as_ref() != Some(&rows_as_of)).then(|| {
                        self.store
                            .read(cx)
                            .items()
                            .iter()
                            .enumerate()
                            .filter_map(|(index, item)| match item {
                                ThreadItem::Message(row) => Some((row.id.clone(), index)),
                                ThreadItem::Day(_) => None,
                            })
                            .collect()
                    });
                self.selection_rows = Some(rows_as_of);
                let store = self.store.clone();
                self.selection.begin(
                    order
                        .as_ref()
                        .map(|order| order.iter().map(|(id, index)| (id.as_str(), *index))),
                    move |index, cx| match store.read(cx).items().get(index)? {
                        ThreadItem::Message(row) => match &row.body {
                            Body::Text(text) | Body::TextWithMissing(text) => Some(
                                rich_text::lines(text)
                                    .iter()
                                    .map(|line| line.text())
                                    .collect(),
                            ),
                            _ => None,
                        },
                        ThreadItem::Day(_) => None,
                    },
                    window,
                    cx,
                );
                crate::ui::scroll::frame(
                    "thread-list-frame",
                    &self.list,
                    &self.drag,
                    // The space above the first row and under the last is part
                    // of those rows. As padding of the list it is counted by
                    // gpui and not by the scroll bar, and the two then disagree
                    // about where the end is.
                    list(
                        self.list.clone(),
                        cx.processor(|this, ix: usize, _, cx| {
                            let last = this.store.read(cx).items().len().saturating_sub(1);
                            div()
                                .when(ix == 0, |row| row.pt(px(10.)))
                                .when(ix == last, |row| row.pb(px(10.)))
                                .child(this.render_item(ix, cx))
                                .into_any_element()
                        }),
                    )
                    .flex_1(),
                    cx,
                )
                .child(self.selection.finish())
                .children((!self.at_newest()).then(|| {
                    // Over the list's lower right corner while the newest
                    // message is out of view.
                    let unseen = self.unseen(cx);
                    div()
                        .id("jump-newest")
                        .debug_selector(|| "jump-newest".to_owned())
                        .absolute()
                        .right(px(22.))
                        .bottom(px(12.))
                        .flex()
                        .items_center()
                        .gap_1()
                        .h(px(t.scaled(30.)))
                        .min_w(px(t.scaled(30.)))
                        .px(px(9.))
                        .justify_center()
                        .rounded_full()
                        .bg(color(t.bg_elev))
                        .border_1()
                        .border_color(color(t.border))
                        .shadow_md()
                        .cursor_pointer()
                        .text_size(px(t.scaled(13.)))
                        .text_color(color(t.text))
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .child("\u{2193}")
                        .children((unseen > 0).then(|| {
                            div()
                                .px(px(5.))
                                .rounded_full()
                                .bg(color(t.accent))
                                .text_color(gpui::white())
                                .text_size(px(t.scaled(11.)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(unseen_label(unseen))
                        }))
                        .tooltip(|window, cx| Tooltip::new(JUMP_TIP).build(window, cx))
                        .on_click(cx.listener(|this, _, _, cx| this.go_to_newest(cx)))
                }))
                .into_any_element()
            }
        };

        let drop_tint = color(t.accent_soft);
        // What went wrong with the last attachment that was clicked.
        let problem = self.avatars.read(cx).problem().map(str::to_owned);
        let notice = self.store.read(cx).notice().cloned();
        let open = self.store.read(cx).chat_id().is_some();
        let editing = self.store.read(cx).editing().cloned();
        let reply = self.store.read(cx).reply_to().cloned();
        // The line over the box that says what the box is for right now.
        let pending = editing
            .as_ref()
            .map(|editing| (editing.banner.clone(), CANCEL_EDIT_TIP))
            .or_else(|| reply.map(|reply| (reply.preview, CANCEL_REPLY_TIP)));
        let pending_bar = pending.filter(|_| open).map(|(text, _tip)| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .px(px(14.))
                .py(px(6.))
                .bg(color(t.bg_elev))
                .border_t_1()
                .border_color(color(t.border_soft))
                .text_size(px(t.scaled(12.5)))
                .text_color(color(t.text_dim))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .border_l_2()
                        .border_color(color(t.accent))
                        .pl(px(9.))
                        .child(text),
                )
                .child(
                    div()
                        .id("cancel-pending")
                        .px(px(6.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .hover(|style| style.bg(color(t.bg_hover)))
                        .child("\u{2715}")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.cancel_pending(window, cx)),
                        ),
                )
        });
        let popup = self.popup.clone().and_then(|popup| {
            let store = self.store.read(cx);
            let (chat, message) = (store.chat(cx)?, store.message(&popup.message_id, cx)?);
            let panel = div()
                .p(px(5.))
                .rounded(px(8.))
                .bg(color(t.bg_elev))
                .border_1()
                .border_color(color(t.border))
                .text_color(color(t.text))
                .text_size(px(t.scaled(13.)))
                .occlude()
                // Text selected in the messages stays selected while the
                // menu is used: two of its entries are about it.
                .keep_text_selection("message-menu-panel")
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_popup(cx)));
            let panel = if popup.picker {
                let favourites = self.session.read(cx).favorite_reactions();
                panel
                    .w(px(t.scaled(196.)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .children(EMOJI.iter().enumerate().map(|(n, emoji)| {
                                // A favourite shows the number of its key.
                                let number =
                                    crate::model::quick_reactions::number_of(&favourites, emoji);
                                div()
                                    .id(("emoji", n))
                                    .debug_selector(move || format!("reaction-emoji-{n}"))
                                    .relative()
                                    .size(px(t.scaled(46.)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .text_size(px(t.scaled(20.)))
                                    .hover(|style| style.bg(color(t.bg_hover)))
                                    .child(*emoji)
                                    .children(number.map(|number| {
                                        div()
                                            .absolute()
                                            .right(px(3.))
                                            .bottom(px(1.))
                                            .text_size(px(t.scaled(10.)))
                                            .text_color(color(t.accent))
                                            .child(number.to_string())
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.pick_reaction(emoji, cx)
                                    }))
                                    // The right button makes it a
                                    // favourite, or takes it off.
                                    .on_mouse_down(
                                        gpui::MouseButton::Right,
                                        cx.listener(move |this, _, _, cx| {
                                            this.session.update(cx, |session, cx| {
                                                session.toggle_favorite_reaction(emoji, cx)
                                            });
                                            cx.notify();
                                        }),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .pb(px(4.))
                            .text_size(px(t.scaled(11.)))
                            .text_color(color(t.text_dim))
                            .child(crate::model::quick_reactions::HINT),
                    )
            } else {
                let now = chrono::Utc::now().timestamp_millis();
                panel.min_w(px(t.scaled(190.))).children(
                    menu_items(&chat, &message, now)
                        .into_iter()
                        .chain([Item {
                            label: crate::model::picked::MENU_LABEL.to_owned(),
                            action: Action::Pick,
                            danger: false,
                        }])
                        .chain([crate::model::message_menu::star_item(
                            self.session.read(cx).state().is_starred(&message.id),
                        )])
                        .chain(crate::model::message_menu::reminder_items(
                            crate::model::reminders::has(
                                &self.session.read(cx).reminders(),
                                &message.id,
                            ),
                        ))
                        .chain(self.selection_entries())
                        .enumerate()
                        .map(|(n, item)| {
                            let name = match item.action {
                                Action::SelectAll => "message-menu-select-all",
                                Action::CopyWithNames => "message-menu-copy-with-names",
                                _ => "message-menu-entry",
                            };
                            div()
                                .id(("message-menu", n))
                                .debug_selector(move || name.to_owned())
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .text_color(color(if item.danger { t.danger } else { t.text }))
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(item.label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose(item.action, window, cx)
                                }))
                        }),
                )
            };
            Some(
                gpui::deferred(
                    gpui::anchored()
                        .position(gpui::point(px(popup.at.0), px(popup.at.1)))
                        .snap_to_window_with_margin(px(8.))
                        .child(panel),
                )
                .with_priority(1),
            )
        });
        let picture_popup = self.picture_menu.clone().map(|menu| {
            let panel = div()
                .p(px(5.))
                .rounded(px(8.))
                .bg(color(t.bg_elev))
                .border_1()
                .border_color(color(t.border))
                .text_color(color(t.text))
                .text_size(px(t.scaled(13.)))
                .min_w(px(t.scaled(190.)))
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_popup(cx)))
                .children(
                    picture_menu::items(self.animation(&menu.path, cx))
                        .into_iter()
                        .enumerate()
                        .map(|(n, (label, action))| {
                            div()
                                .id(("picture-menu", n))
                                .px(px(10.))
                                .py(px(5.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .debug_selector(move || format!("picture-menu-{n}"))
                                .child(label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose_picture(action, window, cx)
                                }))
                        }),
                );
            gpui::deferred(
                gpui::anchored()
                    .position(gpui::point(px(menu.at.0), px(menu.at.1)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .with_priority(1)
        });
        let asking = self.asking_delete.is_some().then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.5))
                .occlude()
                .child(
                    div()
                        .w(px(t.scaled(380.)))
                        .max_w(gpui::relative(0.9))
                        .p(px(18.))
                        .rounded(px(t.radius_lg))
                        .bg(color(t.bg_elev))
                        .border_1()
                        .border_color(color(t.border))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_size(px(t.scaled(16.)))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(DELETE_TITLE),
                        )
                        .child(div().text_color(color(t.text_dim)).child(DELETE_TEXT))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .pt(px(6.))
                                .child(
                                    button("delete-cancel", "Cancel", Kind::Ghost, false, &t)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.answer_delete(false, cx)
                                        })),
                                )
                                .child(
                                    button(
                                        "delete-confirm",
                                        DELETE_CONFIRM,
                                        Kind::Primary,
                                        false,
                                        &t,
                                    )
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.confirm_delete_click(cx)),
                                    ),
                                ),
                        ),
                )
        });
        let waiting = self.store.read(cx).attachments().to_vec();
        let uploading = self.store.read(cx).uploading();
        let chips = (open && (!waiting.is_empty() || uploading > 0)).then(|| {
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .px(px(14.))
                .pt(px(8.))
                .bg(color(t.bg_elev))
                .border_t_1()
                .border_color(color(t.border_soft))
                .children(waiting.iter().enumerate().map(|(n, attachment)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .max_w_full()
                        .pl(px(10.))
                        .pr(px(4.))
                        .py(px(3.))
                        .rounded(px(999.))
                        .bg(color(t.bg_hover))
                        .border_1()
                        .border_color(color(t.border))
                        .text_size(px(t.scaled(12.5)))
                        // A picture is shown small before its name.
                        .children(self.store.read(cx).preview(&attachment.upload_id).map(
                            |preview| {
                                let id = attachment.upload_id.clone();
                                div()
                                    .debug_selector(move || format!("chip-picture-{id}"))
                                    .flex_none()
                                    .size(px(t.scaled(28.)))
                                    .child(crate::ui::gif::still(preview.clone(), 5.))
                            },
                        ))
                        .child(div().min_w_0().truncate().child(attachment.chip()))
                        .child(
                            div()
                                .id(("remove-attachment", n))
                                .flex_none()
                                .px(px(5.))
                                .rounded(px(999.))
                                .cursor_pointer()
                                .text_color(color(t.text_dim))
                                .hover(|style| style.bg(color(t.bg_elev_2)))
                                .child("\u{2715}")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.store
                                        .update(cx, |store, cx| store.remove_attachment(n, cx));
                                })),
                        )
                }))
                .children((uploading > 0).then(|| {
                    div()
                        .px(px(10.))
                        .py(px(3.))
                        .rounded(px(999.))
                        .border_1()
                        .border_color(color(t.border))
                        .text_size(px(t.scaled(12.5)))
                        .text_color(color(t.text_dim))
                        .child(UPLOADING_CHIP)
                }))
        });
        // A small button beside the message box. A press does not take
        // the keyboard out of the box.
        let tool = |name: &'static str, glyph: &'static str, tip: &'static str| {
            div()
                .id(name)
                .debug_selector(move || format!("composer-{name}"))
                .flex_none()
                .px(px(8.))
                .py(px(6.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_size(px(t.scaled(16.)))
                .text_color(color(t.text_dim))
                .hover(|style| style.bg(color(t.bg_hover)))
                .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                    window.prevent_default()
                })
                .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                .child(glyph)
        };
        // The emoji that can be put in the box, above their button.
        let covered = self.session.read(cx).covered();
        let emoji_picker = (self.emoji_open && !covered).then(|| {
            gpui::deferred(
                div()
                    .absolute()
                    .bottom_full()
                    .right_0()
                    .mb(px(6.))
                    .w(px(t.scaled(196.)))
                    .p(px(4.))
                    .rounded(px(8.))
                    .bg(color(t.bg_elev))
                    .border_1()
                    .border_color(color(t.border))
                    .occlude()
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        // On the button the press is the button's: it
                        // closes the picker itself.
                        if !this.emoji_button_hovered {
                            this.close_emoji(cx);
                        }
                    }))
                    .flex()
                    .flex_wrap()
                    .children(EMOJI.iter().enumerate().map(|(n, emoji)| {
                        div()
                            .id(("composer-emoji", n))
                            .debug_selector(move || format!("composer-emoji-{n}"))
                            .size(px(t.scaled(46.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_size(px(t.scaled(20.)))
                            .hover(|style| style.bg(color(t.bg_hover)))
                            .child(*emoji)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.insert_emoji(emoji, window, cx)
                            }))
                    })),
            )
            .with_priority(1)
        });
        // The times a text can be set to be sent at, above their button.
        let later_menu = (self.later_open && !covered).then(|| {
            gpui::deferred(
                div()
                    .absolute()
                    .bottom_full()
                    .right_0()
                    .mb(px(6.))
                    .w(px(t.scaled(210.)))
                    .p(px(4.))
                    .rounded(px(8.))
                    .bg(color(t.bg_elev))
                    .border_1()
                    .border_color(color(t.border))
                    .occlude()
                    .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        if !this.later_button_hovered && std::mem::take(&mut this.later_open) {
                            cx.notify();
                        }
                    }))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(4.))
                            .text_size(px(t.scaled(11.5)))
                            .text_color(color(t.text_dim))
                            .child("Send what is in the box"),
                    )
                    .children(crate::model::reminders::When::ALL.iter().enumerate().map(
                        |(n, when)| {
                            let when = *when;
                            div()
                                .id(("send-later", n))
                                .debug_selector(move || format!("send-later-{n}"))
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_size(px(t.scaled(13.)))
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(when.short())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.send_later(when, window, cx)
                                }))
                        },
                    )),
            )
            .with_priority(1)
        });
        // The messages of this chat that wait to be sent, above the box.
        let waiting: Vec<_> = self
            .store
            .read(cx)
            .chat(cx)
            .map(|chat| {
                crate::model::send_later::of_chat(&self.session.read(cx).scheduled(), &chat.id)
            })
            .unwrap_or_default();
        let waiting_bar =
            (!waiting.is_empty()).then(|| {
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .px(px(14.))
                    .py(px(4.))
                    .bg(color(t.bg_elev))
                    .border_t_1()
                    .border_color(color(t.border_soft))
                    .debug_selector(|| "send-later-waiting".to_owned())
                    .children(waiting.into_iter().enumerate().map(|(n, one)| {
                        let small = |id: (&'static str, usize), label: &'static str| {
                            div()
                                .id(id)
                                .flex_none()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .text_color(color(t.accent))
                                .hover(|style| style.bg(color(t.bg_hover)))
                                .child(label)
                        };
                        let (send_id, drop_id) = (one.id.clone(), one.id.clone());
                        let sending = self.session.read(cx).is_sending_later(&one.id);
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .py(px(2.))
                            .text_size(px(t.scaled(12.5)))
                            .text_color(color(if one.held && !sending {
                                t.danger
                            } else {
                                t.text_dim
                            }))
                            .child(div().flex_1().min_w_0().truncate().child(if sending {
                                crate::model::send_later::sending_text(&one)
                            } else {
                                crate::model::send_later::waiting_text(&one, &chrono::Local)
                            }))
                            .child(
                                small(("later-now", n), crate::model::send_later::SEND_NOW)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.session.update(cx, |session, cx| {
                                            session.send_scheduled_now(&send_id, cx)
                                        });
                                    })),
                            )
                            .child(
                                small(("later-drop", n), crate::model::send_later::DISCARD)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.session.update(cx, |session, cx| {
                                            session.discard_scheduled(&drop_id, cx)
                                        });
                                    })),
                            )
                    }))
            });
        // What can be done with the picked messages, above the box.
        let picked_bar = self.picked.as_ref().map(|picked| {
            let count = picked.len();
            let act = |id: &'static str, label: &'static str, off: bool| {
                let act = div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .flex_none()
                    .px(px(10.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .text_color(color(if off { t.text_faint } else { t.accent }))
                    .child(label);
                if off {
                    act
                } else {
                    act.cursor_pointer()
                        .hover(|style| style.bg(color(t.bg_hover)))
                }
            };
            let none = count == 0;
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .py(px(6.))
                .bg(color(t.bg_elev))
                .border_t_1()
                .border_color(color(t.border_soft))
                .text_size(px(t.scaled(12.5)))
                .debug_selector(|| "picked-bar".to_owned())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(color(t.text_dim))
                        .child(crate::model::picked::count_text(count)),
                )
                .child(
                    act("picked-copy", crate::model::picked::COPY, none)
                        .on_click(cx.listener(|this, _, _, cx| this.copy_picked(cx))),
                )
                .child(
                    act("picked-forward", crate::model::picked::FORWARD, none)
                        .on_click(cx.listener(|this, _, _, cx| this.forward_picked(cx))),
                )
                .child(
                    act("picked-export", crate::model::picked::EXPORT, none)
                        .on_click(cx.listener(|this, _, _, cx| this.export_picked(cx))),
                )
                .child(
                    act("picked-cancel", crate::model::picked::CANCEL, false)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_picking(cx))),
                )
        });
        let send_tip = if editing.is_some() {
            crate::model::composer::SAVE_TIP
        } else {
            crate::model::composer::SEND_TIP
        };
        let composer = open.then(|| {
            div()
                .flex_none()
                .flex()
                .items_end()
                .gap(px(8.))
                .px(px(14.))
                .py(px(10.))
                .bg(color(t.bg_elev))
                .border_t_1()
                .border_color(color(t.border_soft))
                // An edit changes text only: no attaching during one.
                .children(editing.is_none().then(|| {
                    tool("attach", "\u{1F4CE}", crate::model::composer::ATTACH_TIP)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx)))
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(t.scaled(14.)))
                        .child(Textarea::new(&self.composer)),
                )
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            tool("emoji", "\u{1F642}", crate::model::composer::EMOJI_TIP)
                                .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                                    this.emoji_button_hovered = *hovered;
                                }))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_emoji(cx))),
                        )
                        .children(emoji_picker),
                )
                .children(editing.is_none().then(|| {
                    tool(
                        "attach-image",
                        "\u{1F5BC}",
                        crate::model::composer::ATTACH_IMAGE_TIP,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx)))
                }))
                .child(
                    button(
                        "send",
                        if editing.is_some() {
                            SAVE_LABEL
                        } else {
                            SEND_LABEL
                        },
                        Kind::Primary,
                        false,
                        &t,
                    )
                    .tooltip(move |window, cx| Tooltip::new(send_tip).build(window, cx))
                    .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                )
                // A new message can be set to go out later. Not an edit.
                .children(editing.is_none().then(|| {
                    div()
                        .relative()
                        .flex_none()
                        .child(
                            tool(
                                "send-later",
                                crate::model::send_later::GLYPH,
                                crate::model::send_later::MENU_TIP,
                            )
                            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                                this.later_button_hovered = *hovered;
                            }))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_later(cx))),
                        )
                        .children(later_menu)
                }))
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(color(t.bg))
            .text_color(color(t.text))
            .track_focus(&self.focus)
            .relative()
            // A picture or files on the clipboard are attached. Text is
            // left for the box to paste.
            // Up and Down in an empty or untouched box open and step an
            // edit. Otherwise they are the caret's.
            // Tab types nothing into a message. The keyboard stays in the
            // box: the buttons beside it cannot take it, and the next stop
            // would be the divider. The search box keeps its own Tab.
            .capture_action(cx.listener(
                |this, _: &gpui_component::input::IndentInline, window, cx| {
                    if !this.search_box_focused(window, cx) {
                        cx.stop_propagation();
                    }
                },
            ))
            .capture_action(cx.listener(
                |this, _: &gpui_component::input::OutdentInline, window, cx| {
                    if !this.search_box_focused(window, cx) {
                        cx.stop_propagation();
                    }
                },
            ))
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.arrow_key(true, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                if this.arrow_key(false, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &Paste, window, cx| {
                // In the search box a paste is the box's own.
                if this.search_box_focused(window, cx) {
                    return;
                }
                if this.paste(cx) {
                    cx.stop_propagation();
                }
            }))
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_tint))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| {
                this.drop_paths(files.paths().to_vec(), cx);
            }))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                // Any key closes the emoji picker. Escape is left to the
                // handler below, which then keeps the chat open.
                if event.keystroke.key != "escape" {
                    this.close_emoji(cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                // Ctrl+V with the focus on the thread and not in the box.
                // In the box the key is the box's own paste, caught above.
                let keys = &event.keystroke;
                let main = if cfg!(target_os = "macos") {
                    keys.modifiers.platform && !keys.modifiers.control
                } else {
                    keys.modifiers.control && !keys.modifiers.platform
                };
                if keys.key == "v" && main && !keys.modifiers.alt && !keys.modifiers.shift {
                    this.paste_key(window, cx);
                    cx.stop_propagation();
                    return;
                }
                // Escape closes what this view has open before it reaches
                // the window, which would close the chat.
                if event.keystroke.key == "escape" && this.escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .children(header)
            .children(search_row)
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
            .children(notice.map(|notice| {
                div()
                    .id("thread-notice")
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
                    .text_color(color(if notice.error { t.danger } else { t.text_dim }))
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(notice.text))
                    .child("\u{2715}")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.store.update(cx, |store, cx| store.clear_notice(cx));
                    }))
            }))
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
            .children(pending_bar)
            .children(chips)
            .children(waiting_bar)
            .children(picked_bar)
            .children(composer)
            .children(popup)
            .children(picture_popup)
            .children(asking)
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

    fn view_on(
        chat: &str,
        cx: &mut TestAppContext,
    ) -> (
        crate::store::testing::Fixture,
        Entity<Session>,
        Entity<ThreadStore>,
        gpui::WindowHandle<ThreadView>,
    ) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        thread.update(cx, |t, cx| t.open(chat, cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        (f, session, thread, window)
    }

    fn pending_texts(
        session: &Entity<Session>,
        chat: &str,
        cx: &mut TestAppContext,
    ) -> Vec<String> {
        session.read_with(cx, |s, _| {
            s.state()
                .messages(chat)
                .iter()
                .filter(|m| m.id.starts_with("~txn:") || m.id.starts_with("sent-"))
                .map(|m| m.text.clone().unwrap_or_default())
                .collect()
        })
    }

    #[gpui::test]
    fn sending_takes_the_text_out_of_the_box(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_on("c1", cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("hello", window, cx);
                view.send(window, cx);
                assert_eq!(view.composer_text(cx), "");
            })
            .unwrap();
        assert_eq!(pending_texts(&session, "c1", cx), ["hello"]);
        // Nothing to send: nothing happens.
        window
            .update(cx, |view, window, cx| view.send(window, cx))
            .unwrap();
        assert_eq!(pending_texts(&session, "c1", cx).len(), 1);
    }

    #[gpui::test]
    fn enter_sends_by_the_setting_and_ctrl_enter_always(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_on("c1", cx);
        // The default: Enter sends, Shift+Enter does not.
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("one", window, cx);
                view.enter(true, false, window, cx);
                assert_eq!(view.composer_text(cx), "one");
                view.enter(false, false, window, cx);
                assert_eq!(view.composer_text(cx), "");
            })
            .unwrap();
        assert_eq!(pending_texts(&session, "c1", cx), ["one"]);
        session.update(cx, |s, cx| {
            let mut patch = serde_json::Map::new();
            patch.insert("sendOnEnter".into(), json!(false));
            s.save_settings(patch, cx);
        });
        until(cx, &session, |s| !s.settings().send_on_enter);
        cx.run_until_parked();
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("two", window, cx);
                view.enter(false, false, window, cx);
                assert_eq!(view.composer_text(cx), "two");
                view.enter(false, true, window, cx);
                assert_eq!(view.composer_text(cx), "");
            })
            .unwrap();
        assert_eq!(pending_texts(&session, "c1", cx).len(), 2);
    }

    #[gpui::test]
    fn a_refused_send_puts_the_text_back_unless_something_new_was_typed(cx: &mut TestAppContext) {
        let (f, _session, thread, window) = view_on("c1", cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("first", window, cx);
                view.send(window, cx);
            })
            .unwrap();
        until(cx, &thread, |t| t.notice().is_some());
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "first"
        );
        // Again, but this time something else is typed before the answer.
        f.fake.fail_next_send(500, json!({"message": "no"}));
        window
            .update(cx, |view, window, cx| {
                view.send(window, cx);
                view.set_composer_text("typing on", window, cx);
            })
            .unwrap();
        until(cx, &thread, |t| t.notice().is_some());
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "typing on"
        );
    }

    #[gpui::test]
    fn each_chat_keeps_what_was_typed_in_it(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_on("c1", cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("for the first chat", window, cx)
            })
            .unwrap();
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("for the second", window, cx)
            })
            .unwrap();
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "for the first chat"
        );
    }

    #[gpui::test]
    fn enter_does_not_send_while_settings_or_a_menu_is_open(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_on("c1", cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("half written", window, cx)
            })
            .unwrap();
        session.update(cx, |s, cx| s.open_settings(cx));
        window
            .update(cx, |view, window, cx| {
                view.enter(false, false, window, cx);
                view.send(window, cx);
                assert_eq!(view.composer_text(cx), "half written");
            })
            .unwrap();
        session.update(cx, |s, cx| {
            s.close_settings(cx);
            s.set_menu_open(true, cx);
        });
        window
            .update(cx, |view, window, cx| {
                view.enter(false, true, window, cx);
                assert_eq!(view.composer_text(cx), "half written");
            })
            .unwrap();
        assert!(pending_texts(&session, "c1", cx).is_empty());
        session.update(cx, |s, cx| s.set_menu_open(false, cx));
        window
            .update(cx, |view, window, cx| view.enter(false, false, window, cx))
            .unwrap();
        assert_eq!(pending_texts(&session, "c1", cx), ["half written"]);
    }

    #[gpui::test]
    fn failed_text_goes_back_to_the_chat_it_was_written_in(cx: &mut TestAppContext) {
        let (f, session, thread, window) = view_on("c1", cx);
        f.fake.fail_next_send(500, json!({"message": "no"}));
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("meant for c1", window, cx);
                view.send(window, cx);
            })
            .unwrap();
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &session, |s| {
            s.state()
                .messages("c1")
                .iter()
                .any(|m| bb_core::send_status::send_state(m) == SendState::Failed)
        });
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        // Not in the other chat's box.
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "meant for c1"
        );
    }

    /// The group chat open in a view, with one message of ours in it.
    fn view_with_own(
        cx: &mut TestAppContext,
    ) -> (
        crate::store::testing::Fixture,
        Entity<Session>,
        Entity<ThreadStore>,
        gpui::WindowHandle<ThreadView>,
    ) {
        let (f, session, thread) = opened_app(cx);
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "mine", "chatID": "c2", "isSender": true, "senderID": "me",
                "text": "Tom &amp; I are late", "sortKey": "9",
                "timestamp": (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339()}),
            ],
        );
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:mine")
        });
        cx.run_until_parked();
        (f, session, thread, window)
    }

    #[gpui::test]
    fn the_menu_replies_copies_and_opens_the_picker(cx: &mut TestAppContext) {
        let (f, session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("t0001", (40.0, 60.0), cx);
                assert_eq!(
                    view.popup(),
                    Some(&Popup {
                        message_id: "t0001".into(),
                        at: (40.0, 60.0),
                        picker: false
                    })
                );
                view.choose(Action::Reply, window, cx);
                assert_eq!(view.popup(), None);
            })
            .unwrap();
        assert_eq!(
            thread.read_with(cx, |t, _| t.reply_to().map(|r| r.message_id.clone())),
            Some("t0001".into())
        );
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::CopyText, window, cx);
                assert_eq!(view.popup(), None);
            })
            .unwrap();
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("Tom & I are late".into())
        );
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::CopyId, window, cx);
            })
            .unwrap();
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("mine".into())
        );
        // React swaps the menu for the picker, in the same place.
        window
            .update(cx, |view, window, cx| {
                view.open_menu("t0001", (40.0, 60.0), cx);
                view.choose(Action::React, window, cx);
                assert_eq!(
                    view.popup(),
                    Some(&Popup {
                        message_id: "t0001".into(),
                        at: (40.0, 60.0),
                        picker: true
                    })
                );
                view.pick_reaction("\u{1F44D}", cx);
                assert_eq!(view.popup(), None);
            })
            .unwrap();
        until(cx, &session, |s| {
            s.state()
                .messages("c2")
                .iter()
                .any(|m| m.id == "t0001" && !m.reactions.is_empty())
        });
        assert!(
            !f.fake
                .requests_to("/v1/chats/c2/messages/t0001/reactions")
                .is_empty()
        );
    }

    #[gpui::test]
    fn an_edit_goes_through_the_message_box(cx: &mut TestAppContext) {
        let (f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("half a thought", window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Edit, window, cx);
                assert_eq!(view.composer_text(cx), "Tom & I are late");
                // Send saves the edit; it does not send a message.
                view.set_composer_text("Tom & I are here", window, cx);
                view.send(window, cx);
            })
            .unwrap();
        until(cx, &thread, |t| t.editing().is_none());
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages/mine")
                .iter()
                .any(|r| r.method == "PUT")
        );
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages")
                .iter()
                .all(|r| r.method != "POST")
        );
        // Cancelling an edit empties the box too.
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Edit, window, cx);
                assert_eq!(view.composer_text(cx), "Tom & I are here");
                view.cancel_pending(window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        assert_eq!(thread.read_with(cx, |t, _| t.editing().cloned()), None);
    }

    #[gpui::test]
    fn an_edit_left_behind_is_not_kept_as_unsent_text(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Edit, window, cx);
            })
            .unwrap();
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        assert_eq!(
            window
                .read_with(cx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
    }

    #[gpui::test]
    fn unsent_text_does_not_outlive_a_sign_out(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        // Text waiting in another chat, and text in the box.
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("for the first chat", window, cx)
            })
            .unwrap();
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| t.status() == ThreadStatus::Ready);
        cx.run_until_parked();
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("half a thought", window, cx)
            })
            .unwrap();

        // The list of chats knows of the text left in the first chat.
        assert_eq!(
            session.read_with(cx, |s, _| s.state().local_draft("c1").map(str::to_owned)),
            Some("for the first chat".to_owned())
        );
        assert!(session.read_with(cx, |s, _| s.state().local_draft("c2").is_none()));
        session.update(cx, |s, cx| s.sign_out(cx));
        cx.run_until_parked();
        assert!(session.read_with(cx, |s, _| s.state().local_draft("c1").is_none()));
        window
            .read_with(cx, |view, cx| {
                assert_eq!(view.composer_text(cx), "");
                assert!(view.drafts.is_empty(), "{:?}", view.drafts);
            })
            .unwrap();
    }

    #[gpui::test]
    fn unsent_text_of_a_closed_chat_does_not_outlive_a_sign_out(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("half a thought", window, cx)
            })
            .unwrap();
        // The chat is closed first, so nothing is open at the sign-out.
        thread.update(cx, |t, cx| t.close(cx));
        cx.run_until_parked();
        window
            .read_with(cx, |view, _| assert_eq!(view.drafts.len(), 1))
            .unwrap();
        session.update(cx, |s, cx| s.sign_out(cx));
        cx.run_until_parked();
        window
            .read_with(cx, |view, _| {
                assert!(view.drafts.is_empty(), "{:?}", view.drafts)
            })
            .unwrap();
    }

    #[gpui::test]
    fn deleting_asks_first(cx: &mut TestAppContext) {
        let (f, session, _thread, window) = view_with_own(cx);
        let deletes = || {
            f.fake
                .requests_to("/v1/chats/c2/messages/mine")
                .iter()
                .filter(|r| r.method == "DELETE")
                .count()
        };
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::DeleteForEveryone, window, cx);
                assert_eq!(view.asking_delete(), Some("mine"));
                view.answer_delete(false, cx);
                assert_eq!(view.asking_delete(), None);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(deletes(), 0);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::DeleteForEveryone, window, cx);
                view.answer_delete(true, cx);
                assert_eq!(view.asking_delete(), None);
            })
            .unwrap();
        until(cx, &session, |s| {
            s.state().messages("c2").iter().all(|m| m.id != "mine")
        });
        assert_eq!(deletes(), 1);
    }

    #[gpui::test]
    fn escape_closes_one_thing_per_press(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                assert!(!view.escape(window, cx));
                view.open_menu("t0001", (1.0, 2.0), cx);
                view.choose(Action::Reply, window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::DeleteForEveryone, window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
                // The menu, then the question, then the reply.
                assert!(view.escape(window, cx));
                assert_eq!(view.popup(), None);
                assert_eq!(view.asking_delete(), Some("mine"));
                assert!(view.escape(window, cx));
                assert_eq!(view.asking_delete(), None);
            })
            .unwrap();
        assert!(thread.read_with(cx, |t, _| t.reply_to().is_some()));
        window
            .update(cx, |view, window, cx| {
                assert!(view.escape(window, cx));
                assert!(!view.escape(window, cx));
            })
            .unwrap();
        assert_eq!(thread.read_with(cx, |t, _| t.reply_to().cloned()), None);
    }

    #[gpui::test]
    fn nothing_is_sent_from_behind_the_menu_or_the_delete_question(cx: &mut TestAppContext) {
        let (f, _session, _thread, window) = view_with_own(cx);
        let posts = || {
            f.fake
                .requests_to("/v1/chats/c2/messages")
                .iter()
                .filter(|r| r.method == "POST")
                .count()
        };
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("half a thought", window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
                view.enter(false, false, window, cx);
                assert_eq!(view.composer_text(cx), "half a thought");
                view.choose(Action::DeleteForEveryone, window, cx);
                view.enter(false, false, window, cx);
                view.send(window, cx);
                assert_eq!(view.composer_text(cx), "half a thought");
                assert_eq!(view.asking_delete(), Some("mine"));
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(posts(), 0);
    }

    #[gpui::test]
    fn the_delete_button_does_not_count_at_once(cx: &mut TestAppContext) {
        let (f, session, _thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::DeleteForEveryone, window, cx);
                // The second click of a double click.
                view.confirm_delete_click(cx);
                assert_eq!(view.asking_delete(), Some("mine"));
            })
            .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(600));
        cx.run_until_parked();
        assert!(
            f.fake
                .requests_to("/v1/chats/c2/messages/mine")
                .iter()
                .all(|r| r.method != "DELETE")
        );
        window
            .update(cx, |view, _, cx| view.confirm_delete_click(cx))
            .unwrap();
        until(cx, &session, |s| {
            s.state().messages("c2").iter().all(|m| m.id != "mine")
        });
    }

    #[gpui::test]
    fn a_menu_or_question_about_a_message_that_is_gone_closes(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::DeleteForEveryone, window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
            })
            .unwrap();
        session.update(cx, |s, cx| s.state_mut(cx).remove_message("c2", "mine"));
        cx.run_until_parked();
        window
            .update(cx, |view, _, _| {
                assert_eq!(view.popup(), None);
                assert_eq!(view.asking_delete(), None);
            })
            .unwrap();
    }

    fn waiting(thread: &Entity<ThreadStore>, cx: &mut TestAppContext) -> Vec<(String, String)> {
        thread.read_with(cx, |t, _| {
            t.attachments()
                .iter()
                .map(|a| (a.file_name.clone(), a.mime_type.clone()))
                .collect()
        })
    }

    #[gpui::test]
    fn a_pasted_picture_is_attached_and_pasted_text_is_left_to_the_box(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_on("c1", cx);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("just words".into()));
        assert!(!window.update(cx, |view, _, cx| view.paste(cx)).unwrap());
        let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3, 4]);
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&png));
        assert!(window.update(cx, |view, _, cx| view.paste(cx)).unwrap());
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert_eq!(
            waiting(&thread, cx),
            [("pasted-image.png".to_owned(), "image/png".to_owned())]
        );
    }

    #[gpui::test]
    fn pasted_and_dropped_files_are_attached(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_on("c1", cx);
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.txt"), dir.path().join("b.pdf"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                vec![a.clone()].into(),
            ))],
        });
        assert!(window.update(cx, |view, _, cx| view.paste(cx)).unwrap());
        until(cx, &thread, |t| t.attachments().len() == 1);
        window
            .update(cx, |view, _, cx| view.drop_paths(vec![b], cx))
            .unwrap();
        until(cx, &thread, |t| t.attachments().len() == 2);
        let names: Vec<String> = waiting(&thread, cx)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["a.txt", "b.pdf"]);
        until(cx, &thread, |t| {
            t.notice().is_some_and(|n| n.text == "Attached 1 file")
        });
    }

    #[gpui::test]
    fn nothing_is_attached_while_an_edit_is_open(cx: &mut TestAppContext) {
        let (f, _session, thread, window) = view_with_own(cx);
        let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3, 4]);
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&png));
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Edit, window, cx);
                // An edit changes text only: nothing is attached, and the
                // box is left to paste whatever text there is.
                assert!(!view.paste(cx));
                view.pick_files(cx);
            })
            .unwrap();
        crate::store::testing::settle(cx, std::time::Duration::from_millis(200));
        assert!(thread.read_with(cx, |t, _| t.attachments().is_empty()));
        assert!(f.fake.requests_to("/v1/assets/upload").is_empty());
    }

    #[gpui::test]
    fn a_pasted_bitmap_is_attached_as_a_png_and_a_file_list_wins_over_a_picture(
        cx: &mut TestAppContext,
    ) {
        let (_f, _session, thread, window) = view_on("c1", cx);
        let mut bmp = Vec::new();
        image::RgbImage::from_pixel(40, 30, image::Rgb([9, 99, 199]))
            .write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp)
            .unwrap();
        let picture = gpui::Image::from_bytes(gpui::ImageFormat::Bmp, bmp);
        cx.write_to_clipboard(gpui::ClipboardItem::new_image(&picture));
        assert!(window.update(cx, |view, _, cx| view.paste(cx)).unwrap());
        until(cx, &thread, |t| t.attachments().len() == 1);
        assert_eq!(
            waiting(&thread, cx),
            [("pasted-image.png".to_owned(), "image/png".to_owned())]
        );
        // Some apps put the same picture on the clipboard as a file and as
        // a bitmap. It is attached once, as the file.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("photo.jpg");
        std::fs::write(&file, b"jpg").unwrap();
        cx.write_to_clipboard(gpui::ClipboardItem {
            entries: vec![
                gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(vec![file].into())),
                gpui::ClipboardEntry::Image(picture),
            ],
        });
        assert!(window.update(cx, |view, _, cx| view.paste(cx)).unwrap());
        until(cx, &thread, |t| {
            t.attachments().len() == 2 && t.uploading() == 0
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(200));
        let names: Vec<String> = waiting(&thread, cx)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["pasted-image.png", "photo.jpg"]);
    }

    #[gpui::test]
    fn escape_leaves_a_reply_alone_while_a_dialog_covers_the_chat(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Reply, window, cx);
                view.open_menu("mine", (1.0, 2.0), cx);
                view.choose(Action::Share, window, cx);
            })
            .unwrap();
        assert!(session.read_with(cx, |s, _| s.covered()));
        window
            .update(cx, |view, window, cx| assert!(!view.escape(window, cx)))
            .unwrap();
        assert!(thread.read_with(cx, |t, _| t.reply_to().is_some()));
    }

    #[gpui::test]
    fn up_in_an_empty_box_opens_the_last_message_for_editing(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        let editing = |cx: &mut TestAppContext| {
            thread.read_with(cx, |t, _| t.editing().map(|e| e.message_id.clone()))
        };
        // Text in the box: the arrow is left to the caret.
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("hi", window, cx);
                assert!(!view.arrow_key(true, window, cx));
                view.set_composer_text("", window, cx);
            })
            .unwrap();
        assert_eq!(editing(cx), None);
        // A menu is open: the arrow is not ours.
        session.update(cx, |s, cx| s.set_menu_open(true, cx));
        window
            .update(cx, |view, window, cx| {
                assert!(!view.arrow_key(true, window, cx))
            })
            .unwrap();
        assert_eq!(editing(cx), None);
        session.update(cx, |s, cx| s.set_menu_open(false, cx));
        // An empty box: the message goes into it.
        window
            .update(cx, |view, window, cx| {
                assert!(view.arrow_key(true, window, cx));
                assert_eq!(view.composer_text(cx), "Tom & I are late");
                // Nothing older: the key is left alone and the edit stays.
                assert!(!view.arrow_key(true, window, cx));
                assert_eq!(view.composer_text(cx), "Tom & I are late");
            })
            .unwrap();
        assert_eq!(editing(cx).as_deref(), Some("mine"));
    }

    #[gpui::test]
    fn typing_in_the_box_marks_the_chat_read_and_text_set_by_the_app_does_not(
        cx: &mut TestAppContext,
    ) {
        let (f, session, _thread, window) = view_with_own(cx);
        cx.run_until_parked();
        let asked =
            |f: &crate::store::testing::Fixture| f.fake.requests_to("/v1/chats/c2/read").len();
        // Something arrived and was not marked read.
        let unread = |cx: &mut TestAppContext| {
            session.update(cx, |s, cx| {
                s.state_mut(cx)
                    .upsert_chat(&json!({"id": "c2", "unreadCount": 3}));
            });
        };
        unread(cx);
        let before = asked(&f);
        // Text put in the box by the app is not typing.
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("a draft", window, cx);
                view.focus_box(window, cx);
            })
            .unwrap();
        cx.run_until_parked();
        crate::store::testing::settle(cx, std::time::Duration::from_millis(200));
        assert_eq!(asked(&f), before, "a draft marked the chat read");
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        vcx.simulate_input("x");
        vcx.run_until_parked();
        crate::store::testing::until_true(&mut vcx, "marked read on typing", || asked(&f) > before);
    }

    #[gpui::test]
    fn several_messages_are_picked_and_copied_forwarded_or_dropped(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            vcx.run_until_parked();
        };
        draw(&mut vcx);
        assert!(vcx.debug_bounds("picked-bar").is_none());
        let ids: Vec<String> = session.read_with(&vcx, |s, _| {
            s.state()
                .messages("c2")
                .iter()
                .map(|m| m.id.clone())
                .collect()
        });
        let (first, last) = (ids[0].clone(), ids.last().unwrap().clone());
        // Picking starts with one message; the bar and the boxes show.
        window
            .update(&mut vcx, |view, _, cx| view.pick(&last, cx))
            .unwrap();
        draw(&mut vcx);
        assert!(vcx.debug_bounds("picked-bar").is_some());
        assert!(
            vcx.debug_bounds(Box::leak(format!("pick-{last}").into_boxed_str()))
                .is_some()
        );
        // A click on another row's box picks it too.
        let other = vcx
            .debug_bounds(Box::leak(format!("pick-{first}").into_boxed_str()))
            .expect("the first message's box")
            .center();
        vcx.simulate_click(other, gpui::Modifiers::none());
        draw(&mut vcx);
        assert_eq!(
            window
                .read_with(&vcx, |view, _| view.picked().map(<[String]>::len))
                .unwrap(),
            Some(2)
        );
        // Copied in the chat's order, with names; picking ends.
        window
            .update(&mut vcx, |view, _, cx| view.copy_picked(cx))
            .unwrap();
        let copied = vcx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        let lines: Vec<&str> = copied.lines().collect();
        assert_eq!(lines.len(), 2, "{copied}");
        assert!(lines[1].contains("Me: Tom & I are late"), "{copied}");
        assert!(
            window
                .read_with(&vcx, |view, _| view.picked().is_none())
                .unwrap()
        );
        // Forwarded as one message through the share dialog.
        window
            .update(&mut vcx, |view, _, cx| {
                view.pick(&first, cx);
                view.pick(&last, cx);
                view.forward_picked(cx);
            })
            .unwrap();
        let shared = session.read_with(&vcx, |s, _| s.share().map(|(m, _)| m.text.clone()));
        let text = shared.flatten().expect("a message to share");
        assert!(text.ends_with("\n\nTom & I are late"), "{text}");
        session.update(&mut vcx, |s, cx| s.close_share(cx));
        // Escape drops the picking.
        window
            .update(&mut vcx, |view, window, cx| {
                view.pick(&first, cx);
                assert!(view.escape(window, cx));
            })
            .unwrap();
        assert!(
            window
                .read_with(&vcx, |view, _| view.picked().is_none())
                .unwrap()
        );
    }

    #[gpui::test]
    fn what_is_in_the_box_can_be_set_to_go_out_later(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session, _thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            vcx.run_until_parked();
        };
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-send-later").is_some());
        assert!(vcx.debug_bounds("send-later-waiting").is_none());
        // An empty box sets nothing.
        window
            .update(&mut vcx, |view, window, cx| {
                view.send_later(When::InAnHour, window, cx)
            })
            .unwrap();
        assert!(session.read_with(&vcx, |s, _| s.scheduled().is_empty()));
        // The text leaves the box and waits above it. Nothing is sent.
        window
            .update(&mut vcx, |view, window, cx| {
                view.set_composer_text("see you at the game", window, cx);
                view.send_later(When::Tomorrow, window, cx);
            })
            .unwrap();
        draw(&mut vcx);
        assert_eq!(
            window
                .read_with(&vcx, |view, cx| view.composer_text(cx))
                .unwrap(),
            ""
        );
        let waiting = session.read_with(&vcx, |s, _| s.scheduled());
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (waiting[0].chat_id.as_str(), waiting[0].text.as_str()),
            ("c2", "see you at the game")
        );
        assert!(vcx.debug_bounds("send-later-waiting").is_some());
        assert!(
            f.fake
                .requests()
                .iter()
                .all(|r| !(r.method == "POST" && r.path == "/v1/chats/c2/messages"))
        );
        // Dropped: the line goes.
        session.update(&mut vcx, |s, cx| s.discard_scheduled(&waiting[0].id, cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("send-later-waiting").is_none());
    }

    #[gpui::test]
    fn a_reply_is_not_set_for_later_and_stays_a_reply(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (_f, session, thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let id = session.read_with(&vcx, |s, _| s.state().messages("c2")[0].id.clone());
        thread.update(&mut vcx, |t, cx| t.start_reply(&id, cx));
        assert!(thread.read_with(&vcx, |t, _| t.reply_to().is_some()));
        window
            .update(&mut vcx, |view, window, cx| {
                view.set_composer_text("about that", window, cx);
                view.send_later(When::Tomorrow, window, cx);
            })
            .unwrap();
        // A message set for later carries no reply: it is refused, and
        // the text and the reply are left as they are.
        assert!(session.read_with(&vcx, |s, _| s.scheduled().is_empty()));
        assert_eq!(
            session.read_with(&vcx, |s, _| s.toast().map(|t| (t.text.clone(), t.error))),
            Some((crate::model::send_later::PLAIN_ONLY_TEXT.into(), true))
        );
        assert_eq!(
            window
                .read_with(&vcx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "about that"
        );
        assert!(thread.read_with(&vcx, |t, _| t.reply_to().is_some()));
    }

    #[gpui::test]
    fn picking_ends_when_another_chat_is_opened(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let id = session.read_with(&vcx, |s, _| s.state().messages("c2")[0].id.clone());
        window
            .update(&mut vcx, |view, _, cx| {
                view.pick(&id, cx);
                view.toggle_later(cx);
            })
            .unwrap();
        assert!(
            window
                .read_with(&vcx, |view, _| view.picked().is_some())
                .unwrap()
        );
        thread.update(&mut vcx, |t, cx| t.open("c1", cx));
        until(&mut vcx, &thread, |t| t.status() == ThreadStatus::Ready);
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        vcx.run_until_parked();
        assert!(
            window
                .read_with(&vcx, |view, _| view.picked().is_none())
                .unwrap()
        );
        assert!(!window.read_with(&vcx, |view, _| view.later_open).unwrap());
    }

    #[gpui::test]
    fn the_emoji_button_puts_an_emoji_in_the_box_where_the_caret_is(cx: &mut TestAppContext) {
        let (_f, _session, _thread, window) = view_with_own(cx);
        cx.update(gpui_component::init);
        cx.run_until_parked();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let view = window.root(&mut vcx).unwrap();
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        view.update_in(&mut vcx, |view, window, cx| {
            view.set_composer_text("ab", window, cx);
            view.focus_box(window, cx);
        });
        draw(&mut vcx);
        // The row has the Electron app's buttons.
        for name in ["composer-attach", "composer-emoji", "composer-attach-image"] {
            assert!(vcx.debug_bounds(name).is_some(), "no {name}");
        }
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        let click = |vcx: &mut gpui::VisualTestContext, name: &'static str| {
            let at = vcx
                .debug_bounds(name)
                .unwrap_or_else(|| panic!("no {name}"));
            vcx.simulate_click(at.center(), gpui::Modifiers::default());
        };
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        click(&mut vcx, "composer-emoji-0");
        draw(&mut vcx);
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            format!("ab{}", crate::model::message_menu::EMOJI[0])
        );
        // The picker is gone and the keyboard is in the box: typing goes on.
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        assert!(view.update_in(&mut vcx, |view, window, cx| {
            view.composer_focused(window, cx)
        }));
        vcx.simulate_input("c");
        draw(&mut vcx);
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            format!("ab{}c", crate::model::message_menu::EMOJI[0])
        );
        // In the middle: where the caret is, not at the end.
        view.update_in(&mut vcx, |view, window, cx| {
            view.set_composer_text("xy", window, cx);
            view.composer.update(cx, |input, cx| {
                input.set_cursor_position(gpui_component::input::Position::new(0, 1), window, cx);
            });
            view.insert_emoji("\u{2764}\u{FE0F}", window, cx);
        });
        draw(&mut vcx);
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            "x\u{2764}\u{FE0F}y"
        );
        vcx.simulate_input("!");
        draw(&mut vcx);
        assert_eq!(
            view.read_with(&vcx, |view, cx| view.composer_text(cx)),
            "x\u{2764}\u{FE0F}!y"
        );
        // Typing closes the picker.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_some());
        vcx.simulate_input("z");
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        // A message's menu opening closes it too: one popup at a time.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        view.update(&mut vcx, |view, cx| {
            view.open_menu("mine", (10.0, 10.0), cx)
        });
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        view.update(&mut vcx, |view, cx| view.close_popup(cx));
        // A dialog opening closes it, and it is not there under one.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_some());
        _session.update(&mut vcx, |s, cx| s.open_settings(cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        _session.update(&mut vcx, |s, cx| s.close_settings(cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        // Another chat: closed.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        _thread.update(&mut vcx, |t, cx| t.open("c1", cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        _thread.update(&mut vcx, |t, cx| t.open("c2", cx));
        draw(&mut vcx);
        // An edit changes text only: no attach buttons during one, and the
        // emoji button stays.
        _thread.update(&mut vcx, |t, cx| t.start_edit("mine", cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-attach").is_none());
        assert!(vcx.debug_bounds("composer-attach-image").is_none());
        assert!(vcx.debug_bounds("composer-emoji").is_some());
        _thread.update(&mut vcx, |t, cx| t.cancel_edit(cx));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-attach").is_some());
        // Escape closes the picker and not the chat.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        assert!(view.update_in(&mut vcx, |view, window, cx| view.escape(window, cx)));
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
        // A second press of the button closes the picker without a pick.
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_some());
        click(&mut vcx, "composer-emoji");
        draw(&mut vcx);
        assert!(vcx.debug_bounds("composer-emoji-0").is_none());
    }

    #[gpui::test]
    fn tab_types_nothing_and_the_keyboard_stays_in_the_message_box(cx: &mut TestAppContext) {
        let (_f, _session, _thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.set_composer_text("hello", window, cx);
                view.focus_box(window, cx);
            })
            .unwrap();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        vcx.simulate_keystrokes("shift-tab");
        vcx.run_until_parked();
        assert_eq!(
            window
                .read_with(&vcx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "hello"
        );
        // What is typed next still goes into the box.
        vcx.simulate_input("!");
        vcx.run_until_parked();
        assert_eq!(
            window
                .read_with(&vcx, |view, cx| view.composer_text(cx))
                .unwrap(),
            "hello!"
        );
    }

    #[gpui::test]
    fn the_up_key_itself_reaches_the_edit(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| view.focus_box(window, cx))
            .unwrap();
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        vcx.simulate_keystrokes("up");
        vcx.run_until_parked();
        assert_eq!(
            thread
                .read_with(&vcx, |t, _| t.editing().map(|e| e.message_id.clone()))
                .as_deref(),
            Some("mine")
        );
        // Typed text makes the arrow the caret's again: the edit stays.
        vcx.simulate_input("x");
        vcx.simulate_keystrokes("up");
        vcx.run_until_parked();
        let text = window
            .update(&mut vcx, |view, _, cx| view.composer_text(cx))
            .unwrap();
        assert!(text.contains('x'), "{text}");
    }

    #[gpui::test]
    fn an_arrow_outside_the_message_box_is_not_an_edit(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.focus.focus(window, cx);
                assert!(!view.arrow_key(true, window, cx));
            })
            .unwrap();
        assert!(thread.read_with(cx, |t, _| t.editing().is_none()));
    }

    #[gpui::test]
    fn a_click_on_a_quote_goes_to_the_message_it_answers(cx: &mut TestAppContext) {
        let (_f, session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, _, cx| view.open_quote("mine", cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.lit().map(str::to_owned))
                .as_deref(),
            Some("mine")
        );
        // The view took the request and scrolled.
        assert_eq!(thread.update(cx, |t, _| t.take_jump()), None);
        // A message the stored history does not have is said to be
        // missing from it, once the store has been asked.
        window
            .update(cx, |view, _, cx| view.open_quote("not-loaded", cx))
            .unwrap();
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|t| t.text == crate::model::message_menu::NOT_STORED)
        });
    }

    #[gpui::test]
    fn the_buttons_beside_a_message_fold_delete_and_open_the_menus(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        let body = |cx: &mut TestAppContext| {
            thread.read_with(cx, |t, _| {
                t.items().iter().find_map(|item| match item {
                    ThreadItem::Message(row) if row.id == "mine" => Some(row.body.clone()),
                    _ => None,
                })
            })
        };
        let press = |action, cx: &mut TestAppContext| {
            window
                .update(cx, |view, _, cx| view.hover(action, "mine", (5.0, 6.0), cx))
                .unwrap();
            cx.run_until_parked();
        };
        // The picker and the menu open where the pointer is.
        press(Hover::React, cx);
        let popup = window
            .update(cx, |view, _, _| view.popup().cloned())
            .unwrap();
        assert_eq!(
            popup,
            Some(Popup {
                message_id: "mine".into(),
                at: (5.0, 6.0),
                picker: true
            })
        );
        press(Hover::More, cx);
        let popup = window
            .update(cx, |view, _, _| view.popup().cloned())
            .unwrap();
        assert_eq!(
            popup,
            Some(Popup {
                message_id: "mine".into(),
                at: (5.0, 6.0),
                picker: false
            })
        );
        // Folded: one line stands for the message, and a click opens it.
        press(Hover::Hide, cx);
        // The line is the stored text, as in the Electron app.
        assert_eq!(
            body(cx),
            Some(Body::Collapsed("Tom &amp; I are late".into()))
        );
        assert_eq!(
            window
                .update(cx, |view, _, _| view.popup().cloned())
                .unwrap(),
            None
        );
        window
            .update(cx, |view, _, cx| view.show_message("mine", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(matches!(body(cx), Some(Body::Text(_))), "{:?}", body(cx));
        // Deleted here: the row is gone.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        press(Hover::DeleteHere, cx);
        assert_eq!(body(cx), None);
    }

    #[gpui::test]
    fn the_second_click_of_a_double_click_does_not_remove_another_message(cx: &mut TestAppContext) {
        let (_f, session, _thread, window) = view_with_own(cx);
        let deleted = |cx: &mut TestAppContext| {
            session.read_with(cx, |s, _| s.state().deleted_list().to_vec())
        };
        window
            .update(cx, |view, _, cx| {
                view.hover(Hover::DeleteHere, "mine", (5.0, 6.0), cx);
                // The row is gone and the next one is under the pointer.
                view.hover(Hover::DeleteHere, "t0001", (5.0, 6.0), cx);
                view.hover(Hover::Hide, "t0001", (5.0, 6.0), cx);
            })
            .unwrap();
        assert_eq!(deleted(cx), ["mine"]);
        assert!(!session.read_with(cx, |s, _| s.state().is_message_hidden("t0001")));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(500));
        cx.run_until_parked();
        window
            .update(cx, |view, _, cx| {
                view.hover(Hover::DeleteHere, "t0001", (5.0, 6.0), cx)
            })
            .unwrap();
        assert_eq!(deleted(cx), ["mine", "t0001"]);
    }

    #[gpui::test]
    fn a_right_click_opens_the_menu_and_a_right_drag_scrolls_instead(cx: &mut TestAppContext) {
        let (_f, _session, _thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        assert!(vcx.debug_bounds("thread-list-frame").is_some());
        let row = vcx.debug_bounds("row-mine").expect("the row is drawn");
        let none = gpui::Modifiers::default();
        let right = gpui::MouseButton::Right;
        let menu = |vcx: &mut gpui::VisualTestContext| {
            window
                .read_with(vcx, |view, _| view.popup().is_some())
                .unwrap()
        };
        // Pressed, dragged and released: no menu.
        let away = gpui::point(row.center().x, row.center().y - px(60.));
        vcx.simulate_mouse_down(row.center(), right, none);
        draw(&mut vcx);
        assert!(!menu(&mut vcx), "the menu waits for the release");
        vcx.simulate_mouse_move(away, Some(right), none);
        vcx.simulate_mouse_up(away, right, none);
        draw(&mut vcx);
        assert!(!menu(&mut vcx), "a drag is not a click");
        // Pressed and released in place: the menu.
        let row = vcx.debug_bounds("row-mine").expect("the row is drawn");
        vcx.simulate_mouse_down(row.center(), right, none);
        vcx.simulate_mouse_up(row.center(), right, none);
        draw(&mut vcx);
        assert!(menu(&mut vcx));
    }

    #[gpui::test]
    fn deleting_here_the_message_that_is_edited_ends_the_edit(cx: &mut TestAppContext) {
        let (_f, _session, thread, window) = view_with_own(cx);
        window
            .update(cx, |view, window, cx| {
                view.focus_box(window, cx);
                assert!(view.arrow_key(true, window, cx));
                view.hover(Hover::DeleteHere, "mine", (5.0, 6.0), cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert!(thread.read_with(cx, |t, _| t.editing().is_none()));
        let text = window
            .update(cx, |view, _, cx| view.composer_text(cx))
            .unwrap();
        assert_eq!(text, "");
    }

    #[gpui::test]
    fn a_button_beside_a_message_takes_no_click_until_the_pointer_is_on_the_row(
        cx: &mut TestAppContext,
    ) {
        let (_f, session, _thread, window) = view_with_own(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        let deleted = |vcx: &mut gpui::VisualTestContext| {
            session.read_with(vcx, |s, _| s.state().deleted_list().to_vec())
        };
        // Not drawn yet, so it has no place to click.
        assert_eq!(vcx.debug_bounds("hover-DeleteHere-mine"), None);
        // The pointer comes onto the row: the button is there and works.
        let row = vcx.debug_bounds("row-mine").expect("the row is drawn");
        vcx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
        vcx.run_until_parked();
        let button = vcx
            .debug_bounds("hover-DeleteHere-mine")
            .expect("the button shows under the pointer");
        assert!(deleted(&mut vcx).is_empty());
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(deleted(&mut vcx), ["mine"]);
    }

    #[gpui::test]
    fn a_line_with_a_link_is_selected_too_and_the_link_still_opens(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "linked", "chatID": "c2", "senderID": "ana", "senderName": "Ana",
                "text": "see https://example.test/page now", "sortKey": "9",
                "timestamp": chrono::Utc::now().to_rfc3339()}),
            ],
        );
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:linked")
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let bubble = vcx
            .debug_bounds("bubble-linked")
            .expect("the bubble is drawn");
        let y = bubble.origin.y + px(20.);
        let from = gpui::point(bubble.origin.x + px(14.), y);
        let to = gpui::point(bubble.origin.x + bubble.size.width - px(14.), y);
        let none = gpui::Modifiers::default();
        vcx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), none);
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
        draw(&mut vcx);
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        assert!(
            selected.contains("https://example.test/page"),
            "selected: {selected:?}"
        );
        // The drag ended over plain text and opened nothing.
        assert_eq!(vcx.opened_url(), None);

        // A drag that starts and ends inside the link selects and does not
        // open it.
        let on_link = gpui::point(bubble.origin.x + px(14. + 90.), y);
        let further = gpui::point(on_link.x + px(40.), y);
        vcx.simulate_mouse_down(on_link, gpui::MouseButton::Left, none);
        draw(&mut vcx);
        vcx.simulate_mouse_move(further, Some(gpui::MouseButton::Left), none);
        draw(&mut vcx);
        vcx.simulate_mouse_up(further, gpui::MouseButton::Left, none);
        draw(&mut vcx);
        assert_ne!(vcx.update(gpui_base::TextSelection::selected_text), "");
        assert_eq!(vcx.opened_url(), None);

        // A click on the link opens it, and takes the selection away as a
        // press anywhere does. A hand is not still: the pointer moves a
        // little between the press and the release.
        let nudged = gpui::point(on_link.x + px(1.), y);
        vcx.simulate_mouse_down(on_link, gpui::MouseButton::Left, none);
        draw(&mut vcx);
        vcx.simulate_mouse_move(nudged, Some(gpui::MouseButton::Left), none);
        draw(&mut vcx);
        vcx.simulate_mouse_up(nudged, gpui::MouseButton::Left, none);
        draw(&mut vcx);
        assert_eq!(
            vcx.opened_url().as_deref(),
            Some("https://example.test/page")
        );
        assert_eq!(vcx.update(gpui_base::TextSelection::selected_text), "");
    }

    #[gpui::test]
    fn a_double_click_selects_a_word_and_shift_click_extends_it(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        draw(&mut vcx);
        let bubble = vcx.debug_bounds("bubble-m0238").expect("a message");
        let at = gpui::point(bubble.origin.x + px(20.), bubble.origin.y + px(20.));
        let press = |vcx: &mut gpui::VisualTestContext, at, clicks, modifiers| {
            vcx.simulate_event(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers,
                click_count: clicks,
                first_mouse: false,
            });
            vcx.simulate_event(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers,
                click_count: clicks,
            });
        };
        press(&mut vcx, at, 1, gpui::Modifiers::default());
        press(&mut vcx, at, 2, gpui::Modifiers::default());
        draw(&mut vcx);
        draw(&mut vcx);
        assert_eq!(
            vcx.update(gpui_base::TextSelection::selected_text),
            "message"
        );

        // A click with Shift held on the next message takes the selection
        // as far as the word clicked there.
        let next = vcx.debug_bounds("bubble-m0239").expect("the next message");
        press(
            &mut vcx,
            gpui::point(next.origin.x + px(20.), next.origin.y + px(20.)),
            1,
            gpui::Modifiers::shift(),
        );
        draw(&mut vcx);
        draw(&mut vcx);
        assert_eq!(
            vcx.update(gpui_base::TextSelection::selected_text),
            "message 238\nmessage"
        );
    }

    /// The long chat in a window of its own, for tests of selecting.
    fn long_chat(
        cx: &mut TestAppContext,
    ) -> (
        crate::store::testing::Fixture,
        Entity<ThreadStore>,
        gpui::WindowHandle<gpui_component::Root>,
    ) {
        let (f, session, thread) = opened_app(cx);
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        (f, thread, window)
    }

    fn press_at(
        vcx: &mut gpui::VisualTestContext,
        at: gpui::Point<gpui::Pixels>,
        clicks: usize,
        modifiers: gpui::Modifiers,
    ) {
        vcx.simulate_event(gpui::MouseDownEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers,
            click_count: clicks,
            first_mouse: false,
        });
    }

    fn release_at(
        vcx: &mut gpui::VisualTestContext,
        at: gpui::Point<gpui::Pixels>,
        clicks: usize,
        modifiers: gpui::Modifiers,
    ) {
        vcx.simulate_event(gpui::MouseUpEvent {
            button: gpui::MouseButton::Left,
            position: at,
            modifiers,
            click_count: clicks,
        });
    }

    fn draw_now(vcx: &mut gpui::VisualTestContext) {
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    }

    #[gpui::test]
    fn a_selection_shows_and_goes_without_anything_else_redrawing(cx: &mut TestAppContext) {
        let (_f, _thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let bubble = vcx.debug_bounds("bubble-m0238").expect("a message");
        let from = gpui::point(bubble.origin.x + px(14.), bubble.origin.y + px(20.));
        let none = gpui::Modifiers::default();
        let left = gpui::MouseButton::Left;
        // From here on the window is drawn only when the app asks for it.
        vcx.simulate_mouse_down(from, left, none);
        vcx.simulate_mouse_move(gpui::point(from.x + px(20.), from.y), Some(left), none);
        vcx.simulate_mouse_move(gpui::point(from.x + px(40.), from.y), Some(left), none);
        vcx.simulate_mouse_up(gpui::point(from.x + px(40.), from.y), left, none);
        vcx.run_until_parked();
        let view = vcx.update(|window, cx| {
            window
                .root::<gpui_component::Root>()
                .flatten()
                .map(|root| {
                    root.read(cx)
                        .view()
                        .clone()
                        .downcast::<ThreadView>()
                        .unwrap()
                })
                .unwrap()
        });
        let shown = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|_, cx| view.read(cx).selection.text(cx))
        };
        let selected = shown(&mut vcx);
        assert!(
            selected.starts_with("mes") && selected.len() < "message".len() + 2,
            "selected: {selected:?}"
        );

        // Escape takes the mark off the text too.
        let used = vcx.update(|window, cx| view.update(cx, |view, cx| view.escape(window, cx)));
        assert!(used);
        vcx.run_until_parked();
        assert_eq!(shown(&mut vcx), "");
    }

    #[gpui::test]
    fn a_double_click_keeps_its_word_when_the_window_is_drawn_before_the_release(
        cx: &mut TestAppContext,
    ) {
        let (_f, _thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let bubble = vcx.debug_bounds("bubble-m0238").expect("a message");
        let at = gpui::point(bubble.origin.x + px(20.), bubble.origin.y + px(20.));
        let none = gpui::Modifiers::default();
        press_at(&mut vcx, at, 1, none);
        release_at(&mut vcx, at, 1, none);
        press_at(&mut vcx, at, 2, none);
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        assert_eq!(
            vcx.update(gpui_base::TextSelection::selected_text),
            "message"
        );
        release_at(&mut vcx, at, 2, none);
        draw_now(&mut vcx);
        assert_eq!(
            vcx.update(gpui_base::TextSelection::selected_text),
            "message"
        );
    }

    #[gpui::test]
    fn a_word_selected_by_double_click_is_extended_after_the_chat_was_scrolled(
        cx: &mut TestAppContext,
    ) {
        let (_f, _thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let frame = vcx.debug_bounds("thread-list-frame").expect("the frame");
        let bubble = vcx.debug_bounds("bubble-m0239").expect("the newest");
        let at = gpui::point(bubble.origin.x + px(20.), bubble.origin.y + px(20.));
        let none = gpui::Modifiers::default();
        press_at(&mut vcx, at, 1, none);
        release_at(&mut vcx, at, 1, none);
        press_at(&mut vcx, at, 2, none);
        release_at(&mut vcx, at, 2, none);
        draw_now(&mut vcx);
        for _ in 0..8 {
            vcx.simulate_event(gpui::ScrollEvent {
                position: frame.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(400.))),
                ..Default::default()
            });
            draw_now(&mut vcx);
        }
        assert_eq!(
            vcx.update(gpui_base::TextSelection::selected_text),
            "message"
        );
        let top = (0..239usize)
            .find(|i| {
                vcx.debug_bounds(Box::leak(format!("bubble-m{i:04}").into_boxed_str()))
                    .is_some_and(|b| b.origin.y >= frame.origin.y)
            })
            .expect("a message in view");
        let target = vcx
            .debug_bounds(Box::leak(format!("bubble-m{top:04}").into_boxed_str()))
            .unwrap();
        let to = gpui::point(target.origin.x + px(20.), target.origin.y + px(20.));
        press_at(&mut vcx, to, 1, gpui::Modifiers::shift());
        draw_now(&mut vcx);
        release_at(&mut vcx, to, 1, gpui::Modifiers::shift());
        draw_now(&mut vcx);
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        let lines: Vec<&str> = selected.lines().collect();
        assert_eq!(lines.len(), 240 - top, "selected: {selected:?}");
        assert_eq!(
            lines.first().copied(),
            Some(format!("message {top}").as_str())
        );
        assert_eq!(lines.last().copied(), Some("message"));
    }

    fn thread_view(vcx: &mut gpui::VisualTestContext) -> Entity<ThreadView> {
        vcx.update(|window, cx| {
            window
                .root::<gpui_component::Root>()
                .flatten()
                .map(|root| {
                    root.read(cx)
                        .view()
                        .clone()
                        .downcast::<ThreadView>()
                        .unwrap()
                })
                .unwrap()
        })
    }

    #[gpui::test]
    fn a_line_stands_above_the_first_message_that_was_unread(cx: &mut TestAppContext) {
        let (_f, _thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let line = vcx.debug_bounds("unread-line").expect("the line is drawn");
        let first = vcx.debug_bounds("bubble-m0238").expect("the first unread");
        let before = vcx.debug_bounds("bubble-m0237").expect("the last read");
        assert!(line.bottom() <= first.top(), "{line:?} {first:?}");
        assert!(line.top() >= before.bottom(), "{line:?} {before:?}");
    }

    #[gpui::test]
    fn a_button_goes_to_the_newest_message_and_counts_what_came_meanwhile(cx: &mut TestAppContext) {
        let (f, thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        // At the newest message there is nothing to go to.
        assert!(vcx.debug_bounds("jump-newest").is_none());
        let frame = vcx.debug_bounds("thread-list-frame").expect("the frame");
        for _ in 0..4 {
            vcx.simulate_event(gpui::ScrollEvent {
                position: frame.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(400.))),
                ..Default::default()
            });
            draw_now(&mut vcx);
        }
        draw_now(&mut vcx);
        let button = vcx
            .debug_bounds("jump-newest")
            .expect("the button shows when scrolled up");
        let view = thread_view(&mut vcx);
        assert_eq!(view.read_with(&vcx, |view, cx| view.unseen(cx)), 0);

        // Two messages of others and one of mine come in. Mine is not
        // counted.
        let now = chrono::Utc::now().timestamp_millis();
        f.deliver(
            "c1",
            json!({"id": "new-1", "senderID": "x", "text": "one", "timestamp": now}),
        );
        f.deliver("c1", json!({"id": "new-2", "senderID": "me", "isSender": true, "text": "mine", "timestamp": now + 1}));
        f.deliver(
            "c1",
            json!({"id": "new-3", "senderID": "x", "text": "three", "timestamp": now + 2}),
        );
        until(&mut vcx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:new-3")
        });
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        assert_eq!(view.read_with(&vcx, |view, cx| view.unseen(cx)), 2);
        assert!(
            vcx.debug_bounds("bubble-new-3").is_none(),
            "still scrolled up"
        );

        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        assert!(vcx.debug_bounds("bubble-new-3").is_some(), "at the newest");
        assert!(vcx.debug_bounds("jump-newest").is_none());
        assert_eq!(view.read_with(&vcx, |view, cx| view.unseen(cx)), 0);
    }

    #[gpui::test]
    fn all_the_loaded_text_of_a_chat_can_be_selected_and_copied_with_names(
        cx: &mut TestAppContext,
    ) {
        let (_f, thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let view = thread_view(&mut vcx);
        let loaded = thread.read_with(&vcx, |t, _| {
            t.items()
                .iter()
                .filter(|item| matches!(item, ThreadItem::Message(_)))
                .count()
        });
        // Nothing is selected: copying with names is not offered.
        vcx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu("m0239", (1.0, 2.0), cx);
                assert_eq!(
                    view.selection_entries()
                        .into_iter()
                        .map(|item| item.action)
                        .collect::<Vec<_>>(),
                    [Action::SelectAll]
                );
                view.choose(Action::SelectAll, window, cx);
                assert_eq!(view.popup(), None);
            })
        });
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        let lines: Vec<&str> = selected.lines().collect();
        assert_eq!(lines.len(), loaded);
        assert_eq!(lines.last().copied(), Some("message 239"));
        assert!(vcx.update(gpui_base::TextSelection::has_selection));

        vcx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu("m0239", (1.0, 2.0), cx);
                assert_eq!(
                    view.selection_entries()
                        .into_iter()
                        .map(|item| item.action)
                        .collect::<Vec<_>>(),
                    [Action::CopyWithNames, Action::SelectAll]
                );
                view.choose(Action::CopyWithNames, window, cx);
            })
        });
        let copied = vcx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .expect("something was copied");
        let copied: Vec<&str> = copied.lines().collect();
        assert_eq!(copied.len(), loaded);
        let last = copied.last().copied().unwrap();
        assert!(
            last.starts_with('[') && last.ends_with("] Sam: message 239"),
            "{last}"
        );

        // A press in the chat lets the selection go.
        let bubble = vcx.debug_bounds("bubble-m0239").expect("a message");
        vcx.simulate_click(
            gpui::point(bubble.right() + px(30.), bubble.center().y),
            gpui::Modifiers::default(),
        );
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        assert_eq!(vcx.update(gpui_base::TextSelection::selected_text), "");
    }

    #[gpui::test]
    fn a_click_on_the_menu_copies_the_selection_with_names(cx: &mut TestAppContext) {
        let (_f, _thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let bubble = vcx.debug_bounds("bubble-m0238").expect("a message");
        let from = gpui::point(bubble.origin.x + px(14.), bubble.origin.y + px(20.));
        let none = gpui::Modifiers::default();
        let left = gpui::MouseButton::Left;
        vcx.simulate_mouse_down(from, left, none);
        vcx.simulate_mouse_move(gpui::point(from.x + px(40.), from.y), Some(left), none);
        vcx.simulate_mouse_up(gpui::point(from.x + px(40.), from.y), left, none);
        vcx.run_until_parked();
        let view = thread_view(&mut vcx);
        vcx.update(|_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("before".to_owned()));
            view.update(cx, |view, cx| view.open_menu("m0238", (40.0, 40.0), cx));
        });
        vcx.run_until_parked();
        let entry = vcx
            .debug_bounds("message-menu-copy-with-names")
            .expect("copying with names is offered");
        vcx.simulate_click(entry.center(), none);
        vcx.run_until_parked();
        let copied = vcx.read_from_clipboard().and_then(|item| item.text());
        let copied = copied.as_deref().unwrap_or_default();
        assert!(
            copied.starts_with('[') && copied.contains("] Sam: mes"),
            "copied: {copied:?}"
        );
        assert!(view.read_with(&vcx, |view, _| view.popup().is_none()));

        // The entry that selects everything does so at one click, with a
        // selection there already.
        vcx.update(|_, cx| view.update(cx, |view, cx| view.open_menu("m0238", (40.0, 40.0), cx)));
        vcx.run_until_parked();
        let entry = vcx
            .debug_bounds("message-menu-select-all")
            .expect("selecting all is offered");
        vcx.simulate_click(entry.center(), none);
        vcx.run_until_parked();
        assert!(view.read_with(&vcx, |view, _| view.popup().is_none()));
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        assert!(selected.lines().count() > 10, "selected: {selected:?}");
    }

    #[gpui::test]
    fn everything_stays_selected_when_the_last_message_gets_another_id(cx: &mut TestAppContext) {
        let (f, thread, window) = long_chat(cx);
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let view = thread_view(&mut vcx);
        vcx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu("m0239", (1.0, 2.0), cx);
                view.choose(Action::SelectAll, window, cx);
            })
        });
        draw_now(&mut vcx);
        let before = vcx.update(gpui_base::TextSelection::selected_text);
        // A message comes in: it is the last one now, and it is selected
        // with the rest.
        f.deliver("c1", json!({"id": "new-1", "senderID": "x", "text": "fresh", "timestamp": chrono::Utc::now().timestamp_millis()}));
        until(&mut vcx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:new-1")
        });
        draw_now(&mut vcx);
        draw_now(&mut vcx);
        let after = vcx.update(gpui_base::TextSelection::selected_text);
        assert_eq!(after, format!("{before}\nfresh"));
    }

    #[gpui::test]
    fn a_chat_without_text_has_nothing_to_select(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        f.fake
            .seed_chat(json!({"id": "pics", "title": "Pictures", "type": "single"}));
        f.fake.seed_messages(
            "pics",
            vec![
                json!({"id": "p1", "chatID": "pics", "senderID": "ana", "senderName": "Ana",
                "sortKey": "1", "timestamp": chrono::Utc::now().to_rfc3339(),
                "attachments": [{"type": "img", "srcURL": "mxc://x/y", "fileName": "a.png"}]}),
            ],
        );
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("pics", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        draw_now(&mut vcx);
        let view = thread_view(&mut vcx);
        vcx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_menu("p1", (1.0, 2.0), cx);
                view.choose(Action::SelectAll, window, cx);
            })
        });
        draw_now(&mut vcx);
        assert!(!vcx.update(gpui_base::TextSelection::has_selection));
    }

    #[gpui::test]
    fn a_selection_can_be_longer_than_what_is_on_screen(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        draw(&mut vcx);
        let frame = vcx.debug_bounds("thread-list-frame").expect("the frame");
        let none = gpui::Modifiers::default();
        let left = gpui::MouseButton::Left;
        // Where a message's words begin.
        let words = |bubble: gpui::Bounds<gpui::Pixels>| {
            gpui::point(bubble.origin.x + px(14.), bubble.origin.y + px(20.))
        };

        // Pressed at the start of the newest message.
        let newest = vcx
            .debug_bounds("bubble-m0239")
            .expect("the newest message");
        let from = words(newest);
        vcx.simulate_mouse_down(from, left, none);
        vcx.simulate_mouse_move(gpui::point(from.x + px(30.), from.y), Some(left), none);
        draw(&mut vcx);

        // With the button held, the chat is scrolled until the message is
        // out of view.
        for _ in 0..8 {
            vcx.simulate_event(gpui::ScrollEvent {
                position: frame.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(400.))),
                ..Default::default()
            });
            draw(&mut vcx);
        }
        assert!(
            vcx.debug_bounds("bubble-m0239").is_none(),
            "the message the selection began in is no longer drawn"
        );

        // Dragged on to the start of the topmost message that is in view.
        let top = (0..239usize)
            .find(|i| {
                vcx.debug_bounds(Box::leak(format!("bubble-m{i:04}").into_boxed_str()))
                    .is_some_and(|b| b.origin.y >= frame.origin.y)
            })
            .expect("a message in view");
        assert!(top < 230, "the view moved well away: {top}");
        let to = words(
            vcx.debug_bounds(Box::leak(format!("bubble-m{top:04}").into_boxed_str()))
                .unwrap(),
        );
        vcx.simulate_mouse_move(gpui::point(to.x + px(5.), to.y), Some(left), none);
        draw(&mut vcx);
        vcx.simulate_mouse_move(to, Some(left), none);
        draw(&mut vcx);
        vcx.simulate_mouse_up(to, left, none);
        draw(&mut vcx);

        // Every message from there to the one it began in is selected,
        // most of them not drawn now.
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        let lines: Vec<&str> = selected.lines().collect();
        assert_eq!(
            lines.first().copied(),
            Some(format!("message {top}").as_str())
        );
        for i in top..239 {
            assert_eq!(
                lines.get(i - top).copied(),
                Some(format!("message {i}").as_str()),
                "line {} of {selected:?}",
                i - top
            );
        }
        assert_eq!(
            lines.len(),
            239 - top,
            "it began before the newest message's words"
        );
    }

    #[gpui::test]
    fn text_in_a_bubble_is_selected_by_dragging_over_it(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        f.fake.seed_messages(
            "c2",
            vec![
                json!({"id": "words", "chatID": "c2", "senderID": "ana", "senderName": "Ana",
                "text": "alpha beta gamma", "sortKey": "9",
                "timestamp": chrono::Utc::now().to_rfc3339()}),
            ],
        );
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:words")
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let bubble = vcx
            .debug_bounds("bubble-words")
            .expect("the bubble is drawn");
        let y = bubble.origin.y + px(20.);
        let from = gpui::point(bubble.origin.x + px(14.), y);
        let to = gpui::point(bubble.origin.x + px(110.), y);
        let none = gpui::Modifiers::default();
        vcx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), none);
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        assert!(selected.contains("beta"), "selected: {selected:?}");
        // Ctrl+C copies it.
        vcx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        });
        vcx.run_until_parked();
        let copied = vcx.read_from_clipboard().and_then(|item| item.text());
        assert_eq!(copied.as_deref(), Some(selected.trim()));
        // The keyboard goes to the message box: the selection is let go.
        let view = vcx.update(|window, cx| {
            window
                .root::<gpui_component::Root>()
                .flatten()
                .map(|root| {
                    root.read(cx)
                        .view()
                        .clone()
                        .downcast::<ThreadView>()
                        .unwrap()
                })
                .unwrap()
        });
        vcx.update(|window, cx| view.update(cx, |view, cx| view.focus_box(window, cx)));
        assert_eq!(vcx.update(gpui_base::TextSelection::selected_text), "");
    }

    #[gpui::test]
    fn text_selected_over_several_messages_is_copied_in_reading_order_and_escape_drops_it(
        cx: &mut TestAppContext,
    ) {
        let (f, session, thread) = opened_app(cx);
        let now = chrono::Utc::now();
        f.fake.seed_messages(
            "c2",
            (0..12)
                .map(|n| {
                    json!({"id": format!("w{n:02}"), "chatID": "c2", "senderID": "ana",
                        "senderName": "Ana", "text": format!("line{n:02} of words"),
                        "sortKey": format!("5{n:02}"),
                        "timestamp": (now - chrono::Duration::seconds(600 - n)).to_rfc3339()})
                })
                .collect(),
        );
        cx.update(gpui_component::init);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| {
                let view = cx.new(|cx| ThreadView::new(thread, session, avatars, window, cx));
                gpui_component::Root::new(view, window, cx)
            }
        });
        thread.update(cx, |t, cx| t.open("c2", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && t.items().iter().any(|i| i.key() == "msg:w11")
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.update(|window, _| window.activate_window());
        vcx.run_until_parked();
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let first = vcx
            .debug_bounds("bubble-w00")
            .expect("the first bubble is drawn");
        let last = vcx
            .debug_bounds("bubble-w11")
            .expect("the last bubble is drawn");
        let from = gpui::point(first.origin.x + px(14.), first.origin.y + px(20.));
        let to = gpui::point(last.origin.x + px(60.), last.origin.y + px(20.));
        let none = gpui::Modifiers::default();
        vcx.simulate_mouse_down(from, gpui::MouseButton::Left, none);
        vcx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), none);
        vcx.simulate_mouse_up(to, gpui::MouseButton::Left, none);
        vcx.run_until_parked();
        draw(&mut vcx);
        let selected = vcx.update(gpui_base::TextSelection::selected_text);
        let numbers: Vec<&str> = selected
            .lines()
            .filter_map(|line| line.split("line").nth(1).map(|rest| &rest[..2]))
            .collect();
        let mut sorted = numbers.clone();
        sorted.sort();
        assert!(numbers.len() >= 10, "selected: {selected:?}");
        assert_eq!(numbers, sorted, "selected: {selected:?}");
        // Escape drops the selection and leaves the chat open.
        let view = vcx.update(|window, cx| {
            window
                .root::<gpui_component::Root>()
                .flatten()
                .map(|root| {
                    root.read(cx)
                        .view()
                        .clone()
                        .downcast::<ThreadView>()
                        .unwrap()
                })
                .unwrap()
        });
        let used = vcx.update(|window, cx| view.update(cx, |view, cx| view.escape(window, cx)));
        assert!(used);
        assert_eq!(vcx.update(gpui_base::TextSelection::selected_text), "");
        assert!(thread.read_with(&vcx, |t, _| t.chat_id().is_some()));
    }

    #[gpui::test]
    fn the_conversation_search_opens_waits_for_typing_and_closes_with_escape(
        cx: &mut TestAppContext,
    ) {
        let (_f, _session, thread, window) = view_with_own(cx);
        let search = window
            .read_with(cx, |view, _| view.search().clone())
            .unwrap();
        window
            .update(cx, |view, window, cx| {
                view.open_search(window, cx);
                assert!(!view.composer_focused(window, cx));
                view.search_typed("la", cx);
                view.search_typed("late", cx);
            })
            .unwrap();
        assert!(search.read_with(cx, |s, _| s.is_open() && s.query().is_empty()));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        assert_eq!(search.read_with(cx, |s, _| s.query().to_owned()), "late");
        until(cx, &search, |s| !s.searching());
        // Escape closes the search and nothing else, and the message box
        // has the keyboard again.
        window
            .update(cx, |view, window, cx| {
                assert!(view.escape(window, cx));
                assert!(view.composer_focused(window, cx));
            })
            .unwrap();
        assert!(!search.read_with(cx, |s, _| s.is_open()));
        assert_eq!(
            thread
                .read_with(cx, |t, _| t.chat_id().map(str::to_owned))
                .as_deref(),
            Some("c2")
        );
        // A change that comes after closing is not searched for.
        window
            .update(cx, |view, window, cx| {
                view.open_search(window, cx);
                view.search_typed("late", cx);
                view.close_search(window, cx);
            })
            .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.run_until_parked();
        assert_eq!(search.read_with(cx, |s, _| s.query().to_owned()), "");
    }

    #[gpui::test]
    fn dragging_the_list_to_its_top_asks_for_older_messages(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        cx.update(gpui_component::init);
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
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        draw(&mut vcx);
        // The chat opens at its newest message, with older ones above.
        let first = |vcx: &mut gpui::VisualTestContext| {
            window
                .update(vcx, |view, _, _| view.list.logical_scroll_top().item_ix)
                .unwrap()
        };
        assert!(first(&mut vcx) > 0, "the view starts below the top");
        assert!(!thread.read_with(&vcx, |t, _| t.loading_older()));
        let before = thread.read_with(&vcx, |t, _| t.items().len());
        let frame = vcx.debug_bounds("thread-list-frame").expect("the frame");
        let none = gpui::Modifiers::default();
        let right = gpui::MouseButton::Right;
        // Drag after drag from the upper part of the list to its lower
        // part: the list follows the pointer until its top shows.
        let from = gpui::point(frame.center().x, frame.origin.y + px(40.));
        let to = gpui::point(from.x, frame.origin.y + frame.size.height - px(40.));
        for _ in 0..12 {
            vcx.simulate_mouse_down(from, right, none);
            vcx.simulate_mouse_move(gpui::point(from.x, from.y + px(10.)), Some(right), none);
            draw(&mut vcx);
            vcx.simulate_mouse_move(to, Some(right), none);
            draw(&mut vcx);
            vcx.simulate_mouse_up(to, right, none);
            draw(&mut vcx);
            if thread.read_with(&vcx, |t, _| t.items().len() > before || t.loading_older()) {
                break;
            }
        }
        // Older messages are fetched and put above.
        until(&mut vcx, &thread, |t| t.items().len() > before);
    }

    #[gpui::test]
    fn a_drag_at_the_newest_message_leaves_the_chat_following_new_ones(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        cx.update(gpui_component::init);
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        thread.update(cx, |t, cx| t.open("c1", cx));
        until(cx, &thread, |t| {
            t.status() == ThreadStatus::Ready && !t.items().is_empty()
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        draw(&mut vcx);
        let frame = vcx.debug_bounds("thread-list-frame").expect("the frame");
        let offset = |vcx: &mut gpui::VisualTestContext| {
            use gpui_component::scroll::ScrollbarHandle;
            window
                .update(vcx, |view, _, _| {
                    f32::from(ScrollbarHandle::offset(&view.list).y)
                })
                .unwrap()
        };
        let at_bottom = offset(&mut vcx);
        // The pointer goes up a little: there is nothing further down, so
        // the list stays where it is.
        let none = gpui::Modifiers::default();
        let right = gpui::MouseButton::Right;
        let from = frame.center();
        let to = gpui::point(from.x, from.y - px(30.));
        vcx.simulate_mouse_down(from, right, none);
        vcx.simulate_mouse_move(to, Some(right), none);
        draw(&mut vcx);
        vcx.simulate_mouse_up(to, right, none);
        draw(&mut vcx);
        assert_eq!(offset(&mut vcx), at_bottom, "nothing is hidden at the end");
        // A message that arrives now is shown.
        let items = thread.read_with(&vcx, |t, _| t.items().len());
        f.deliver("c1", json!({"id": "new-1", "senderID": "x", "text": "fresh", "timestamp": chrono::Utc::now().timestamp_millis()}));
        until(&mut vcx, &thread, |t| t.items().len() > items);
        draw(&mut vcx);
        draw(&mut vcx);
        let row = vcx
            .debug_bounds("row-new-1")
            .expect("the new message is drawn");
        assert!(
            row.origin.y + row.size.height <= frame.origin.y + frame.size.height,
            "the new message is in view: {row:?} in {frame:?}"
        );
    }

    #[gpui::test]
    fn a_jump_puts_the_message_at_the_top_whichever_way_it_goes(cx: &mut TestAppContext) {
        let (f, session, thread) = opened_app(cx);
        let avatars = cx.new(|cx| Avatars::new(f.backend.clone(), cx));
        let window = cx.add_window({
            let (thread, session) = (thread.clone(), session.clone());
            move |window, cx| ThreadView::new(thread, session, avatars, window, cx)
        });
        // All 240 messages of c1, paged in by going to an old one.
        session.update(cx, |s, cx| s.open_chat_at("c1", "m0003", cx));
        until(cx, &thread, |t| t.lit() == Some("m0003"));
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        let draw = |vcx: &mut gpui::VisualTestContext| {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(&mut vcx);
        let top = |vcx: &mut gpui::VisualTestContext| {
            let ix = window
                .update(vcx, |view, _, _| view.list.logical_scroll_top().item_ix)
                .unwrap();
            thread.read_with(vcx, |t, _| t.items()[ix].key())
        };
        assert_eq!(top(&mut vcx), "msg:m0003");
        // Down, over rows that were never drawn.
        thread.update(&mut vcx, |t, cx| t.jump_to("m0200", cx));
        draw(&mut vcx);
        assert_eq!(top(&mut vcx), "msg:m0200");
        thread.update(&mut vcx, |t, cx| t.jump_to("m0100", cx));
        draw(&mut vcx);
        assert_eq!(top(&mut vcx), "msg:m0100");
    }

    #[gpui::test]
    fn the_results_window_opens_with_the_matches_of_the_search(cx: &mut TestAppContext) {
        let (_f, _session, _thread, window) = view_with_own(cx);
        let search = window
            .read_with(cx, |view, _| view.search().clone())
            .unwrap();
        window
            .update(cx, |view, window, cx| {
                view.open_search(window, cx);
                view.search_enter_text("late", cx);
            })
            .unwrap();
        until(cx, &search, |s| !s.searching() && !s.matches().is_empty());
        cx.run_until_parked();
        assert!(cx.update(crate::ui::results::is_open));
        window
            .update(cx, |view, window, cx| view.close_search(window, cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!cx.update(crate::ui::results::is_open));
    }

    #[gpui::test]
    fn the_results_window_docks_is_pulled_off_and_is_remembered(cx: &mut TestAppContext) {
        use crate::model::results_window::{Saved, docked_rect};
        use crate::ui::results;
        use bb_core::window_bounds::Rect;
        let (_f, session, _thread, window) = view_with_own(cx);
        let search = window
            .read_with(cx, |view, _| view.search().clone())
            .unwrap();
        let find = |cx: &mut TestAppContext| {
            window
                .update(cx, |view, window, cx| {
                    view.open_search(window, cx);
                    view.search_enter_text("late", cx);
                })
                .unwrap();
            until(cx, &search, |s| !s.searching() && !s.matches().is_empty());
            cx.run_until_parked();
            assert!(cx.update(results::is_open));
        };
        let close = |cx: &mut TestAppContext| {
            window
                .update(cx, |view, window, cx| view.close_search(window, cx))
                .unwrap();
            cx.run_until_parked();
        };
        let main = window
            .update(cx, |_, window, _| {
                crate::ui::window::rect_of(window.bounds())
            })
            .unwrap();
        let saved = |cx: &mut TestAppContext| {
            session.read_with(cx, |s, _| {
                s.settings()
                    .search_results_bounds
                    .as_ref()
                    .and_then(Saved::from_value)
            })
        };

        // It opens docked: in the main window's lower right corner.
        find(cx);
        let corner = docked_rect(&main, (420, 560));
        assert_eq!(cx.update(results::place), Some((corner, true)));
        assert_eq!(cx.update(results::window_rect), Some(corner));

        // The main window moves: a docked window is to go along.
        let shifted = Rect {
            x: main.x + 50,
            y: main.y + 30,
            ..main
        };
        let follow = cx.update(|cx| results::main_moved(shifted, cx));
        assert_eq!(follow, Some(docked_rect(&shifted, (420, 560))));
        let corner = docked_rect(&shifted, (420, 560));

        // Where the app can move windows, a report within a second of its
        // own move is that move's answer. The hand comes later.
        let later = |cx: &mut TestAppContext| {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(1100));
            cx.run_until_parked();
        };
        later(cx);
        // Pulled off. Nothing is decided while it is still moving.
        let away = Rect {
            x: 40,
            y: 60,
            width: 500,
            height: 400,
        };
        let on_the_way = Rect { x: 300, ..away };
        cx.update(|cx| results::moved(on_the_way, cx));
        cx.update(|cx| results::moved(away, cx));
        assert_eq!(cx.update(results::place), Some((corner, true)));
        assert_eq!(saved(cx), None);
        // At rest it is off the dock, and that is saved.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(450));
        cx.run_until_parked();
        assert_eq!(cx.update(results::place), Some((away, false)));
        until(cx, &session, |s| {
            s.settings().search_results_bounds.is_some()
        });
        assert_eq!(
            saved(cx),
            Some(Saved {
                rect: away,
                docked: false
            })
        );
        // The main window moves: the window that was pulled off stays.
        assert_eq!(cx.update(|cx| results::main_moved(main, cx)), None);
        // A minimized main window is not a place to go to.
        let gone = Rect {
            x: -32000,
            y: -32000,
            ..main
        };
        assert_eq!(cx.update(|cx| results::main_moved(gone, cx)), None);

        // Closed and opened again: where it was left, at its size.
        close(cx);
        find(cx);
        assert_eq!(cx.update(results::place), Some((away, false)));
        assert_eq!(cx.update(results::window_rect), Some(away));

        later(cx);
        // Dropped near its corner: once at rest it docks, and is to be put
        // onto the corner.
        let corner_here = docked_rect(&main, (500, 400));
        let near = Rect {
            x: corner_here.x + 10,
            y: corner_here.y - 10,
            ..corner_here
        };
        cx.update(|cx| results::moved(near, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(450));
        cx.run_until_parked();
        assert_eq!(cx.update(results::place), Some((corner_here, true)));
        until(cx, &session, |s| {
            s.settings()
                .search_results_bounds
                .as_ref()
                .and_then(Saved::from_value)
                == Some(Saved {
                    rect: corner_here,
                    docked: true,
                })
        });

        // A report that follows a move by the app is where the window is,
        // not a move by hand: nothing is undocked and nothing is saved.
        cx.update(results::expect_report);
        let reported = Rect {
            x: corner_here.x + 9,
            y: corner_here.y + 30,
            ..corner_here
        };
        cx.update(|cx| results::moved(reported, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(450));
        cx.run_until_parked();
        assert_eq!(cx.update(results::place), Some((reported, true)));
        assert_eq!(
            saved(cx),
            Some(Saved {
                rect: corner_here,
                docked: true
            })
        );
        close(cx);
    }

    #[gpui::test]
    fn the_menu_and_the_row_button_save_attachments(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let (f, session, thread, window) = view_with_own(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("a.pdf");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"pdf").unwrap();
        let one = json!({"id": "a1", "srcURL": file.to_string_lossy(), "fileName": "a.pdf"});
        let two = json!({"id": "a2", "srcURL": file.to_string_lossy(), "fileName": "b.pdf"});
        session.update(cx, |s, cx| {
            s.state_mut(cx).upsert_messages(
                "c2",
                &[
                    json!({"id": "files", "chatID": "c2", "senderID": "ana", "text": "two files",
                    "sortKey": "95", "timestamp": chrono::Utc::now().to_rfc3339(),
                    "attachments": [one.clone(), two]}),
                ],
                chrono::Utc::now().timestamp_millis(),
            );
        });
        until(cx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:files")
        });
        let asked = Rc::new(RefCell::new(Vec::new()));
        session.update(cx, |s, _| {
            let asked = asked.clone();
            // Every dialog is cancelled: only what was asked is of interest.
            s.set_save_chooser(move |_, name, _| {
                asked.borrow_mut().push(name.to_owned());
                gpui::Task::ready(None)
            });
        });
        // The menu entry saves all of the message's files.
        window
            .update(cx, |view, window, cx| {
                view.open_menu("files", (1.0, 2.0), cx);
                view.choose(Action::Download, window, cx);
            })
            .unwrap();
        until(cx, &session, |_| asked.borrow().len() == 2);
        assert_eq!(*asked.borrow(), ["a.pdf", "b.pdf"]);
        // The button on a row saves that file, and does not open it.
        let opened = Rc::new(RefCell::new(0));
        let avatars = window
            .read_with(cx, |view, _| view.avatars.clone())
            .unwrap();
        avatars.update(cx, |avatars, _| {
            let opened = opened.clone();
            avatars.set_opener(move |_, _, _| {
                *opened.borrow_mut() += 1;
                Ok(())
            });
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let button = vcx
            .debug_bounds("save-files-0")
            .expect("the row has a save button");
        vcx.simulate_click(button.center(), gpui::Modifiers::default());
        until(&mut vcx, &session, |_| asked.borrow().len() == 3);
        assert_eq!(asked.borrow()[2], "a.pdf");
        vcx.run_until_parked();
        assert_eq!(*opened.borrow(), 0);
    }

    #[gpui::test]
    fn a_right_click_on_a_picture_opens_its_own_menu(cx: &mut TestAppContext) {
        use crate::model::picture_menu::{COPIED, PictureAction};
        use std::cell::RefCell;
        use std::rc::Rc;
        let (f, session, thread, window) = view_with_own(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("cat.png");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(&file, &png).unwrap();
        let address = file.to_string_lossy().into_owned();
        session.update(cx, |s, cx| {
            s.state_mut(cx).upsert_messages(
                "c2",
                &[
                    json!({"id": "pic", "chatID": "c2", "senderID": "ana", "text": "a cat",
                    "sortKey": "95", "timestamp": chrono::Utc::now().to_rfc3339(),
                    "attachments": [{"id": "p1", "type": "img", "srcURL": address,
                        "fileName": "cat.png", "mimeType": "image/png"}]}),
                ],
                chrono::Utc::now().timestamp_millis(),
            );
        });
        until(cx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:pic")
        });
        let asked = Rc::new(RefCell::new(Vec::new()));
        session.update(cx, |s, _| {
            let asked = asked.clone();
            s.set_save_chooser(move |_, name, _| {
                asked.borrow_mut().push(name.to_owned());
                gpui::Task::ready(None)
            });
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        // The picture is drawn once its file has been found.
        let mut place = None;
        for _ in 0..200 {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            place = vcx.debug_bounds("picture-pic-0");
            if place.is_some() {
                break;
            }
            vcx.executor()
                .timer(std::time::Duration::from_millis(20))
                .detach();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let place = place.expect("the picture is drawn");
        // The viewer would be given this picture, the only one here.
        let source = thread.read_with(&vcx, |t, _| {
            t.items()
                .iter()
                .find_map(|item| match item {
                    ThreadItem::Message(row) if row.id == "pic" => {
                        Some(row.attachments[0].source.clone())
                    }
                    _ => None,
                })
                .unwrap()
        });
        let (pictures, at) = window
            .read_with(&vcx, |view, cx| view.gallery(&source, cx))
            .unwrap()
            .expect("the picture is known");
        assert_eq!(at, 0);
        assert_eq!(pictures.len(), 1);
        assert_eq!(
            (pictures[0].path.clone(), pictures[0].name.as_str()),
            (file.clone(), "cat.png")
        );
        assert!(
            window
                .read_with(&vcx, |view, cx| view.gallery("{\"id\":\"none\"}", cx))
                .unwrap()
                .is_none()
        );
        vcx.simulate_mouse_down(
            place.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            place.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        let (menu, popup) = window
            .update(&mut vcx, |view, _, _| {
                (view.picture_menu().cloned(), view.popup().cloned())
            })
            .unwrap();
        let menu = menu.expect("the picture menu is open");
        assert_eq!(popup, None, "the message menu stays shut");
        assert_eq!(menu.name, "cat.png");

        // Copy file name: the name in the message, and the file's own
        // when that is another.
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                view.choose_picture(PictureAction::CopyName, window, cx);
                assert_eq!(view.picture_menu(), None);
            })
            .unwrap();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some(picture_menu::file_name(&menu.name, &menu.path))
        );
        assert!(
            picture_menu::file_name(&menu.name, &menu.path).starts_with("cat.png"),
            "{}",
            picture_menu::file_name(&menu.name, &menu.path)
        );

        window
            .update(&mut vcx, |view, _, cx| {
                view.open_picture_menu(menu.clone(), cx)
            })
            .unwrap();

        // Copy image address: the address Beeper gave. The menu closes.
        window
            .update(&mut vcx, |view, window, cx| {
                view.choose_picture(PictureAction::CopyAddress, window, cx);
                assert_eq!(view.picture_menu(), None);
            })
            .unwrap();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some(address.clone())
        );

        // Copy image: the file's bytes, as a picture.
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                view.choose_picture(PictureAction::Copy, window, cx);
            })
            .unwrap();
        until(&mut vcx, &session, |s| {
            s.toast().is_some_and(|t| t.text == COPIED && !t.error)
        });
        let copied = vcx.read_from_clipboard().expect("something was copied");
        match copied.entries() {
            [gpui::ClipboardEntry::Image(image)] => {
                assert_eq!(image.format, gpui::ImageFormat::Png);
                let back = image::load_from_memory(&image.bytes).unwrap();
                assert_eq!((back.width(), back.height()), (4, 4));
            }
            other => panic!("not a picture: {other:?}"),
        }

        // A file that is not a picture, whatever its name says: nothing is
        // copied and the toast says why.
        std::fs::write(&file, b"not a picture").unwrap();
        vcx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                view.choose_picture(PictureAction::Copy, window, cx);
            })
            .unwrap();
        until(&mut vcx, &session, |s| {
            s.toast()
                .is_some_and(|t| t.text == crate::model::picture_menu::NOT_AN_IMAGE && t.error)
        });
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some("before".to_owned())
        );
        // A file that is gone.
        std::fs::remove_file(&file).unwrap();
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                view.choose_picture(PictureAction::Copy, window, cx);
            })
            .unwrap();
        until(&mut vcx, &session, |s| {
            s.toast()
                .is_some_and(|t| t.text == crate::model::picture_menu::COPY_FAILED && t.error)
        });
        std::fs::write(&file, &png).unwrap();

        // A click on a drawn entry does what the entry says.
        vcx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        window
            .update(&mut vcx, |view, _, cx| {
                view.open_picture_menu(menu.clone(), cx)
            })
            .unwrap();
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let entry = vcx
            .debug_bounds("picture-menu-3")
            .expect("the menu is drawn");
        vcx.simulate_click(entry.center(), gpui::Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(
            vcx.read_from_clipboard().and_then(|item| item.text()),
            Some(address.clone())
        );
        assert_eq!(
            window
                .update(&mut vcx, |view, _, _| view.picture_menu().cloned())
                .unwrap(),
            None
        );

        // Save image...: the dialog is asked for that file.
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                view.choose_picture(PictureAction::Save, window, cx);
            })
            .unwrap();
        until(&mut vcx, &session, |_| asked.borrow().len() == 1);
        assert_eq!(asked.borrow()[0], "cat.png");

        // Escape closes the menu.
        window
            .update(&mut vcx, |view, window, cx| {
                view.open_picture_menu(menu.clone(), cx);
                assert!(view.escape(window, cx));
                assert_eq!(view.picture_menu(), None);
            })
            .unwrap();
    }

    #[gpui::test]
    fn an_animated_gif_is_played_here_and_its_menu_stops_and_starts_it(cx: &mut TestAppContext) {
        use crate::model::picture_menu::PictureAction;
        let (f, session, thread, window) = view_with_own(cx);
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let (moving, still) = (media.join("dance.gif"), media.join("one.gif"));
        std::fs::write(&moving, crate::ui::gif::gif_bytes(3, 2000)).unwrap();
        std::fs::write(&still, crate::ui::gif::gif_bytes(1, 2000)).unwrap();
        let attachment = |id: &str, file: &std::path::Path| {
            json!({"id": id, "type": "img", "srcURL": file.to_string_lossy(),
                "fileName": file.file_name().unwrap().to_string_lossy(), "mimeType": "image/gif"})
        };
        session.update(cx, |s, cx| {
            s.state_mut(cx).upsert_messages(
                "c2",
                &[
                    json!({"id": "gifs", "chatID": "c2", "senderID": "ana", "text": "look",
                    "sortKey": "95", "timestamp": chrono::Utc::now().to_rfc3339(),
                    "attachments": [attachment("g1", &moving), attachment("g2", &still)]}),
                ],
                chrono::Utc::now().timestamp_millis(),
            );
        });
        until(cx, &thread, |t| {
            t.items().iter().any(|i| i.key() == "msg:gifs")
        });
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        // Drawn until both files have been read.
        let mut places = None;
        for _ in 0..400 {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            let known = window
                .update(&mut vcx, |view, _, cx| view.animation(&moving, cx))
                .unwrap();
            places = vcx
                .debug_bounds("picture-gifs-0")
                .zip(vcx.debug_bounds("picture-gifs-1"));
            if known.is_some() && places.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let (first, second) = places.expect("both pictures are drawn");
        let state = |vcx: &mut gpui::VisualTestContext, file: &std::path::Path| {
            window
                .update(vcx, |view, _, cx| view.animation(file, cx))
                .unwrap()
        };
        assert_eq!(state(&mut vcx, &moving), Some(false), "it plays");
        assert_eq!(state(&mut vcx, &still), None, "one frame is a picture");

        // The menu of the playing GIF offers to pause it, and then to play.
        vcx.simulate_mouse_down(
            first.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            first.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("picture-menu-5").is_some(), "six entries");
        let entry = vcx.debug_bounds("picture-menu-0").unwrap();
        vcx.simulate_click(entry.center(), gpui::Modifiers::default());
        vcx.run_until_parked();
        assert_eq!(state(&mut vcx, &moving), Some(true), "paused");
        window
            .update(&mut vcx, |view, window, cx| {
                assert_eq!(view.picture_menu(), None);
                let menu = PictureMenu {
                    message_id: "gifs".into(),
                    source: String::new(),
                    path: moving.clone(),
                    name: "dance.gif".into(),
                    pixels: None,
                    open: crate::model::thread::OpenAction::Launch,
                    at: (1.0, 1.0),
                };
                view.open_picture_menu(menu, cx);
                view.choose_picture(PictureAction::ToggleAnimation, window, cx);
            })
            .unwrap();
        assert_eq!(state(&mut vcx, &moving), Some(false), "playing again");

        // The still one has the plain menu.
        vcx.simulate_mouse_down(
            second.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            second.center(),
            gpui::MouseButton::Right,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();
        vcx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(vcx.debug_bounds("picture-menu-4").is_some());
        assert!(vcx.debug_bounds("picture-menu-5").is_none());

        // Leaving the chat forgets the frames.
        thread.update(&mut vcx, |t, cx| t.open("c1", cx));
        for _ in 0..200 {
            vcx.run_until_parked();
            if state(&mut vcx, &moving).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(state(&mut vcx, &moving), None);
        // Back in the chat it is read again, and it is as the reader left
        // it: playing without end, not three loops from the start.
        thread.update(&mut vcx, |t, cx| t.open("c2", cx));
        for _ in 0..400 {
            vcx.run_until_parked();
            vcx.update(|window, cx| {
                let _ = window.draw(cx);
            });
            if state(&mut vcx, &moving).is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(state(&mut vcx, &moving), Some(false));
    }
}
