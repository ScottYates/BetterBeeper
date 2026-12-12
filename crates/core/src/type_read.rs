//! Marking the open chat read when the user starts typing in it.

#[derive(Clone, Copy, Debug)]
pub struct TypeRead {
    pub has_open_chat: bool,
    pub chat_unread: bool,
    pub mark_read_enabled: bool,
}

impl Default for TypeRead {
    fn default() -> Self {
        TypeRead {
            has_open_chat: false,
            chat_unread: false,
            mark_read_enabled: true,
        }
    }
}

/// Whether a keystroke in the composer should mark the open chat read.
/// Typing a reply is reading the message being replied to.
pub fn should_mark_on_typing(input: TypeRead) -> bool {
    input.has_open_chat && input.mark_read_enabled && input.chat_unread
}

#[cfg(test)]
#[path = "rules_tests/type_read.rs"]
mod tests;
