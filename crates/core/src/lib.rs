//! Better Beeper without the interface.
//!
//! Everything the app does that is not drawing: the Beeper REST and WebSocket
//! clients, sign-in, the local message history, the media store, the settings
//! and the rules the interface applies. Nothing here depends on a UI crate,
//! so all of it is tested without a window.

pub mod auth;
pub mod bridge_placeholder;
pub mod chat_filter;
pub mod chat_list_refresh;
pub mod chat_preview;
pub mod chat_titles;
pub mod client;
pub mod composer_edit_rules;
pub mod config;
pub mod contact_refresh;
pub mod entities;
pub mod error;
pub mod events;
pub mod focus_read;
pub mod history;
pub mod inbox_chats;
pub mod jsstr;
pub mod mark_all_read;
pub mod mcp;
pub mod media;
pub mod media_kind;
pub mod model;
pub mod notify;
pub mod participant_numbers;
pub mod participants;
pub mod paths;
pub mod read_receipts;
pub mod rich_text;
pub mod search_nav;
pub mod send_status;
pub mod service;
pub mod settings;
pub mod share;
pub mod share_queue;
pub mod state;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;
pub mod thread_window;
pub mod token_store;
pub mod type_read;
pub mod unread;
pub mod update;
pub mod update_apply;
pub mod window_bounds;

pub use error::{Error, Result};
pub use service::{Service, ServiceEvent};
