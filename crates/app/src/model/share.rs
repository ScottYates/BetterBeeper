//! The wording of the share dialog. The rules for what is sent and to
//! whom are in the core (`share`, `share_queue`). This follows
//! `openSharePicker` in the Electron app's `modals.js`.

use bb_core::share_queue::{Outcome, OutcomeState};
use serde_json::Value;

pub const TITLE: &str = "Share with...";
pub const MENU_LABEL: &str = "Share with...";
pub const TEXT_PLACEHOLDER: &str = "Add a message...";
pub const SEARCH_PLACEHOLDER: &str = "Search chats and contacts...";
pub const CONTACTS_SEARCHING: &str = "Searching contacts...";

/// How many contacts one search asks for.
pub const CONTACT_LIMIT: u32 = 20;

/// How long typing rests before contacts are searched, in milliseconds.
pub const CONTACT_REST_MS: u64 = 200;

/// The line under a contact's name: `detail` is its user name, phone
/// number or email, whichever it has first.
pub fn contact_sub(detail: &str) -> String {
    format!(
        "Start a new chat - {}",
        if detail.is_empty() { "contact" } else { detail }
    )
}
pub const NOTHING_TO_SEND: &str = "There is nothing to send - add some text, or keep a file.";
pub const STOPPING_TEXT: &str = "Stopping after this one...";
pub const SOME_DID_NOT_GO: &str = "Some of it did not go.";

/// Who the message is from and where, over the text.
pub fn from_line(sender_name: &str, source_chat: &str) -> String {
    let from = if sender_name.is_empty() {
        String::new()
    } else {
        format!("From {sender_name}")
    };
    [from.as_str(), source_chat]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" in ")
}

/// The files that go with the text. Nothing when there are none.
pub fn files_line(file_names: &[String]) -> Option<String> {
    if file_names.is_empty() {
        return None;
    }
    let names: Vec<&str> = file_names
        .iter()
        .map(|name| if name.is_empty() { "attachment" } else { name })
        .collect();
    Some(format!(
        "{} file{} going along: {}",
        names.len(),
        if names.len() == 1 { "" } else { "s" },
        names.join(", ")
    ))
}

/// The Send button, by who is ticked.
pub fn send_label(chosen: &[String]) -> String {
    match chosen {
        [] => "Send".to_owned(),
        [one] => format!("Send to {one}"),
        many => format!("Send to {} people", many.len()),
    }
}

pub fn retry_label(failed: usize) -> String {
    if failed > 0 {
        format!("Retry {failed} failed")
    } else {
        "Retry".to_owned()
    }
}

pub fn again_label(stopped: usize) -> String {
    if stopped > 0 {
        format!("Send {stopped} more")
    } else {
        "Send the rest".to_owned()
    }
}

/// The line under the list of chats.
pub fn list_summary(matches: usize, contacts: usize, read_only: usize, query: &str) -> String {
    let hidden = if read_only > 0 {
        format!(
            " {read_only} read-only chat{} left out - they cannot receive messages.",
            if read_only == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };
    let counted = |count: usize, what: &str| {
        (count > 0).then(|| format!("{count} {what}{}", if count == 1 { "" } else { "s" }))
    };
    let parts: Vec<String> = [counted(matches, "chat"), counted(contacts, "contact")]
        .into_iter()
        .flatten()
        .collect();
    if parts.is_empty() {
        return if query.is_empty() {
            format!("No chats to share into yet.{hidden}")
        } else {
            format!("Nothing matched \"{query}\".{hidden}")
        };
    }
    format!("{}.{hidden}", parts.join(", "))
}

/// What a destination's row says while and after the run.
pub fn state_text(outcome: &Outcome) -> String {
    match outcome.state {
        OutcomeState::Sent if outcome.sent > 1 => format!("Sent ({} messages)", outcome.sent),
        OutcomeState::Sent => "Sent".to_owned(),
        OutcomeState::Failed => format!(
            "Failed - {}",
            if outcome.error.is_empty() {
                "could not be sent"
            } else {
                &outcome.error
            }
        ),
        OutcomeState::Stopped => "Not sent".to_owned(),
        OutcomeState::Waiting => "Waiting".to_owned(),
    }
}

/// The text for a file Beeper took without giving an upload back.
pub const UPLOAD_EMPTY: &str = "Beeper did not take the file.";

/// The answer to a re-upload, when it names an upload. A send with no
/// upload would go out without its file.
pub fn checked_upload(answer: Value) -> Result<Value, String> {
    let named = answer
        .get("uploadID")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty());
    if named {
        Ok(answer)
    } else {
        Err(UPLOAD_EMPTY.to_owned())
    }
}

