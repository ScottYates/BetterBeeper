//! Plain Rust that turns the core crate's state into what the views draw.
//! Nothing here depends on GPUI, so every rule is tested without a window.

pub mod autostart;
pub mod chat_actions;
pub mod composer;
pub mod download;
pub mod export;
pub mod format;
pub mod gif;
pub mod go_to_date;
pub mod jobs;
pub mod layout;
pub mod mcp_tools;
pub mod menu;
pub mod message_menu;
pub mod message_selection;
pub mod mute;
pub mod network_icons;
pub mod new_chat;
pub mod notify;
pub mod one_copy;
pub mod participants;
pub mod picture_menu;
pub mod player;
pub mod results_window;
pub mod search;
pub mod settings;
pub mod share;
pub mod sidebar;
pub mod spelling;
pub mod taskbar;
pub mod theme;
pub mod thread;
pub mod thread_search;
pub mod tray;
pub mod viewer;
pub mod window;
