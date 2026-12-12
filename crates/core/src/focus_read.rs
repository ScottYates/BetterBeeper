//! Marking the open chat read when the window comes back.

/// What the app knows when its window regains focus.
#[derive(Clone, Copy, Debug)]
pub struct FocusRead {
    pub window_focused: bool,
    pub window_visible: bool,
    pub has_open_chat: bool,
    pub chat_unread: bool,
    pub mark_read_enabled: bool,
}

impl Default for FocusRead {
    fn default() -> Self {
        FocusRead {
            window_focused: false,
            window_visible: false,
            has_open_chat: false,
            chat_unread: false,
            mark_read_enabled: true,
        }
    }
}

/// Whether returning to the window should mark the open chat read.
///
/// A message that arrived while the window was in the background was not
/// read. It is read once the window is focused and visible with that chat
/// open, and only if the user has "mark read on open" turned on.
pub fn should_mark_on_return(input: FocusRead) -> bool {
    input.window_focused
        && input.window_visible
        && input.has_open_chat
        && input.mark_read_enabled
        && input.chat_unread
}

#[cfg(test)]
#[path = "rules_tests/focus_read.rs"]
mod tests;
