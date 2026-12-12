use super::*;
use serde_json::json;
use std::cell::RefCell;

fn message(value: Value) -> Message {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_message_with_text_or_a_file_can_be_shared() {
    assert!(can_share(&message(json!({"text": "hi"}))));
    assert!(can_share(&message(
        json!({"attachments": [{"fileName": "a.png"}]})
    )));
    assert!(!can_share(&message(json!({"text": "   "}))));
    assert!(!can_share(&message(
        json!({"text": "hi", "isDeleted": true})
    )));
    assert!(!can_share(&Message::default()));
}

#[test]
fn text_alone_is_one_send() {
    let queue = share_queue(&message(json!({"text": " hello "})), None);
    assert_eq!(
        queue,
        [Payload {
            text: Some("hello".into()),
            attachment: None
        }]
    );
    assert_eq!(
        share_queue(&Message::default(), None),
        [Payload {
            text: Some(String::new()),
            attachment: None
        }]
    );
}

#[test]
fn every_file_is_its_own_send_and_the_text_rides_on_the_first() {
    let m = message(
        json!({"text": "look", "attachments": [{"fileName": "a.png"}, {"fileName": "b.png"}, {"fileName": "c.png"}]}),
    );
    let queue = share_queue(&m, None);
    assert_eq!(queue.len(), 3);
    assert_eq!(queue[0].text.as_deref(), Some("look"));
    assert_eq!(
        queue[0].attachment.as_ref().unwrap().file_name.as_deref(),
        Some("a.png")
    );
    assert_eq!(queue[1].text, None);
    assert_eq!(
        queue[2].attachment.as_ref().unwrap().file_name.as_deref(),
        Some("c.png")
    );
    assert_eq!(share_send_count(&m, None), 3);
    let edited = share_queue(&m, Some(""));
    assert_eq!(edited[0].text, None);
    assert_eq!(
        share_queue(&m, Some("mine"))[0].text.as_deref(),
        Some("mine")
    );
}

#[test]
fn the_notice_says_how_many_messages_each_person_gets() {
    assert_eq!(
        share_notice(&message(json!({"text": "x"})), None),
        "Pick one or more people to send this to."
    );
    let two = message(json!({"attachments": [{}, {}]}));
    assert_eq!(
        share_notice(&two, None),
        "Each person gets 2 messages, one per file - Beeper takes a single file at a time."
    );
}

fn chats() -> Vec<Chat> {
    serde_json::from_value(json!([
        {"id": "source", "title": "Source", "lastActivity": "2026-10-09T00:00:00Z"},
        {"id": "sam-old", "title": "Sam", "network": "Signal", "lastActivity": "2026-10-01T00:00:00Z"},
        {"id": "sam-new", "title": " sam ", "network": "signal", "lastActivity": "2026-10-05T00:00:00Z"},
        {"id": "sam-wa", "title": "Sam", "network": "WhatsApp", "lastActivity": "2026-10-02T00:00:00Z"},
        {"id": "amp", "title": "Tom &amp; Jerry", "lastActivity": "2026-10-03T00:00:00Z"},
        {"id": "untitled-1", "lastActivity": "2026-09-01T00:00:00Z"},
        {"id": "untitled-2", "lastActivity": "2026-09-02T00:00:00Z"},
        {"id": "archived", "title": "Gone", "isArchived": true},
        {"id": "locked", "title": "Locked", "isReadOnly": true, "lastActivity": "2026-08-01T00:00:00Z"}
    ]))
    .unwrap()
}

fn offered(query: &str) -> Vec<String> {
    let list = chats();
    shareable_chats(&list, "source", query, |_| false, |c| c.is_archived)
        .iter()
        .map(|c| c.id.clone())
        .collect()
}

#[test]
fn the_picker_offers_the_inbox_without_the_source_chat() {
    assert_eq!(
        offered(""),
        [
            "sam-new",
            "amp",
            "sam-wa",
            "untitled-2",
            "untitled-1",
            "locked"
        ]
    );
}

#[test]
fn look_alike_rows_are_reduced_to_the_most_recent_one() {
    let ids = offered("sam");
    assert_eq!(ids, ["sam-new", "sam-wa"]);
}

#[test]
fn the_query_matches_the_title_as_drawn() {
    assert_eq!(offered("tom & j"), ["amp"]);
    assert!(offered("zzz").is_empty());
}

#[test]
fn read_only_chats_are_set_apart() {
    let list = chats();
    let all = shareable_chats(&list, "source", "", |_| false, |c| c.is_archived);
    let (writable, read_only) = partition_shareable(&all);
    assert_eq!(read_only.len(), 1);
    assert_eq!(read_only[0].id, "locked");
    assert_eq!(writable.len(), all.len() - 1);
}

#[test]
fn a_chat_is_named_as_it_is_drawn() {
    let list = chats();
    assert_eq!(chat_display_name(&list[4]), "Tom & Jerry");
    assert_eq!(chat_display_name(&list[5]), "Untitled chat");
    assert_eq!(share_identity(&list[5]), "");
    assert_eq!(share_identity(&list[1]), "sam\0signal");
}

/// Records what was sent, and refuses the send numbered `refuse_at`.
pub(crate) struct Recorder {
    pub sends: RefCell<Vec<(Option<String>, Option<Value>)>>,
    pub refuse_at: Option<usize>,
    pub refuse_upload: bool,
}

impl Recorder {
    pub fn new(refuse_at: Option<usize>) -> Self {
        Recorder {
            sends: RefCell::new(Vec::new()),
            refuse_at,
            refuse_upload: false,
        }
    }
}

impl PayloadIo for Recorder {
    async fn reupload(&self, attachment: &Attachment) -> Result<Value, String> {
        if self.refuse_upload {
            return Err("upload refused".into());
        }
        Ok(json!({"uploadID": format!("up-{}", attachment.file_name.as_deref().unwrap_or("?"))}))
    }
    async fn send(&self, text: Option<&str>, attachment: Option<Value>) -> Result<(), String> {
        if self.refuse_at == Some(self.sends.borrow().len()) {
            return Err(String::new());
        }
        self.sends
            .borrow_mut()
            .push((text.map(str::to_owned), attachment));
        Ok(())
    }
}

fn three_files() -> Vec<Payload> {
    share_queue(
        &message(
            json!({"text": "look", "attachments": [{"fileName": "a"}, {"fileName": "b"}, {"fileName": "c"}]}),
        ),
        None,
    )
}

#[tokio::test]
async fn every_payload_is_sent_in_order_with_its_own_upload() {
    let io = Recorder::new(None);
    let delivery = deliver_payloads(&three_files(), &io).await;
    assert!(delivery.ok);
    assert_eq!(delivery.sent.len(), 3);
    assert!(delivery.pending.is_empty());
    let sends = io.sends.borrow();
    assert_eq!(
        sends[0],
        (Some("look".into()), Some(json!({"uploadID": "up-a"})))
    );
    assert_eq!(sends[2], (None, Some(json!({"uploadID": "up-c"}))));
}

#[tokio::test]
async fn a_refusal_stops_the_run_and_reports_what_is_left() {
    let io = Recorder::new(Some(1));
    let delivery = deliver_payloads(&three_files(), &io).await;
    assert!(!delivery.ok);
    assert_eq!(delivery.sent.len(), 1);
    assert_eq!(delivery.pending.len(), 2);
    assert_eq!(
        delivery.pending[0]
            .attachment
            .as_ref()
            .unwrap()
            .file_name
            .as_deref(),
        Some("b")
    );
    assert_eq!(delivery.error, "Could not share this.");
    assert_eq!(io.sends.borrow().len(), 1);
}

#[tokio::test]
async fn a_refused_upload_is_a_refusal_with_its_own_reason() {
    let io = Recorder {
        refuse_upload: true,
        ..Recorder::new(None)
    };
    let delivery = deliver_payloads(&three_files(), &io).await;
    assert!(!delivery.ok);
    assert_eq!(delivery.pending.len(), 3);
    assert_eq!(delivery.error, "upload refused");
}
