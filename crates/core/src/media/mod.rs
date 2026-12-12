//! Files that belong to messages: where they are, and the app's own copies.

pub mod asset_source;
pub mod path;
pub mod store;

pub use asset_source::{DownloadRequest, Located, locate_attachment};
pub use path::MediaRoots;
pub use store::MediaStore;
