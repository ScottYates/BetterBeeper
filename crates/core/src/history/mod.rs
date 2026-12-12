//! The local message history: the store, and the sync that fills it.

pub mod store;

pub use store::{Around, ChatStatus, Page, SearchHit, Stats, Store, SweepRow};
