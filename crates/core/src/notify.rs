//! Whether a message gets a desktop notification, and what it says.
//!
//! Pure functions, so every combination of preferences can be checked
//! without a live message.

use crate::model::{Chat, Message};
use crate::settings::Settings;

/// What is known when a message arrives.
#[derive(Clone, Copy, Debug)]
pub struct NotifyInput<'a> {
    /// Nothing means the settings could not be read; nothing is shown then.
    pub prefs: Option<&'a Settings>,
    pub window_focused: bool,
    pub window_visible: bool,
    pub chat: Option<&'a Chat>,
    pub message_is_own: bool,
}

pub fn should_notify(input: NotifyInput<'_>) -> bool {
    let Some(prefs) = input.prefs else {
        return false;
    };
    if !prefs.notify_enabled {
        return false;
    }
    // Never notify the user about their own message.
    if input.message_is_own {
        return false;
    }
    let looking = input.window_focused && input.window_visible;
    if looking && !prefs.notify_when_focused {
        return false;
    }
    let muted = input.chat.is_some_and(|chat| chat.is_muted);
    !(muted && !prefs.notify_muted_chats)
}

/// The notification's text for a preview mode of `full`, `sender` or `none`.
pub fn notification_body(entry: &Message, preview_mode: &str) -> String {
    const FALLBACK: &str = "New message";
    if preview_mode == "none" {
        return FALLBACK.to_owned();
    }
    let sender = entry.sender_name.as_deref().unwrap_or("").trim();
    let or_fallback = |text: &str| if text.is_empty() { FALLBACK } else { text }.to_owned();
    if preview_mode == "sender" {
        return or_fallback(sender);
    }

    let text = entry.text.as_deref().unwrap_or("").trim();
    let what = if !text.is_empty() {
        // A body written as HTML is shown as its words.
        if crate::rich_text::looks_like_html(text) {
            crate::rich_text::readable_line(text)
        } else {
            text.to_owned()
        }
    } else if !entry.attachments.is_empty() {
        let count = entry.attachments.len();
        format!("{count} attachment{}", if count > 1 { "s" } else { "" })
    } else {
        entry.type_.as_deref().unwrap_or("").to_lowercase()
    };

    if what.is_empty() {
        or_fallback(sender)
    } else if sender.is_empty() || entry.is_sender {
        what
    } else {
        format!("{sender}: {what}")
    }
}

#[cfg(test)]
#[path = "rules_tests/notify.rs"]
mod tests;
