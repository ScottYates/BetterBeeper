//! The width of the sidebar. Ported from `layout.js`.

pub const MIN: f32 = 200.0;
pub const MAX: f32 = 620.0;
/// The thread always keeps at least this much width.
pub const MIN_THREAD: f32 = 360.0;
pub const DEFAULT: f32 = 300.0;
/// How far an arrow key moves the splitter, and how far with Shift.
pub const NUDGE: f32 = 12.0;
pub const NUDGE_FAST: f32 = 40.0;
/// How long after the last change the width is saved.
pub const SAVE_DELAY_MS: u64 = 320;

/// The width the user asked for, kept within what the sidebar allows.
pub fn preferred(px: f32) -> f32 {
    px.round().clamp(MIN, MAX)
}

/// The preferred width as stored in the settings.
pub fn preferred_from_setting(saved: Option<f64>) -> f32 {
    match saved {
        Some(value) if value.is_finite() => (value as f32).clamp(MIN, MAX),
        _ => DEFAULT,
    }
}

/// The width the sidebar is drawn at in a window of `window_width`.
pub fn sidebar_width(preferred: f32, window_width: f32) -> f32 {
    let room = (window_width - MIN_THREAD).max(MIN);
    preferred.clamp(MIN, MAX.min(room))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_width_is_clamped_and_leaves_room_for_the_thread() {
        assert_eq!(sidebar_width(300.0, 1200.0), 300.0);
        assert_eq!(sidebar_width(50.0, 1200.0), 200.0);
        assert_eq!(sidebar_width(900.0, 1200.0), 620.0);
        assert_eq!(sidebar_width(500.0, 760.0), 400.0);
        assert_eq!(sidebar_width(500.0, 400.0), 200.0);
        assert_eq!(preferred_from_setting(None), 300.0);
        assert_eq!(preferred_from_setting(Some(10.0)), 200.0);
        assert_eq!(preferred_from_setting(Some(450.0)), 450.0);
        assert_eq!(preferred_from_setting(Some(f64::NAN)), 300.0);
        assert_eq!(preferred(333.4), 333.0);
        assert_eq!(preferred(5000.0), 620.0);
    }
}
