//! Better Beeper without the interface.
//!
//! Everything the app does that is not drawing: the Beeper REST and WebSocket
//! clients, sign-in, the local message history, the media store, the settings
//! and the rules the interface applies. Nothing here depends on a UI crate,
//! so all of it is tested without a window.

pub mod config;
pub mod error;
pub mod jsstr;
pub mod model;
pub mod settings;

pub use error::{Error, Result};
