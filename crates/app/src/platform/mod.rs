//! The parts that talk to one window system and have no test here.

#[cfg(windows)]
pub mod autostart_windows;
pub mod mpv;
pub mod mpv_source;

/// Has the app started when the user signs in, or not. Only Windows has
/// this here. The work is done on a thread of its own.
pub fn set_autostart(on: bool) {
    #[cfg(windows)]
    {
        let command = on
            .then(|| std::env::current_exe().ok())
            .flatten()
            .and_then(|program| crate::model::autostart::command(&program));
        // Turned on with no command to write: left as it is.
        if on && command.is_none() {
            return;
        }
        std::thread::spawn(move || autostart_windows::set(command.as_deref()));
    }
    #[cfg(not(windows))]
    {
        let _ = on;
    }
}
#[cfg(windows)]
pub mod one_copy_windows;
pub mod sound;
#[cfg(windows)]
pub mod spell_windows;
#[cfg(windows)]
pub mod taskbar_windows;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod tray_windows;
pub mod window;
