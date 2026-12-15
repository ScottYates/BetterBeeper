//! The state the views draw, and the calls into the core service.

pub mod avatars;
pub mod backend;
pub mod live;
pub mod new_chat;
pub mod notifier;
pub mod search;
pub mod session;
pub mod share;
pub mod spelling;
pub mod taskbar;
pub mod thread;
pub mod thread_search;
pub mod tray;
pub mod updater;

#[cfg(test)]
pub mod testing;
