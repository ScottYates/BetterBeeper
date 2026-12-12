//! Better Beeper without the interface.
//!
//! Everything the app does that is not drawing: the Beeper REST and WebSocket
//! clients, sign-in, the local message history, the media store, the settings
//! and the rules the interface applies. Nothing here depends on a UI crate,
//! so all of it is tested without a window.

pub mod bridge_placeholder;
pub mod chat_filter;
pub mod config;
pub mod entities;
pub mod error;
pub mod jsstr;
pub mod media_kind;
pub mod model;
pub mod search_nav;
pub mod send_status;
pub mod settings;
pub mod thread_window;
pub mod unread;

pub use error::{Error, Result};
