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
        // Off the main thread: the first sound after the audio device
        // slept can take a moment to start.
        std::thread::spawn(|| {
            use windows::Win32::Media::Audio::{
                PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_NOSTOP, SND_SYSTEM,
            };
            use windows::Win32::UI::Shell::{
                QUNS_ACCEPTS_NOTIFICATIONS, SHQueryUserNotificationState,
            };
            use windows::core::w;
            unsafe {
                // Windows holds notifications back during a presentation,
                // a full-screen app or quiet time. Then there is no sound
                // either. When Windows cannot say, the sound is played.
                if let Ok(state) = SHQueryUserNotificationState()
                    && state != QUNS_ACCEPTS_NOTIFICATIONS
                {
                    return;
                }
                // The alias is the sound set for notifications. With none
                // set nothing is played, not the default beep. A sound
                // that is still playing is not cut off by the next one,
                // and it belongs to the system sounds in the mixer.
                let _ = PlaySoundW(
                    w!("Notification.Default"),
                    None,
                    SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_NOSTOP | SND_SYSTEM,
                );
            }
        });
    }
    #[cfg(not(windows))]
    ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
