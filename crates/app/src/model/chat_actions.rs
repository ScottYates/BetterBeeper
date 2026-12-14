//! The actions on a chat: mute, pin, archive and mark unread. Labels and
//! wording follow `renderHeader`, `togglePin`, `patchChat`,
//! `archiveActive` and `markActiveUnread` in the Electron app's
//! `thread.js`, and `chat-actions.js`.

/// How often Beeper is asked whether an archive took, and how long
/// between asks.
pub const CONFIRM_ATTEMPTS: usize = 5;
pub const CONFIRM_DELAY_MS: u64 = 400;

pub const UPDATED_NOTE: &str = "Chat updated";
pub const PINNED_NOTE: &str = "Pinned to top";
pub const UNPINNED_NOTE: &str = "Unpinned";
pub const ARCHIVED_NOTE: &str = "Chat archived";
pub const ARCHIVED_HERE_NOTE: &str = "Archived in this app only - Beeper still lists it";
pub const RESTORED_NOTE: &str = "Moved back to inbox";
pub const UNREAD_NOTE: &str = "Marked as unread";
pub const UNREAD_TIP: &str = "Mark as unread";

/// A button in the thread header: what it shows, what it says it does,
/// and whether it is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderButton {
    pub glyph: &'static str,
    pub tip: &'static str,
    pub on: bool,
}

pub fn mute_button(muted: bool) -> HeaderButton {
    HeaderButton {
        glyph: if muted { "\u{1F515}" } else { "\u{1F514}" },
        tip: if muted {
            "Unmute notifications"
        } else {
            "Mute notifications"
        },
        on: muted,
    }
}

/// The button that re-syncs the open chat. It is lit while the chat is
/// syncing, whoever started it.
pub fn refresh_button(busy: bool) -> HeaderButton {
    HeaderButton {
        glyph: "\u{21BB}",
        tip: if busy {
            "Re-syncing in the background"
        } else {
            "Re-sync this chat from Beeper"
        },
        on: busy,
    }
}

pub fn pin_button(pinned: bool) -> HeaderButton {
    HeaderButton {
        glyph: "\u{1F4CC}",
        tip: if pinned {
            "Unpin from top"
        } else {
            "Pin to top"
        },
        on: pinned,
    }
}

pub fn archive_button(archived: bool) -> HeaderButton {
    HeaderButton {
        glyph: if archived { "\u{1F4E5}" } else { "\u{1F5C4}" },
        tip: if archived {
            "Move back to inbox"
        } else {
            "Archive chat"
        },
        on: archived,
    }
}

/// What Beeper said when asked whether the archive took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Beeper's copy of the chat agrees.
    Agreed,
    /// Beeper accepted the request and still lists the chat as before.
    Disagreed,
    /// Beeper could not be asked.
    Unknown,
}

/// What this app should remember by itself about the chat's archive
/// state: `Some(true)` to keep it archived here because Beeper will not,
/// `Some(false)` to stop doing so, `None` to leave the note as it is.
pub fn archive_override(archived: bool, verdict: Verdict) -> Option<bool> {
    match (archived, verdict) {
        // Moving back to the inbox always drops the local note.
        (false, _) => Some(false),
        (true, Verdict::Disagreed) => Some(true),
        (true, Verdict::Agreed) => Some(false),
        (true, Verdict::Unknown) => None,
    }
}

/// What is said after archiving or restoring.
pub fn archive_note(archived: bool, verdict: Verdict) -> &'static str {
    match (archived, verdict) {
        (false, _) => RESTORED_NOTE,
        (true, Verdict::Disagreed) => ARCHIVED_HERE_NOTE,
        (true, _) => ARCHIVED_NOTE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_refresh_button_says_when_the_chat_is_syncing() {
        let idle = refresh_button(false);
        assert_eq!(
            (idle.tip, idle.on),
            ("Re-sync this chat from Beeper", false)
        );
        let busy = refresh_button(true);
        assert_eq!((busy.tip, busy.on), ("Re-syncing in the background", true));
        assert_eq!(idle.glyph, busy.glyph);
    }

    #[test]
    fn the_header_buttons_say_what_a_click_will_do() {
        assert_eq!(mute_button(false).tip, "Mute notifications");
        assert_eq!(mute_button(true).tip, "Unmute notifications");
        assert!(mute_button(true).on && !mute_button(false).on);
        assert_ne!(mute_button(true).glyph, mute_button(false).glyph);
        assert_eq!(pin_button(false).tip, "Pin to top");
        assert_eq!(pin_button(true).tip, "Unpin from top");
        assert!(pin_button(true).on);
        assert_eq!(archive_button(false).tip, "Archive chat");
        assert_eq!(archive_button(true).tip, "Move back to inbox");
        assert!(archive_button(true).on);
    }

    #[test]
    fn an_archive_beeper_ignores_is_remembered_here() {
        assert_eq!(archive_override(true, Verdict::Disagreed), Some(true));
        assert_eq!(archive_override(true, Verdict::Agreed), Some(false));
        assert_eq!(archive_override(true, Verdict::Unknown), None);
        for verdict in [Verdict::Agreed, Verdict::Disagreed, Verdict::Unknown] {
            assert_eq!(archive_override(false, verdict), Some(false));
            assert_eq!(archive_note(false, verdict), RESTORED_NOTE);
        }
        assert_eq!(archive_note(true, Verdict::Agreed), ARCHIVED_NOTE);
        assert_eq!(archive_note(true, Verdict::Unknown), ARCHIVED_NOTE);
        assert_eq!(archive_note(true, Verdict::Disagreed), ARCHIVED_HERE_NOTE);
    }
}
