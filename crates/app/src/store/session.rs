//! The signed-in session: whether the app is connected, the chats, and
//! which chat is open. Ported from `main.js` (`boot`, `enterApp`,
//! `loadChats`, `subscribeVisibleChats`, `wireConnectScreen`).

use crate::model::chat_actions::{
    CONFIRM_ATTEMPTS, CONFIRM_DELAY_MS, PINNED_NOTE, UNPINNED_NOTE, UNREAD_NOTE, UPDATED_NOTE,
    Verdict, archive_note, archive_override,
};
use crate::model::message_menu::{DELETED_HERE_NOTE, HIDDEN_NOTE, SHOWN_NOTE};
use std::collections::{HashMap, HashSet};

use crate::model::menu::{API_DOCS_URL, Command};
use crate::model::theme::{text_scale_from_setting, text_scale_step};
use bb_core::chat_preview::merge_chat_summary;
use bb_core::client::Paging;
use bb_core::events::EventStatus;
use bb_core::focus_read::{FocusRead, should_mark_on_return};

/// How long a failed mark is left alone, as in the Electron app.
const MARK_RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

use bb_core::model::Message;
use bb_core::model::{Account, Attachment, Chat};
use bb_core::service::{Bootstrap, Discovery};
use bb_core::settings::Settings;
use bb_core::state::State;
use bb_core::type_read::{TypeRead, should_mark_on_typing};
use bb_core::unread::chat_is_unread;
use bb_core::update::Release;
use gpui::Context;
use serde_json::Value;

use super::backend::Backend;
use crate::model::download;
use crate::model::layout;

/// How many chats one page of the list holds.
pub const CHAT_PAGE: u32 = 100;
/// How stale the chat list may be before returning to the window reads it
/// again.
pub const INBOX_REFRESH_AGE_MS: i64 = 60_000;
/// How many chats the live stream follows, besides the open one.
pub const SUBSCRIBE_LIMIT: usize = 50;

/// Which write of the settings carries what the dialog chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Carried {
    /// None: the dialog asked for nothing, or it has been answered.
    No,
    /// The one being written now.
    Written,
    /// The next one, which waits for the one being written.
    Waiting,
}

/// How the save asked for by the settings dialog is going.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogSave {
    /// Nothing was asked for.
    Idle,
    Saving,
    Saved,
    /// It could not be saved, and why.
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Starting,
    Connect,
    Main,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillState {
    Unknown,
    Ok,
    Bad,
    Busy,
}

/// The status line of the connect screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pill {
    pub state: PillState,
    pub label: String,
}

impl Pill {
    fn new(state: PillState, label: impl Into<String>) -> Pill {
        Pill {
            state,
            label: label.into(),
        }
    }
}

/// What the connect screen is waiting for, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    No,
    Approval,
    Token,
}

/// The list of MCP tools, while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolsList {
    /// Still being read from Beeper.
    pub loading: bool,
    pub rows: Vec<crate::model::mcp_tools::Row>,
}

/// The list of pictures and videos, while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Gallery {
    /// The chat it is held to. Nothing for all chats.
    pub chat_id: Option<String>,
    /// Which reading this is. An answer to an earlier one is not taken.
    pub reading: u64,
    pub entries: Vec<crate::model::gallery::Entry>,
    /// Whether more are stored than are listed.
    pub more: bool,
    pub loading: bool,
    /// The time the next page is read before.
    pub before: Option<bb_core::history::store::FilesBefore>,
}

/// What the dialog over the message box offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertKind {
    /// Saved replies and the texts sent most often.
    Replies,
    /// Emoji, found by name.
    Emoji,
}

/// The list of the people in a chat, while it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Members {
    pub chat_id: String,
    /// Which opening of the list this is. An answer to an earlier one is
    /// not taken.
    pub opening: u64,
    /// Phone numbers from Beeper's own store, by participant id. Empty
    /// until they have been read.
    pub numbers: HashMap<String, String>,
    /// How much of the chat is stored on this device. Nothing until it
    /// has been counted.
    pub stored: Option<crate::model::chat_info::Stored>,
}

/// Where a check for a newer build stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    /// The update is on its way to this machine.
    Downloading(Release),
    /// The update is here, checked, at this path, for this kind of copy.
    Ready(Release, std::path::PathBuf, bb_core::update::Copy),
    Failed(String),
}

impl UpdateState {
    /// One line for the About section and the banner.
    pub fn text(&self) -> String {
        match self {
            UpdateState::Idle => String::new(),
            UpdateState::Checking => "Checking...".to_owned(),
            UpdateState::UpToDate => "You have the newest build.".to_owned(),
            UpdateState::Available(release) => {
                format!("{} {} is available.", crate::PRODUCT, release.version)
            }
            UpdateState::Downloading(release) => {
                format!("Downloading {} {}...", crate::PRODUCT, release.version)
            }
            UpdateState::Ready(release, _, _) => format!(
                "{} {} is downloaded. Restart to install it.",
                crate::PRODUCT,
                release.version
            ),
            UpdateState::Failed(reason) => reason.clone(),
        }
    }
}

pub struct Session {
    backend: Backend,
    state: State,
    settings: Settings,
    phase: Phase,
    pill: Pill,
    connect_error: Option<String>,
    busy: Busy,
    active_chat: Option<String>,
    /// A chat and the message it is to be shown at.
    focus_message: Option<(String, String)>,
    /// That message as Beeper gave it, when the store may not lead to it.
    focus_extra: Option<Value>,
    /// The attachments that wait to be saved, and whether the sequence
    /// that asks for each is running.
    save_queue: std::collections::VecDeque<Attachment>,
    saving: bool,
    /// What asks where a file is saved, when it is not the system's dialog.
    #[allow(clippy::type_complexity)]
    save_chooser: Option<
        std::rc::Rc<
            dyn Fn(
                &std::path::Path,
                &str,
                &mut gpui::App,
            ) -> gpui::Task<Option<std::path::PathBuf>>,
        >,
    >,
    live_status: EventStatus,
    /// What the live stream last said about itself: why it dropped, or
    /// when it will try again.
    live_detail: String,
    window_active: bool,
    /// Shows desktop notifications. None where there is no way to.
    toaster: Option<std::rc::Rc<dyn crate::store::notifier::Toaster>>,
    /// The message a reminder shown in a chat was about, until the
    /// notification is clicked.
    reminded: HashMap<String, String>,
    /// How many messages were set for later in this run, to tell them
    /// apart.
    later_made: u64,
    gallery_readings: u64,
    /// Installs a newer build. Without one, updates are only announced.
    updater: Option<std::rc::Rc<dyn crate::store::updater::Updater>>,
    /// Addresses release files may come from.
    update_downloads: String,
    /// Bytes of the update written so far and expected.
    update_progress: std::sync::Arc<(std::sync::atomic::AtomicU64, std::sync::atomic::AtomicU64)>,
    /// Counts downloads, so that the end of one that was dismissed is
    /// not taken for the end of the next.
    update_download: u64,
    /// The helper has the update; the app is to quit.
    quit_wanted: bool,
    /// A failed save of the settings was told and none has worked since.
    save_failure_said: bool,
    /// The message box should take the keyboard: now, and once more when
    /// the window comes to the front.
    composer_focus_asked: bool,
    composer_focus_on_return: bool,
    /// The taskbar button, where there is one to reach; the count last put
    /// on it, and whether it is flashing.
    taskbar: Option<std::rc::Rc<dyn crate::store::taskbar::Taskbar>>,
    tray: Option<std::rc::Rc<dyn crate::store::tray::Tray>>,
    tray_applied: Option<crate::model::tray::Shown>,
    /// The window is hidden in the notification area.
    window_hidden: bool,
    badge_applied: Option<u32>,
    /// A menu command waiting for the views to do it.
    window_command: Option<Command>,
    /// Beeper's answer about the chat that was just opened, until the
    /// thread takes it.
    opened_chat: Option<(String, Value)>,
    flashing: bool,
    /// Counts sign-ins and sign-outs, so an answer that belongs to an
    /// earlier session is dropped.
    epoch: u64,
    /// Counts chat list loads, so an older load cannot overwrite a newer one.
    chat_load: u64,
    discovery_load: u64,
    /// The sidebar width the user asked for.
    sidebar_width: f32,
    width_change: u64,
    /// Counts the reports of the window moving, so only the last is saved.
    window_change: u64,
    /// The last thing the window said about itself, and the last place
    /// it had while it was not maximized.
    last_window: Option<bb_core::window_bounds::WindowState>,
    last_windowed: Option<bb_core::window_bounds::Rect>,
    /// The settings dialog is showing.
    settings_open: bool,
    menu_open: bool,
    /// The list of keys is open.
    shortcuts_open: bool,
    /// How the save asked for by the settings dialog is going.
    dialog_save: DialogSave,
    /// Which write carries the dialog's choices.
    dialog_carried: Carried,
    toast: Option<Toast>,
    share: Option<(Message, Option<Chat>)>,
    members: Option<Members>,
    member_openings: u64,
    new_chat_open: bool,
    /// The dialog that asks for a day to go to in the open chat.
    date_open: bool,
    /// The dialog that puts something in the message box, while open.
    insert_open: Option<InsertKind>,
    /// The list of starred messages is open.
    starred_open: bool,
    /// A chat and message a list asked to have opened.
    pending_jump: Option<(String, String)>,
    /// The pictures and videos of the chats, while their list is open.
    gallery: Option<Gallery>,
    /// Text a dialog asked to have put in the message box.
    pending_insert: Option<String>,
    /// The short texts sent most often, once they have been read.
    frequent_replies: Option<Vec<(String, u64)>>,
    /// Scheduled messages that are being sent right now.
    sending_later: HashSet<String>,
    /// The waiting messages Beeper has taken. One of them that comes
    /// back from the settings file, because its removal was not written,
    /// is not sent again.
    sent_later: HashSet<String>,
    /// What a save could not write. It is written with the next save.
    unsaved: Option<serde_json::Map<String, Value>>,
    tools: Option<ToolsList>,
    /// Counts the openings of the tools list. An answer for an earlier
    /// one is not shown.
    tools_asked: u64,
    creating_chat: bool,
    jobs: crate::model::jobs::Panel,
    jobs_clock: Box<dyn Fn() -> u64>,
    /// When the panel is next looked at by the clock alone.
    jobs_wake: Option<u64>,
    /// A job that fetched messages has ended since the totals were read.
    jobs_fetched: bool,
    /// The actions on chats (chat, which one) that are on their way.
    acting: std::collections::HashSet<(String, &'static str)>,
    /// Counts toasts, so each one's time is its own.
    toasts: u64,
    /// The last check for updates was asked for by the user, so its answer
    /// is shown even when there is nothing new.
    update_asked: bool,
    update_running: bool,
    /// A settings change is being written.
    saving_files: bool,
    /// Settings changes made while another was being written.
    waiting_save: Option<serde_json::Map<String, Value>>,
    update: UpdateState,
    /// Where the list of releases is read from.
    update_url: String,
    /// Whether the daily check has been started.
    update_timer: bool,
    mute_timer: bool,
    /// What Beeper said about itself when last asked.
    discovery: Option<Discovery>,
    /// Chats Beeper is being told have been read.
    marks_in_flight: HashSet<String>,
    /// When marking a chat read last failed.
    failed_marks: HashMap<String, std::time::Instant>,
    /// When the chat list was last read again for a returning user.
    last_inbox_refresh_ms: i64,
}

/// The pill for an answer from discovery.
pub fn pill_for(discovery: Option<&Discovery>) -> Pill {
    let Some(discovery) = discovery else {
        return Pill::new(PillState::Bad, "Could not reach Beeper Desktop");
    };
    if !discovery.reachable {
        let reason = discovery.error.clone().filter(|e| !e.is_empty());
        return Pill::new(
            PillState::Bad,
            reason.unwrap_or_else(|| "Beeper Desktop is not reachable".to_owned()),
        );
    }
    let info = discovery.info.as_ref();
    let version = info
        .and_then(|i| i.pointer("/app/version"))
        .map(|v| {
            v.as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string())
        })
        .unwrap_or_else(|| "undefined".to_owned());
    let mcp = info
        .and_then(|i| i.pointer("/server/mcp_enabled"))
        .is_some_and(|v| v.as_bool().unwrap_or(false));
    let mcp = if mcp { " \u{b7} MCP on" } else { "" };
    Pill::new(PillState::Ok, format!("Beeper {version} detected{mcp}"))
}

/// Whether an address in a message may be handed to the system to open.
pub fn is_openable(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
}

