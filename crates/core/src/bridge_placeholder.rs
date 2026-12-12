//! The text a bridge writes in front of a message whose attachment it lost.
//!
//! When a bridge cannot fetch an attachment it sends the sender's words with
//! "Failed to download attachment" and a blank line in front of them. Shown
//! as it arrives, that reads as if the sender wrote it. The thread shows the
//! sender's words and a separate notice instead.
//!
//! The rule is narrow on purpose. Only the placeholder at the very start,
//! followed by a newline, is the bridge's. The same words anywhere else, or
//! with more words after them on the same line, are the sender's own.

pub const PLACEHOLDER: &str = "Failed to download attachment";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeSplit {
    /// The bridge said an attachment could not be downloaded.
    pub missing: bool,
    /// What the sender wrote.
    pub text: String,
}

pub fn split_bridge_placeholder(raw: &str) -> BridgeSplit {
    let rest = raw
        .strip_prefix(PLACEHOLDER)
        .filter(|rest| rest.starts_with('\n'));
    match rest {
        Some(rest) => BridgeSplit {
            missing: true,
            text: rest.trim_start_matches('\n').to_owned(),
        },
        None => BridgeSplit {
            missing: false,
            text: raw.to_owned(),
        },
    }
}

#[cfg(test)]
#[path = "rules_tests/bridge_placeholder.rs"]
mod tests;
