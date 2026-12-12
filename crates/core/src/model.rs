//! The shapes Beeper sends.
//!
//! Beeper's API is loosely typed in practice: a field can be absent, null, or
//! now and then the wrong type, and new fields appear without notice. The
//! JavaScript app coped by reading properties off whatever arrived. These
//! types cope the same way. Every field has a default, a field of the wrong
//! type falls back to that default without failing the item it belongs to,
//! and a field this crate does not know is kept in `extra` and written back
//! out, so a payload stored in the history database loses nothing.
//!
//! A round trip is faithful in meaning, not byte for byte: a field equal to
//! its default (`false`, an empty list, nothing) is left out when written,
//! which reads back the same.

use chrono::DateTime;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Deserialize a field, falling back to its default when the value is the
/// wrong type or null.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Deserialize a list item by item, leaving out the items that are not what
/// the list holds: a `null` in a participant list is skipped, not fatal.
fn lenient_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let Value::Array(items) = Value::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value(item).ok())
        .collect())
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Milliseconds since the epoch, from whatever Beeper sent.
///
/// The same port of `toMillis` the history store uses: a number is taken as
/// milliseconds, a string is parsed as a date, anything else is nothing.
pub fn to_millis(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => {
            let f = n.as_f64()?;
            f.is_finite().then_some(f as i64)
        }
        Value::String(s) => parse_date(s),
        _ => None,
    }
}

/// `{ ...base, ...over }`: `base` with every key `over` carries laid on top.
///
/// The typed structs cannot tell an absent field from a default one, so a
/// merge that has to respect "the incoming object does not have this key"
/// is done on the JSON, where absence is still visible. `over` is the object
/// as it arrived.
pub fn spread<T>(base: Option<&T>, over: &Value) -> T
where
    T: Serialize + DeserializeOwned + Default,
{
    let mut merged = match base.map(serde_json::to_value) {
        Some(Ok(Value::Object(map))) => map,
        _ => Map::new(),
    };
    if let Value::Object(over) = over {
        for (key, value) in over {
            merged.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(Value::Object(merged)).unwrap_or_default()
}

/// `Date.parse` for the strings Beeper sends: milliseconds, or nothing.
pub fn parse_date(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.timestamp_millis());
    }
    // A bare number in a string, which `new Date("...")` would not take but a
    // sloppy bridge might send.
    text.parse::<f64>()
        .ok()
        .filter(|f| f.is_finite())
        .map(|f| f as i64)
}

/// A moment, kept in the form it arrived so it is written back unchanged.
#[derive(Clone, Debug)]
pub struct Timestamp {
    ms: i64,
    text: Option<String>,
}

impl Timestamp {
    pub fn from_millis(ms: i64) -> Self {
        Timestamp { ms, text: None }
    }

    pub fn millis(&self) -> i64 {
        self.ms
    }

    /// What JavaScript's `String(value)` gave for the original: the text as
    /// it arrived, or the number of milliseconds.
    pub fn as_js_string(&self) -> String {
        match &self.text {
            Some(text) => text.clone(),
            None => self.ms.to_string(),
        }
    }

    /// Reads a timestamp out of a JSON value, or nothing if it is not one.
    pub fn from_value(value: &Value) -> Option<Self> {
        let ms = to_millis(value)?;
        let text = value.as_str().map(str::to_owned);
        Some(Timestamp { ms, text })
    }
}

impl PartialEq for Timestamp {
    fn eq(&self, other: &Self) -> bool {
        self.ms == other.ms
    }
}

impl Eq for Timestamp {}

impl PartialOrd for Timestamp {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Timestamp {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.ms.cmp(&other.ms)
    }
}

impl Serialize for Timestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.text {
            Some(text) => serializer.serialize_str(text),
            None => serializer.serialize_i64(self.ms),
        }
    }
}

fn lenient_timestamp<'de, D>(deserializer: D) -> Result<Option<Timestamp>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(Timestamp::from_value(&value))
}

