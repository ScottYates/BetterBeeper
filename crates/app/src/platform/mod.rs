//! The parts that talk to one window system and have no test here.

pub mod mpv;
pub mod mpv_source;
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
