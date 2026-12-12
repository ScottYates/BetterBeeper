//! The local message history: the store, and the sync that fills it.

pub mod store;
pub mod sync;

pub use store::{Around, ChatStatus, Page, SearchHit, Stats, Store, SweepRow};
pub use sync::{HistorySync, Job, JobKind, JobState, SyncIo, SyncOptions, SyncStatus};
