//! Test support: a Beeper Desktop that runs inside the test process.

pub mod fake_beeper;

pub use fake_beeper::{FakeBeeper, RecordedRequest};
