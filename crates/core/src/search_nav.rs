//! Stepping through search hits.

/// The hit to show after a step forward (`step >= 0`) or back.
///
/// From no current hit, forward lands on the first and back on the last.
/// Both ends wrap. With no hits there is nowhere to go.
pub fn next_index(current: Option<usize>, total: usize, step: i32) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let back = step < 0;
    Some(match current {
        None if back => total - 1,
        None => 0,
        Some(0) if back => total - 1,
        Some(at) if back => at - 1,
        Some(at) if at + 1 >= total => 0,
        Some(at) => at + 1,
    })
}

#[cfg(test)]
#[path = "rules_tests/search_nav.rs"]
mod tests;