/// The items of a list answer: Beeper sends either an array or an object
/// with `items`.
fn items_of(value: &Value) -> &[Value] {
    value
        .as_array()
        .or_else(|| value.get("items").and_then(Value::as_array))
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

impl Session {
    pub fn new(backend: Backend, _cx: &mut Context<Session>) -> Session {
        let settings = backend.service().settings_get();
        Session {
            sidebar_width: layout::preferred_from_setting(Some(settings.sidebar_width)),
            width_change: 0,
            window_change: 0,
            last_window: None,
            last_windowed: None,
            settings_open: false,
            menu_open: false,
            shortcuts_open: false,
            dialog_save: DialogSave::Idle,
            dialog_carried: Carried::No,
            toast: None,
            share: None,
            members: None,
            member_openings: 0,
            new_chat_open: false,
            date_open: false,
            insert_open: None,
            starred_open: false,
            pending_insert: None,
            pending_jump: None,
            gallery: None,
            frequent_replies: None,
            sending_later: HashSet::new(),
            sent_later: HashSet::new(),
            unsaved: None,
            tools: None,
            tools_asked: 0,
            creating_chat: false,
            jobs: crate::model::jobs::Panel::new(),
            jobs_clock: {
                // Not the wall clock: that one can be set back.
                let start = std::time::Instant::now();
                Box::new(move || start.elapsed().as_millis() as u64)
            },
            jobs_wake: None,
            jobs_fetched: false,
            acting: std::collections::HashSet::new(),
            toasts: 0,
            update_asked: false,
            update_running: false,
            saving: false,
            waiting_save: None,
            update: UpdateState::Idle,
            update_url: backend.update_url().to_owned(),
            update_timer: false,
            mute_timer: false,
            discovery: None,
            marks_in_flight: HashSet::new(),
            failed_marks: HashMap::new(),
            last_inbox_refresh_ms: 0,
            backend,
            state: State::new(),
            settings,
            phase: Phase::Starting,
            pill: Pill::new(PillState::Unknown, "Checking Beeper Desktop\u{2026}"),
            connect_error: None,
            busy: Busy::No,
            active_chat: None,
            focus_message: None,
            focus_extra: None,
            save_queue: std::collections::VecDeque::new(),
            saving_files: false,
            save_chooser: None,
            live_status: EventStatus::Idle,
            live_detail: String::new(),
            window_active: true,
            toaster: None,
            reminded: HashMap::new(),
            later_made: 0,
            gallery_readings: 0,
            updater: None,
            update_downloads: bb_core::update::DOWNLOADS.to_owned(),
            update_progress: Default::default(),
            update_download: 0,
            quit_wanted: false,
            save_failure_said: false,
            composer_focus_asked: false,
            composer_focus_on_return: false,
            taskbar: None,
            badge_applied: None,
            tray: None,
            tray_applied: None,
            window_hidden: false,
            window_command: None,
            opened_chat: None,
            flashing: false,
            epoch: 0,
            chat_load: 0,
            discovery_load: 0,
        }
    }

    pub fn backend(&self) -> &Backend {
        &self.backend
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn pill(&self) -> &Pill {
        &self.pill
    }

    pub fn connect_error(&self) -> Option<&str> {
        self.connect_error.as_deref()
    }

    pub fn busy(&self) -> Busy {
        self.busy
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// The state, to change. Everything drawn from it is drawn again.
    pub fn state_mut(&mut self, cx: &mut Context<Self>) -> &mut State {
        cx.notify();
        &mut self.state
    }

    /// The state, to change it without telling anyone yet. The caller
    /// tells when something did change.
    pub fn state_mut_quiet(&mut self) -> &mut State {
        &mut self.state
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn active_chat(&self) -> Option<&str> {
        self.active_chat.as_deref()
    }

    pub fn live_status(&self) -> EventStatus {
        self.live_status
    }

    /// The reason behind the live status, when the stream gave one. The
    /// reason a connection was lost is kept while it is being retried, since
    /// "retrying in 4s" alone does not say what is wrong.
    pub fn live_detail(&self) -> &str {
        &self.live_detail
    }

    pub fn set_live_status(&mut self, status: EventStatus, cx: &mut Context<Self>) {
        self.set_live(status, "", cx);
    }

    pub fn set_live(&mut self, status: EventStatus, detail: &str, cx: &mut Context<Self>) {
        let detail = match status {
            EventStatus::Ready | EventStatus::Connected | EventStatus::Idle => String::new(),
            // Between attempts the stream only says when the next one is.
            EventStatus::Reconnecting | EventStatus::Connecting => self.live_detail.clone(),
            _ => detail.to_owned(),
        };
        if self.live_status != status || self.live_detail != detail {
            self.live_status = status;
            self.live_detail = detail;
            cx.notify();
        }
    }

    pub fn update(&self) -> &UpdateState {
        &self.update
    }

    /// Reads the releases from another address. For tests.
    /// Whether a check for a newer build is under way.
    pub fn update_running(&self) -> bool {
        self.update_running
    }

    pub fn set_update_url(&mut self, url: String) {
        self.update_url = url;
    }

    /// Reads the list of releases and the release files from other
    /// addresses. For tests, which must not ask GitHub.
    pub fn set_update_source(&mut self, url: String, downloads: String) {
        self.update_url = url;
        self.update_downloads = downloads;
    }

    pub fn set_updater(&mut self, updater: std::rc::Rc<dyn crate::store::updater::Updater>) {
        self.updater = Some(updater);
    }

    /// Hides the news of a newer build until the next check. A download
    /// on its way is given up.
    pub fn dismiss_update(&mut self, cx: &mut Context<Self>) {
        self.update = UpdateState::Idle;
        self.update_download += 1;
        cx.notify();
    }

    /// The file that updates this copy, when a newer build was found and
    /// this copy can update itself.
    fn update_file(&self) -> Option<(Release, bb_core::update::Download, bb_core::update::Copy)> {
        let UpdateState::Available(release) = &self.update else {
            return None;
        };
        let copy = self.updater.as_ref()?.copy()?;
        let download = release.download(copy)?.clone();
        Some((release.clone(), download, copy))
    }

    /// Whether the newer build that was found can be downloaded and
    /// installed from here.
    pub fn can_install_update(&self) -> bool {
        self.update_file().is_some()
    }

    /// Whether a downloaded update waits for the restart.
    pub fn update_ready(&self) -> bool {
        matches!(self.update, UpdateState::Ready(..))
    }

    /// How much of the update has arrived, in hundredths, while it is
    /// downloading and its size is known.
    pub fn update_percent(&self) -> Option<u8> {
        use std::sync::atomic::Ordering::Relaxed;
        if !matches!(self.update, UpdateState::Downloading(_)) {
            return None;
        }
        let (done, total) = (
            self.update_progress.0.load(Relaxed),
            self.update_progress.1.load(Relaxed),
        );
        (total > 0).then(|| (done.min(total) * 100 / total) as u8)
    }

    /// Downloads the newer build and checks it. Nothing is installed yet.
    pub fn download_update(&mut self, cx: &mut Context<Self>) {
        use std::sync::atomic::Ordering::Relaxed;
        let Some((release, download, copy)) = self.update_file() else {
            return;
        };
        self.update = UpdateState::Downloading(release.clone());
        self.update_download += 1;
        let mine = self.update_download;
        let progress = std::sync::Arc::new((
            std::sync::atomic::AtomicU64::new(0),
            std::sync::atomic::AtomicU64::new(0),
        ));
        self.update_progress = progress.clone();
        cx.notify();
        let dir = self
            .backend
            .service()
            .dirs()
            .data
            .join(crate::store::updater::UPDATE_DIR);
        let work = self.backend.run(move |_| async move {
            bb_core::update::fetch(&download, &dir, |done, total| {
                progress.0.store(done, Relaxed);
                progress.1.store(total, Relaxed);
            })
            .await
        });
        // The bar shows how far the download is.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                let going = this.update(cx, |this, cx| {
                    let going = this.update_download == mine
                        && matches!(this.update, UpdateState::Downloading(_));
                    if going {
                        cx.notify();
                    }
                    going
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                if this.update_download != mine {
                    // Dismissed meanwhile. The file stays until the next
                    // start: a later download may be the same file.
                    return;
                }
                match answer {
                    Some(Ok(file)) => this.update = UpdateState::Ready(release, file, copy),
                    failed => {
                        // The newer build is still offered, to try again.
                        this.update = UpdateState::Available(release);
                        let why = match failed {
                            Some(Err(error)) => error.to_string(),
                            _ => "The update was not installed.".to_owned(),
                        };
                        this.say(why, true, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Hands the downloaded update to the helper and asks the app to
    /// quit. The helper installs it and starts the app again.
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        let UpdateState::Ready(_, file, copy) = &self.update else {
            return;
        };
        let Some(updater) = self.updater.clone() else {
            return;
        };
        let result = self
            .backend
            .service()
            .dirs()
            .data
            .join(crate::store::updater::RESULT_FILE);
        match updater.hand_over(*copy, file, &result) {
            Ok(()) => self.quit_wanted = true,
            Err(why) => {
                self.update = UpdateState::Failed(why);
                self.update_asked = true;
            }
        }
        cx.notify();
    }

    /// Whether the app is to quit for an update. Asked once.
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit_wanted)
    }

    /// Tells how the update before this start went, and removes what it
    /// left behind.
    fn report_last_update(&mut self, cx: &mut Context<Self>) {
        let data = self.backend.service().dirs().data.clone();
        crate::store::updater::clean_leftovers(
            &data.join(crate::store::updater::UPDATE_DIR),
            crate::store::updater::LEFTOVER_AFTER,
        );
        let note = data.join(crate::store::updater::RESULT_FILE);
        if let Some(outcome) = bb_core::update_apply::take_result(&note) {
            self.say(outcome.message(), !outcome.ok(), cx);
        }
    }

    /// Whether a menu is open: one of the menu bar, or that of a chat's row.
    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn set_menu_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.menu_open != open {
            self.menu_open = open;
            cx.notify();
        }
    }

    /// Whether something is open on top of the window that takes the
    /// keys: the settings dialog, a menu, the share dialog, the list of
    /// people or the New chat dialog.
    pub fn covered(&self) -> bool {
        self.menu_open || self.dialog_open()
    }

    /// Whether a dialog is open. Another one does not open over it.
    fn dialog_open(&self) -> bool {
        self.settings_open
            || self.shortcuts_open
            || self.share.is_some()
            || self.members().is_some()
            || self.new_chat_open
            || self.date_open
            || self.insert_open.is_some()
            || self.starred_open
            || self.gallery.is_some()
            || self.tools.is_some()
    }

    /// Whether any chat has something unread: the mark-all-read button
    /// is only there when it would do something.
    pub fn anything_unread(&self) -> bool {
        // Across every chat, not only the ones the list shows now: the
        // action is not held to the view either.
        self.state.chat_list().iter().any(|chat| {
            chat.merged_into_chat_id.as_deref().unwrap_or("").is_empty() && chat.unread() > 0
        })
    }

    /// Marks every chat with something unread as read, a few at a time,
    /// and says once how it went.
    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        use crate::model::sidebar::{MARK_ALL_BATCH, mark_all_text};
        if self.phase != Phase::Main {
            return;
        }
        let ids: Vec<String> = bb_core::mark_all_read::mark_all_targets(self.state.chat_list())
            .iter()
            .map(|chat| chat.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        // At once, so the list settles on the click and not on the last
        // of however many round trips this takes.
        for id in &ids {
            self.state
                .upsert_chat(&serde_json::json!({"id": id, "unreadCount": 0}));
        }
        cx.notify();
        let epoch = self.epoch;
        let ids_asked = ids.len();
        let work = self.backend.run(move |service| async move {
            bb_core::mark_all_read::in_batches(ids, MARK_ALL_BATCH, |id| {
                let service = service.clone();
                async move { service.chats_mark_read_now(&id).await.is_ok() }
            })
            .await
        });
        cx.spawn(async move |this, cx| {
            let asked = ids_asked;
            // No answer at all counts as every one of them failing.
            let results = work.await.unwrap_or_else(|| vec![false; asked]);
            this.update(cx, |this, cx| {
                if this.epoch != epoch || this.phase != Phase::Main {
                    return;
                }
                let marked = results.iter().filter(|ok| **ok).count();
                let failed = results.len() - marked;
                // One line for all of it: a toast a chat is not a report.
                let (text, error) = mark_all_text(marked, failed);
                this.say(text, error, cx);
                // A chat whose write failed still says it is read. The
                // list is read again from Beeper to put that right.
                if failed > 0 {
                    this.load_chats(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The list of MCP tools, while it is open.
    pub fn tools(&self) -> Option<&ToolsList> {
        self.tools.as_ref()
    }

    /// Opens the list of what Beeper's MCP server offers, in place of the
    /// settings it is opened from, and reads it.
    pub fn open_tools(&mut self, cx: &mut Context<Self>) {
        // From the settings, which it takes the place of. Not over any
        // other dialog, and only when connected.
        let other = self.share.is_some()
            || self.members().is_some()
            || self.new_chat_open
            || self.tools.is_some();
        if other || self.phase != Phase::Main {
            return;
        }
        self.settings_open = false;
        self.tools = Some(ToolsList {
            loading: true,
            rows: Vec::new(),
        });
        self.tools_asked += 1;
        let asked = self.tools_asked;
        cx.notify();
        let work = self
            .backend
            .run(|service| async move { service.mcp_tools().await });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                // Closed, or opened again, in the meantime.
                if this.tools_asked != asked || this.tools.is_none() {
                    return;
                }
                // A reading that failed shows as no tools, and the
                // failure is said, as in the Electron app.
                let tools = match answer {
                    Some(Ok(tools)) => tools,
                    Some(Err(error)) => {
                        this.say(error.to_string(), true, cx);
                        Vec::new()
                    }
                    None => Vec::new(),
                };
                this.tools = Some(ToolsList {
                    loading: false,
                    rows: crate::model::mcp_tools::rows(&tools),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn close_tools(&mut self, cx: &mut Context<Self>) {
        if self.tools.take().is_some() {
            self.tools_asked += 1;
            cx.notify();
        }
    }

    /// What the background sync is doing, for the panel in the sidebar,
    /// with each row's chat named.
    /// Counts sign-ins and sign-outs, so an answer for an earlier
    /// account can be told from one for this.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Whether this chat's history is being synced now.
    pub fn chat_syncing(&self, chat_id: &str) -> bool {
        self.jobs.syncing(chat_id)
    }

    pub fn jobs_view(&self) -> (crate::model::jobs::View, Vec<String>) {
        let view = self.jobs.view((self.jobs_clock)());
        let names = view
            .rows
            .iter()
            .map(|row| {
                self.state
                    .chat(&row.chat_id)
                    .map(bb_core::state::chat_title)
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| "Chat".to_owned())
            })
            .collect();
        (view, names)
    }

    /// Reads the jobs and the totals in one reading. At the start it makes
    /// the panel right before the first event; after work that fetched
    /// something it brings the totals up to date.
    fn load_jobs(&mut self, cx: &mut Context<Self>) {
        let work = self
            .backend
            .run(|service| async move { service.history_sync_status().ok() });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let Some(Some(status)) = work.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.epoch != epoch || this.phase != Phase::Main {
                    return;
                }
                let now = (this.jobs_clock)();
                // An event may have come while this was read. The panel
                // keeps whichever is newer.
                for job in status.jobs {
                    this.jobs.ingest_snapshot(job, now);
                }
                this.jobs.set_messages(status.stats.messages);
                this.schedule_jobs(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Has the panel looked at again when the clock alone changes it: a
    /// job that has lasted long enough gets its row, or the list folds.
    fn schedule_jobs(&mut self, cx: &mut Context<Self>) {
        let now = (self.jobs_clock)();
        let Some(wait) = self.jobs.next_change(now) else {
            return;
        };
        let due = now + wait;
        // A wake that is already set for no later than this will do.
        if self.jobs_wake.is_some_and(|set| set > now && set <= due) {
            return;
        }
        self.jobs_wake = Some(due);
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(wait));
        cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |this, cx| {
                if this.jobs_wake != Some(due) {
                    return;
                }
                this.jobs_wake = None;
                this.jobs.tick((this.jobs_clock)());
                cx.notify();
                this.schedule_jobs(cx);
            })
            .ok();
        })
        .detach();
    }

    /// A sync job changed.
    pub fn on_sync(&mut self, job: bb_core::history::sync::Job, cx: &mut Context<Self>) {
        use bb_core::history::sync::JobState;
        if self.phase != Phase::Main {
            return;
        }
        let now = (self.jobs_clock)();
        let before = self.jobs.view(now);
        let chat_id = job.chat_id.clone();
        let was_syncing = self.jobs.syncing(&chat_id);
        // The totals have moved when a job that fetched something ends.
        if matches!(job.state, JobState::Done | JobState::Failed) && job.fetched > 0 {
            self.jobs_fetched = true;
        }
        self.jobs.ingest(job, now);
        // They are read once the work is over, not after every job: the
        // count walks the whole store.
        if self.jobs_fetched && !self.jobs.working() {
            self.jobs_fetched = false;
            self.load_jobs(cx);
        }
        self.schedule_jobs(cx);
        // Progress comes several times a second. Everything that shows
        // the session is drawn again only when the panel changed.
        // The chat heading's button also shows whether its chat is syncing.
        if self.jobs.view(now) != before || self.jobs.syncing(&chat_id) != was_syncing {
            cx.notify();
        }
    }

    /// The caret of the jobs panel.
    pub fn toggle_jobs(&mut self, cx: &mut Context<Self>) {
        let now = (self.jobs_clock)();
        // With no work there is no list to fold. A press then is not
        // taken as a wish for later.
        if !self.jobs.view(now).busy {
            return;
        }
        self.jobs.toggle(now);
        cx.notify();
    }

    /// Sets the clock the jobs panel reads, in milliseconds. For tests.
    pub fn set_jobs_clock(&mut self, clock: impl Fn() -> u64 + 'static) {
        self.jobs_clock = Box::new(clock);
    }

    /// Whether Beeper is creating a chat that was asked for.
    pub fn creating_chat(&self) -> bool {
        self.creating_chat
    }

    /// Has Beeper create a chat. The answer is told in a toast whether or
    /// not the dialog that asked is still open. The new chat is opened
    /// only when it is: a reader who closed the dialog has moved on.
    pub fn create_chat(&mut self, request: bb_core::client::CreateChat, cx: &mut Context<Self>) {
        use crate::model::new_chat;
        if self.creating_chat {
            return;
        }
        self.creating_chat = true;
        cx.notify();
        let work = self
            .backend
            .run(move |service| async move { service.chats_create(&request).await });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.creating_chat = false;
                cx.notify();
                // Signed out in the meantime: nothing of the old account
                // is shown or said.
                if this.phase != Phase::Main {
                    return;
                }
                match answer {
                    Some(Ok(mut chat)) => {
                        let waited = std::mem::take(&mut this.new_chat_open);
                        this.say(new_chat::CREATED, false, cx);
                        if let Some(id) = new_chat::created_id(&chat) {
                            // The answer may name the chat only by `chatID`.
                            if let Some(fields) = chat.as_object_mut() {
                                fields.insert("id".to_owned(), id.clone().into());
                            }
                            this.state.upsert_chat(&chat);
                            this.load_chats(cx);
                            if waited {
                                this.set_active_chat(Some(id), cx);
                            }
                        }
                    }
                    Some(Err(error)) => this.say(error.to_string(), true, cx),
                    None => this.say(new_chat::CREATE_FAILED, true, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn new_chat_open(&self) -> bool {
        self.new_chat_open
    }

    /// Opens the New chat dialog.
    pub fn open_new_chat(&mut self, cx: &mut Context<Self>) {
        // Not over another dialog, and only when connected. A menu does
        // not count: its own entry opens this.
        if self.dialog_open() || self.phase != Phase::Main {
            return;
        }
        self.new_chat_open = true;
        cx.notify();
    }

    pub fn close_new_chat(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.new_chat_open) {
            cx.notify();
        }
    }

    /// The list of people that is open, if one is.
    pub fn members(&self) -> Option<&Members> {
        // A list for a chat that has gone is not open any more.
        self.members
            .as_ref()
            .filter(|members| self.state.chat(&members.chat_id).is_some())
    }

    /// Opens the list of the people in a chat. Their phone numbers are
    /// read from Beeper's own store and arrive a moment later.
    pub fn open_members(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        // Not over a dialog or a menu, and only on a chat that is there.
        if self.covered() {
            return;
        }
        let Some(chat) = self.state.chat(chat_id) else {
            return;
        };
        let ids: Vec<String> = chat
            .participants
            .as_ref()
            .map(|people| people.items.iter().map(|p| p.id.clone()).collect())
            .unwrap_or_default();
        self.member_openings += 1;
        let opening = self.member_openings;
        self.members = Some(Members {
            chat_id: chat_id.to_owned(),
            opening,
            numbers: HashMap::new(),
            stored: None,
        });
        cx.notify();
        // How much of the chat is stored, for the details above the
        // people.
        let asked = chat_id.to_owned();
        let count = self
            .backend
            .run(move |service| async move { service.history_span(&asked) });
        cx.spawn(async move |this, cx| {
            let Some(Ok((count, oldest, newest))) = count.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Some(members) = this
                    .members
                    .as_mut()
                    .filter(|members| members.opening == opening)
                {
                    members.stored = Some(crate::model::chat_info::Stored {
                        count,
                        oldest,
                        newest,
                    });
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        if ids.is_empty() {
            return;
        }
        let work = self
            .backend
            .run(move |service| async move { service.participants_numbers(&ids) });
        cx.spawn(async move |this, cx| {
            let numbers = work.await;
            this.update(cx, |this, cx| {
                this.take_member_numbers(opening, numbers, cx)
            })
            .ok();
        })
        .detach();
    }

    /// The answer to the read of the phone numbers that opening
    /// `opening` of the list asked for. `None` is a read that failed.
    pub fn take_member_numbers(
        &mut self,
        opening: u64,
        numbers: Option<HashMap<String, String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(numbers) = numbers else {
            return;
        };
        if let Some(members) = self
            .members
            .as_mut()
            .filter(|members| members.opening == opening)
        {
            members.numbers = numbers;
            cx.notify();
        }
    }

    pub fn close_members(&mut self, cx: &mut Context<Self>) {
        if self.members.take().is_some() {
            cx.notify();
        }
    }

    /// The message that is being shared, and the chat it is from.
    pub fn share(&self) -> Option<&(Message, Option<Chat>)> {
        self.share.as_ref()
    }

    /// Opens the share dialog on a message.
    pub fn open_share(&mut self, message: Message, source: Option<Chat>, cx: &mut Context<Self>) {
        self.share = Some((message, source));
        cx.notify();
    }

    pub fn close_share(&mut self, cx: &mut Context<Self>) {
        if self.share.take().is_some() {
            cx.notify();
        }
    }

    pub fn settings_open(&self) -> bool {
        self.settings_open
    }

    pub fn dialog_save(&self) -> &DialogSave {
        &self.dialog_save
    }

    /// Saves what the settings dialog changed. With nothing changed the
    /// dialog closes. Otherwise it stays, and `dialog_save` says how the
    /// save goes.
    pub fn save_from_dialog(
        &mut self,
        patch: serde_json::Map<String, Value>,
        cx: &mut Context<Self>,
    ) {
        if patch.is_empty() {
            self.close_settings(cx);
            return;
        }
        self.dialog_save = DialogSave::Saving;
        // Whether these choices go out now or wait behind another write.
        self.dialog_carried = if self.saving {
            Carried::Waiting
        } else {
            Carried::Written
        };
        cx.notify();
        self.save_settings(patch, cx);
    }

    pub fn shortcuts_open(&self) -> bool {
        self.shortcuts_open
    }

    /// Opens the list of keys, unless another dialog is open.
    pub fn date_open(&self) -> bool {
        self.date_open
    }

    /// Opens the dialog that asks for a day, when a chat is open and no
    /// other dialog is.
    pub fn open_go_to_date(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Main && self.active_chat.is_some() && !self.dialog_open() {
            self.date_open = true;
            cx.notify();
        }
    }

    pub fn close_go_to_date(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.date_open) {
            cx.notify();
        }
    }

    /// The starred messages.
    pub fn stars(&self) -> Vec<crate::model::stars::Star> {
        crate::model::stars::read(&self.settings.starred_messages)
    }

    fn keep_stars(&mut self, list: &[crate::model::stars::Star], cx: &mut Context<Self>) {
        let written = crate::model::stars::written(list);
        self.settings.starred_messages = written.clone();
        self.sync_starred();
        let mut patch = serde_json::Map::new();
        patch.insert(crate::model::stars::KEY.to_owned(), Value::Array(written));
        self.save_settings(patch, cx);
        cx.notify();
    }

    /// Stars a message, or takes its star away.
    pub fn toggle_star(&mut self, chat_id: &str, message: &Message, cx: &mut Context<Self>) {
        use crate::model::stars;
        if self.phase != Phase::Main || chat_id.is_empty() || message.id.is_empty() {
            return;
        }
        let all = self.stars();
        if stars::has(&all, &message.id) {
            self.keep_stars(&stars::without(&all, &message.id), cx);
            return;
        }
        let words = bb_core::rich_text::readable_line(message.text.as_deref().unwrap_or_default());
        let words = if words.trim().is_empty() {
            crate::model::message_menu::reply_preview(message)
        } else {
            bb_core::entities::clip_text(&words, 200)
        };
        let new = stars::Star {
            chat_id: chat_id.to_owned(),
            message_id: message.id.clone(),
            sent: message.ts(),
            starred: chrono::Utc::now().timestamp_millis(),
            chat: self
                .state
                .chat(chat_id)
                .map(bb_core::state::chat_title)
                .unwrap_or_default(),
            who: if message.is_sender {
                "Me".to_owned()
            } else {
                message.sender_name.clone().unwrap_or_default()
            },
            words,
        };
        match stars::with(&all, new) {
            Some(list) => self.keep_stars(&list, cx),
            None => self.say(stars::FULL_TEXT, true, cx),
        }
    }

    /// Takes the star off a message, from the list.
    pub fn unstar(&mut self, message_id: &str, cx: &mut Context<Self>) {
        let all = self.stars();
        if crate::model::stars::has(&all, message_id) {
            self.keep_stars(&crate::model::stars::without(&all, message_id), cx);
        }
    }

    pub fn starred_open(&self) -> bool {
        self.starred_open
    }

    /// Opens the list of starred messages, unless another dialog is
    /// open.
    pub fn open_starred(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Main && !self.dialog_open() {
            self.starred_open = true;
            cx.notify();
        }
    }

    pub fn close_starred(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.starred_open) {
            cx.notify();
        }
    }

    /// The list of pictures and videos, while it is open.
    pub fn gallery(&self) -> Option<&Gallery> {
        self.gallery.as_ref()
    }

    /// Opens the list of pictures and videos: of one chat, or of all.
    /// With the list open already, it is held to that chat anew.
    pub fn open_gallery(&mut self, chat_id: Option<String>, cx: &mut Context<Self>) {
        if self.phase != Phase::Main || (self.gallery.is_none() && self.dialog_open()) {
            return;
        }
        self.gallery_readings += 1;
        self.gallery = Some(Gallery {
            chat_id,
            reading: self.gallery_readings,
            entries: Vec::new(),
            more: false,
            loading: false,
            before: None,
        });
        cx.notify();
        self.read_gallery(cx);
    }

    pub fn close_gallery(&mut self, cx: &mut Context<Self>) {
        if self.gallery.take().is_some() {
            cx.notify();
        }
    }

    /// Reads the next older page of the list.
    pub fn gallery_more(&mut self, cx: &mut Context<Self>) {
        if self.gallery.as_ref().is_some_and(|g| g.more && !g.loading) {
            self.read_gallery(cx);
        }
    }

    fn read_gallery(&mut self, cx: &mut Context<Self>) {
        use crate::model::gallery;
        let Some(open) = self.gallery.as_mut() else {
            return;
        };
        open.loading = true;
        let (reading, chat_id, before) = (open.reading, open.chat_id.clone(), open.before.clone());
        let work = self.backend.run(move |service| async move {
            service.history_with_files(chat_id.as_deref(), before.as_ref(), gallery::PAGE)
        });
        cx.spawn(async move |this, cx| {
            let found = work.await;
            this.update(cx, |this, cx| {
                let entries = match &found {
                    Some(Ok(found)) => {
                        gallery::entries(found, |id| this.state.is_message_deleted(id))
                    }
                    _ => Vec::new(),
                };
                let Some(open) = this.gallery.as_mut().filter(|g| g.reading == reading) else {
                    return;
                };
                open.loading = false;
                match found {
                    Some(Ok(found)) => {
                        open.more = found.len() >= gallery::PAGE;
                        open.before = gallery::next_before(&found).or(open.before.take());
                        open.entries.extend(entries);
                    }
                    _ => open.more = false,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Closes the lists that lead to a message and asks for the chat to
    /// be opened at it.
    pub fn go_to_message(&mut self, chat_id: &str, message_id: &str, cx: &mut Context<Self>) {
        self.starred_open = false;
        self.gallery = None;
        self.pending_jump = Some((chat_id.to_owned(), message_id.to_owned()));
        cx.notify();
    }

    /// The chat and message that were asked to be gone to, once.
    pub fn take_jump(&mut self) -> Option<(String, String)> {
        self.pending_jump.take()
    }

    /// The dialog that puts something in the message box, if open.
    pub fn insert_open(&self) -> Option<InsertKind> {
        self.insert_open
    }

    /// Opens that dialog, when a chat is open and no other dialog is.
    /// For the replies, the texts sent most often are read again.
    pub fn open_insert(&mut self, kind: InsertKind, cx: &mut Context<Self>) {
        if self.phase != Phase::Main || self.active_chat.is_none() || self.dialog_open() {
            return;
        }
        self.insert_open = Some(kind);
        cx.notify();
        if kind == InsertKind::Replies {
            self.load_frequent_replies(cx);
        }
    }

    pub fn close_insert(&mut self, cx: &mut Context<Self>) {
        if self.insert_open.take().is_some() {
            cx.notify();
        }
    }

    /// Closes the dialog and asks for a text to be put in the message
    /// box, where the caret is.
    pub fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.insert_open = None;
        if !text.is_empty() {
            self.pending_insert = Some(text.to_owned());
        }
        cx.notify();
    }

    /// The text that was asked to be put in the message box, once.
    pub fn take_insert(&mut self) -> Option<String> {
        self.pending_insert.take()
    }

    /// The saved replies.
    pub fn saved_replies(&self) -> Vec<String> {
        crate::model::replies::cleaned(&self.settings.saved_replies)
    }

    /// The texts sent most often that are worth offering. Nothing until
    /// they have been read.
    pub fn frequent_replies(&self) -> Vec<(String, u64)> {
        crate::model::replies::frequent(
            self.frequent_replies.as_deref().unwrap_or_default(),
            &self.settings.saved_replies,
        )
    }

    fn load_frequent_replies(&mut self, cx: &mut Context<Self>) {
        use crate::model::replies::{FREQUENT_ASKED, FREQUENT_LEAST};
        let epoch = self.epoch;
        let work = self.backend.run(|service| async move {
            service.history_frequent_replies(FREQUENT_ASKED, FREQUENT_LEAST)
        });
        cx.spawn(async move |this, cx| {
            let Some(Ok(found)) = work.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.epoch == epoch {
                    this.frequent_replies = Some(found);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn keep_replies(&mut self, list: Vec<String>, cx: &mut Context<Self>) {
        self.settings.saved_replies = list.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(crate::model::replies::KEY.to_owned(), Value::from(list));
        self.save_settings(patch, cx);
        cx.notify();
    }

    /// Saves a text as a quick reply, and says how that went.
    pub fn save_reply(&mut self, text: &str, cx: &mut Context<Self>) {
        use crate::model::replies::{self, Refused};
        match replies::added(&self.settings.saved_replies, text) {
            Ok(list) => {
                self.keep_replies(list, cx);
                self.say(replies::SAVED_TEXT, false, cx);
            }
            Err(Refused::Known) => {}
            Err(Refused::Empty) => self.say(replies::EMPTY_TEXT, true, cx),
            Err(Refused::Full) => self.say(replies::FULL_TEXT, true, cx),
        }
    }

    /// Takes a saved reply off the list.
    pub fn remove_reply(&mut self, text: &str, cx: &mut Context<Self>) {
        use crate::model::replies;
        let list = replies::removed(&self.settings.saved_replies, text);
        if list.len() != self.saved_replies().len() {
            self.keep_replies(list, cx);
            self.say(replies::REMOVED_TEXT, false, cx);
        }
    }

    /// The messages that wait to be sent later.
    pub fn scheduled(&self) -> Vec<crate::model::send_later::Scheduled> {
        let mut all = crate::model::send_later::read(&self.settings.scheduled_messages);
        all.retain(|one| !self.sent_later.contains(&one.id));
        all
    }

    /// Whether Beeper is being given this waiting message right now.
    pub fn is_sending_later(&self, id: &str) -> bool {
        self.sending_later.contains(id)
    }

    fn keep_scheduled(
        &mut self,
        list: &[crate::model::send_later::Scheduled],
        cx: &mut Context<Self>,
    ) {
        let written = crate::model::send_later::written(list);
        self.settings.scheduled_messages = written.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(
            crate::model::send_later::KEY.to_owned(),
            Value::Array(written),
        );
        self.save_settings(patch, cx);
        cx.notify();
    }

    /// Sets a text to be sent to a chat later. True when it was taken,
    /// so that the message box can be emptied.
    pub fn send_later(
        &mut self,
        chat_id: &str,
        text: &str,
        when: crate::model::reminders::When,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::model::send_later::{self, Scheduled};
        if self.phase != Phase::Main || chat_id.is_empty() {
            return false;
        }
        if text.trim().is_empty() {
            self.say(send_later::EMPTY_TEXT, true, cx);
            return false;
        }
        let now = chrono::Local::now();
        let at = when.at(&now);
        self.later_made += 1;
        let new = Scheduled {
            id: format!("{}-{}", now.timestamp_millis(), self.later_made),
            chat_id: chat_id.to_owned(),
            text: text.trim().to_owned(),
            at,
            held: false,
        };
        match send_later::with(&self.scheduled(), new) {
            Some(list) => {
                self.keep_scheduled(&list, cx);
                self.say(send_later::set_text(at, &chrono::Local), false, cx);
                true
            }
            None => {
                self.say(send_later::FULL_TEXT, true, cx);
                false
            }
        }
    }

    /// Drops a message that waits.
    pub fn discard_scheduled(&mut self, id: &str, cx: &mut Context<Self>) {
        // One that is on its way cannot be taken back.
        if self.sending_later.contains(id) {
            self.say(crate::model::send_later::SENDING_TEXT, true, cx);
            return;
        }
        let all = self.scheduled();
        let left = crate::model::send_later::without(&all, id);
        if left.len() != all.len() {
            self.keep_scheduled(&left, cx);
            self.say(crate::model::send_later::DISCARDED_TEXT, false, cx);
        }
    }

    /// Sends a message that waits, whatever its time.
    pub fn send_scheduled_now(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(one) = self.scheduled().into_iter().find(|s| s.id == id) {
            self.send_scheduled(one, cx);
        }
    }

    /// Sends the waiting messages whose time has come. One whose time
    /// passed long ago, while the app was not running, is held: it is
    /// sent only when the user says so.
    pub fn run_scheduled(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        if self.phase != Phase::Main || self.settings.scheduled_messages.is_empty() {
            return;
        }
        let all = self.scheduled();
        let (send, keep) = crate::model::send_later::due(&all, now_ms);
        // Those to send stay in the list until Beeper has taken them.
        let mut list = keep;
        list.extend(send.iter().cloned());
        list.sort_by_key(|s| s.at);
        // The file may still hold one that was sent: it is written
        // again without it.
        if list != crate::model::send_later::read(&self.settings.scheduled_messages) {
            self.keep_scheduled(&list, cx);
        }
        for one in send {
            self.send_scheduled(one, cx);
        }
    }

    fn send_scheduled(&mut self, one: crate::model::send_later::Scheduled, cx: &mut Context<Self>) {
        use crate::model::send_later;
        if self.phase != Phase::Main || self.sent_later.contains(&one.id) {
            return;
        }
        // One send for each, however often it is asked for.
        if !self.sending_later.insert(one.id.clone()) {
            return;
        }
        // It is held from now on. If the app stops before Beeper's
        // answer is kept, or the answer is a failure, it is not sent a
        // second time by itself.
        let held: Vec<_> = self
            .scheduled()
            .into_iter()
            .map(|s| {
                if s.id == one.id {
                    send_later::Scheduled { held: true, ..s }
                } else {
                    s
                }
            })
            .collect();
        self.keep_scheduled(&held, cx);
        let epoch = self.epoch;
        let work = self.backend.run({
            let (chat_id, text) = (one.chat_id.clone(), one.text.clone());
            move |service| async move {
                let message = bb_core::client::SendMessage {
                    text: Some(text),
                    reply_to_message_id: None,
                    attachment: None,
                };
                service.messages_send(&chat_id, &message).await
            }
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.sending_later.remove(&one.id);
                // The list is this device's, whoever is signed in now:
                // what was sent leaves it also after a sign-out.
                let same = this.epoch == epoch;
                match answer {
                    Some(Ok(_)) => {
                        this.sent_later.insert(one.id.clone());
                        let left = this.scheduled();
                        this.keep_scheduled(&left, cx);
                        if same {
                            this.say(send_later::SENT_TEXT, false, cx);
                        }
                    }
                    // Not sent: it waits, held, and is not tried again
                    // by itself.
                    _ => {
                        cx.notify();
                        if same {
                            this.say(send_later::FAILED_TEXT, true, cx);
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn open_shortcuts(&mut self, cx: &mut Context<Self>) {
        if !self.dialog_open() {
            self.shortcuts_open = true;
            cx.notify();
        }
    }

    pub fn close_shortcuts(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.shortcuts_open) {
            cx.notify();
        }
    }

    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        // Not over the share dialog: Escape would then act on the wrong one.
        if !self.dialog_open() {
            // How an earlier save went is not about this opening.
            self.dialog_save = DialogSave::Idle;
            self.settings_open = true;
            cx.notify();
        }
    }

    pub fn close_settings(&mut self, cx: &mut Context<Self>) {
        self.dialog_save = DialogSave::Idle;
        if self.settings_open {
            self.settings_open = false;
            cx.notify();
        }
    }

    /// What the bar above the chats says about updates, if anything. A
    /// newer build is always announced. "Nothing new" and failures are
    /// only shown for a check the user asked for.
    pub fn update_banner(&self) -> Option<String> {
        match &self.update {
            UpdateState::Idle => None,
            UpdateState::Available(_) | UpdateState::Downloading(_) | UpdateState::Ready(..) => {
                Some(self.update.text())
            }
            _ if self.update_asked => Some(self.update.text()),
            _ => None,
        }
    }

    /// Asks whether a newer build has been published, because the user
    /// asked.
    pub fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        self.check_updates(true, cx);
    }

    fn check_updates(&mut self, asked: bool, cx: &mut Context<Self>) {
        // A download is not disturbed by a check.
        if self.update_running
            || matches!(
                self.update,
                UpdateState::Downloading(_) | UpdateState::Ready(..)
            )
        {
            return;
        }
        self.update_running = true;
        self.update_asked = asked;
        // A check nobody asked for does not hide the news of a newer
        // build while it runs, or when it fails.
        let keep = match &self.update {
            UpdateState::Available(release) if !asked => Some(release.clone()),
            _ => None,
        };
        if keep.is_none() {
            self.update = UpdateState::Checking;
        }
        cx.notify();
        let url = self.update_url.clone();
        let downloads = self.update_downloads.clone();
        let work = self.backend.run(move |_| async move {
            bb_core::update::check_from(&url, &downloads, env!("CARGO_PKG_VERSION")).await
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.update_running = false;
                if matches!(
                    this.update,
                    UpdateState::Downloading(_) | UpdateState::Ready(..)
                ) {
                    return;
                }
                this.update = match (answer, keep) {
                    (Some(Ok(Some(release))), _) => UpdateState::Available(release),
                    (Some(Ok(None)), _) => UpdateState::UpToDate,
                    (_, Some(release)) => UpdateState::Available(release),
                    (Some(Err(error)), None) => UpdateState::Failed(error.to_string()),
                    (None, None) => UpdateState::Failed("Could not check for updates.".to_owned()),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Checks once now and then once a day, while the setting is on. The
    /// setting is read again before every check, so turning it off stops
    /// the checks without a restart.
    fn start_update_checks(&mut self, cx: &mut Context<Self>) {
        if self.update_timer {
            return;
        }
        self.update_timer = true;
        cx.spawn(async move |this, cx| {
            loop {
                let alive = this.update(cx, |this, cx| {
                    if this.settings.auto_updates {
                        this.check_updates(false, cx);
                    }
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(bb_core::update::CHECK_EVERY)
                    .await;
            }
        })
        .detach();
    }

    /// What Beeper said its version is, when it has been asked.
    pub fn beeper_version(&self) -> Option<String> {
        let version = self
            .discovery
            .as_ref()?
            .info
            .as_ref()?
            .pointer("/app/version")?;
        Some(
            version
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| version.to_string()),
        )
    }

    /// The text size in use.
    pub fn text_scale(&self) -> f32 {
        text_scale_from_setting(self.settings.text_scale)
    }

    /// Changes the text size at once and saves it.
    pub fn set_text_scale(&mut self, scale: f32, cx: &mut Context<Self>) {
        let scale = (f64::from(scale) * 100.0).round() / 100.0;
        if self.settings.text_scale == scale {
            return;
        }
        self.settings.text_scale = scale;
        cx.notify();
        let mut patch = serde_json::Map::new();
        patch.insert("textScale".to_owned(), Value::from(scale));
        self.save_settings(patch, cx);
    }

    /// Replaces the dialog that asks where a file is saved. Tests give
    /// the answer themselves.
    pub fn set_save_chooser(
        &mut self,
        chooser: impl Fn(
            &std::path::Path,
            &str,
            &mut gpui::App,
        ) -> gpui::Task<Option<std::path::PathBuf>>
        + 'static,
    ) {
        self.save_chooser = Some(std::rc::Rc::new(chooser));
    }

    /// Whether a sequence of saves is running.
    #[cfg(test)]
    pub fn saving_files(&self) -> bool {
        self.saving_files
    }

    /// Saves attachments to places the user chooses, one after the other.
    /// A dialog that is cancelled saves nothing and says nothing.
    pub fn save_attachments(&mut self, attachments: Vec<Attachment>, cx: &mut Context<Self>) {
        if self.phase != Phase::Main {
            return;
        }
        self.save_queue.extend(attachments);
        // One dialog at a time: a sequence that is running takes these too.
        if self.saving_files {
            return;
        }
        self.saving_files = true;
        let chooser = self.save_chooser.clone();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let next = this.update(cx, |this, _| {
                    let next = this.save_queue.pop_front();
                    if next.is_none() {
                        this.saving_files = false;
                    }
                    next
                });
                let Ok(Some(attachment)) = next else {
                    return;
                };
                let name = download::suggested_name(&attachment);
                let folder = download::downloads_folder();
                // Where to: the test's answer, or the system's dialog. A
                // dialog that could not be shown is a failure; one that was
                // cancelled is not.
                let chosen = match &chooser {
                    Some(chooser) => Ok(cx.update(|cx| chooser(&folder, &name, cx)).await),
                    None => match cx
                        .update(|cx| cx.prompt_for_new_path(&folder, Some(&name)))
                        .await
                    {
                        Ok(Ok(chosen)) => Ok(chosen),
                        Ok(Err(error)) => Err(format!("{error:#}")),
                        Err(_) => Err(String::new()),
                    },
                };
                // The account was left while the dialog was open.
                let signed_in = this
                    .update(cx, |this, _| {
                        let signed_in = this.phase == Phase::Main;
                        if !signed_in {
                            this.saving_files = false;
                        }
                        signed_in
                    })
                    .unwrap_or(false);
                if !signed_in {
                    return;
                }
                let saved = match chosen {
                    Ok(None) => continue,
                    Err(error) => Some(Err(error)),
                    Ok(Some(destination)) => {
                        let work = backend.run({
                            let (attachment, destination) =
                                (attachment.clone(), destination.clone());
                            move |service| async move {
                                service
                                    .assets_save_to(&attachment, &destination)
                                    .await
                                    .map_err(|error| error.to_string())
                            }
                        });
                        work.await.map(|saved| saved.map(|()| destination))
                    }
                };
                let said = this.update(cx, |this, cx| match saved {
                    Some(Ok(destination)) => {
                        let name = destination.file_name().and_then(|name| name.to_str());
                        this.say(download::saved_text(name, &attachment), false, cx);
                    }
                    Some(Err(error)) if !error.is_empty() => this.say(error, true, cx),
                    _ => this.say(download::FAILED, true, cx),
                });
                if said.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Folds a message away on this device, or opens it again. Beeper is
    /// not told.
    pub fn set_message_hidden(&mut self, message_id: &str, hidden: bool, cx: &mut Context<Self>) {
        if message_id.is_empty() {
            return;
        }
        self.state_mut(cx).set_message_hidden(message_id, hidden);
        let list: Vec<Value> = self
            .state
            .hidden_list()
            .iter()
            .cloned()
            .map(Value::from)
            .collect();
        let mut patch = serde_json::Map::new();
        patch.insert("hiddenMessages".to_owned(), Value::Array(list));
        self.save_settings(patch, cx);
        self.say(if hidden { HIDDEN_NOTE } else { SHOWN_NOTE }, false, cx);
    }

    /// Takes a message out of the thread on this device. Beeper keeps it.
    pub fn delete_message_here(&mut self, message_id: &str, cx: &mut Context<Self>) {
        if message_id.is_empty() {
            return;
        }
        self.state_mut(cx).set_message_deleted(message_id, true);
        // Deleting takes the message off the folded list too, so both
        // lists are saved.
        let list = |ids: &[String]| Value::Array(ids.iter().cloned().map(Value::from).collect());
        let mut patch = serde_json::Map::new();
        patch.insert(
            "deletedMessages".to_owned(),
            list(self.state.deleted_list()),
        );
        patch.insert("hiddenMessages".to_owned(), list(self.state.hidden_list()));
        self.save_settings(patch, cx);
        self.say(DELETED_HERE_NOTE, false, cx);
    }

    /// Shows again the messages deleted on this device. Returns how many.
    pub fn clear_deleted_messages(&mut self, cx: &mut Context<Self>) -> usize {
        let restored = self.state.clear_deleted_messages();
        let mut patch = serde_json::Map::new();
        patch.insert("deletedMessages".to_owned(), Value::Array(Vec::new()));
        self.save_settings(patch, cx);
        cx.notify();
        restored
    }

    /// Does a menu command that needs no window. Returns whether it did.
    pub fn run_command(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        match command {
            Command::RefreshChats => self.load_chats(cx),
            Command::PauseNotifications => self.toggle_notification_pause(cx),
            Command::NewChat => self.open_new_chat(cx),
            Command::CheckForUpdates => self.check_for_updates(cx),
            Command::Disconnect => self.sign_out(cx),
            Command::TextLarger => {
                self.set_text_scale(text_scale_step(self.text_scale(), true), cx)
            }
            Command::TextSmaller => {
                self.set_text_scale(text_scale_step(self.text_scale(), false), cx)
            }
            Command::TextDefault => self.set_text_scale(1.0, cx),
            Command::Shortcuts => self.open_shortcuts(cx),
            Command::ApiDocs => self.open_external(API_DOCS_URL, cx),
            Command::Releases => self.open_external(bb_core::update::RELEASES_PAGE, cx),
            Command::Settings | Command::Quit => return false,
            // Done by the views, which have the window.
            other if other.needs_window() => {
                self.window_command = Some(other);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// A command that needs the window, handed over once to the views.
    pub fn take_window_command(&mut self) -> Option<Command> {
        self.window_command.take()
    }

    /// Saves a change to the settings and takes the saved settings into use.
    ///
    /// Saves are written one at a time, in the order they were asked for. A
    /// change made while another is being written waits and is merged with
    /// any others waiting. Written side by side, the last one asked for is
    /// not always the last one written.
    pub fn save_settings(&mut self, patch: serde_json::Map<String, Value>, cx: &mut Context<Self>) {
        match &mut self.waiting_save {
            Some(waiting) => waiting.extend(patch),
            None if self.saving => self.waiting_save = Some(patch),
            None => self.write_settings(patch, cx),
        }
    }

    fn write_settings(&mut self, patch: serde_json::Map<String, Value>, cx: &mut Context<Self>) {
        self.saving = true;
        // What an earlier save could not write goes with this one, under
        // what is newer.
        let patch = match self.unsaved.take() {
            Some(mut older) => {
                older.extend(patch);
                older
            }
            None => patch,
        };
        let written = patch.clone();
        let work = self
            .backend
            .run(move |service| async move { service.settings_set(patch) });
        cx.spawn(async move |this, cx| {
            let saved = work.await;
            this.update(cx, |this, cx| {
                this.saving = false;
                if matches!(saved, Some(Err(_))) {
                    this.unsaved = Some(written);
                }
                // A save that failed is said: what was chosen is not kept.
                // It is said once until a
                // save works again, since every move of the window saves.
                match &saved {
                    // The dialog says it itself while it is open.
                    Some(Err(_))
                        if this.dialog_carried == Carried::Written && this.settings_open => {}
                    Some(Err(error)) if !this.save_failure_said => {
                        this.save_failure_said = true;
                        this.say(
                            format!("The settings could not be saved: {error}"),
                            true,
                            cx,
                        );
                    }
                    Some(Ok(_)) => this.save_failure_said = false,
                    _ => {}
                }
                // The dialog is told how the write that carried its choices
                // went, not how a later one did.
                if this.dialog_carried == Carried::Written {
                    this.dialog_carried = Carried::No;
                    if this.dialog_save == DialogSave::Saving {
                        this.dialog_save = match &saved {
                            Some(Ok(_)) => DialogSave::Saved,
                            Some(Err(error)) => DialogSave::Failed(error.to_string()),
                            None => DialogSave::Failed("the app is shutting down".to_owned()),
                        };
                        cx.notify();
                    }
                }
                if let Some(next) = this.waiting_save.take() {
                    // What was just saved is already out of date here.
                    if this.dialog_carried == Carried::Waiting {
                        this.dialog_carried = Carried::Written;
                    }
                    this.write_settings(next, cx);
                    return;
                }
                if let Some(Ok(settings)) = saved {
                    this.apply_settings(settings);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn window_active(&self) -> bool {
        self.window_active
    }

    /// Records whether the window is in front. Coming back marks the open
    /// chat read, since a message that arrived in the background was not.
    pub fn set_window_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.window_active != active {
            self.window_active = active;
            if active {
                self.mark_active_read(cx);
                // A clicked notification asked for the message box while
                // the window was still in the background.
                if std::mem::take(&mut self.composer_focus_on_return) {
                    self.composer_focus_asked = true;
                }
                // The user is back: the button stops flashing.
                if std::mem::take(&mut self.flashing)
                    && let Some(taskbar) = self.taskbar.clone()
                {
                    taskbar.flash(false, cx);
                }
            }
            cx.notify();
        }
    }

    /// Gives the session the taskbar button and puts the count on it.
    pub fn set_taskbar(
        &mut self,
        taskbar: std::rc::Rc<dyn crate::store::taskbar::Taskbar>,
        cx: &mut Context<Self>,
    ) {
        self.taskbar = Some(taskbar);
        self.badge_applied = None;
        self.sync_taskbar(cx);
    }

    /// The window went to the notification area, or came back from it.
    /// Back, it has a new taskbar button, with no count on it yet.
    pub fn window_hidden(&mut self, hidden: bool, cx: &mut Context<Self>) {
        self.window_hidden = hidden;
        if !hidden {
            self.badge_applied = None;
            self.sync_taskbar(cx);
        }
    }

    /// Gives the session the icon in the notification area.
    pub fn set_tray(
        &mut self,
        tray: std::rc::Rc<dyn crate::store::tray::Tray>,
        cx: &mut Context<Self>,
    ) {
        self.tray = Some(tray);
        self.tray_applied = None;
        self.sync_tray(cx);
    }

    /// Shows the icon in the notification area as the setting says, with
    /// the unread total on it. The icon is only touched for a change.
    pub fn sync_tray(&mut self, cx: &mut Context<Self>) {
        let total = bb_core::unread::total_unread(self.state.chat_list(), |chat| {
            self.state.is_archived(chat)
        });
        self.show_on_tray(total, cx);
    }

    fn show_on_tray(&mut self, total: u32, cx: &mut Context<Self>) {
        let Some(tray) = self.tray.clone() else {
            return;
        };
        let next = (self.settings.minimize_to_tray, total);
        if crate::model::tray::should_apply(self.tray_applied, next) {
            self.tray_applied = Some(next);
            tray.set(next.0, next.1, cx);
        }
    }

    /// Puts the unread total on the taskbar button when it has changed.
    /// Asked for after every change to the chats; the button is only
    /// touched for a new number.
    pub fn sync_taskbar(&mut self, cx: &mut Context<Self>) {
        let total = bb_core::unread::total_unread(self.state.chat_list(), |chat| {
            self.state.is_archived(chat)
        });
        self.show_on_tray(total, cx);
        let Some(taskbar) = self.taskbar.clone() else {
            return;
        };
        if crate::model::taskbar::should_apply(self.badge_applied, total) {
            self.badge_applied = Some(total);
            taskbar.badge(total, cx);
        }
    }

    /// Starts the taskbar button flashing for a message Beeper reported
    /// while the window is in the background. Not held to the notification
    /// settings: a flash is not a notification.
    pub fn flash_for(&mut self, frame: &Value, cx: &mut Context<Self>) {
        let Some(taskbar) = self.taskbar.clone() else {
            return;
        };
        let has_chat = frame
            .get("chatID")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty());
        if !has_chat || self.flashing {
            return;
        }
        let own = crate::model::notify::entry_of(frame)
            .and_then(|entry| entry.get("isSender"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        // Not while the window is in the notification area: it has no
        // taskbar button to flash, and the icon there shows the count.
        if !self.window_hidden && crate::model::taskbar::should_start_flash(self.window_active, own)
        {
            self.flashing = true;
            taskbar.flash(true, cx);
        }
    }

    pub fn set_toaster(&mut self, toaster: std::rc::Rc<dyn crate::store::notifier::Toaster>) {
        self.toaster = Some(toaster);
    }

    /// Asks for the keyboard to go to the message box. When the window is
    /// not in front it is asked once more when it gets there, since focus
    /// set in a background window does not always last.
    pub fn ask_composer_focus(&mut self, cx: &mut Context<Self>) {
        self.composer_focus_asked = true;
        self.composer_focus_on_return = !self.window_active;
        cx.notify();
    }

    /// Whether the message box was asked to take the keyboard. Asking is
    /// used up by this.
    pub fn take_composer_focus(&mut self) -> bool {
        std::mem::take(&mut self.composer_focus_asked)
    }

    /// Someone else wrote in a snoozed chat: it is back in the list.
    /// This does not depend on notifications being shown.
    pub fn wake_for_frame(&mut self, frame: &Value, cx: &mut Context<Self>) {
        let chat_id = frame.get("chatID").and_then(Value::as_str).unwrap_or("");
        if chat_id.is_empty() || !self.state.is_snoozed(chat_id) {
            return;
        }
        let theirs = crate::model::notify::entry_of(frame)
            .is_some_and(|entry| entry.get("isSender").and_then(Value::as_bool) != Some(true));
        if theirs {
            let chat_id = chat_id.to_owned();
            self.wake(&chat_id, false, cx);
        }
    }

    /// Shows a desktop notification for a message Beeper reported, when
    /// the settings, the chat and the message allow one. Beeper is asked
    /// about the chat first, and everything is checked again after its
    /// answer: the user may have come back meanwhile.
    pub fn notify_frame(&mut self, frame: &Value, cx: &mut Context<Self>) {
        use crate::model::notify;
        if self.toaster.is_none() {
            return;
        }
        let chat_id = frame.get("chatID").and_then(Value::as_str).unwrap_or("");
        if chat_id.is_empty() || notify::skip_early(&self.settings, self.window_active) {
            return;
        }
        let Some(entry) = notify::entry_of(frame).cloned() else {
            return;
        };
        let chat_id = chat_id.to_owned();
        let asked = chat_id.clone();
        let epoch = self.epoch;
        let work = self
            .backend
            .run(move |service| async move { service.chats_get(&asked, None).await });
        cx.spawn(async move |this, cx| {
            // No answer, no notification.
            let Some(Ok(chat)) = work.await else {
                return;
            };
            // An answer that is not a chat is no answer.
            let Ok(chat) = serde_json::from_value::<bb_core::model::Chat>(chat) else {
                return;
            };
            this.update(cx, |this, cx| {
                // Signed out meanwhile: the message is not this session's.
                if this.epoch != epoch {
                    return;
                }
                // Quiet hours, or a pause: the message is counted and
                // nothing is shown.
                let now = chrono::Local::now();
                let minute = chrono::Timelike::hour(&now) * 60 + chrono::Timelike::minute(&now);
                if crate::model::quiet::is_quiet(&this.settings, minute, now.timestamp_millis()) {
                    return;
                }
                let me = notify::my_names(this.state.accounts());
                let toast = notify::toast_for(
                    &chat_id,
                    Some(&chat),
                    &entry,
                    &this.settings,
                    this.window_active,
                    &me,
                );
                if let (Some(toast), Some(toaster)) = (toast, this.toaster.clone()) {
                    // It takes the place of a reminder's notification
                    // for this chat: a click on it opens the chat at its
                    // end.
                    this.reminded.remove(&chat_id);
                    toaster.show(&toast, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Tells Beeper the open chat has been read, when the rules allow it:
    /// the window is in front, the chat is unread, and the setting is on.
    pub fn mark_active_read(&mut self, cx: &mut Context<Self>) {
        self.mark_active_read_then(false, false, cx);
    }

    /// Whether marking this chat read failed within the last minute.
    pub fn mark_failed_lately(&self, chat_id: &str) -> bool {
        self.failed_marks
            .get(chat_id)
            .is_some_and(|at| at.elapsed() < MARK_RETRY_AFTER)
    }

    /// The user typed in the message box. Typing a reply is reading the
    /// message replied to, so the open chat is marked read if it is unread
    /// and the setting is on. Whether the window is in front is not asked:
    /// nobody types into a window that is not.
    pub fn mark_read_on_typing(&mut self, cx: &mut Context<Self>) {
        self.mark_active_read_then(false, true, cx);
    }

    /// What follows opening a chat: Beeper is told it was read, and then the
    /// chat is read again for what the list's summary does not carry. In
    /// that order, so the answer cannot bring back the old unread count.
    pub fn after_open(&mut self, cx: &mut Context<Self>) {
        self.mark_active_read_then(true, false, cx);
    }

    fn mark_active_read_then(&mut self, refresh: bool, typing: bool, cx: &mut Context<Self>) {
        let Some(chat_id) = self.active_chat.clone() else {
            return;
        };
        let unread = self.state.chat(&chat_id).is_some_and(chat_is_unread);
        let should = if typing {
            should_mark_on_typing(TypeRead {
                has_open_chat: true,
                chat_unread: unread,
                mark_read_enabled: self.settings.mark_read_on_open,
            })
        } else {
            should_mark_on_return(FocusRead {
                window_focused: self.window_active,
                window_visible: self.window_active,
                has_open_chat: true,
                chat_unread: unread,
                mark_read_enabled: self.settings.mark_read_on_open,
            })
        };
        // A mark that failed is not tried again for a minute, whatever
        // the failure was: typing asks at every key.
        let failed_lately = self.mark_failed_lately(&chat_id);
        if !should || failed_lately || !self.marks_in_flight.insert(chat_id.clone()) {
            if refresh {
                self.read_chat(&chat_id, None, true, cx);
            }
            return;
        }
        let work = self.backend.run({
            let chat_id = chat_id.clone();
            |s| async move { s.chats_mark_read(&chat_id, None).await }
        });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.marks_in_flight.remove(&chat_id);
                // Signed out meanwhile: the answer is another session's.
                if this.epoch != epoch {
                    return;
                }
                if matches!(answer, Some(Ok(_))) {
                    this.failed_marks.remove(&chat_id);
                } else {
                    this.failed_marks
                        .insert(chat_id.clone(), std::time::Instant::now());
                }
                if matches!(answer, Some(Ok(_))) && this.state.chat(&chat_id).is_some() {
                    this.state
                        .upsert_chat(&serde_json::json!({"id": chat_id, "unreadCount": 0}));
                    cx.notify();
                }
                if refresh {
                    this.read_chat(&chat_id, None, true, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Reads one chat again after something changed in it. `preview` is the
    /// newest message of the event that caused this; Beeper's answer cannot
    /// be trusted to bring one.
    pub fn refresh_chat_summary(
        &mut self,
        chat_id: &str,
        preview: Option<Message>,
        cx: &mut Context<Self>,
    ) {
        self.read_chat(chat_id, preview, false, cx);
    }

    /// Beeper's answer about a chat that was just opened, handed over
    /// once. The thread checks the chat's people against it, so opening
    /// asks Beeper about the chat one time and not two.
    pub fn take_opened_chat(&mut self) -> Option<(String, Value)> {
        self.opened_chat.take()
    }

    /// Reads one chat again. With `opened`, the answer is also kept for
    /// `take_opened_chat`.
    fn read_chat(
        &mut self,
        chat_id: &str,
        preview: Option<Message>,
        opened: bool,
        cx: &mut Context<Self>,
    ) {
        if chat_id.is_empty() {
            return;
        }
        let chat_id = chat_id.to_owned();
        let work = self.backend.run({
            let chat_id = chat_id.clone();
            |s| async move { s.chats_get(&chat_id, None).await }
        });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let Some(Ok(fresh)) = work.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                let existing = this.state.chat(&chat_id);
                let mut merged = merge_chat_summary(existing, &fresh, preview.as_ref(), &chat_id);
                // An answer may carry fewer people than the chat has, or
                // none. Those it leaves out have not left.
                let fresh_people = fresh
                    .get("participants")
                    .and_then(|people| serde_json::from_value(people.clone()).ok());
                merged.participants = Some(bb_core::contact_refresh::merge_participants(
                    existing.and_then(|chat| chat.participants.as_ref()),
                    fresh_people.as_ref(),
                ));
                this.state.put_chat(merged);
                if opened {
                    this.opened_chat = Some((chat_id.clone(), fresh.clone()));
                }
                this.subscribe_visible(cx);
                // Beeper's answer may count a message that arrived while the
                // chat was open and in front. Nothing else would clear that.
                if this.active_chat.as_deref() == Some(chat_id.as_str()) {
                    this.mark_active_read(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the first page of the chat list again when the last such read
    /// is more than a minute old. A contact renamed while the window was
    /// away is otherwise shown by the old name until its chat next changes.
    pub fn refresh_inbox_if_stale(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        if self.phase != Phase::Main || now_ms - self.last_inbox_refresh_ms < INBOX_REFRESH_AGE_MS {
            return;
        }
        self.last_inbox_refresh_ms = now_ms;
        let work = self.backend.run(|s| async move {
            let paging = Paging {
                limit: Some(CHAT_PAGE),
                ..Paging::default()
            };
            s.chats_list(&paging, &[]).await
        });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let Some(Ok(page)) = work.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                for chat in items_of(&page) {
                    this.state.upsert_chat(chat);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads what the app needs for its first frame and goes to the chat
    /// list or the connect screen. No chat is opened: nothing is open
    /// because the user has not opened anything.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.report_last_update(cx);
        let work = self.backend.run(|s| async move { s.app_bootstrap().await });
        cx.spawn(async move |this, cx| {
            let bootstrap = work.await;
            this.update(cx, |this, cx| this.apply_bootstrap(bootstrap, cx))
                .ok();
        })
        .detach();
    }

    /// Takes the answer to the start-up read.
    fn apply_bootstrap(&mut self, bootstrap: Option<Bootstrap>, cx: &mut Context<Self>) {
        let Some(bootstrap) = bootstrap else {
            self.phase = Phase::Connect;
            self.pill = pill_for(None);
            cx.notify();
            return;
        };
        self.apply_settings(bootstrap.settings);
        self.pill = pill_for(Some(&bootstrap.discovery));
        self.discovery = Some(bootstrap.discovery);
        self.start_update_checks(cx);
        self.start_mute_checks(cx);
        // The status in the answer was read a moment ago on another thread
        // and may already be out of date. The service's own word is current,
        // and anything newer still arrives as an event.
        self.live_status = self.backend.service().events_status();
        if bootstrap.authenticated {
            self.enter_app(cx);
        } else {
            self.phase = Phase::Connect;
        }
        cx.notify();
    }

    fn apply_settings(&mut self, settings: Settings) {
        self.sidebar_width = layout::preferred_from_setting(Some(settings.sidebar_width));
        self.state.load_pins(&settings.pinned_chats);
        self.state
            .load_archived(&Value::from(settings.archived_chats.clone()));
        self.state
            .load_hidden_messages(&Value::from(settings.hidden_messages.clone()));
        self.state
            .load_deleted_messages(&Value::from(settings.deleted_messages.clone()));
        self.settings = settings;
        self.sync_snoozed();
        self.sync_starred();
    }

    /// Tells the thread which messages are starred, from the settings.
    fn sync_starred(&mut self) -> bool {
        let starred = crate::model::stars::read(&self.settings.starred_messages);
        self.state
            .set_starred(starred.into_iter().map(|star| star.message_id).collect())
    }

    /// Tells the list which chats are snoozed, from the settings.
    fn sync_snoozed(&mut self) -> bool {
        let now = chrono::Utc::now().timestamp_millis();
        let snoozed = crate::model::snooze::read(&self.settings.snoozed_until, now);
        self.state.set_snoozed(snoozed.into_keys().collect())
    }

    /// Asks Beeper whether it is there, for the connect screen.
    pub fn refresh_discovery(&mut self, cx: &mut Context<Self>) {
        self.discovery_load += 1;
        let load = self.discovery_load;
        let work = self.backend.run(|s| async move { s.discover().await });
        cx.spawn(async move |this, cx| {
            let discovery = work.await;
            this.update(cx, |this, cx| {
                if this.discovery_load == load && this.busy == Busy::No {
                    this.pill = pill_for(discovery.as_ref());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Signs in through Beeper's approval page in the system browser.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy != Busy::No {
            return;
        }
        self.busy = Busy::Approval;
        self.connect_error = None;
        self.pill = Pill::new(PillState::Busy, "Approve this app inside Beeper Desktop");
        cx.notify();
        let work = self.backend.run(|s| async move {
            s.auth_connect(|url| open::that(url).map_err(bb_core::Error::from))
                .await
        });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.busy = Busy::No;
                match answer {
                    Some(Ok(accounts)) => {
                        this.pill = Pill::new(PillState::Ok, "Connected");
                        this.signed_in(&accounts, cx);
                    }
                    _ => {
                        this.pill = Pill::new(PillState::Bad, "Connection failed");
                        this.connect_error = Some(
                            "Could not complete the connection. Check that Beeper is running and try again."
                                .to_owned(),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Signs in with a token the user pasted.
    pub fn connect_with_token(&mut self, token: String, cx: &mut Context<Self>) {
        if self.busy != Busy::No {
            return;
        }
        let token = token.trim().to_owned();
        if token.is_empty() {
            self.connect_error = Some("Paste a token first.".to_owned());
            cx.notify();
            return;
        }
        self.busy = Busy::Token;
        self.connect_error = None;
        cx.notify();
        let work = self
            .backend
            .run(|s| async move { s.auth_manual(&token).await });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.busy = Busy::No;
                match answer {
                    Some(Ok(accounts)) => this.signed_in(&accounts, cx),
                    _ => this.connect_error = Some("Beeper rejected that token.".to_owned()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn signed_in(&mut self, accounts: &Value, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.connect_error = None;
        self.set_accounts(accounts);
        self.phase = Phase::Main;
        self.load_chats(cx);
        self.load_jobs(cx);
    }

    fn set_accounts(&mut self, accounts: &Value) {
        let accounts: Vec<Account> = items_of(accounts)
            .iter()
            .filter_map(|item| serde_json::from_value(item.clone()).ok())
            .collect();
        self.state.set_accounts(accounts);
    }

    /// Shows the main window and reads the accounts and the chats.
    fn enter_app(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Main;
        self.load_jobs(cx);
        let work = self.backend.run(|s| async move { s.accounts_list().await });
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let accounts = work.await;
            this.update(cx, |this, cx| {
                if this.epoch != epoch {
                    return;
                }
                if let Some(Ok(accounts)) = accounts {
                    this.set_accounts(&accounts);
                    cx.notify();
                }
                this.load_chats(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Forgets the token and returns to the connect screen.
    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.chat_load += 1;
        self.state = State::new();
        self.opened_chat = None;
        let settings = self.settings.clone();
        self.apply_settings(settings);
        self.active_chat = None;
        // A message of the account that is left is not shared any more.
        self.focus_message = None;
        self.focus_extra = None;
        // Files of the account that is left are not asked for any more.
        self.save_queue.clear();
        self.share = None;
        self.members = None;
        self.new_chat_open = false;
        // Lists and dialogs of the account that is left.
        self.gallery = None;
        self.starred_open = false;
        self.insert_open = None;
        self.pending_jump = None;
        self.pending_insert = None;
        self.frequent_replies = None;
        self.reminded.clear();
        // What waits to be sent is held: another account does not send
        // it by itself.
        let waiting = self.scheduled();
        if waiting.iter().any(|one| !one.held) {
            let held: Vec<_> = waiting
                .into_iter()
                .map(|one| crate::model::send_later::Scheduled { held: true, ..one })
                .collect();
            self.keep_scheduled(&held, cx);
        }
        self.tools = None;
        self.tools_asked += 1;
        self.jobs = crate::model::jobs::Panel::new();
        self.jobs_wake = None;
        self.jobs_fetched = false;
        self.phase = Phase::Connect;
        self.busy = Busy::No;
        self.connect_error = None;
        cx.notify();
        let work = self
            .backend
            .run(|s| async move { s.auth_disconnect().await });
        cx.spawn(async move |this, cx| {
            work.await;
            this.update(cx, |this, cx| this.refresh_discovery(cx)).ok();
        })
        .detach();
    }

    /// Reads the chat list: one page, and a second when there is more, so
    /// the sidebar has some depth.
    pub fn load_chats(&mut self, cx: &mut Context<Self>) {
        self.chat_load += 1;
        let load = self.chat_load;
        let first = self.backend.run(|s| async move {
            let paging = Paging {
                limit: Some(CHAT_PAGE),
                ..Paging::default()
            };
            s.chats_list(&paging, &[]).await
        });
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let Some(Ok(page)) = first.await else {
                return;
            };
            let more = this
                .update(cx, |this, cx| {
                    (this.chat_load == load).then(|| this.apply_chat_page(&page, cx))
                })
                .ok()
                .flatten()
                .flatten();
            let Some(cursor) = more else {
                return;
            };
            let second = backend.run(|s| async move {
                let paging = Paging {
                    limit: Some(CHAT_PAGE),
                    ..Paging::before(cursor)
                };
                s.chats_list(&paging, &[]).await
            });
            if let Some(Ok(page)) = second.await {
                this.update(cx, |this, cx| {
                    if this.chat_load == load {
                        this.apply_chat_page(&page, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Takes one page of the chat list. Returns where the next page starts
    /// when there is one.
    fn apply_chat_page(&mut self, page: &Value, cx: &mut Context<Self>) -> Option<String> {
        for chat in items_of(page) {
            self.state.upsert_chat(chat);
        }
        let cursor = page.get("oldestCursor").and_then(Value::as_str);
        let has_more = page
            .get("hasMore")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.state.note_chat_page(cursor, has_more);
        // A timed mute that ended while the app was closed, or before
        // its chat was read, is ended now.
        self.unmute_due(chrono::Utc::now().timestamp_millis(), cx);
        self.subscribe_visible(cx);
        cx.notify();
        cursor.filter(|_| has_more).map(str::to_owned)
    }

    /// The chats the live stream should follow: the first of the list and
    /// the open chat, which is not always among them.
    pub fn subscription_set(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .state
            .chat_list()
            .iter()
            .take(SUBSCRIBE_LIMIT)
            .map(|chat| chat.id.clone())
            .collect();
        if let Some(active) = &self.active_chat
            && !ids.contains(active)
        {
            ids.insert(0, active.clone());
        }
        ids
    }

    pub fn subscribe_visible(&mut self, _cx: &mut Context<Self>) {
        self.backend
            .service()
            .events_subscribe(self.subscription_set());
    }

    /// The sidebar width the user asked for, before the window limits it.
    pub fn sidebar_width(&self) -> f32 {
        self.sidebar_width
    }

    /// Takes a new sidebar width and saves it once the dragging has stopped.
    pub fn set_sidebar_width(&mut self, px: f32, cx: &mut Context<Self>) {
        let width = layout::preferred(px);
        if width == self.sidebar_width {
            return;
        }
        self.sidebar_width = width;
        self.width_change += 1;
        let change = self.width_change;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(layout::SAVE_DELAY_MS))
                .await;
            // Saved in turn with the other settings, so an answer that
            // comes late cannot undo a newer one.
            this.update(cx, |this, cx| {
                if this.width_change == change {
                    let mut patch = serde_json::Map::new();
                    patch.insert("sidebarWidth".to_owned(), Value::from(f64::from(width)));
                    this.save_settings(patch, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The window was moved, resized, maximized or restored. Its place is
    /// saved once it has stayed still, since dragging reports every step.
    pub fn window_moved(
        &mut self,
        state: bb_core::window_bounds::WindowState,
        cx: &mut Context<Self>,
    ) {
        if !self.note_window(state) {
            return;
        }
        self.window_change += 1;
        let change = self.window_change;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    crate::model::window::SAVE_DELAY_MS,
                ))
                .await;
            this.update(cx, |this, cx| {
                if this.window_change != change {
                    return;
                }
                let Some(place) = this.window_place() else {
                    return;
                };
                let saved = this.settings.window_bounds.as_ref();
                let maximized = this.settings.window_maximized;
                if !crate::model::window::is_saved(place, saved, maximized) {
                    this.save_settings(crate::model::window::patch(place), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Takes in what the window says about itself. A minimized or
    /// full-screen window says nothing worth keeping.
    fn note_window(&mut self, state: bb_core::window_bounds::WindowState) -> bool {
        if state.minimized || state.fullscreen {
            return false;
        }
        if !state.maximized {
            self.last_windowed = Some(state.normal_bounds);
        }
        self.last_window = Some(state);
        true
    }

    /// The place to keep, from the last thing the window said.
    fn window_place(&self) -> Option<(bb_core::window_bounds::Rect, bool)> {
        crate::model::window::place(
            self.last_window.as_ref()?,
            self.last_windowed,
            self.settings.window_bounds.as_ref(),
        )
    }

    /// The window is closing. Its place is written before this returns: a
    /// window closed straight after a move would otherwise open where it
    /// was before the move, and the app may quit before a later write.
    pub fn window_closing(&mut self, state: bb_core::window_bounds::WindowState) {
        self.note_window(state);
        self.flush_window();
    }

    /// Writes the last place the window reported, now. For the ways out
    /// that do not close the window first: the Quit command and the
    /// system shutting down.
    pub fn flush_window(&mut self) {
        // A move still waiting for its delay is older than this.
        self.window_change += 1;
        let Some(place) = self.window_place() else {
            return;
        };
        // So is a place queued behind another save.
        if let Some(waiting) = &mut self.waiting_save {
            waiting.remove("windowBounds");
            waiting.remove("windowMaximized");
        }
        // Written even when it looks saved already: a save on its way may
        // be about to put an older place there. A failed write leaves the
        // place saved before.
        let patch = crate::model::window::patch(place);
        if let Ok(settings) = self.backend.service().settings_set(patch) {
            self.apply_settings(settings);
        }
    }

    /// Writes settings before this returns, for what must not be lost
    /// when the app ends right after: the place of a window that is
    /// closing. A failed write leaves what was saved before.
    pub fn save_settings_now(&mut self, patch: serde_json::Map<String, Value>) {
        // A value for the same setting queued behind another save is
        // older than this one.
        if let Some(waiting) = &mut self.waiting_save {
            for key in patch.keys() {
                waiting.remove(key);
            }
        }
        if let Ok(settings) = self.backend.service().settings_set(patch) {
            self.apply_settings(settings);
        }
    }

    /// Opens a link in the system's browser or mail program. Only web and
    /// mail addresses are opened; anything else in a message is left alone.
    pub fn open_external(&mut self, url: &str, cx: &mut Context<Self>) {
        if is_openable(url) {
            cx.open_url(url);
        }
    }

    /// A short word to the user that goes away by itself.
    pub fn toast(&self) -> Option<&Toast> {
        self.toast.as_ref()
    }

    /// Shows a toast.
    pub fn say(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.toast = Some(Toast {
            text: text.into(),
            error,
        });
        self.toasts += 1;
        let mine = self.toasts;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(if error {
                    TOAST_ERROR_MS
                } else {
                    TOAST_MS
                }))
                .await;
            this.update(cx, |this, cx| {
                // A newer toast has its own time.
                if this.toasts == mine && this.toast.take().is_some() {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub fn dismiss_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast.take().is_some() {
            cx.notify();
        }
    }

    /// Pins a chat to the top of the list, or unpins it. The choice is
    /// this app's own and is kept in its settings.
    pub fn toggle_pin(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.state.chat(chat_id).cloned() else {
            return;
        };
        let pinning = !self.state.is_pinned(&chat);
        self.state_mut(cx).set_pinned(chat_id, pinning);
        let mut patch = serde_json::Map::new();
        patch.insert(
            "pinnedChats".to_owned(),
            Value::Object(self.state.pin_map()),
        );
        self.save_settings(patch, cx);
        self.say(if pinning { PINNED_NOTE } else { UNPINNED_NOTE }, false, cx);
    }

    /// Mutes a chat at Beeper, or unmutes it.
    pub fn toggle_mute(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.state.chat(chat_id).cloned() else {
            return;
        };
        self.set_mute(chat_id, !chat.is_muted, None, true, cx);
    }

    /// Mutes a chat for so many hours. Beeper mutes without an end; the
    /// app keeps the end and unmutes the chat then (`unmute_due`).
    pub fn mute_for(&mut self, chat_id: &str, hours: u32, cx: &mut Context<Self>) {
        let end = crate::model::mute::end(chrono::Utc::now().timestamp_millis(), hours);
        self.set_mute(chat_id, true, Some(end), true, cx);
    }

    /// The favourite reactions, in the order of their keys.
    pub fn favorite_reactions(&self) -> Vec<String> {
        crate::model::quick_reactions::cleaned(&self.settings.favorite_reactions)
    }

    /// Makes an emoji a favourite reaction, or takes it off the list,
    /// says which, and keeps the list.
    pub fn toggle_favorite_reaction(&mut self, emoji: &str, cx: &mut Context<Self>) {
        use crate::model::quick_reactions as quick;
        let Some(list) = quick::toggled(&self.settings.favorite_reactions, emoji) else {
            self.say(quick::FULL, true, cx);
            return;
        };
        self.settings.favorite_reactions = list.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(quick::KEY.to_owned(), Value::from(list.clone()));
        self.save_settings(patch, cx);
        self.say(quick::changed_text(&list, emoji), false, cx);
        cx.notify();
    }

    /// Whether a pause of the notifications is running.
    pub fn notifications_paused(&self) -> bool {
        crate::model::quiet::paused(&self.settings, chrono::Utc::now().timestamp_millis())
    }

    /// Pauses the notifications for an hour, or ends the pause, and
    /// says which.
    pub fn toggle_notification_pause(&mut self, cx: &mut Context<Self>) {
        use crate::model::quiet;
        if self.phase != Phase::Main {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let (until, said) = if quiet::paused(&self.settings, now) {
            (0, quiet::RESUMED_TEXT)
        } else {
            (now + quiet::PAUSE_MS, quiet::PAUSED_TEXT)
        };
        self.settings.notify_paused_until = until;
        let mut patch = serde_json::Map::new();
        patch.insert(quiet::PAUSE_KEY.to_owned(), Value::from(until));
        self.save_settings(patch, cx);
        self.say(said, false, cx);
        cx.notify();
    }

    /// The reminders that wait.
    pub fn reminders(&self) -> Vec<crate::model::reminders::Reminder> {
        crate::model::reminders::read(&self.settings.reminders)
    }

    fn keep_reminders(
        &mut self,
        list: &[crate::model::reminders::Reminder],
        cx: &mut Context<Self>,
    ) {
        use crate::model::reminders;
        let written = reminders::written(list);
        self.settings.reminders = written.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(reminders::KEY.to_owned(), Value::Array(written));
        self.save_settings(patch, cx);
        cx.notify();
    }

    /// Sets a reminder about a message, in place of any it had.
    pub fn remind(
        &mut self,
        chat_id: &str,
        message: &Message,
        when: crate::model::reminders::When,
        cx: &mut Context<Self>,
    ) {
        use crate::model::reminders;
        if self.phase != Phase::Main || chat_id.is_empty() || message.id.is_empty() {
            return;
        }
        let at = when.at(&chrono::Local::now());
        let words = bb_core::rich_text::readable_line(message.text.as_deref().unwrap_or_default());
        let new = reminders::Reminder {
            chat_id: chat_id.to_owned(),
            message_id: message.id.clone(),
            at,
            chat: self
                .state
                .chat(chat_id)
                .and_then(|chat| chat.title.clone())
                .unwrap_or_default(),
            words: bb_core::entities::clip_text(&words, 140),
        };
        match reminders::with(&self.reminders(), new) {
            Some(list) => {
                self.keep_reminders(&list, cx);
                self.say(reminders::set_text(at, &chrono::Local), false, cx);
            }
            None => self.say(reminders::FULL_TEXT, true, cx),
        }
    }

    /// Takes a message's reminder away.
    pub fn cancel_reminder(&mut self, message_id: &str, cx: &mut Context<Self>) {
        use crate::model::reminders;
        let all = self.reminders();
        if !reminders::has(&all, message_id) {
            return;
        }
        self.keep_reminders(&reminders::without(&all, message_id), cx);
        self.say(reminders::CANCELLED_TEXT, false, cx);
    }

    /// Shows the reminders whose time has come. Quiet hours do not hold
    /// them back: the user asked for each.
    pub fn fire_reminders(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        use crate::model::reminders;
        if self.phase != Phase::Main || self.settings.reminders.is_empty() {
            return;
        }
        let (due, rest) = reminders::due(&self.reminders(), now_ms);
        if due.is_empty() {
            return;
        }
        for reminder in &due {
            let (title, body) = reminders::notice(reminder);
            // A click on the notification goes to the message.
            self.reminded
                .insert(reminder.chat_id.clone(), reminder.message_id.clone());
            if let Some(toaster) = self.toaster.clone() {
                toaster.show(
                    &crate::model::notify::Toast {
                        chat_id: reminder.chat_id.clone(),
                        title: title.clone(),
                        body: body.clone(),
                        silent: false,
                    },
                    cx,
                );
            }
            self.say(format!("{title}: {body}"), false, cx);
        }
        self.keep_reminders(&rest, cx);
    }

    #[cfg(test)]
    pub fn remember_reminded_for_test(&mut self, chat_id: &str, message_id: &str) {
        self.reminded
            .insert(chat_id.to_owned(), message_id.to_owned());
    }

    /// The message a reminder in this chat was about, once: the chat is
    /// opened at it.
    pub fn take_reminded(&mut self, chat_id: &str) -> Option<String> {
        self.reminded.remove(chat_id)
    }

    /// Keeps a chat out of the list for a while, or until someone
    /// writes in it.
    pub fn snooze(
        &mut self,
        chat_id: &str,
        how: crate::model::snooze::For,
        cx: &mut Context<Self>,
    ) {
        use crate::model::snooze;
        if self.phase != Phase::Main || chat_id.is_empty() {
            return;
        }
        let until = how.until(&chrono::Local::now());
        self.keep_snoozed(
            snooze::with(&self.settings.snoozed_until, chat_id, Some(until)),
            cx,
        );
        self.say(snooze::set_text(until, &chrono::Local), false, cx);
    }

    /// Brings a snoozed chat back into the list.
    pub fn wake(&mut self, chat_id: &str, say: bool, cx: &mut Context<Self>) {
        use crate::model::snooze;
        if !self.settings.snoozed_until.contains_key(chat_id) {
            return;
        }
        self.keep_snoozed(
            snooze::with(&self.settings.snoozed_until, chat_id, None),
            cx,
        );
        if say {
            self.say(snooze::WOKEN_TEXT, false, cx);
        }
    }

    /// Brings back the chats whose snooze has run out.
    pub fn wake_due(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        use crate::model::snooze;
        if self.phase != Phase::Main {
            return;
        }
        let over = snooze::over(&self.settings.snoozed_until, now_ms);
        if over.is_empty() {
            return;
        }
        let mut kept = self.settings.snoozed_until.clone();
        for chat in &over {
            kept.remove(chat);
        }
        self.keep_snoozed(kept, cx);
    }

    fn keep_snoozed(&mut self, value: serde_json::Map<String, Value>, cx: &mut Context<Self>) {
        self.settings.snoozed_until = value.clone();
        self.sync_snoozed();
        let mut patch = serde_json::Map::new();
        patch.insert(crate::model::snooze::KEY.to_owned(), Value::Object(value));
        self.save_settings(patch, cx);
        cx.notify();
    }

    /// What this chat notifies of.
    pub fn chat_notify(&self, chat_id: &str) -> crate::model::notify::ChatMode {
        crate::model::notify::mode_of(&self.settings.chat_notify, chat_id)
    }

    /// Puts the chat in the next notification mode, says which, and keeps
    /// it.
    pub fn next_chat_notify(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if self.phase != Phase::Main || chat_id.is_empty() {
            return;
        }
        let mode = self.chat_notify(chat_id).next();
        let modes = crate::model::notify::with_mode(&self.settings.chat_notify, chat_id, mode);
        self.settings.chat_notify = modes.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(
            crate::model::notify::MODES_KEY.to_owned(),
            Value::Object(modes),
        );
        self.save_settings(patch, cx);
        self.say(mode.label(), false, cx);
        cx.notify();
    }

    /// Writes the chat's stored messages to a file the user names: text
    /// for a name ending in .txt, one HTML page otherwise. Its pictures
    /// go in a folder beside the file, named after it. A dialog that
    /// is cancelled writes nothing and says nothing.
    pub fn export_chat(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        self.export_part(chat_id, None, cx);
    }

    /// `export_chat`, of these messages only.
    pub fn export_messages(&mut self, chat_id: &str, only: Vec<String>, cx: &mut Context<Self>) {
        self.export_part(chat_id, Some(only), cx);
    }

    fn export_part(&mut self, chat_id: &str, only: Option<Vec<String>>, cx: &mut Context<Self>) {
        use crate::model::export;
        if self.phase != Phase::Main || chat_id.is_empty() {
            return;
        }
        let title = self
            .state
            .chat(chat_id)
            .and_then(|chat| chat.title.clone())
            .unwrap_or_default();
        let gone = self.state.deleted_list().to_vec();
        let chooser = self.save_chooser.clone();
        let backend = self.backend.clone();
        let inline_wanted = self.settings.export_pictures_inline;
        let (epoch, asked) = (self.epoch, chat_id.to_owned());
        let read = self
            .backend
            .run(move |service| async move { service.history_all(&asked) });
        cx.spawn(async move |this, cx| {
            let mut messages = match read.await {
                Some(Ok(messages)) => messages,
                _ => {
                    this.update(cx, |this, cx| this.say(export::FAILED, true, cx))
                        .ok();
                    return;
                }
            };
            if let Some(only) = &only {
                messages.retain(|message| only.contains(&message.id));
            }
            if export::count(&messages, &gone, &chrono::Local) == 0 {
                this.update(cx, |this, cx| this.say(export::NOTHING, false, cx))
                    .ok();
                return;
            }
            let name = export::suggested_name(&title);
            let folder = download::downloads_folder();
            let chosen = match &chooser {
                Some(chooser) => Ok(cx.update(|cx| chooser(&folder, &name, cx)).await),
                None => match cx
                    .update(|cx| cx.prompt_for_new_path(&folder, Some(&name)))
                    .await
                {
                    Ok(Ok(chosen)) => Ok(chosen),
                    Ok(Err(error)) => Err(format!("{error:#}")),
                    Err(_) => Err(String::new()),
                },
            };
            let destination = match chosen {
                Ok(None) => return,
                Ok(Some(destination)) => Ok(destination),
                Err(error) => Err(error),
            };
            let written = match destination {
                Err(error) => Err(error),
                Ok(destination) => {
                    // The pictures first, into a folder beside the file.
                    let wanted = export::wanted(&messages, &gone);
                    let folder = export::folder_name(&destination);
                    // Inside the page, when the setting says so and the
                    // file is a page. They are then fetched to a folder
                    // of the app's own among the temporary files, which
                    // is taken away again.
                    let inline =
                        inline_wanted && export::kind_of(&destination) == export::Kind::Html;
                    let dir = if inline {
                        std::env::temp_dir().join(format!(
                            "BetterBeeperRust-export-{}-{}",
                            std::process::id(),
                            chrono::Utc::now().timestamp_millis()
                        ))
                    } else {
                        destination.with_file_name(&folder)
                    };
                    let mut pictures = export::Pictures::new();
                    let mut made = Ok(());
                    if !wanted.is_empty() {
                        let said = this.update(cx, |this, cx| {
                            this.say(export::saving_text(wanted.len()), false, cx)
                        });
                        if said.is_err() {
                            return;
                        }
                        let dir = dir.clone();
                        made = cx
                            .background_executor()
                            .spawn(async move {
                                // Only the folder itself is made: a place
                                // that is not there stays not there.
                                match std::fs::create_dir(&dir) {
                                    Err(error) if !dir.is_dir() => {
                                        Err(format!("{}: {error}", export::FAILED))
                                    }
                                    _ => Ok(()),
                                }
                            })
                            .await;
                    }
                    let asked_for = wanted.len();
                    if made.is_ok() {
                        for (number, (key, attachment)) in wanted.into_iter().enumerate() {
                            // The account was left: nothing more of it
                            // is fetched or written.
                            let still = this
                                .read_with(cx, |this, _| this.epoch == epoch)
                                .unwrap_or(false);
                            if !still {
                                if inline {
                                    let _ = std::fs::remove_dir(&dir);
                                }
                                return;
                            }
                            let fetching = dir.join(format!("{:04}.fetching", number + 1));
                            let fetched = backend
                                .run({
                                    let to = fetching.clone();
                                    move |service| async move {
                                        service.assets_save_to(&attachment, &to).await.is_ok()
                                    }
                                })
                                .await
                                .unwrap_or(false);
                            let dir = dir.clone();
                            let kept = cx
                                .background_executor()
                                .spawn(async move {
                                    // What it is, by its bytes. What is no
                                    // picture is not kept.
                                    let kind = fetched
                                        .then(|| {
                                            use std::io::Read as _;
                                            let mut head = Vec::new();
                                            std::fs::File::open(&fetching)
                                                .and_then(|file| {
                                                    file.take(64).read_to_end(&mut head)
                                                })
                                                .ok()
                                                .and_then(|_| export::picture_kind(&head))
                                        })
                                        .flatten();
                                    let kept = kind.and_then(|(ending, drawn)| {
                                        if inline {
                                            return std::fs::read(&fetching).ok().map(|bytes| {
                                                (export::data_address(ending, &bytes), drawn)
                                            });
                                        }
                                        let name = export::picture_name(number + 1, ending);
                                        std::fs::rename(&fetching, dir.join(&name))
                                            .ok()
                                            .map(|()| (name, drawn))
                                    });
                                    // Its own fetched copy goes when it
                                    // is in the page or is no picture.
                                    if kept.is_none() || inline {
                                        let _ = std::fs::remove_file(&fetching);
                                    }
                                    kept
                                })
                                .await;
                            if let Some((name, drawn)) = kept {
                                pictures.insert(
                                    key,
                                    export::Saved {
                                        path: if inline {
                                            name
                                        } else {
                                            format!("{folder}/{name}")
                                        },
                                        drawn,
                                        inside: inline,
                                    },
                                );
                            }
                        }
                    }
                    if inline && asked_for > 0 {
                        // Empty by now; a folder that is not stays.
                        let _ = std::fs::remove_dir(&dir);
                    }
                    let (saved, failed) = (pictures.len(), asked_for - pictures.len());
                    let to = destination.clone();
                    match made {
                        Err(error) => Err(error),
                        Ok(()) => cx
                            .background_executor()
                            .spawn(async move {
                                let now = chrono::Utc::now().timestamp_millis();
                                let zone = chrono::Local;
                                let count = export::count(&messages, &gone, &zone);
                                let body = match export::kind_of(&to) {
                                    export::Kind::Text => export::text(
                                        &title, &messages, &gone, &zone, now, &pictures,
                                    ),
                                    export::Kind::Html => export::html(
                                        &title, &messages, &gone, &zone, now, &pictures,
                                    ),
                                };
                                std::fs::write(&to, body)
                                    .map(|()| count)
                                    .map_err(|error| format!("{}: {error}", export::FAILED))
                            })
                            .await
                            .map(|count| (count, saved, failed, destination)),
                    }
                }
            };
            this.update(cx, |this, cx| {
                // The account was left meanwhile: nothing is said.
                if this.epoch != epoch {
                    return;
                }
                match written {
                    Ok((count, saved, failed, destination)) => {
                        let name = destination.file_name().and_then(|name| name.to_str());
                        this.say(
                            export::done_text_with(count, name, saved, failed),
                            false,
                            cx,
                        );
                    }
                    Err(error) if !error.is_empty() => this.say(error, true, cx),
                    Err(_) => this.say(export::FAILED, true, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Unmutes the chats whose timed mute has ended by `now_ms`, and
    /// forgets those ends. A chat that is no longer muted, or no longer
    /// known, only has its end forgotten.
    pub fn unmute_due(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        if self.phase != Phase::Main {
            return;
        }
        let due = crate::model::mute::due(&self.settings.mute_until, now_ms);
        if due.is_empty() {
            return;
        }
        let mut gone = Vec::new();
        for chat_id in due {
            match self.state.chat(&chat_id).map(|chat| chat.is_muted) {
                // The end goes when Beeper has unmuted the chat.
                Some(true) => self.set_mute(&chat_id, false, None, false, cx),
                Some(false) => gone.push(chat_id),
                // Not in the list: it may not be read yet. The end
                // waits for the chat, for a while.
                None => {
                    let end = self.settings.mute_until.get(&chat_id);
                    if crate::model::mute::forgotten(end, now_ms) {
                        gone.push(chat_id);
                    }
                }
            }
        }
        if !gone.is_empty() {
            let mut ends = self.settings.mute_until.clone();
            for chat_id in &gone {
                ends.remove(chat_id);
            }
            self.keep_mute_ends(ends, cx);
        }
    }

    fn keep_mute_ends(&mut self, ends: serde_json::Map<String, Value>, cx: &mut Context<Self>) {
        if ends == self.settings.mute_until {
            return;
        }
        // Shown at once, so that a second look does not act twice.
        self.settings.mute_until = ends.clone();
        let mut patch = serde_json::Map::new();
        patch.insert(crate::model::mute::KEY.to_owned(), Value::Object(ends));
        self.save_settings(patch, cx);
    }

    /// Looks every half minute for timed mutes that have ended.
    fn start_mute_checks(&mut self, cx: &mut Context<Self>) {
        if self.mute_timer {
            return;
        }
        self.mute_timer = true;
        cx.spawn(async move |this, cx| {
            loop {
                let alive = this.update(cx, |this, cx| {
                    let now = chrono::Utc::now().timestamp_millis();
                    this.unmute_due(now, cx);
                    this.wake_due(now, cx);
                    this.fire_reminders(now, cx);
                    this.run_scheduled(now, cx);
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(
                        crate::model::mute::CHECK_SECONDS,
                    ))
                    .await;
            }
        })
        .detach();
    }

    /// Mutes or unmutes a chat at Beeper. `end` is when a timed mute
    /// ends; any other change forgets the chat's end. `say` shows the
    /// outcome, which a mute that ended by itself does not.
    fn set_mute(
        &mut self,
        chat_id: &str,
        muting: bool,
        end: Option<i64>,
        say: bool,
        cx: &mut Context<Self>,
    ) {
        if self.state.chat(chat_id).is_none() || !self.begin_action(chat_id, "mute") {
            return;
        }
        let work = self.backend.run({
            let chat_id = chat_id.to_owned();
            move |service| async move {
                service
                    .chats_patch(&chat_id, &serde_json::json!({"isMuted": muting}))
                    .await
            }
        });
        let chat_id = chat_id.to_owned();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.acting.remove(&(chat_id.clone(), "mute"));
                match answer {
                    Some(Ok(_)) => {
                        // Only what was asked for is changed. The rest of
                        // Beeper's answer can be older than what is shown.
                        this.set_chat_flag(&chat_id, "isMuted", muting, cx);
                        let ends = crate::model::mute::with(
                            &this.settings.mute_until,
                            &chat_id,
                            end.filter(|_| muting),
                        );
                        this.keep_mute_ends(ends, cx);
                        if say {
                            this.say(UPDATED_NOTE, false, cx);
                        }
                    }
                    Some(Err(error)) if say => {
                        this.say(format!("Could not update the chat: {error}"), true, cx)
                    }
                    // A mute that could not be ended is tried again at
                    // the next look.
                    Some(Err(_)) | None => {}
                }
            })
            .ok();
        })
        .detach();
    }

    /// Archives a chat, or moves it back to the inbox. Beeper accepts the
    /// request for some chats and changes nothing; those are remembered
    /// here as archived.
    pub fn set_archived(&mut self, chat_id: &str, archived: bool, cx: &mut Context<Self>) {
        self.archive(chat_id, archived, false, cx);
    }

    fn archive(&mut self, chat_id: &str, archived: bool, from_list: bool, cx: &mut Context<Self>) {
        if self.state.chat(chat_id).is_none() || !self.begin_action(chat_id, "archive") {
            return;
        }
        let work = self.backend.run({
            let chat_id = chat_id.to_owned();
            move |service| async move {
                service.chats_archive(&chat_id, archived).await?;
                // Beeper is asked whether it took, a few times: its own
                // copy can lag behind the answer.
                for _ in 0..CONFIRM_ATTEMPTS {
                    let Ok(fresh) = service.chats_get(&chat_id, None).await else {
                        return Ok((None, Verdict::Unknown));
                    };
                    if fresh
                        .get("isArchived")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                        == archived
                    {
                        return Ok((Some(fresh), Verdict::Agreed));
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(CONFIRM_DELAY_MS)).await;
                }
                bb_core::Result::Ok((None, Verdict::Disagreed))
            }
        });
        let chat_id = chat_id.to_owned();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, cx| {
                this.acting.remove(&(chat_id.clone(), "archive"));
                let (_, verdict) = match answer {
                    Some(Ok(answer)) => answer,
                    Some(Err(error)) => {
                        let what = if archived { "archive" } else { "restore" };
                        this.say(format!("Could not {what} the chat: {error}"), true, cx);
                        return;
                    }
                    None => return,
                };
                if let Some(keep) = archive_override(archived, verdict) {
                    this.state_mut(cx).set_archived_override(&chat_id, keep);
                }
                this.set_chat_flag(&chat_id, "isArchived", archived, cx);
                let mut patch = serde_json::Map::new();
                patch.insert(
                    "archivedChats".to_owned(),
                    Value::from(this.state.archived_list().to_vec()),
                );
                this.save_settings(patch, cx);
                this.say(archive_note(archived, verdict), false, cx);
                // An archived chat leaves the screen with the list it was
                // in. From a row of the list, a restored one does too.
                if (archived || from_list) && this.active_chat.as_deref() == Some(chat_id.as_str())
                {
                    this.set_active_chat(None, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The archive button on a chat list row: archives the chat, or moves
    /// it back to the inbox. Either way the chat closes if it is the open
    /// one, since it leaves the list being looked at.
    pub fn archive_from_list(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.state.chat(chat_id) else {
            return;
        };
        let archived = self.state.is_archived(chat);
        self.archive(chat_id, !archived, true, cx);
    }

    /// Notes that an action on a chat is on its way to Beeper. False when
    /// the same one already is: a second click asks nothing.
    fn begin_action(&mut self, chat_id: &str, what: &'static str) -> bool {
        self.acting.insert((chat_id.to_owned(), what))
    }

    /// Sets one flag of a chat as it is now, leaving the rest alone.
    fn set_chat_flag(&mut self, chat_id: &str, key: &str, on: bool, cx: &mut Context<Self>) {
        if let Some(mut chat) = self
            .state
            .chat(chat_id)
            .and_then(|chat| serde_json::to_value(chat).ok())
        {
            chat[key] = Value::Bool(on);
            self.state_mut(cx).upsert_chat(&chat);
        }
    }

    /// Marks a chat unread at Beeper and closes it.
    pub fn mark_unread(&mut self, chat_id: &str, cx: &mut Context<Self>) {
        if self.state.chat(chat_id).is_none() || !self.begin_action(chat_id, "unread") {
            return;
        }
        let work = self.backend.run({
            let chat_id = chat_id.to_owned();
            move |service| async move { service.chats_mark_unread(&chat_id).await }
        });
        let chat_id = chat_id.to_owned();
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            this.update(cx, |this, _| {
                this.acting.remove(&(chat_id.clone(), "unread"));
            })
            .ok();
            this.update(cx, |this, cx| match answer {
                Some(Ok(_)) => {
                    if let Some(mut chat) = this
                        .state
                        .chat(&chat_id)
                        .and_then(|chat| serde_json::to_value(chat).ok())
                    {
                        let unread = chat.get("unreadCount").and_then(Value::as_u64).unwrap_or(0);
                        chat["unreadCount"] = Value::from(unread.max(1));
                        this.state_mut(cx).upsert_chat(&chat);
                    }
                    this.say(UNREAD_NOTE, false, cx);
                    if this.active_chat.as_deref() == Some(chat_id.as_str()) {
                        this.set_active_chat(None, cx);
                    }
                }
                Some(Err(error)) => {
                    this.say(format!("Could not mark the chat unread: {error}"), true, cx)
                }
                None => {}
            })
            .ok();
        })
        .detach();
    }

    /// Opens a chat on one of its messages, as a click on a search result
    /// does. The thread goes to the message once it has it.
    pub fn open_chat_at(&mut self, chat_id: &str, message_id: &str, cx: &mut Context<Self>) {
        self.focus_message = Some((chat_id.to_owned(), message_id.to_owned()));
        self.focus_extra = None;
        if self.active_chat.as_deref() == Some(chat_id) {
            cx.notify();
        } else {
            self.active_chat = Some(chat_id.to_owned());
            self.subscribe_visible(cx);
            cx.notify();
        }
    }

    /// Opens a chat on a message that was fetched from Beeper. When the
    /// stored history does not lead to it, the thread shows it from this
    /// copy.
    pub fn open_chat_at_with(&mut self, chat_id: &str, message: Value, cx: &mut Context<Self>) {
        let Some(id) = message.get("id").and_then(Value::as_str).map(str::to_owned) else {
            return;
        };
        self.open_chat_at(chat_id, &id, cx);
        self.focus_extra = Some(message);
    }

    /// The fetched copy of the message that is asked for, once.
    pub fn take_focus_extra(&mut self) -> Option<Value> {
        self.focus_extra.take()
    }

    /// The message the open chat is to be shown at.
    pub fn focus_message(&self, chat_id: &str) -> Option<&str> {
        self.focus_message
            .as_ref()
            .filter(|(chat, _)| chat == chat_id)
            .map(|(_, message)| message.as_str())
    }

    /// The thread has gone to the message, or cannot.
    pub fn clear_focus_message(&mut self) {
        self.focus_message = None;
        self.focus_extra = None;
    }

    pub fn set_active_chat(&mut self, chat_id: Option<String>, cx: &mut Context<Self>) {
        // A message asked for belongs to the opening that asked for it.
        self.focus_message = None;
        self.focus_extra = None;
        if self.active_chat == chat_id {
            return;
        }
        // The list of people is about the chat that is left.
        self.members = None;
        self.active_chat = chat_id;
        self.subscribe_visible(cx);
        cx.notify();
    }
}

/// A short word to the user that goes away by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub text: String,
    pub error: bool,
}

/// How long a toast stays, and how long one that reports a problem does.
pub const TOAST_MS: u64 = 2600;
pub const TOAST_ERROR_MS: u64 = 4200;

#[cfg(test)]
mod tests {
    use gpui::{AppContext, TestAppContext};
    use serde_json::json;

    use super::*;
    use crate::store::testing::{Fixture, settle, until, until_true};

    #[test]
    fn the_pill_says_what_discovery_found() {
        let found = |info: Value| Discovery {
            reachable: true,
            info: Some(info),
            error: None,
            endpoints: Default::default(),
        };
        assert_eq!(
            pill_for(Some(&found(json!({"app": {"version": "4.2.1"}})))),
            Pill::new(PillState::Ok, "Beeper 4.2.1 detected")
        );
        assert_eq!(
            pill_for(Some(&found(
                json!({"app": {"version": "4.2.1"}, "server": {"mcp_enabled": true}})
            ))),
            Pill::new(PillState::Ok, "Beeper 4.2.1 detected \u{b7} MCP on")
        );
        let missing = |error: Option<&str>| Discovery {
            reachable: false,
            info: None,
            error: error.map(str::to_owned),
            endpoints: Default::default(),
        };
        assert_eq!(
            pill_for(Some(&missing(Some(
                "Could not reach Beeper Desktop at http://x"
            )))),
            Pill::new(PillState::Bad, "Could not reach Beeper Desktop at http://x")
        );
        assert_eq!(
            pill_for(Some(&missing(None))),
            Pill::new(PillState::Bad, "Beeper Desktop is not reachable")
        );
        assert_eq!(
            pill_for(None),
            Pill::new(PillState::Bad, "Could not reach Beeper Desktop")
        );
    }

    #[test]
    fn only_web_and_mail_addresses_are_opened() {
        assert!(is_openable("https://example.com/a?b"));
        assert!(is_openable("HTTP://example.com"));
        assert!(is_openable("mailto:sam@example.com"));
        for refused in [
            "file:///C:/Windows/system32/calc.exe",
            "javascript:alert(1)",
            "ms-settings:",
            "C:\\x.exe",
            "",
            "data:text/html,x",
        ] {
            assert!(!is_openable(refused), "{refused}");
        }
    }

    #[gpui::test]
    fn a_fresh_install_starts_on_the_connect_screen_with_beeper_detected(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.read_with(cx, |s, _| {
            assert_eq!(s.phase(), Phase::Starting);
            assert_eq!(s.pill().state, PillState::Unknown);
        });
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.phase() == Phase::Connect);
        session.read_with(cx, |s, _| {
            assert_eq!(s.pill().state, PillState::Ok);
            assert!(s.pill().label.starts_with("Beeper "), "{}", s.pill().label);
            assert!(s.pill().label.contains(" detected"));
            assert!(s.state().chat_list().is_empty());
        });
    }

    #[gpui::test]
    fn beeper_not_running_is_said_on_the_connect_screen(cx: &mut TestAppContext) {
        let f = Fixture::unreachable(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.phase() == Phase::Connect);
        session.read_with(cx, |s, _| {
            assert_eq!(s.pill().state, PillState::Bad);
            assert!(
                s.pill()
                    .label
                    .starts_with("Could not reach Beeper Desktop at "),
                "{}",
                s.pill().label
            );
        });
    }

    #[gpui::test]
    fn a_token_signs_in_and_fills_the_chat_list(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.phase() == Phase::Connect);
        let token = f.fake.token();
        session.update(cx, |s, cx| s.connect_with_token(format!("  {token}\n"), cx));
        assert_eq!(session.read_with(cx, |s, _| s.busy()), Busy::Token);
        until(cx, &session, |s| {
            s.phase() == Phase::Main && s.state().chat_list().len() == 2
        });
        session.read_with(cx, |s, _| {
            assert_eq!(s.busy(), Busy::No);
            assert_eq!(s.state().accounts().len(), 1);
            assert_eq!(s.active_chat(), None);
            assert_eq!(s.connect_error(), None);
        });
        until_true(cx, "the subscription", || {
            f.fake.subscribed() == ["c1", "c2"]
        });
    }

    #[gpui::test]
    fn a_stored_token_goes_straight_to_the_chat_list(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == Phase::Main && s.state().chat_list().len() == 2
        });
        session.read_with(cx, |s, _| {
            assert_eq!(s.state().accounts().len(), 1);
            assert_eq!(s.active_chat(), None);
        });
    }

    #[gpui::test]
    fn an_empty_or_wrong_token_stays_on_the_connect_screen_with_a_reason(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.phase() == Phase::Connect);
        session.update(cx, |s, cx| s.connect_with_token("   ".into(), cx));
        session.read_with(cx, |s, _| {
            assert_eq!(s.connect_error(), Some("Paste a token first."));
            assert_eq!(s.busy(), Busy::No);
        });
        session.update(cx, |s, cx| s.connect_with_token("wrong".into(), cx));
        until(cx, &session, |s| s.busy() == Busy::No);
        session.read_with(cx, |s, _| {
            assert_eq!(s.phase(), Phase::Connect);
            assert_eq!(s.connect_error(), Some("Beeper rejected that token."));
        });
    }

    #[gpui::test]
    fn a_long_chat_list_is_read_in_two_pages_and_the_first_fifty_are_followed(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in_with_chats(cx, 150);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 150);
        until_true(cx, "fifty chats followed", || {
            f.fake.subscribed().len() == 50
        });
        session.update(cx, |s, cx| s.set_active_chat(Some("chat-149".into()), cx));
        until_true(cx, "the open chat followed first", || {
            f.fake
                .subscribed()
                .first()
                .is_some_and(|id| id == "chat-149")
        });
        assert_eq!(f.fake.subscribed().len(), 51);
    }

    #[gpui::test]
    fn the_start_up_answer_does_not_put_back_an_older_live_status(cx: &mut TestAppContext) {
        // The answer is read on another thread. By the time it is applied,
        // the live stream may have moved on and said so.
        let f = Fixture::signed_in(cx);
        let service = f.backend.service().clone();
        until_true(cx, "the live stream ready", || {
            service.events_status() == EventStatus::Ready
        });
        let mut stale = f.block_on(service.app_bootstrap());
        stale.events_status = EventStatus::Connecting;
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| {
            s.set_live_status(EventStatus::Ready, cx);
            s.apply_bootstrap(Some(stale), cx);
            assert_eq!(s.live_status(), EventStatus::Ready);
        });
    }

    #[gpui::test]
    fn the_reason_a_connection_dropped_is_kept_while_it_is_retried(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| {
            s.set_live(EventStatus::Error, "HTTP error: 403 Forbidden", cx);
            assert_eq!(s.live_detail(), "HTTP error: 403 Forbidden");
            s.set_live(EventStatus::Disconnected, "HTTP error: 403 Forbidden", cx);
            s.set_live(EventStatus::Reconnecting, "Retrying in 4s", cx);
            assert_eq!(s.live_status(), EventStatus::Reconnecting);
            assert_eq!(s.live_detail(), "HTTP error: 403 Forbidden");
            s.set_live(EventStatus::Connecting, "", cx);
            assert_eq!(s.live_detail(), "HTTP error: 403 Forbidden");
            s.set_live(EventStatus::Ready, "", cx);
            assert_eq!(s.live_detail(), "");
        });
    }

    #[gpui::test]
    fn saved_settings_are_taken_into_use(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        assert_eq!(session.read_with(cx, |s, _| s.settings().text_scale), 1.0);
        let mut patch = serde_json::Map::new();
        patch.insert("textScale".into(), Value::from(1.3));
        patch.insert("theme".into(), Value::from("light"));
        session.update(cx, |s, cx| s.save_settings(patch, cx));
        until(cx, &session, |s| s.settings().text_scale == 1.3);
        assert_eq!(
            session.read_with(cx, |s, _| s.settings().theme.clone()),
            "light"
        );
        assert_eq!(f.backend.service().settings_get().text_scale, 1.3);
    }

    #[gpui::test]
    fn the_dialog_hears_about_its_own_write_and_a_new_opening_starts_clean(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        let patch = |key: &str, value: Value| {
            let mut patch = serde_json::Map::new();
            patch.insert(key.to_owned(), value);
            patch
        };
        // The dialog's write fails. One that was asked for meanwhile, as a
        // moved divider asks, works.
        let file = f.backend.service().dirs().data.join("settings.json");
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir_all(&file).unwrap();
        session.update(cx, |s, cx| {
            s.open_settings(cx);
            s.save_from_dialog(patch("theme", json!("light")), cx);
            s.save_settings(patch("sidebarWidth", json!(333.0)), cx);
        });
        until(cx, &session, |s| *s.dialog_save() != DialogSave::Saving);
        std::fs::remove_dir_all(&file).unwrap();
        assert!(
            matches!(
                session.read_with(cx, |s, _| s.dialog_save().clone()),
                DialogSave::Failed(_)
            ),
            "the dialog was told of the other write"
        );
        // Asked for behind another write, it hears of the one it went in.
        session.update(cx, |s, cx| {
            s.save_settings(patch("sidebarWidth", json!(334.0)), cx);
            s.save_from_dialog(patch("theme", json!("dark")), cx);
        });
        until(cx, &session, |s| *s.dialog_save() == DialogSave::Saved);
        until_true(cx, "the theme was written", || {
            f.backend.service().settings_get().theme == "dark"
        });
        // Left without closing, by a dialog that takes its place: the next
        // opening does not show how the last save went.
        session.update(cx, |s, cx| {
            s.close_settings(cx);
            s.open_settings(cx);
            s.save_from_dialog(patch("theme", json!("light")), cx);
        });
        until(cx, &session, |s| *s.dialog_save() == DialogSave::Saved);
        session.update(cx, |s, cx| {
            // As the tools button in the dialog does it.
            s.settings_open = false;
            cx.notify();
            s.open_settings(cx);
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.dialog_save().clone()),
            DialogSave::Idle
        );
    }

    #[gpui::test]
    fn settings_that_cannot_be_written_are_said_so_once(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        // A folder where the settings file should be: no write can succeed.
        let file = f.backend.service().dirs().data.join("settings.json");
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir_all(&file).unwrap();
        let patch = |theme: &str| {
            let mut patch = serde_json::Map::new();
            patch.insert("theme".to_owned(), json!(theme));
            patch
        };
        session.update(cx, |s, cx| s.save_settings(patch("light"), cx));
        until(cx, &session, |s| s.toast().is_some());
        let said = session.read_with(cx, |s, _| {
            let toast = s.toast().unwrap();
            assert!(toast.error);
            assert!(
                toast.text.starts_with("The settings could not be saved"),
                "{}",
                toast.text
            );
            s.toasts
        });
        // The next saves fail too, as every move of the window would. It
        // is not said again.
        session.update(cx, |s, cx| s.save_settings(patch("dark"), cx));
        until(cx, &session, |s| !s.saving);
        assert_eq!(session.read_with(cx, |s, _| s.toasts), said);
        // After a save that worked, a failure is news again.
        std::fs::remove_dir_all(&file).unwrap();
        session.update(cx, |s, cx| s.save_settings(patch("light"), cx));
        until(cx, &session, |s| s.settings().theme == "light");
        std::fs::create_dir_all(&file).ok();
    }

    #[gpui::test]
    fn a_check_for_updates_reports_a_newer_build_or_none_or_why_not(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let newer = json!([{"tag_name": "rust-v99.0.0", "html_url": "https://example.test/99"}]);
        f.fake.serve_json("/releases", newer);
        f.fake
            .serve_json("/old", json!([{"tag_name": "rust-v0.0.1"}]));
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.update().clone()),
            UpdateState::Idle
        );

        session.update(cx, |s, cx| {
            s.set_update_url(format!("{}/releases", f.fake.base_url()));
            s.check_for_updates(cx);
            assert_eq!(s.update(), &UpdateState::Checking);
        });
        until(cx, &session, |s| s.update() != &UpdateState::Checking);
        session.read_with(cx, |s, _| {
            let UpdateState::Available(release) = s.update() else {
                panic!("{:?}", s.update())
            };
            assert_eq!(release.version, "99.0.0");
            assert_eq!(s.update().text(), "Better Beeper Rust 99.0.0 is available.");
        });

        session.update(cx, |s, cx| {
            s.set_update_url(format!("{}/old", f.fake.base_url()));
            s.check_for_updates(cx);
        });
        until(cx, &session, |s| s.update() != &UpdateState::Checking);
        assert_eq!(
            session.read_with(cx, |s, _| s.update().clone()),
            UpdateState::UpToDate
        );

        session.update(cx, |s, cx| {
            s.set_update_url(format!("{}/missing", f.fake.base_url()));
            s.check_for_updates(cx);
        });
        until(cx, &session, |s| s.update() != &UpdateState::Checking);
        session.read_with(cx, |s, _| {
            assert!(matches!(s.update(), UpdateState::Failed(reason) if reason.starts_with("Could not check for updates")));
        });
        session.update(cx, |s, cx| s.dismiss_update(cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.update().clone()),
            UpdateState::Idle
        );
    }

    #[gpui::test]
    fn the_daily_check_only_speaks_up_when_there_is_something_new(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        // The fixture's releases list is empty: nothing newer.
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.update() == &UpdateState::UpToDate);
        assert_eq!(session.read_with(cx, |s, _| s.update_banner()), None);
        // Asked for by the user, the same answer is shown.
        session.update(cx, |s, cx| s.check_for_updates(cx));
        until(cx, &session, |s| s.update() == &UpdateState::UpToDate);
        assert_eq!(
            session.read_with(cx, |s, _| s.update_banner()),
            Some("You have the newest build.".into())
        );
        session.update(cx, |s, cx| s.dismiss_update(cx));
        assert_eq!(session.read_with(cx, |s, _| s.update_banner()), None);
    }

    #[gpui::test]
    fn the_daily_check_does_not_run_when_the_setting_is_off(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let mut patch = serde_json::Map::new();
        patch.insert("autoUpdates".into(), Value::Bool(false));
        f.backend.service().settings_set(patch).unwrap();
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == Phase::Main && s.state().chat_list().len() == 2
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.update().clone()),
            UpdateState::Idle
        );
        assert!(f.fake.requests_to("/no-releases").is_empty());
    }

    #[gpui::test]
    fn menu_commands_change_the_text_size_and_save_it(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| {
            assert!(s.run_command(Command::TextLarger, cx));
            assert_eq!(s.text_scale(), 1.15);
            assert!(s.run_command(Command::TextLarger, cx));
            assert_eq!(s.text_scale(), 1.3);
            assert!(s.run_command(Command::TextDefault, cx));
            assert_eq!(s.text_scale(), 1.0);
            assert!(s.run_command(Command::TextSmaller, cx));
            assert!(s.run_command(Command::TextSmaller, cx));
            assert_eq!(s.text_scale(), 0.9);
            assert!(!s.run_command(Command::Settings, cx));
            assert!(!s.run_command(Command::Quit, cx));
        });
        let service = f.backend.service().clone();
        until_true(cx, "the size saved", || {
            service.settings_get().text_scale == 0.9
        });
    }

    #[gpui::test]
    fn clearing_the_deleted_list_shows_those_messages_again_and_saves(cx: &mut TestAppContext) {
        let f = Fixture::start(cx);
        let mut patch = serde_json::Map::new();
        patch.insert("deletedMessages".into(), json!(["m1", "m2"]));
        f.backend.service().settings_set(patch).unwrap();
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().deleted_list().len() == 2);
        assert_eq!(session.update(cx, |s, cx| s.clear_deleted_messages(cx)), 2);
        assert!(session.read_with(cx, |s, _| s.state().deleted_list().is_empty()));
        let service = f.backend.service().clone();
        until_true(cx, "the list saved empty", || {
            service.settings_get().deleted_messages.is_empty()
        });
    }

    #[gpui::test]
    fn dragging_the_splitter_saves_the_width_once(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        assert_eq!(session.read_with(cx, |s, _| s.sidebar_width()), 300.0);
        for width in [310.0, 350.4, 9000.0, 412.0] {
            session.update(cx, |s, cx| s.set_sidebar_width(width, cx));
        }
        assert_eq!(session.read_with(cx, |s, _| s.sidebar_width()), 412.0);
        let service = f.backend.service().clone();
        assert_eq!(
            service.settings_get().sidebar_width,
            300.0,
            "saved before the dragging stopped"
        );
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        until_true(cx, "the width saved", || {
            service.settings_get().sidebar_width == 412.0
        });
    }

    fn window_at(x: i32) -> bb_core::window_bounds::WindowState {
        bb_core::window_bounds::WindowState {
            normal_bounds: bb_core::window_bounds::Rect {
                x,
                y: 60,
                width: 900,
                height: 700,
            },
            maximized: false,
            minimized: false,
            fullscreen: false,
        }
    }

    fn saved_window(f: &Fixture) -> (Option<i64>, bool) {
        let settings = f.backend.service().settings_get();
        (
            settings
                .window_bounds
                .and_then(|bounds| bounds["x"].as_i64()),
            settings.window_maximized,
        )
    }

    const WINDOW_DELAY: std::time::Duration = std::time::Duration::from_millis(400);

    #[gpui::test]
    fn the_windows_place_is_saved_once_it_stays_still_and_at_once_on_closing(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        // Dragged: a report for every step, one save at the end.
        for x in [10, 20, 30] {
            session.update(cx, |s, cx| s.window_moved(window_at(x), cx));
        }
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(399));
        cx.run_until_parked();
        assert_eq!(saved_window(&f).0, None, "saved while still moving");
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(1));
        until_true(cx, "the place saved", || saved_window(&f).0 == Some(30));
        // Closed straight after a move: saved before the call returns.
        session.update(cx, |s, cx| s.window_moved(window_at(70), cx));
        session.update(cx, |s, _| s.window_closing(window_at(80)));
        assert_eq!(saved_window(&f).0, Some(80));
        // The move that was waiting does not undo it.
        cx.executor().advance_clock(WINDOW_DELAY);
        settle(cx, std::time::Duration::from_millis(300));
        assert_eq!(saved_window(&f).0, Some(80));
        assert!(!session.read_with(cx, |s, _| s.settings().window_maximized));
    }

    #[gpui::test]
    fn quitting_saves_the_last_place_the_window_reported(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        // Nothing reported: nothing written.
        session.update(cx, |s, _| s.flush_window());
        assert_eq!(saved_window(&f).0, None);
        session.update(cx, |s, cx| s.window_moved(window_at(55), cx));
        session.update(cx, |s, _| s.flush_window());
        assert_eq!(saved_window(&f).0, Some(55));
    }

    #[gpui::test]
    fn a_place_waiting_to_be_saved_does_not_undo_the_one_saved_on_closing(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| {
            // One save on its way, and an older place waiting behind it.
            let mut first = serde_json::Map::new();
            first.insert("sidebarWidth".into(), json!(333.0));
            s.save_settings(first, cx);
            let mut waiting = crate::model::window::patch((window_at(5).normal_bounds, false));
            waiting.insert("theme".into(), json!("light"));
            s.save_settings(waiting, cx);
            s.window_closing(window_at(80));
        });
        let service = f.backend.service().clone();
        until_true(cx, "the rest of what waited saved", || {
            service.settings_get().theme == "light"
        });
        assert_eq!(saved_window(&f).0, Some(80));
        assert_eq!(
            session.read_with(cx, |s, _| s.settings().window_bounds.clone().unwrap()["x"]
                .clone()),
            json!(80)
        );
    }

    #[gpui::test]
    fn a_maximized_window_keeps_the_place_it_had_and_minimizing_changes_nothing(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.window_moved(window_at(30), cx));
        // Some window systems give a maximized window's whole rectangle.
        let mut big = window_at(0);
        big.maximized = true;
        big.normal_bounds.width = 1920;
        session.update(cx, |s, cx| s.window_moved(big, cx));
        cx.executor().advance_clock(WINDOW_DELAY);
        until_true(cx, "maximized saved", || saved_window(&f).1);
        assert_eq!(saved_window(&f).0, Some(30));
        // Minimized: it reads as a plain window somewhere else.
        let mut small = window_at(-32000);
        small.minimized = true;
        session.update(cx, |s, cx| s.window_moved(small, cx));
        cx.executor().advance_clock(WINDOW_DELAY);
        settle(cx, std::time::Duration::from_millis(300));
        assert_eq!(saved_window(&f), (Some(30), true));
        // Closed from the taskbar while minimized: still nothing changes.
        session.update(cx, |s, _| s.window_closing(small));
        assert_eq!(saved_window(&f), (Some(30), true));
        // Brought back, maximized as before: the place from before the
        // window was minimized, not where it was parked.
        session.update(cx, |s, _| s.window_closing(big));
        assert_eq!(saved_window(&f), (Some(30), true));
    }

    #[gpui::test]
    fn reading_a_chat_again_keeps_the_people_a_shortened_answer_leaves_out(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "participants": {"items": [
                    {"id": "a", "fullName": "Ana"},
                    {"id": "b", "fullName": "Ben"},
                    {"id": "c", "fullName": "Cy"},
                ]}}));
        });
        // Beeper sends one person, renamed, and says there are more.
        f.fake
            .seed_chat(json!({"id": "c2", "title": "Team chat", "participants": {
            "hasMore": true, "items": [{"id": "a", "fullName": "Anna"}]}}));
        session.update(cx, |s, cx| s.refresh_chat_summary("c2", None, cx));
        let names = |s: &Session| -> Vec<String> {
            s.state()
                .chat("c2")
                .and_then(|chat| chat.participants.as_ref())
                .map(|people| {
                    people
                        .items
                        .iter()
                        .filter_map(|person| person.full_name.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        until(cx, &session, |s| names(s).contains(&"Anna".to_owned()));
        assert_eq!(
            session.read_with(cx, |s, _| names(s)),
            ["Anna", "Ben", "Cy"]
        );
    }

    #[gpui::test]
    fn signing_out_returns_to_the_connect_screen_and_forgets_the_chats(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| s.sign_out(cx));
        session.read_with(cx, |s, _| {
            assert_eq!(s.phase(), Phase::Connect);
            assert!(s.state().chat_list().is_empty());
        });
        let service = f.backend.service().clone();
        until_true(cx, "the token forgotten", || {
            !f.block_on(service.auth_status()).authenticated
        });
    }

    #[gpui::test]
    fn a_failed_daily_check_does_not_take_the_news_of_a_newer_build_away(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        f.fake.serve_json(
            "/releases",
            serde_json::json!([{"tag_name": "rust-v99.0.0"}]),
        );
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| {
            s.set_update_url(format!("{}/releases", f.fake.base_url()));
            s.check_for_updates(cx);
        });
        until(cx, &session, |s| {
            matches!(s.update(), UpdateState::Available(_))
        });
        // The next check, not asked for, cannot reach the list.
        session.update(cx, |s, cx| {
            s.set_update_url("http://127.0.0.1:9/none".to_owned());
            s.check_updates(false, cx);
        });
        assert!(session.read_with(cx, |s, _| s.update_banner().is_some()));
        until(cx, &session, |s| !s.update_running());
        assert!(session.read_with(cx, |s, _| matches!(s.update(), UpdateState::Available(_))));
        // Asked for by the user, the failure is what is shown.
        session.update(cx, |s, cx| s.check_for_updates(cx));
        until(cx, &session, |s| {
            matches!(s.update(), UpdateState::Failed(_))
        });
    }

    use crate::model::chat_actions::{
        ARCHIVED_HERE_NOTE, ARCHIVED_NOTE, PINNED_NOTE, RESTORED_NOTE, UNPINNED_NOTE, UNREAD_NOTE,
        UPDATED_NOTE,
    };

    fn with_chats(cx: &mut TestAppContext) -> (Fixture, gpui::Entity<Session>) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| {
            s.phase() == Phase::Main && s.state().chat_list().len() == 2
        });
        (f, session)
    }

    fn said(session: &gpui::Entity<Session>, cx: &mut TestAppContext) -> Option<(String, bool)> {
        session.read_with(cx, |s, _| s.toast().map(|t| (t.text.clone(), t.error)))
    }

    #[gpui::test]
    fn a_toast_goes_away_by_itself_and_a_newer_one_is_not_cut_short(cx: &mut TestAppContext) {
        let (_f, session) = with_chats(cx);
        session.update(cx, |s, cx| s.say("first", false, cx));
        assert_eq!(said(&session, cx), Some(("first".into(), false)));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(TOAST_MS - 500));
        session.update(cx, |s, cx| s.say("second", false, cx));
        // The first one's time runs out; the second stays its own time.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(1000));
        cx.run_until_parked();
        assert_eq!(said(&session, cx), Some(("second".into(), false)));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(TOAST_MS));
        cx.run_until_parked();
        assert_eq!(said(&session, cx), None);
        session.update(cx, |s, cx| {
            s.say("third", false, cx);
            s.dismiss_toast(cx);
        });
        assert_eq!(said(&session, cx), None);
    }

    #[gpui::test]
    fn pinning_is_kept_in_the_settings(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let pinned = |s: &Session| s.state().chat("c1").is_some_and(|c| s.state().is_pinned(c));
        assert!(!session.read_with(cx, |s, _| pinned(s)));
        session.update(cx, |s, cx| s.toggle_pin("c1", cx));
        assert!(session.read_with(cx, |s, _| pinned(s)));
        assert_eq!(said(&session, cx), Some((PINNED_NOTE.into(), false)));
        let service = f.backend.service().clone();
        until_true(cx, "the pin was saved", || {
            service.settings_get().pinned_chats.get("c1") == Some(&Value::Bool(true))
        });
        session.update(cx, |s, cx| s.toggle_pin("c1", cx));
        assert!(!session.read_with(cx, |s, _| pinned(s)));
        assert_eq!(said(&session, cx), Some((UNPINNED_NOTE.into(), false)));
        until_true(cx, "the unpin was saved", || {
            service.settings_get().pinned_chats.get("c1") == Some(&Value::Bool(false))
        });
    }

    #[gpui::test]
    fn muting_asks_beeper_and_shows_the_answer(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let muted = |s: &Session| s.state().chat("c1").is_some_and(|c| c.is_muted);
        session.update(cx, |s, cx| s.toggle_mute("c1", cx));
        until(cx, &session, muted);
        assert_eq!(said(&session, cx), Some((UPDATED_NOTE.into(), false)));
        let patch = f
            .fake
            .requests_to("/v1/chats/c1")
            .into_iter()
            .find(|r| r.method == "PATCH")
            .unwrap();
        assert_eq!(patch.body, json!({"isMuted": true}));
        // Refused: nothing changes and the reason is said.
        f.fake
            .fail_next_on("PATCH", "/v1/chats/c1", 500, json!({"message": "no"}));
        session.update(cx, |s, cx| s.toggle_mute("c1", cx));
        until(cx, &session, |s| s.toast().is_some_and(|t| t.error));
        assert!(session.read_with(cx, |s, _| muted(s)));
    }

    #[gpui::test]
    fn the_pictures_of_all_chats_or_of_one_are_listed_page_by_page(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let picture = |chat: &str, id: &str, ts: i64| {
            service
                .history_upsert(
                    chat,
                    &json!({"id": id, "chatID": chat, "timestamp": ts, "senderName": "Sam",
                            "attachments": [{"id": id, "type": "img", "fileName": format!("{id}.jpg")}]}),
                )
                .unwrap();
        };
        for n in 0..70 {
            picture("c1", &format!("p{n:02}"), 1_000_000 + n);
        }
        picture("c2", "other", 2_000_000);
        // Of all chats: the newest first, one page.
        session.update(cx, |s, cx| s.open_gallery(None, cx));
        assert!(session.read_with(cx, |s, _| s.covered()));
        until(cx, &session, |s| s.gallery().is_some_and(|g| !g.loading));
        let first = session.read_with(cx, |s, _| s.gallery().cloned().unwrap());
        assert_eq!(first.entries.len(), crate::model::gallery::PAGE);
        assert_eq!(first.entries[0].message_id, "other");
        assert_eq!(first.entries[1].message_id, "p69");
        assert!(first.more);
        // The older ones follow, with none twice.
        session.update(cx, |s, cx| s.gallery_more(cx));
        until(cx, &session, |s| {
            s.gallery()
                .is_some_and(|g| !g.loading && g.entries.len() > 60)
        });
        let all = session.read_with(cx, |s, _| s.gallery().cloned().unwrap());
        assert_eq!(all.entries.len(), 71);
        assert!(!all.more);
        let ids: std::collections::HashSet<&str> =
            all.entries.iter().map(|e| e.message_id.as_str()).collect();
        assert_eq!(ids.len(), 71);
        // Held to one chat.
        session.update(cx, |s, cx| s.open_gallery(Some("c2".into()), cx));
        until(cx, &session, |s| s.gallery().is_some_and(|g| !g.loading));
        let one = session.read_with(cx, |s, _| s.gallery().cloned().unwrap());
        assert_eq!(one.chat_id.as_deref(), Some("c2"));
        assert_eq!(one.entries.len(), 1);
        // Going to a picture's message closes the list.
        session.update(cx, |s, cx| s.go_to_message("c2", "other", cx));
        assert!(session.read_with(cx, |s, _| s.gallery().is_none()));
        assert_eq!(
            session.update(cx, |s, _| s.take_jump()),
            Some(("c2".to_owned(), "other".to_owned()))
        );
    }

    #[gpui::test]
    fn a_message_is_starred_listed_and_gone_to(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let message: Message = serde_json::from_value(
            json!({"id": "m7", "text": "the <b>wifi</b> password is hunter2", "senderName": "Sam",
                   "timestamp": 1_796_116_500_000i64}),
        )
        .unwrap();
        session.update(cx, |s, cx| s.toggle_star("c1", &message, cx));
        let stars = session.read_with(cx, |s, _| s.stars());
        assert_eq!(stars.len(), 1);
        assert_eq!(
            (
                stars[0].who.as_str(),
                stars[0].words.as_str(),
                stars[0].sent
            ),
            ("Sam", "the wifi password is hunter2", 1_796_116_500_000)
        );
        assert!(!stars[0].chat.is_empty());
        assert!(session.read_with(cx, |s, _| s.state().is_starred("m7")));
        until_true(cx, "the star was saved", || {
            service.settings_get().starred_messages.len() == 1
        });
        // The list opens, and choosing a star closes it and asks for
        // the chat at the message, once.
        session.update(cx, |s, cx| s.open_starred(cx));
        assert!(session.read_with(cx, |s, _| s.starred_open() && s.covered()));
        session.update(cx, |s, cx| s.go_to_message("c1", "m7", cx));
        assert!(!session.read_with(cx, |s, _| s.starred_open()));
        assert_eq!(
            session.update(cx, |s, _| s.take_jump()),
            Some(("c1".to_owned(), "m7".to_owned()))
        );
        assert_eq!(session.update(cx, |s, _| s.take_jump()), None);
        // The same entry again takes the star away.
        session.update(cx, |s, cx| s.toggle_star("c1", &message, cx));
        assert!(session.read_with(cx, |s, _| s.stars().is_empty()));
        assert!(!session.read_with(cx, |s, _| s.state().is_starred("m7")));
    }

    #[gpui::test]
    fn quick_replies_are_saved_removed_and_joined_by_the_texts_sent_most(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        for n in 0..4 {
            service
                .history_upsert(
                    "c1",
                    &json!({"id": format!("q{n}"), "chatID": "c1", "timestamp": 1000 + n,
                            "isSender": true, "text": "on my way"}),
                )
                .unwrap();
            service
                .history_upsert(
                    "c1",
                    &json!({"id": format!("r{n}"), "chatID": "c1", "timestamp": 2000 + n,
                            "isSender": true, "text": "ok"}),
                )
                .unwrap();
        }
        // The dialog needs an open chat.
        session.update(cx, |s, cx| s.open_insert(InsertKind::Replies, cx));
        assert_eq!(session.read_with(cx, |s, _| s.insert_open()), None);
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.open_insert(InsertKind::Replies, cx);
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.insert_open()),
            Some(InsertKind::Replies)
        );
        assert!(session.read_with(cx, |s, _| s.covered()));
        until(cx, &session, |s| s.frequent_replies().len() == 2);
        // Saving one takes it out of the often-sent ones.
        session.update(cx, |s, cx| s.save_reply("ok", cx));
        assert_eq!(session.read_with(cx, |s, _| s.saved_replies()), ["ok"]);
        assert_eq!(
            session.read_with(cx, |s, _| s.frequent_replies()),
            [("on my way".to_owned(), 4)]
        );
        until_true(cx, "the reply was saved", || {
            service.settings_get().saved_replies == ["ok"]
        });
        // Nothing to save is said.
        session.update(cx, |s, cx| s.save_reply("  ", cx));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, crate::model::replies::EMPTY_TEXT);
        // Choosing one closes the dialog and hands the text over, once.
        session.update(cx, |s, cx| s.insert_text("ok", cx));
        assert_eq!(session.read_with(cx, |s, _| s.insert_open()), None);
        assert_eq!(
            session.update(cx, |s, _| s.take_insert()),
            Some("ok".to_owned())
        );
        assert_eq!(session.update(cx, |s, _| s.take_insert()), None);
        session.update(cx, |s, cx| s.remove_reply("ok", cx));
        assert!(session.read_with(cx, |s, _| s.saved_replies().is_empty()));
    }

    #[gpui::test]
    fn a_message_set_for_later_is_sent_when_its_time_comes(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session) = with_chats(cx);
        let sends = |f: &Fixture| {
            f.fake
                .requests()
                .into_iter()
                .filter(|r| r.method == "POST" && r.path == "/v1/chats/c1/messages")
                .collect::<Vec<_>>()
        };
        // Nothing to send is refused.
        assert!(!session.update(cx, |s, cx| s.send_later("c1", "  ", When::InAnHour, cx)));
        assert!(session.update(cx, |s, cx| s.send_later(
            "c1",
            " happy birthday ",
            When::InAnHour,
            cx
        )));
        assert!(session.update(cx, |s, cx| s.send_later(
            "c1",
            "second",
            When::InThreeHours,
            cx
        )));
        let waiting = session.read_with(cx, |s, _| s.scheduled());
        assert_eq!(waiting.len(), 2);
        assert_eq!(waiting[0].text, "happy birthday");
        assert_ne!(waiting[0].id, waiting[1].id);
        let now = chrono::Utc::now().timestamp_millis();
        // Not yet.
        session.update(cx, |s, cx| s.run_scheduled(now, cx));
        settle(cx, std::time::Duration::from_millis(100));
        assert!(sends(&f).is_empty());
        // The first one's time has come. Looking twice sends it once.
        session.update(cx, |s, cx| {
            s.run_scheduled(now + 3_600_000 + 1000, cx);
            s.run_scheduled(now + 3_600_000 + 1000, cx);
        });
        until(cx, &session, |s| s.scheduled().len() == 1);
        assert_eq!(sends(&f).len(), 1);
        assert_eq!(sends(&f)[0].body["text"], "happy birthday");
        // The second is long overdue when the app looks again: it is
        // held, not sent, until it is sent by hand.
        session.update(cx, |s, cx| s.run_scheduled(now + 24 * 3_600_000, cx));
        settle(cx, std::time::Duration::from_millis(100));
        assert_eq!(sends(&f).len(), 1);
        let held = session.read_with(cx, |s, _| s.scheduled());
        assert!(held[0].held);
        session.update(cx, |s, cx| s.send_scheduled_now(&held[0].id, cx));
        until(cx, &session, |s| s.scheduled().is_empty());
        assert_eq!(sends(&f)[1].body["text"], "second");
        // One that is dropped is not sent.
        assert!(session.update(cx, |s, cx| s.send_later("c1", "never", When::InAnHour, cx)));
        let id = session.read_with(cx, |s, _| s.scheduled()[0].id.clone());
        session.update(cx, |s, cx| s.discard_scheduled(&id, cx));
        assert!(session.read_with(cx, |s, _| s.scheduled().is_empty()));
        assert_eq!(sends(&f).len(), 2);
    }

    #[gpui::test]
    fn a_message_set_for_later_that_cannot_be_sent_waits_in_its_chat(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session) = with_chats(cx);
        assert!(session.update(cx, |s, cx| s.send_later("c1", "hello", When::InAnHour, cx)));
        f.fake.fail_next_send(500, json!({"error": "no"}));
        let now = chrono::Utc::now().timestamp_millis();
        session.update(cx, |s, cx| s.run_scheduled(now + 3_600_000 + 1000, cx));
        let id = session.read_with(cx, |s, _| s.scheduled()[0].id.clone());
        until(cx, &session, |s| {
            !s.is_sending_later(&id) && s.scheduled().first().is_some_and(|one| one.held)
        });
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            (toast.text.as_str(), toast.error),
            (crate::model::send_later::FAILED_TEXT, true)
        );
        // It is not tried again by itself.
        session.update(cx, |s, cx| s.run_scheduled(now + 3_600_000 + 2000, cx));
        settle(cx, std::time::Duration::from_millis(100));
        assert_eq!(session.read_with(cx, |s, _| s.scheduled().len()), 1);
    }

    fn later_sends(f: &Fixture) -> usize {
        f.fake
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path == "/v1/chats/c1/messages")
            .count()
    }

    fn settled_saves(session: &gpui::Entity<Session>, cx: &mut TestAppContext) {
        until(cx, session, |s| !s.saving && s.waiting_save.is_none());
    }

    #[gpui::test]
    fn a_sent_message_is_not_sent_again_when_its_removal_was_not_saved(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session) = with_chats(cx);
        assert!(session.update(cx, |s, cx| s.send_later("c1", "once", When::InAnHour, cx)));
        settled_saves(&session, cx);
        // From here on the settings cannot be written.
        let data = f.backend.service().dirs().data.clone();
        let blocked = data.join("settings.json.tmp");
        std::fs::create_dir_all(&blocked).unwrap();
        let due = chrono::Utc::now().timestamp_millis() + 3_600_000 + 1000;
        session.update(cx, |s, cx| s.run_scheduled(due, cx));
        until(cx, &session, |s| s.scheduled().is_empty());
        settled_saves(&session, cx);
        assert_eq!(later_sends(&f), 1);
        // They can be written again, and something else is saved: the
        // message does not come back from the file.
        std::fs::remove_dir_all(&blocked).unwrap();
        session.update(cx, |s, cx| s.toggle_notification_pause(cx));
        settled_saves(&session, cx);
        assert!(session.read_with(cx, |s, _| s.scheduled().is_empty()));
        session.update(cx, |s, cx| s.run_scheduled(due + 30_000, cx));
        settle(cx, std::time::Duration::from_millis(150));
        assert_eq!(later_sends(&f), 1);
        // What could not be saved was saved with the next change.
        settled_saves(&session, cx);
        let file: Value =
            serde_json::from_slice(&std::fs::read(data.join("settings.json")).unwrap()).unwrap();
        assert_eq!(file[crate::model::send_later::KEY], json!([]));
    }

    #[gpui::test]
    fn a_message_being_sent_is_held_in_the_file_and_cannot_be_dropped(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session) = with_chats(cx);
        assert!(session.update(cx, |s, cx| s.send_later("c1", "once", When::InAnHour, cx)));
        let due = chrono::Utc::now().timestamp_millis() + 3_600_000 + 1000;
        let id = session.read_with(cx, |s, _| s.scheduled()[0].id.clone());
        session.update(cx, |s, cx| {
            s.run_scheduled(due, cx);
            // If the app stops before Beeper's answer is kept, the file
            // says the message is held: it is not sent again by itself.
            assert!(s.scheduled()[0].held);
            assert!(s.is_sending_later(&id));
            s.discard_scheduled(&id, cx);
            assert_eq!(s.scheduled().len(), 1);
        });
        assert_eq!(
            said(&session, cx),
            Some((crate::model::send_later::SENDING_TEXT.into(), true))
        );
        until(cx, &session, |s| s.scheduled().is_empty());
        assert_eq!(later_sends(&f), 1);
        assert!(!session.read_with(cx, |s, _| s.is_sending_later(&id)));
    }

    #[gpui::test]
    fn signing_out_holds_what_waits_and_a_send_under_way_is_not_repeated(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        let (f, session) = with_chats(cx);
        assert!(session.update(cx, |s, cx| s.send_later("c1", "now", When::InAnHour, cx)));
        assert!(session.update(cx, |s, cx| s.send_later("c1", "later", When::Tomorrow, cx)));
        let due = chrono::Utc::now().timestamp_millis() + 3_600_000 + 1000;
        session.update(cx, |s, cx| {
            s.open_gallery(None, cx);
            assert!(s.gallery().is_some());
            s.run_scheduled(due, cx);
            s.sign_out(cx);
        });
        assert!(session.read_with(cx, |s, _| s.gallery().is_none()));
        until(cx, &session, |s| s.scheduled().len() == 1);
        assert_eq!(later_sends(&f), 1);
        // The one that still waits is held: another account does not
        // send it by itself.
        assert!(session.read_with(cx, |s, _| s.scheduled()[0].held));
        let token = f.fake.token();
        session.update(cx, |s, cx| s.connect_with_token(token, cx));
        until(cx, &session, |s| s.phase() == Phase::Main);
        session.update(cx, |s, cx| s.run_scheduled(due + 30_000, cx));
        settle(cx, std::time::Duration::from_millis(150));
        assert_eq!(later_sends(&f), 1);
        assert_eq!(session.read_with(cx, |s, _| s.scheduled().len()), 1);
    }

    #[gpui::test]
    fn a_chat_is_snoozed_until_its_time_or_until_it_is_brought_back(cx: &mut TestAppContext) {
        use crate::model::snooze::For;
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let snoozed = |s: &Session, id: &str| s.state().is_snoozed(id);
        session.update(cx, |s, cx| s.snooze("c1", For::ThreeHours, cx));
        assert!(session.read_with(cx, |s, _| snoozed(s, "c1") && !snoozed(s, "c2")));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert!(toast.text.starts_with("Snoozed until "), "{}", toast.text);
        until_true(cx, "the snooze was saved", || {
            service.settings_get().snoozed_until.contains_key("c1")
        });
        // Its time has not come: it stays. Then it has: it is back.
        let now = chrono::Utc::now().timestamp_millis();
        session.update(cx, |s, cx| s.wake_due(now, cx));
        assert!(session.read_with(cx, |s, _| snoozed(s, "c1")));
        session.update(cx, |s, cx| s.wake_due(now + 4 * 3_600_000, cx));
        assert!(session.read_with(cx, |s, _| !snoozed(s, "c1")));
        until_true(cx, "the end was taken out", || {
            service.settings_get().snoozed_until.is_empty()
        });
        // Brought back by hand.
        session.update(cx, |s, cx| s.snooze("c2", For::AWeek, cx));
        session.update(cx, |s, cx| s.wake("c2", true, cx));
        assert!(session.read_with(cx, |s, _| !snoozed(s, "c2")));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, crate::model::snooze::WOKEN_TEXT);
    }

    #[gpui::test]
    fn a_reminder_is_kept_shown_when_due_and_can_be_cancelled(cx: &mut TestAppContext) {
        use crate::model::reminders::When;
        use std::cell::RefCell;
        use std::rc::Rc;
        struct Shown(RefCell<Vec<crate::model::notify::Toast>>);
        impl crate::store::notifier::Toaster for Shown {
            fn show(&self, toast: &crate::model::notify::Toast, _: &mut gpui::App) {
                self.0.borrow_mut().push(toast.clone());
            }
        }
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let shown = Rc::new(Shown(RefCell::new(Vec::new())));
        session.update(cx, |s, _| s.set_toaster(shown.clone()));
        let message: Message =
            serde_json::from_value(json!({"id": "m7", "text": "bring the <b>keys</b>"})).unwrap();
        session.update(cx, |s, cx| s.remind("c1", &message, When::InAnHour, cx));
        let kept = session.read_with(cx, |s, _| s.reminders());
        assert_eq!(kept.len(), 1);
        assert_eq!(
            (
                kept[0].chat_id.as_str(),
                kept[0].message_id.as_str(),
                kept[0].words.as_str()
            ),
            ("c1", "m7", "bring the keys")
        );
        until_true(cx, "the reminder was saved", || {
            service.settings_get().reminders.len() == 1
        });
        // Not due yet: nothing is shown.
        let now = chrono::Utc::now().timestamp_millis();
        session.update(cx, |s, cx| s.fire_reminders(now, cx));
        assert!(shown.0.borrow().is_empty());
        // Due, in quiet hours too: shown once, and gone from the list.
        session.update(cx, |s, cx| {
            s.toggle_notification_pause(cx);
            s.fire_reminders(now + 2 * 3_600_000, cx);
            s.fire_reminders(now + 2 * 3_600_000, cx);
        });
        assert_eq!(shown.0.borrow().len(), 1);
        assert_eq!(shown.0.borrow()[0].chat_id, "c1");
        assert!(shown.0.borrow()[0].title.starts_with("Reminder"));
        assert_eq!(shown.0.borrow()[0].body, "bring the keys");
        assert!(session.read_with(cx, |s, _| s.reminders().is_empty()));
        // A click on it goes to the message, once.
        assert_eq!(
            session.update(cx, |s, _| s.take_reminded("c1")),
            Some("m7".to_owned())
        );
        assert_eq!(session.update(cx, |s, _| s.take_reminded("c1")), None);
        // Set and cancelled.
        session.update(cx, |s, cx| s.remind("c1", &message, When::Tomorrow, cx));
        session.update(cx, |s, cx| s.cancel_reminder("m7", cx));
        assert!(session.read_with(cx, |s, _| s.reminders().is_empty()));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, crate::model::reminders::CANCELLED_TEXT);
    }

    #[gpui::test]
    fn notifications_are_paused_for_an_hour_and_resumed(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        assert!(!session.read_with(cx, |s, _| s.notifications_paused()));
        session.update(cx, |s, cx| s.toggle_notification_pause(cx));
        assert!(session.read_with(cx, |s, _| s.notifications_paused()));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, crate::model::quiet::PAUSED_TEXT);
        until_true(cx, "the pause was saved", || {
            service.settings_get().notify_paused_until > chrono::Utc::now().timestamp_millis()
        });
        session.update(cx, |s, cx| s.toggle_notification_pause(cx));
        assert!(!session.read_with(cx, |s, _| s.notifications_paused()));
        until_true(cx, "the pause was ended", || {
            service.settings_get().notify_paused_until == 0
        });
    }

    #[gpui::test]
    fn a_favourite_reaction_is_put_on_the_list_or_taken_off_and_kept(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        assert_eq!(
            session.read_with(cx, |s, _| s.favorite_reactions().len()),
            6
        );
        // A new one goes to the end and gets the next key.
        session.update(cx, |s, cx| s.toggle_favorite_reaction("\u{1F525}", cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.favorite_reactions()[6].clone()),
            "\u{1F525}"
        );
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, "\u{1F525} is a favourite now: Alt+7");
        until_true(cx, "the list was saved", || {
            service.settings_get().favorite_reactions.len() == 7
        });
        // Again: taken off.
        session.update(cx, |s, cx| s.toggle_favorite_reaction("\u{1F525}", cx));
        until_true(cx, "the list was saved", || {
            service.settings_get().favorite_reactions.len() == 6
        });
        // A tenth is refused and said.
        for n in 0..3 {
            session.update(cx, |s, cx| s.toggle_favorite_reaction(&format!("e{n}"), cx));
        }
        session.update(cx, |s, cx| s.toggle_favorite_reaction("tenth", cx));
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            (toast.text.as_str(), toast.error),
            (crate::model::quick_reactions::FULL, true)
        );
        assert_eq!(
            session.read_with(cx, |s, _| s.favorite_reactions().len()),
            9
        );
    }

    #[gpui::test]
    fn a_chats_notifications_go_through_the_modes_and_are_kept(cx: &mut TestAppContext) {
        use crate::model::notify::ChatMode;
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        assert_eq!(
            session.read_with(cx, |s, _| s.chat_notify("c1")),
            ChatMode::All
        );
        session.update(cx, |s, cx| s.next_chat_notify("c1", cx));
        assert_eq!(
            session.read_with(cx, |s, _| s.chat_notify("c1")),
            ChatMode::Mentions
        );
        // The new mode is said and saved.
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, "Notify: when I am named");
        until_true(cx, "the mode was saved", || {
            service.settings_get().chat_notify.get("c1") == Some(&json!("mentions"))
        });
        // Round to the usual one, which is not kept.
        for _ in 0..3 {
            session.update(cx, |s, cx| s.next_chat_notify("c1", cx));
        }
        assert_eq!(
            session.read_with(cx, |s, _| s.chat_notify("c1")),
            ChatMode::All
        );
        until_true(cx, "the mode was taken out", || {
            service.settings_get().chat_notify.is_empty()
        });
    }

    #[gpui::test]
    fn a_chat_is_exported_to_the_file_the_user_names(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let out = f.root.path().join("exported");
        std::fs::create_dir_all(&out).unwrap();
        for (id, text) in [
            ("x1", "first words"),
            ("x2", "taken out here"),
            ("x3", "1 < 2"),
        ] {
            service
                .history_upsert(
                    "c1",
                    &json!({"id": id, "chatID": "c1", "timestamp": 1_796_116_500_000i64,
                            "senderName": "Sam", "text": text}),
                )
                .unwrap();
        }
        // A message with a picture, a program sent as a picture, and a
        // picture that is nowhere.
        let media = f.root.path().join("BeeperTexts").join("media");
        std::fs::create_dir_all(&media).unwrap();
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(b"the rest of a picture");
        std::fs::write(media.join("cat.png"), &png).unwrap();
        std::fs::write(
            media.join("evil.png"),
            b"MZ\x90\0\x03\0\0\0\x04\0\0\0 a program",
        )
        .unwrap();
        let sent = |name: &str| {
            json!({"id": name, "type": "img", "fileName": format!("../{name}"),
                   "srcURL": media.join(name).to_string_lossy()})
        };
        service
            .history_upsert(
                "c1",
                &json!({"id": "x4", "chatID": "c1", "timestamp": 1_796_116_600_000i64,
                        "senderName": "Sam",
                        "attachments": [sent("cat.png"), sent("evil.png"), sent("lost.png")]}),
            )
            .unwrap();
        session.update(cx, |s, cx| s.delete_message_here("x2", cx));
        let asked = Rc::new(RefCell::new(Vec::new()));
        let choose = |session: &gpui::Entity<Session>,
                      cx: &mut TestAppContext,
                      to: Option<std::path::PathBuf>| {
            let asked = asked.clone();
            session.update(cx, |s, cx| {
                s.dismiss_toast(cx);
                s.set_save_chooser(move |_, name, _| {
                    asked.borrow_mut().push(name.to_owned());
                    gpui::Task::ready(to.clone())
                });
                s.export_chat("c1", cx);
            });
        };
        // As text.
        choose(&session, cx, Some(out.join("mine.txt")));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text.starts_with("Exported"))
        });
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            (toast.text.as_str(), toast.error),
            (
                "Exported 3 messages and 1 picture to mine.txt. 2 pictures could not be saved",
                false
            )
        );
        // The picture is beside the file under a name of the app's
        // own, and nothing else is: not the program, and nothing half
        // written.
        let beside = |folder: &str| -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(out.join(folder))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(beside("mine_files"), ["0001.png"]);
        assert_eq!(
            std::fs::read(out.join("mine_files").join("0001.png")).unwrap(),
            png
        );
        assert!(!out.join("cat.png").exists() && !f.root.path().join("cat.png").exists());
        let text = std::fs::read_to_string(out.join("mine.txt")).unwrap();
        assert!(text.contains("Sam: first words"), "{text}");
        assert!(text.contains("Sam: 1 < 2"));
        assert!(!text.contains("taken out here"));
        assert!(text.contains("    + file: ../cat.png (saved as mine_files/0001.png)"));
        assert!(text.contains("    + file: ../evil.png\n"));
        assert!(asked.borrow()[0].ends_with(".html"), "{:?}", asked.borrow());
        // As a page.
        choose(&session, cx, Some(out.join("mine.html")));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text.starts_with("Exported"))
        });
        let page = std::fs::read_to_string(out.join("mine.html")).unwrap();
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains("<img src=\"mine_files/0001.png\" alt=\"../cat.png\""));
        assert!(page.contains("File: ../evil.png</div>"));
        assert_eq!(beside("mine_files"), ["0001.png"]);
        assert!(page.contains("1 &lt; 2"));
        // With the setting, the pictures are written into the page and
        // no folder is made. A text file still gets its folder.
        let mut patch = serde_json::Map::new();
        patch.insert("exportPicturesInline".to_owned(), json!(true));
        session.update(cx, |s, cx| s.save_settings(patch, cx));
        until(cx, &session, |s| s.settings().export_pictures_inline);
        choose(&session, cx, Some(out.join("whole.html")));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text.starts_with("Exported"))
        });
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            toast.text,
            "Exported 3 messages and 1 picture to whole.html. 2 pictures could not be saved"
        );
        let page = std::fs::read_to_string(out.join("whole.html")).unwrap();
        assert!(page.contains(&format!(
            "<img src=\"{}\" alt=\"../cat.png\"",
            crate::model::export::data_address("png", &png)
        )));
        assert!(!out.join("whole_files").exists());
        let left_over = std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(&format!("BetterBeeperRust-export-{}-", std::process::id()))
            })
            .count();
        assert_eq!(left_over, 0);
        choose(&session, cx, Some(out.join("plain.txt")));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text.starts_with("Exported"))
        });
        assert_eq!(beside("plain_files"), ["0001.png"]);
        std::fs::remove_file(out.join("whole.html")).unwrap();
        std::fs::remove_file(out.join("plain.txt")).unwrap();
        std::fs::remove_dir_all(out.join("plain_files")).unwrap();
        // A part of the chat: only the messages named.
        session.update(cx, |s, cx| {
            s.dismiss_toast(cx);
            let to = out.join("part.txt");
            s.set_save_chooser(move |_, _, _| gpui::Task::ready(Some(to.clone())));
            s.export_messages("c1", vec!["x1".to_owned()], cx);
        });
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text.starts_with("Exported"))
        });
        let part = std::fs::read_to_string(out.join("part.txt")).unwrap();
        assert!(
            part.contains("Sam: first words") && !part.contains("1 < 2"),
            "{part}"
        );
        assert!(part.contains("1 message stored"));
        std::fs::remove_file(out.join("part.txt")).unwrap();
        // A dialog that is cancelled writes nothing and says nothing.
        choose(&session, cx, None);
        until(cx, &session, |_| asked.borrow().len() == 5);
        cx.run_until_parked();
        assert!(session.read_with(cx, |s, _| s.toast().is_none()));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 3);
        // A place that cannot be written is said, as an error.
        choose(
            &session,
            cx,
            Some(out.join("no").join("such").join("x.txt")),
        );
        until(cx, &session, |s| s.toast().is_some_and(|t| t.error));
        assert!(!out.join("no").exists());
        // A chat with nothing stored is not asked about.
        session.update(cx, |s, cx| {
            s.dismiss_toast(cx);
            s.export_chat("c2", cx);
        });
        until(cx, &session, |s| s.toast().is_some());
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(toast.text, crate::model::export::NOTHING);
        assert_eq!(asked.borrow().len(), 6);
    }

    #[gpui::test]
    fn a_chat_muted_for_a_time_is_unmuted_when_the_time_is_up(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let muted = |s: &Session| s.state().chat("c1").is_some_and(|c| c.is_muted);
        let before = chrono::Utc::now().timestamp_millis();
        session.update(cx, |s, cx| s.mute_for("c1", 1, cx));
        until(cx, &session, muted);
        // The end is kept, an hour on.
        until_true(cx, "the end was saved", || {
            service.settings_get().mute_until.contains_key("c1")
        });
        let end = service.settings_get().mute_until["c1"].as_i64().unwrap();
        assert!(
            (before + 3_600_000..=before + 3_660_000).contains(&end),
            "{end}"
        );
        // Not yet due: looked at, and left muted.
        session.update(cx, |s, cx| s.unmute_due(end - 1, cx));
        crate::store::testing::settle(cx, std::time::Duration::from_millis(100));
        assert!(session.read_with(cx, |s, _| muted(s)));
        // Due: unmuted at Beeper, and the end forgotten.
        session.update(cx, |s, cx| s.unmute_due(end, cx));
        until(cx, &session, |s| !muted(s));
        until_true(cx, "the end was cleared", || {
            service.settings_get().mute_until.is_empty()
        });
        let patches: Vec<Value> = f
            .fake
            .requests_to("/v1/chats/c1")
            .into_iter()
            .filter(|r| r.method == "PATCH")
            .map(|r| r.body)
            .collect();
        assert_eq!(
            patches,
            [json!({"isMuted": true}), json!({"isMuted": false})]
        );
    }

    #[gpui::test]
    fn a_timed_mute_that_ended_while_the_app_was_closed_is_ended_at_the_start(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let service = f.backend.service().clone();
        f.fake
            .seed_chat(json!({"id": "c9", "title": "Late", "isMuted": true,
            "lastActivity": "2026-12-11T10:00:00Z"}));
        let mut patch = serde_json::Map::new();
        // One end long past for a chat that is there, one for a chat
        // nobody knows, and one from long ago for such a chat.
        let now = chrono::Utc::now().timestamp_millis();
        patch.insert(
            "muteUntil".to_owned(),
            json!({"c9": now - 1000, "nobody": now - 1000, "old": 5}),
        );
        service.settings_set(patch).unwrap();
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        // The first look came before the chats: the end was kept, and
        // the chat is unmuted when the list is read.
        until(cx, &session, |s| {
            s.state().chat("c9").is_some_and(|c| !c.is_muted)
        });
        // The end of a chat that is not in the list waits for it, but
        // not for ever.
        until_true(cx, "the ends were settled", || {
            let ends = service.settings_get().mute_until;
            ends.len() == 1 && ends.contains_key("nobody")
        });
    }

    #[gpui::test]
    fn unmuting_by_hand_forgets_the_end_of_a_timed_mute(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        let muted = |s: &Session| s.state().chat("c1").is_some_and(|c| c.is_muted);
        session.update(cx, |s, cx| s.mute_for("c1", 8, cx));
        until(cx, &session, muted);
        until_true(cx, "the end was saved", || {
            service.settings_get().mute_until.contains_key("c1")
        });
        session.update(cx, |s, cx| s.toggle_mute("c1", cx));
        until(cx, &session, |s| !muted(s));
        until_true(cx, "the end was cleared", || {
            service.settings_get().mute_until.is_empty()
        });
        // A chat that someone unmuted elsewhere is not unmuted again:
        // its end only goes.
        let mut patch = serde_json::Map::new();
        patch.insert("muteUntil".to_owned(), json!({"c2": 5}));
        session.update(cx, |s, cx| s.save_settings(patch, cx));
        until_true(cx, "the end was saved", || {
            service.settings_get().mute_until.contains_key("c2")
        });
        // The session's own copy follows the save's answer; the look
        // below reads that copy.
        until(cx, &session, |s| s.settings().mute_until.contains_key("c2"));
        session.update(cx, |s, cx| s.unmute_due(10, cx));
        until_true(cx, "the end was cleared", || {
            service.settings_get().mute_until.is_empty()
        });
        assert!(
            f.fake
                .requests_to("/v1/chats/c2")
                .into_iter()
                .all(|r| r.method != "PATCH")
        );
    }

    #[gpui::test]
    fn archiving_closes_the_chat_and_restoring_brings_it_back(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let archived = |s: &Session| {
            s.state()
                .chat("c1")
                .is_some_and(|c| s.state().is_archived(c))
        };
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.set_archived("c1", true, cx);
        });
        until(cx, &session, archived);
        until(cx, &session, |s| s.toast().is_some());
        assert_eq!(said(&session, cx), Some((ARCHIVED_NOTE.into(), false)));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
        // Beeper agreed, so nothing needs remembering here.
        assert!(session.read_with(cx, |s, _| s.state().archived_list().is_empty()));
        assert!(
            f.fake
                .requests_to("/v1/chats/c1/archive")
                .iter()
                .any(|r| r.body["archived"] == true)
        );
        session.update(cx, |s, cx| s.set_archived("c1", false, cx));
        until(cx, &session, |s| !archived(s));
        until(cx, &session, |s| {
            s.toast().is_some_and(|t| t.text == RESTORED_NOTE)
        });
    }

    #[gpui::test]
    fn an_archive_beeper_ignores_is_kept_here_and_said(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        f.fake.ignore_archive(true);
        session.update(cx, |s, cx| s.set_archived("c1", true, cx));
        until(cx, &session, |s| s.toast().is_some());
        assert_eq!(said(&session, cx), Some((ARCHIVED_HERE_NOTE.into(), false)));
        assert!(session.read_with(cx, |s, _| {
            s.state()
                .chat("c1")
                .is_some_and(|c| s.state().is_archived(c))
        }));
        assert_eq!(
            session.read_with(cx, |s, _| s.state().archived_list().to_vec()),
            ["c1"]
        );
        let service = f.backend.service().clone();
        until_true(cx, "the archive was saved", || {
            service.settings_get().archived_chats == ["c1"]
        });
        // Moving it back drops the note.
        session.update(cx, |s, cx| s.set_archived("c1", false, cx));
        until(cx, &session, |s| s.state().archived_list().is_empty());
        until_true(cx, "the restore was saved", || {
            service.settings_get().archived_chats.is_empty()
        });
    }

    #[gpui::test]
    fn a_refused_archive_changes_nothing(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        f.fake
            .fail_next_on("POST", "/archive", 500, json!({"message": "no"}));
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.set_archived("c1", true, cx);
        });
        until(cx, &session, |s| s.toast().is_some_and(|t| t.error));
        assert!(session.read_with(cx, |s, _| {
            s.state()
                .chat("c1")
                .is_some_and(|c| !s.state().is_archived(c))
        }));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c1".into())
        );
    }

    #[gpui::test]
    fn marking_unread_counts_one_and_closes_the_chat(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.mark_unread("c1", cx);
        });
        until(cx, &session, |s| s.toast().is_some());
        assert_eq!(said(&session, cx), Some((UNREAD_NOTE.into(), false)));
        assert!(session.read_with(cx, |s, _| {
            s.state()
                .chat("c1")
                .is_some_and(|c| c.unread_count.unwrap_or(0) >= 1)
        }));
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            None
        );
        assert_eq!(f.fake.requests_to("/v1/chats/c1/unread").len(), 1);
    }

    #[gpui::test]
    fn a_toast_about_a_problem_stays_longer(cx: &mut TestAppContext) {
        let (_f, session) = with_chats(cx);
        session.update(cx, |s, cx| s.say("could not", true, cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(TOAST_MS + 300));
        cx.run_until_parked();
        assert_eq!(said(&session, cx), Some(("could not".into(), true)));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(TOAST_ERROR_MS));
        cx.run_until_parked();
        assert_eq!(said(&session, cx), None);
    }

    #[gpui::test]
    fn beepers_answer_changes_only_what_was_asked_for(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        // Beeper's copy has an old unread count; ours is newer.
        f.fake
            .seed_chat(json!({"id": "c1", "title": "Stale title", "unreadCount": 7}));
        let before = session.read_with(cx, |s, _| {
            let chat = s.state().chat("c1").unwrap();
            (chat.title.clone(), chat.unread_count)
        });
        session.update(cx, |s, cx| s.toggle_mute("c1", cx));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.is_muted)
        });
        session.update(cx, |s, cx| s.set_archived("c1", true, cx));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.is_archived)
        });
        let after = session.read_with(cx, |s, _| {
            let chat = s.state().chat("c1").unwrap();
            (chat.title.clone(), chat.unread_count)
        });
        assert_eq!(after, before);
    }

    #[gpui::test]
    fn a_second_click_while_the_first_is_on_its_way_asks_nothing(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        session.update(cx, |s, cx| {
            s.toggle_mute("c1", cx);
            s.toggle_mute("c1", cx);
            s.set_archived("c2", true, cx);
            s.set_archived("c2", true, cx);
            s.mark_unread("c1", cx);
            s.mark_unread("c1", cx);
        });
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| c.is_muted)
                && s.state().chat("c2").is_some_and(|c| c.is_archived)
        });
        until_true(cx, "the unread was asked", || {
            !f.fake.requests_to("/v1/chats/c1/unread").is_empty()
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(200));
        let count = |method: &str, path: &str| {
            f.fake
                .requests_to(path)
                .iter()
                .filter(|r| r.method == method)
                .count()
        };
        assert_eq!(count("PATCH", "/v1/chats/c1"), 1);
        assert_eq!(count("POST", "/v1/chats/c2/archive"), 1);
        assert_eq!(count("POST", "/v1/chats/c1/unread"), 1);
        // Once answered, the next click counts again.
        session.update(cx, |s, cx| s.toggle_mute("c1", cx));
        until(cx, &session, |s| {
            s.state().chat("c1").is_some_and(|c| !c.is_muted)
        });
    }

    #[gpui::test]
    fn the_row_button_closes_the_open_chat_both_ways(cx: &mut TestAppContext) {
        let (_f, session) = with_chats(cx);
        let archived = |s: &Session| {
            s.state()
                .chat("c1")
                .is_some_and(|c| s.state().is_archived(c))
        };
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.archive_from_list("c1", cx);
        });
        until(cx, &session, archived);
        until(cx, &session, |s| s.active_chat().is_none());
        // Opened from the Archive view and moved back: it closes too.
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c1".into()), cx);
            s.archive_from_list("c1", cx);
        });
        until(cx, &session, |s| !archived(s));
        until(cx, &session, |s| s.active_chat().is_none());
        // The header's restore leaves the chat open.
        session.update(cx, |s, cx| {
            s.set_archived("c2", true, cx);
        });
        until(cx, &session, |s| {
            s.state().chat("c2").is_some_and(|c| c.is_archived)
        });
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c2".into()), cx);
            s.set_archived("c2", false, cx);
        });
        until(cx, &session, |s| {
            s.state().chat("c2").is_some_and(|c| !c.is_archived)
        });
        assert_eq!(
            session.read_with(cx, |s, _| s.active_chat().map(str::to_owned)),
            Some("c2".into())
        );
    }

    #[gpui::test]
    fn settings_stay_shut_over_a_share_and_signing_out_drops_the_share(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        let message: bb_core::model::Message =
            serde_json::from_value(json!({"id": "m1", "chatID": "c2", "text": "hello"})).unwrap();
        session.update(cx, |s, cx| {
            s.open_share(message, None, cx);
            s.open_settings(cx);
            assert!(!s.settings_open());
            assert!(s.share().is_some());
            s.sign_out(cx);
            assert!(s.share().is_none());
        });
    }

    #[gpui::test]
    fn a_message_is_folded_or_deleted_on_this_device_and_the_choice_is_saved(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        let toast = |cx: &mut TestAppContext| {
            session.read_with(cx, |s, _| s.toast().map(|t| t.text.clone()))
        };
        session.update(cx, |s, cx| s.set_message_hidden("m1", true, cx));
        assert!(session.read_with(cx, |s, _| s.state().is_message_hidden("m1")));
        assert_eq!(toast(cx).as_deref(), Some("Message hidden"));
        session.update(cx, |s, cx| s.set_message_hidden("m2", true, cx));
        session.update(cx, |s, cx| s.set_message_hidden("m1", false, cx));
        assert!(!session.read_with(cx, |s, _| s.state().is_message_hidden("m1")));
        assert_eq!(toast(cx).as_deref(), Some("Message shown"));
        session.update(cx, |s, cx| s.delete_message_here("m3", cx));
        assert!(session.read_with(cx, |s, _| s.state().is_message_deleted("m3")));
        assert_eq!(toast(cx).as_deref(), Some("Deleted on this device"));
        let service = f.backend.service().clone();
        until_true(cx, "both lists saved", || {
            let saved = service.settings_get();
            saved.hidden_messages == ["m2"] && saved.deleted_messages == ["m3"]
        });
    }

    #[gpui::test]
    fn a_folded_message_that_is_deleted_here_does_not_come_back_folded(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.set_message_hidden("m1", true, cx);
            s.delete_message_here("m1", cx);
        });
        let service = f.backend.service().clone();
        until_true(cx, "both lists saved", || {
            let saved = service.settings_get();
            saved.hidden_messages.is_empty() && saved.deleted_messages == ["m1"]
        });
        cx.run_until_parked();
        assert!(session.read_with(cx, |s, _| s.state().hidden_list().is_empty()));
    }

    #[gpui::test]
    fn attachments_are_saved_where_the_user_says(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("clip.mp4");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"the film").unwrap();
        let out = f.root.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let attachment = |name: &str, src: &std::path::Path| -> Attachment {
            serde_json::from_value(
                json!({"id": name, "srcURL": src.to_string_lossy(), "fileName": name}),
            )
            .unwrap()
        };
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        // The dialog is asked once for each file, with the file's name.
        let asked = Rc::new(RefCell::new(Vec::new()));
        session.update(cx, |s, cx| {
            let (asked, out) = (asked.clone(), out.clone());
            s.set_save_chooser(move |_, name, _| {
                asked.borrow_mut().push(name.to_owned());
                // The second file's dialog is cancelled.
                let answer = (name == "clip.mp4").then(|| out.join("mine.mp4"));
                gpui::Task::ready(answer)
            });
            s.save_attachments(
                vec![
                    attachment("clip.mp4", &file),
                    attachment("other.mp4", &file),
                ],
                cx,
            );
        });
        until(cx, &session, |_| asked.borrow().len() == 2);
        until(cx, &session, |s| s.toast().is_some());
        assert_eq!(*asked.borrow(), ["clip.mp4", "other.mp4"]);
        assert_eq!(std::fs::read(out.join("mine.mp4")).unwrap(), b"the film");
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            (toast.text.as_str(), toast.error),
            ("Saved mine.mp4", false)
        );
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
        // A file that cannot be found is said, as an error.
        session.update(cx, |s, cx| {
            let out = out.clone();
            s.set_save_chooser(move |_, _, _| gpui::Task::ready(Some(out.join("lost.bin"))));
            s.save_attachments(
                vec![attachment("lost.bin", &f.root.path().join("nowhere.bin"))],
                cx,
            );
        });
        until(cx, &session, |s| s.toast().is_some_and(|t| t.error));
        assert!(!out.join("lost.bin").exists());
    }

    #[gpui::test]
    fn one_save_dialog_at_a_time_and_none_after_signing_out(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let f = Fixture::signed_in(cx);
        let file = f
            .root
            .path()
            .join("BeeperTexts")
            .join("media")
            .join("a.bin");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"a").unwrap();
        let attachment = |name: &str| -> Attachment {
            serde_json::from_value(
                json!({"id": name, "srcURL": file.to_string_lossy(), "fileName": name}),
            )
            .unwrap()
        };
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        // Each dialog stays open until the test answers it.
        let asked: Rc<RefCell<Vec<String>>> = Rc::default();
        let answers: Rc<RefCell<Vec<tokio::sync::oneshot::Sender<Option<std::path::PathBuf>>>>> =
            Rc::default();
        session.update(cx, |s, cx| {
            let (asked, answers) = (asked.clone(), answers.clone());
            s.set_save_chooser(move |_, name, cx| {
                asked.borrow_mut().push(name.to_owned());
                let (answer, wait) = tokio::sync::oneshot::channel();
                answers.borrow_mut().push(answer);
                cx.spawn(async move |_| wait.await.ok().flatten())
            });
            s.save_attachments(vec![attachment("one"), attachment("two")], cx);
            s.save_attachments(vec![attachment("three")], cx);
        });
        cx.run_until_parked();
        // Only the first is asked for while its dialog is open.
        assert_eq!(*asked.borrow(), ["one"]);
        answers.borrow_mut().remove(0).send(None).ok();
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), ["one", "two"]);
        // Signed out with a dialog open: its answer saves nothing, and the
        // rest is not asked for.
        session.update(cx, |s, cx| s.sign_out(cx));
        let out = f.root.path().join("late.bin");
        answers.borrow_mut().remove(0).send(Some(out.clone())).ok();
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        assert_eq!(*asked.borrow(), ["one", "two"]);
        assert!(!out.exists());
        // The sequence has ended, so a later save can start one.
        assert!(!session.read_with(cx, |s, _| s.saving_files()));
    }

    #[gpui::test]
    fn the_chats_dialog_counts_what_is_stored_of_it(cx: &mut TestAppContext) {
        let (f, session) = with_chats(cx);
        let service = f.backend.service().clone();
        for (id, at) in [("s1", 1000i64), ("s2", 5000)] {
            service
                .history_upsert(
                    "c2",
                    &json!({"id": id, "chatID": "c2", "timestamp": at, "text": "x"}),
                )
                .unwrap();
        }
        session.update(cx, |s, cx| s.open_members("c2", cx));
        // Not known at once; then it is.
        assert_eq!(
            session.read_with(cx, |s, _| s.members().unwrap().stored),
            None
        );
        until(cx, &session, |s| {
            s.members().is_some_and(|m| m.stored.is_some())
        });
        let stored = session.read_with(cx, |s, _| s.members().unwrap().stored.unwrap());
        assert!(stored.count >= 2, "{stored:?}");
        assert_eq!(stored.oldest, 1000);
        assert!(stored.newest >= 5000);
    }

    #[gpui::test]
    fn the_people_list_opens_on_a_chat_and_takes_the_keys(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            // Not on a chat that is not there.
            s.open_members("nowhere", cx);
            assert_eq!(s.members(), None);
            s.open_members("c2", cx);
            assert_eq!(s.members().map(|m| m.chat_id.as_str()), Some("c2"));
            assert!(s.covered());
            // Settings do not open over it.
            s.open_settings(cx);
            assert!(!s.settings_open());
            let numbers = HashMap::from([("@a:x".to_owned(), "+15550100".to_owned())]);
            let opening = s.members().unwrap().opening;
            s.take_member_numbers(opening, Some(numbers.clone()), cx);
            assert_eq!(s.members().unwrap().numbers, numbers);
            s.close_members(cx);
            assert_eq!(s.members(), None);
            assert!(!s.covered());
            // A chat that goes while its list is open takes the list along.
            s.open_members("c2", cx);
            s.state_mut(cx).remove_chat("c2");
            assert_eq!(s.members(), None);
            assert!(!s.covered());
        });
    }

    #[gpui::test]
    fn the_people_list_stays_shut_under_a_dialog_and_signing_out_closes_it(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.open_settings(cx);
            s.open_members("c2", cx);
            assert_eq!(s.members(), None);
            s.close_settings(cx);
            s.open_members("c2", cx);
            assert!(s.members().is_some());
            s.sign_out(cx);
            // Also when a chat of that id is there again.
            s.state_mut(cx)
                .upsert_chat(&json!({"id": "c2", "title": "Team chat"}));
            assert_eq!(s.members(), None);
            assert!(!s.covered());
        });
    }

    #[gpui::test]
    fn the_people_list_closes_when_another_chat_is_opened(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.set_active_chat(Some("c2".to_owned()), cx);
            s.open_members("c2", cx);
            s.set_active_chat(Some("c1".to_owned()), cx);
            assert_eq!(s.members(), None);
        });
    }

    #[gpui::test]
    fn numbers_from_an_earlier_opening_of_the_list_are_not_taken(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.open_members("c2", cx);
            let first = s.members().unwrap().opening;
            s.close_members(cx);
            s.open_members("c2", cx);
            let second = s.members().unwrap().opening;
            assert_ne!(first, second);
            let good = HashMap::from([("@a:x".to_owned(), "+15550100".to_owned())]);
            s.take_member_numbers(second, Some(good.clone()), cx);
            // The first read answers late, and one that failed answers too.
            s.take_member_numbers(first, Some(HashMap::new()), cx);
            s.take_member_numbers(second, None, cx);
            assert_eq!(s.members().unwrap().numbers, good);
        });
    }

    fn sync_job(
        chat: &str,
        state: bb_core::history::sync::JobState,
        walked: bool,
    ) -> bb_core::history::sync::Job {
        bb_core::history::sync::Job {
            chat_id: chat.to_owned(),
            state,
            kind: bb_core::history::sync::JobKind::Sync,
            pages: 2,
            fetched: 80,
            walked,
            complete: false,
            stalled: false,
            tombstoned: 0,
            recent: false,
            error: None,
            started_at: 0,
            updated_at: 0,
        }
    }

    #[gpui::test]
    fn the_jobs_panel_follows_the_sync_and_names_the_chats(cx: &mut TestAppContext) {
        use bb_core::history::sync::JobState;
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        let clock = std::rc::Rc::new(std::cell::Cell::new(10_000u64));
        session.update(cx, |s, cx| {
            let now = clock.clone();
            s.set_jobs_clock(move || now.get());
            assert!(!s.jobs_view().0.busy);
            s.on_sync(sync_job("c2", JobState::Backfilling, true), cx);
            s.on_sync(sync_job("gone", JobState::Queued, true), cx);
            let (view, names) = s.jobs_view();
            assert_eq!((view.busy, view.showing), (true, true));
            assert_eq!(view.summary, "Syncing 1 of 2");
            assert_eq!(view.rows[0].detail, "2 pages \u{b7} 80 messages");
            // A chat that is not in the list is called "Chat".
            assert_eq!(names, ["Team chat", "Chat"]);
            s.toggle_jobs(cx);
            assert!(!s.jobs_view().0.showing);
            s.toggle_jobs(cx);
            assert!(s.jobs_view().0.showing);
        });
    }

    #[gpui::test]
    fn a_short_job_gets_its_row_when_the_clock_says_so_without_another_event(
        cx: &mut TestAppContext,
    ) {
        use bb_core::history::sync::JobState;
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        let clock = std::rc::Rc::new(std::cell::Cell::new(10_000u64));
        let seen = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let count = seen.clone();
        let _watch = cx.update(|cx| cx.observe(&session, move |_, _| count.set(count.get() + 1)));
        session.update(cx, |s, cx| {
            let now = clock.clone();
            s.set_jobs_clock(move || now.get());
            s.on_sync(sync_job("c1", JobState::Started, false), cx);
            assert!(!s.jobs_view().0.busy, "not worth a row yet");
        });
        // What was started at sign-in has come back by now.
        crate::store::testing::settle(cx, std::time::Duration::from_millis(300));
        let before = seen.get();
        assert!(session.read_with(cx, |s, _| s.jobs_wake.is_some()));
        // The time passes; the window is told to look again by a timer.
        clock.set(10_800);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(800));
        cx.run_until_parked();
        assert!(seen.get() > before, "nothing asked for a redraw");
        session.read_with(cx, |s, _| {
            assert!(s.jobs_view().0.busy);
            // The wake was used. The next one is for the list folding,
            // which a job at work does not need.
            assert_eq!(s.jobs_wake, None);
        });
    }

    #[gpui::test]
    fn progress_that_changes_nothing_on_show_asks_for_no_redraw(cx: &mut TestAppContext) {
        use bb_core::history::sync::JobState;
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        crate::store::testing::settle(cx, std::time::Duration::from_millis(300));
        let seen = std::rc::Rc::new(std::cell::Cell::new(0u32));
        let count = seen.clone();
        let _watch = cx.update(|cx| cx.observe(&session, move |_, _| count.set(count.get() + 1)));
        session.update(cx, |s, cx| {
            s.on_sync(sync_job("c2", JobState::Backfilling, true), cx)
        });
        cx.run_until_parked();
        assert_eq!(seen.get(), 1);
        // The same again: nothing the panel shows has changed.
        session.update(cx, |s, cx| {
            s.on_sync(sync_job("c2", JobState::Backfilling, true), cx)
        });
        cx.run_until_parked();
        assert_eq!(seen.get(), 1);
        // The caret does nothing while there is no work to fold.
        session.update(cx, |s, cx| {
            let mut done = sync_job("c2", JobState::Done, true);
            done.fetched = 0;
            s.on_sync(done, cx);
            assert!(!s.jobs_view().0.busy);
            s.toggle_jobs(cx);
            s.on_sync(sync_job("c1", JobState::Backfilling, true), cx);
            assert!(
                s.jobs_view().0.showing,
                "an idle press folded the next work"
            );
        });
    }

    #[gpui::test]
    fn signing_out_forgets_the_jobs(cx: &mut TestAppContext) {
        use bb_core::history::sync::JobState;
        let f = Fixture::signed_in(cx);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.on_sync(sync_job("c2", JobState::Backfilling, true), cx);
            assert!(s.jobs_view().0.busy);
            s.sign_out(cx);
            let (view, _) = s.jobs_view();
            assert_eq!((view.busy, view.summary.as_str()), (false, "Synced"));
        });
    }

    #[gpui::test]
    fn the_tools_list_opens_in_place_of_the_settings_and_reads_beepers_tools(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        f.fake.seed_mcp_tool(
            json!({"name": "search_messages", "description": "Search every chat.", "inputSchema": {}}),
        );
        f.fake
            .seed_mcp_tool(json!({"name": "send_message", "inputSchema": {}}));
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| {
            s.open_settings(cx);
            s.open_tools(cx);
            assert!(!s.settings_open(), "the settings give way");
            let tools = s.tools().expect("the list is open");
            assert!(tools.loading && tools.rows.is_empty());
            assert!(s.covered());
            // Nothing else opens over it.
            s.open_settings(cx);
            s.open_new_chat(cx);
            assert!(!s.settings_open() && !s.new_chat_open());
        });
        until(cx, &session, |s| {
            s.tools().is_some_and(|tools| !tools.loading)
        });
        session.update(cx, |s, cx| {
            let names: Vec<&str> = s
                .tools()
                .unwrap()
                .rows
                .iter()
                .map(|row| row.name.as_str())
                .collect();
            assert_eq!(names, ["search_messages", "send_message"]);
            s.close_tools(cx);
            assert_eq!(s.tools(), None);
            assert!(!s.covered());
        });
    }

    #[gpui::test]
    fn tools_that_cannot_be_read_leave_an_empty_list_and_a_late_answer_is_dropped(
        cx: &mut TestAppContext,
    ) {
        let f = Fixture::signed_in(cx);
        f.fake.mcp_rejects_the_token(true);
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 2);
        session.update(cx, |s, cx| s.open_tools(cx));
        until(cx, &session, |s| {
            s.tools().is_some_and(|tools| !tools.loading)
        });
        session.update(cx, |s, cx| {
            assert!(s.tools().unwrap().rows.is_empty());
            // An empty list alone would say Beeper has no tools.
            assert!(
                s.toast().is_some_and(|toast| toast.error),
                "the failure is said: {:?}",
                s.toast().map(|toast| toast.text.clone())
            );
            // Closed while a second reading is on its way: it stays closed.
            s.close_tools(cx);
            s.open_tools(cx);
            s.close_tools(cx);
        });
        crate::store::testing::settle(cx, std::time::Duration::from_millis(400));
        session.update(cx, |s, cx| {
            assert_eq!(s.tools(), None);
            // Signing out closes it.
            s.open_tools(cx);
            s.sign_out(cx);
            assert_eq!(s.tools(), None);
        });
    }

    #[gpui::test]
    fn mark_all_read_clears_the_counts_at_once_and_says_how_it_went(cx: &mut TestAppContext) {
        let f = Fixture::signed_in(cx);
        for n in 3..=8 {
            f.fake
                .seed_chat(json!({"id": format!("c{n}"), "title": format!("Chat {n}"),
                "type": "single", "unreadCount": if n == 8 { 0 } else { 2 }}));
        }
        let session = cx.new(|cx| Session::new(f.backend.clone(), cx));
        session.update(cx, |s, cx| s.start(cx));
        until(cx, &session, |s| s.state().chat_list().len() == 8);
        let unread = |s: &Session| {
            s.state()
                .chat_list()
                .iter()
                .filter(|chat| chat.unread() > 0)
                .count()
        };
        let before = session.read_with(cx, |s, _| unread(s));
        assert!(before >= 5);
        assert!(session.read_with(cx, |s, _| s.anything_unread()));
        f.fake
            .fail_next_on("POST", "/v1/chats/c4/read", 500, json!({"message": "no"}));
        session.update(cx, |s, cx| {
            s.mark_all_read(cx);
            // On the click, not after the round trips.
            assert_eq!(unread(s), 0);
            assert!(!s.anything_unread());
            // A second press while it runs asks nothing more.
            s.mark_all_read(cx);
        });
        until(cx, &session, |s| s.toast().is_some());
        let asked: Vec<String> = f
            .fake
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST" && r.path.ends_with("/read"))
            .map(|r| r.path)
            .collect();
        assert_eq!(asked.len(), before, "{asked:?}");
        assert!(
            !asked.iter().any(|path| path.contains("/c8/")),
            "nothing unread there"
        );
        let toast = session.read_with(cx, |s, _| s.toast().cloned()).unwrap();
        assert_eq!(
            (toast.text, toast.error),
            (format!("Marked {} read, 1 failed", before - 1), true)
        );
        // The chat whose write failed is read again from Beeper, so the
        // list does not go on saying it is read. The others stay read.
        until(cx, &session, |s| {
            s.state().chat("c4").is_some_and(|chat| chat.unread() > 0)
        });
        assert_eq!(session.read_with(cx, |s, _| unread(s)), 1);
        // A second press asks Beeper again: the failure is not kept and
        // answered from memory.
        let reads = |f: &Fixture| {
            f.fake
                .requests()
                .into_iter()
                .filter(|r| r.method == "POST" && r.path == "/v1/chats/c4/read")
                .count()
        };
        assert_eq!(reads(&f), 1);
        session.update(cx, |s, cx| s.mark_all_read(cx));
        until(cx, &session, |s| {
            s.toast()
                .is_some_and(|toast| toast.text == "Marked 1 chat as read")
        });
        assert_eq!(reads(&f), 2);
    }
}