/// The outcomes after a further run: a destination keeps its place, takes
/// the newer state, and counts what was sent in both runs.
pub fn merge_outcomes(before: &[Outcome], after: &[Outcome]) -> Vec<Outcome> {
    let mut merged = before.to_vec();
    for outcome in after {
        match merged.iter_mut().find(|o| o.key == outcome.key) {
            Some(old) => {
                let sent = old.sent + outcome.sent;
                *old = outcome.clone();
                old.sent = sent;
            }
            None => merged.push(outcome.clone()),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::share_queue::TargetKind;

    fn outcome(key: &str, state: OutcomeState, sent: usize, error: &str) -> Outcome {
        Outcome {
            key: key.into(),
            kind: TargetKind::Chat,
            id: key.into(),
            label: key.to_uppercase(),
            state,
            sent,
            total: 2,
            error: error.into(),
            chat_id: key.into(),
            pending: Vec::new(),
        }
    }

    #[test]
    fn the_lines_over_the_list() {
        assert_eq!(from_line("Tom", "Family"), "From Tom in Family");
        assert_eq!(from_line("", "Family"), "Family");
        assert_eq!(from_line("Tom", ""), "From Tom");
        assert_eq!(from_line("", ""), "");
        assert_eq!(files_line(&[]), None);
        assert_eq!(
            files_line(&["map.png".into()]).as_deref(),
            Some("1 file going along: map.png")
        );
        assert_eq!(
            files_line(&["a.png".into(), String::new()]).as_deref(),
            Some("2 files going along: a.png, attachment")
        );
    }

    #[test]
    fn the_buttons_say_who_and_how_many() {
        assert_eq!(send_label(&[]), "Send");
        assert_eq!(send_label(&["Ana".into()]), "Send to Ana");
        assert_eq!(
            send_label(&["Ana".into(), "Tom".into(), "Sam".into()]),
            "Send to 3 people"
        );
        assert_eq!(retry_label(2), "Retry 2 failed");
        assert_eq!(retry_label(0), "Retry");
        assert_eq!(again_label(1), "Send 1 more");
        assert_eq!(again_label(0), "Send the rest");
    }

    #[test]
    fn the_line_under_the_list_counts_and_explains() {
        assert_eq!(list_summary(3, 0, 0, ""), "3 chats.");
        assert_eq!(list_summary(1, 0, 0, "an"), "1 chat.");
        assert_eq!(
            list_summary(2, 0, 1, ""),
            "2 chats. 1 read-only chat left out - they cannot receive messages."
        );
        assert_eq!(list_summary(0, 0, 0, ""), "No chats to share into yet.");
        // Contacts found by the search are counted too.
        assert_eq!(list_summary(2, 1, 0, "an"), "2 chats, 1 contact.");
        assert_eq!(list_summary(0, 3, 0, "an"), "3 contacts.");
        assert_eq!(
            list_summary(0, 1, 2, "an"),
            "1 contact. 2 read-only chats left out - they cannot receive messages."
        );
        assert_eq!(contact_sub("ana.k"), "Start a new chat - ana.k");
        assert_eq!(contact_sub(""), "Start a new chat - contact");
        assert_eq!(
            list_summary(0, 0, 2, "zz"),
            "Nothing matched \"zz\". 2 read-only chats left out - they cannot receive messages."
        );
    }

    #[test]
    fn a_row_says_how_its_send_went() {
        assert_eq!(
            state_text(&outcome("a", OutcomeState::Waiting, 0, "")),
            "Waiting"
        );
        assert_eq!(state_text(&outcome("a", OutcomeState::Sent, 1, "")), "Sent");
        assert_eq!(
            state_text(&outcome("a", OutcomeState::Sent, 3, "")),
            "Sent (3 messages)"
        );
        assert_eq!(
            state_text(&outcome("a", OutcomeState::Failed, 0, "no bridge")),
            "Failed - no bridge"
        );
        assert_eq!(
            state_text(&outcome("a", OutcomeState::Failed, 0, "")),
            "Failed - could not be sent"
        );
        assert_eq!(
            state_text(&outcome("a", OutcomeState::Stopped, 0, "")),
            "Not sent"
        );
    }

    #[test]
    fn a_retry_adds_to_what_the_first_run_sent() {
        let first = [
            outcome("a", OutcomeState::Sent, 2, ""),
            outcome("b", OutcomeState::Failed, 1, "no"),
            outcome("c", OutcomeState::Stopped, 0, ""),
        ];
        let retry = [
            outcome("b", OutcomeState::Sent, 1, ""),
            outcome("d", OutcomeState::Sent, 2, ""),
        ];
        let merged = merge_outcomes(&first, &retry);
        let seen: Vec<(&str, OutcomeState, usize)> = merged
            .iter()
            .map(|o| (o.key.as_str(), o.state, o.sent))
            .collect();
        assert_eq!(
            seen,
            [
                ("a", OutcomeState::Sent, 2),
                ("b", OutcomeState::Sent, 2),
                ("c", OutcomeState::Stopped, 0),
                ("d", OutcomeState::Sent, 2),
            ]
        );
    }

    #[test]
    fn an_upload_answer_without_an_upload_is_an_error() {
        use serde_json::json;
        let good = json!({"uploadID": "u1", "mimeType": "image/png"});
        assert_eq!(checked_upload(good.clone()), Ok(good));
        for bad in [
            Value::Null,
            json!({}),
            json!({"uploadID": ""}),
            json!({"uploadID": 7}),
        ] {
            assert_eq!(checked_upload(bad), Err(UPLOAD_EMPTY.to_owned()));
        }
    }
}
