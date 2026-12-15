//! The sound that goes with a notification. gpui's notification is silent
//! on Windows, so the app plays the system's own notification sound, the
//! one the person chose in the system's sound settings.

/// How many times the sound was asked for. Systems other than Windows
/// play nothing; the count is what the tests look at.
#[cfg(not(windows))]
pub static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Plays the notification sound and returns at once.
pub fn notification() {
    #[cfg(windows)]
    {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
        use windows::core::w;
        // The alias is the sound set for notifications. With none set,
        // nothing is played, not the default beep.
        unsafe {
            let _ = PlaySoundW(
                w!("Notification.Default"),
                None,
                SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
    #[cfg(not(windows))]
    ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
