//! Which messages of a long conversation are drawn.
//!
//! A conversation can hold tens of thousands of messages. Only a window
//! around what is on screen is drawn: a margin above and below the visible
//! rows. The window moves when the reader nears one of its edges, and not on
//! every scroll, so scrolling within it costs nothing.

use std::ops::Range;

/// Rows kept above the first visible one.
pub const WINDOW_ABOVE: usize = 250;
/// Rows kept below the last visible one.
pub const WINDOW_BELOW: usize = 150;
/// How close to an edge the reader gets before the window moves.
pub const WINDOW_MARGIN: usize = 60;

/// The rows to draw when rows `first..=last` of `total` are on screen.
pub fn window_range(total: usize, first: usize, last: usize) -> Range<usize> {
    window_range_with(total, first, last, WINDOW_ABOVE, WINDOW_BELOW)
}

pub fn window_range_with(
    total: usize,
    first: usize,
    last: usize,
    above: usize,
    below: usize,
) -> Range<usize> {
    if total == 0 {
        return 0..0;
    }
    let top = first.min(total - 1);
    let bottom = last.max(top).min(total - 1);
    top.saturating_sub(above)..(bottom + below + 1).min(total)
}

/// Whether the drawn window should be replaced by the wanted one.
pub fn should_move_window(
    current: Option<&Range<usize>>,
    wanted: &Range<usize>,
    first: usize,
    last: usize,
) -> bool {
    should_move_window_with(current, wanted, first, last, WINDOW_MARGIN)
}

pub fn should_move_window_with(
    current: Option<&Range<usize>>,
    wanted: &Range<usize>,
    first: usize,
    last: usize,
    margin: usize,
) -> bool {
    let Some(current) = current else {
        return true;
    };
    // A window that already matches stays, even at an edge of the
    // conversation where the edge tests below would always fire.
    if current == wanted {
        return false;
    }
    let margin = margin as i64;
    let near_top = (first as i64) - (current.start as i64) < margin;
    let near_bottom = (current.end as i64) - (last as i64) <= margin;
    let oversized = (current.len() as i64) - (wanted.len() as i64) > margin;
    near_top || near_bottom || oversized
}

#[cfg(test)]
#[path = "rules_tests/thread_window.rs"]
mod tests;