/// One person in a chat, or the user an account belongs to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Participant {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(
        rename = "fullName",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub full_name: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(
        rename = "imgURL",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub img_url: Option<String>,
    #[serde(
        rename = "phoneNumber",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub phone_number: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(
        rename = "cannotMessage",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub cannot_message: bool,
    #[serde(
        rename = "isAdmin",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_admin: bool,
    #[serde(
        rename = "isPending",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_pending: bool,
    #[serde(
        rename = "isNetworkBot",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_network_bot: bool,
    #[serde(
        rename = "isSelf",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_self: bool,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The people in a chat, as the `participants` object of a chat carries them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParticipantList {
    #[serde(deserialize_with = "lenient_vec")]
    pub items: Vec<Participant>,
    #[serde(
        rename = "hasMore",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub has_more: bool,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A connected network account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    #[serde(
        rename = "accountID",
        deserialize_with = "lenient",
        skip_serializing_if = "String::is_empty"
    )]
    pub account_id: String,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub user: Option<Participant>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A file on a message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attachment {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(
        rename = "type",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub type_: Option<String>,
    #[serde(
        rename = "fileName",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub file_name: Option<String>,
    #[serde(
        rename = "mimeType",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub mime_type: Option<String>,
    #[serde(
        rename = "srcURL",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub src_url: Option<String>,
    #[serde(
        rename = "fileSize",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub file_size: Option<u64>,
    #[serde(
        rename = "isGif",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_gif: bool,
    #[serde(
        rename = "isVoiceNote",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_voice_note: bool,
    #[serde(
        rename = "localMediaHash",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_media_hash: Option<String>,
    #[serde(
        rename = "localMediaPath",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_media_path: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One reaction on a message, grouped by key.
///
/// Beeper names the key `reactionKey`; the app's own optimistic entries name
/// it `key`. Both are kept and `key()` reads whichever is there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reaction {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(
        rename = "key",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub key_: Option<String>,
    #[serde(
        rename = "reactionKey",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub reaction_key: Option<String>,
    #[serde(
        rename = "participantID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub participant_id: Option<String>,
    #[serde(
        rename = "userIDs",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub user_ids: Option<Vec<String>>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(
        rename = "isSelf",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub is_self: Option<bool>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Reaction {
    /// `reaction.key ?? reaction.reactionKey`.
    pub fn key(&self) -> Option<&str> {
        self.key_.as_deref().or(self.reaction_key.as_deref())
    }

    /// `reaction.count ?? reaction.userIDs?.length`.
    pub fn count(&self) -> Option<u32> {
        self.count
            .or_else(|| self.user_ids.as_ref().map(|ids| ids.len() as u32))
    }
}

/// One message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Message {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(
        rename = "chatID",
        deserialize_with = "lenient",
        skip_serializing_if = "String::is_empty"
    )]
    pub chat_id: String,
    #[serde(
        rename = "accountID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_id: Option<String>,
    #[serde(
        rename = "senderID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub sender_id: Option<String>,
    #[serde(
        rename = "senderName",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub sender_name: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(
        deserialize_with = "lenient_timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub timestamp: Option<Timestamp>,
    #[serde(
        rename = "editedTimestamp",
        deserialize_with = "lenient_timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub edited_timestamp: Option<Timestamp>,
    #[serde(
        rename = "sortKey",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub sort_key: Option<Value>,
    #[serde(
        rename = "type",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub type_: Option<String>,
    #[serde(
        rename = "isSender",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_sender: bool,
    #[serde(
        rename = "isDeleted",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_deleted: bool,
    #[serde(
        rename = "isHidden",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_hidden: bool,
    #[serde(
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub attachments: Vec<Attachment>,
    #[serde(
        deserialize_with = "lenient_vec",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub reactions: Vec<Reaction>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Value>,
    #[serde(
        rename = "linkedMessageID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub linked_message_id: Option<String>,
    #[serde(
        rename = "sendStatus",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub send_status: Option<Value>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub seen: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Message {
    /// The message's time in milliseconds, or 0 when it has none.
    pub fn ts(&self) -> i64 {
        self.timestamp.as_ref().map_or(0, Timestamp::millis)
    }
}

/// One conversation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(
        rename = "accountID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub account_id: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub network: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(
        rename = "type",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub type_: Option<String>,
    /// Nothing when the chat arrived without a count, which is not the same
    /// as a count of zero: a merge keeps a zero and fills in an absence.
    #[serde(
        rename = "unreadCount",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub unread_count: Option<u32>,
    #[serde(
        rename = "isMuted",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_muted: bool,
    #[serde(
        rename = "isArchived",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_archived: bool,
    #[serde(
        rename = "isPinned",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_pinned: bool,
    #[serde(
        rename = "isReadOnly",
        deserialize_with = "lenient",
        skip_serializing_if = "is_false"
    )]
    pub is_read_only: bool,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub draft: Option<Value>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub participants: Option<ParticipantList>,
    #[serde(
        rename = "lastActivity",
        deserialize_with = "lenient_timestamp",
        skip_serializing_if = "Option::is_none"
    )]
    pub last_activity: Option<Timestamp>,
    #[serde(
        rename = "mergedIntoChatID",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub merged_into_chat_id: Option<String>,
    #[serde(
        rename = "messageExpirySeconds",
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub message_expiry_seconds: Option<u64>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<Value>,
    /// The newest message, as the chat list and search endpoints send it.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub preview: Option<Box<Message>>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Chat {
    /// The unread count, zero when there is none.
    pub fn unread(&self) -> u32 {
        self.unread_count.unwrap_or(0)
    }

    /// The participants, or none when the chat arrived without them.
    pub fn people(&self) -> &[Participant] {
        self.participants.as_ref().map_or(&[], |p| &p.items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_fields_survive_a_round_trip() {
        let raw = json!({"id": "m1", "chatID": "c1", "text": "hi", "zzz": {"a": 1}});
        let message: Message = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(message.extra.get("zzz"), Some(&json!({"a": 1})));
        assert_eq!(serde_json::to_value(&message).unwrap(), raw);
    }

    #[test]
    fn a_message_with_almost_nothing_still_loads() {
        let message: Message = serde_json::from_value(json!({"id": "m", "chatID": "c"})).unwrap();
        assert_eq!(message.id, "m");
        assert_eq!(message.chat_id, "c");
        assert_eq!(message.text, None);
        assert!(message.attachments.is_empty());
        assert_eq!(message.ts(), 0);
    }

    #[test]
    fn a_timestamp_is_the_same_as_a_number_or_an_iso_string() {
        let a: Message =
            serde_json::from_value(json!({"timestamp": 1_700_000_000_000_i64})).unwrap();
        let b: Message =
            serde_json::from_value(json!({"timestamp": "2023-11-14T22:13:20.000Z"})).unwrap();
        assert_eq!(a.timestamp, b.timestamp);
        assert_eq!(a.ts(), 1_700_000_000_000);
    }

    #[test]
    fn a_timestamp_is_written_back_as_it_arrived() {
        let iso = json!({"timestamp": "2023-11-14T22:13:20.000Z"});
        let message: Message = serde_json::from_value(iso.clone()).unwrap();
        assert_eq!(serde_json::to_value(&message).unwrap(), iso);
        let number = json!({"timestamp": 1_700_000_000_000_i64});
        let message: Message = serde_json::from_value(number.clone()).unwrap();
        assert_eq!(serde_json::to_value(&message).unwrap(), number);
    }

    #[test]
    fn a_timestamp_that_is_not_a_date_is_nothing() {
        let message: Message =
            serde_json::from_value(json!({"id": "m", "timestamp": "soon"})).unwrap();
        assert_eq!(message.timestamp, None);
        assert_eq!(message.id, "m");
        assert_eq!(to_millis(&json!(null)), None);
        assert_eq!(to_millis(&json!(true)), None);
        assert_eq!(to_millis(&json!(12.9)), Some(12));
    }

    #[test]
    fn null_participants_are_none() {
        let chat: Chat = serde_json::from_value(json!({"id": "c", "participants": null})).unwrap();
        assert_eq!(chat.participants, None);
        assert!(chat.people().is_empty());
    }

    #[test]
    fn a_field_of_the_wrong_type_does_not_fail_the_chat() {
        let chat: Chat = serde_json::from_value(json!({
            "id": "c",
            "title": "Dana",
            "unreadCount": "3",
            "isMuted": "yes",
            "participants": {"items": [{"id": "p1", "isSelf": true}, {"id": 7}], "total": 2}
        }))
        .unwrap();
        assert_eq!(chat.title.as_deref(), Some("Dana"));
        assert_eq!(chat.unread(), 0);
        assert!(!chat.is_muted);
        assert_eq!(chat.people().len(), 2);
        assert!(chat.people()[0].is_self);
        assert_eq!(chat.people()[1].id, "");
    }

    #[test]
    fn a_chat_keeps_its_preview_message() {
        let chat: Chat = serde_json::from_value(json!({
            "id": "c",
            "preview": {"id": "m9", "text": "see you then", "isSender": true}
        }))
        .unwrap();
        let preview = chat.preview.as_ref().unwrap();
        assert_eq!(preview.text.as_deref(), Some("see you then"));
        assert!(preview.is_sender);
    }

    #[test]
    fn a_reaction_key_is_read_from_either_name() {
        let ours: Reaction = serde_json::from_value(json!({"key": "+1", "count": 2})).unwrap();
        let beepers: Reaction =
            serde_json::from_value(json!({"reactionKey": "heart", "userIDs": ["a", "b", "c"]}))
                .unwrap();
        assert_eq!(ours.key(), Some("+1"));
        assert_eq!(ours.count(), Some(2));
        assert_eq!(beepers.key(), Some("heart"));
        assert_eq!(beepers.count(), Some(3));
    }

    #[test]
    fn an_attachment_keeps_its_fields() {
        let raw = json!({
            "id": "a1", "type": "img", "fileName": "cat.gif", "mimeType": "image/gif",
            "srcURL": "file:///C:/x/cat.gif", "fileSize": 1234, "isGif": true,
            "size": {"width": 10, "height": 20}
        });
        let attachment: Attachment = serde_json::from_value(raw.clone()).unwrap();
        assert!(attachment.is_gif);
        assert_eq!(attachment.file_size, Some(1234));
        assert_eq!(serde_json::to_value(&attachment).unwrap(), raw);
    }
}
