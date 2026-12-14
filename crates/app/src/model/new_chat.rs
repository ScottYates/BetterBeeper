//! Starting a chat with one or more contacts. It follows `openNewChat` in
//! the Electron app's `modals.js`.

use bb_core::client::CreateChat;
use bb_core::model::Account;
use serde_json::Value;

pub const TITLE: &str = "New chat";
pub const TIP: &str = "New chat (Ctrl+N)";
pub const GLYPH: &str = "\u{270E}";
pub const ACCOUNT_LABEL: &str = "Account";
pub const PLACEHOLDER: &str = "Search contacts\u{2026}";
pub const PROMPT: &str = "Search your contacts to start a conversation.";
pub const NO_ACCOUNT: &str = "No account selected.";
pub const SEARCHING: &str = "Searching\u{2026}";
pub const FAILED: &str = "Could not load contacts for that account.";
pub const NONE: &str =
    "No contacts matched. Beeper can only search contacts it has synced for this bridge.";
pub const START: &str = "Start chat";
pub const CREATING: &str = "Creating\u{2026}";
pub const CANCEL: &str = "Cancel";
pub const CREATED: &str = "Chat created";
pub const CREATE_FAILED: &str = "Could not create the chat.";

/// How many contacts one search asks for.
pub const LIMIT: u32 = 40;

/// How long typing rests before the search runs, in milliseconds.
pub const REST_MS: u64 = 300;

/// A contact a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub full_name: Option<String>,
    pub img_url: Option<String>,
}

/// The contacts in a search answer. One without an id is left out.
pub fn contacts(answer: &Value) -> Vec<Contact> {
    let text = |contact: &Value, key: &str| -> Option<String> {
        contact
            .get(key)
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned)
    };
    answer
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|contact| {
            let id = text(contact, "id").or_else(|| text(contact, "userID"))?;
            let (full_name, username, phone, email) = (
                text(contact, "fullName"),
                text(contact, "username"),
                text(contact, "phoneNumber"),
                text(contact, "email"),
            );
            Some(Contact {
                title: full_name
                    .clone()
                    .or_else(|| username.clone())
                    .or_else(|| phone.clone())
                    .unwrap_or_else(|| id.clone()),
                sub: username.or(phone).or(email).unwrap_or_else(|| id.clone()),
                img_url: text(contact, "imgURL"),
                full_name,
                id,
            })
        })
        .collect()
}

/// "1 contact", "12 contacts".
pub fn count_text(count: usize) -> String {
    format!("{count} contact{}", if count == 1 { "" } else { "s" })
}

/// "2 selected", or nothing when none is.
pub fn selected_text(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        format!("{count} selected")
    }
}

/// How an account is named in the list of accounts.
pub fn account_label(account: &Account) -> String {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let network = filled(&account.network).unwrap_or_else(|| account.account_id.clone());
    let user = account
        .user
        .as_ref()
        .and_then(|user| filled(&user.full_name).or_else(|| filled(&user.username)))
        .unwrap_or_default();
    format!("{network} \u{b7} {user}")
}

/// The account the dialog starts on: the first connected one, else the
/// first.
pub fn first_account(accounts: &[Account]) -> Option<String> {
    accounts
        .iter()
        .find(|account| account.extra.get("status").and_then(Value::as_str) == Some("connected"))
        .or(accounts.first())
        .map(|account| account.account_id.clone())
}

/// What Beeper is asked to create: a chat with one contact, or a group
/// named after its members.
pub fn request(account_id: &str, selected: &[Contact]) -> Option<CreateChat> {
    if account_id.is_empty() || selected.is_empty() {
        return None;
    }
    let single = selected.len() == 1;
    Some(CreateChat {
        account_id: account_id.to_owned(),
        chat_type: if single { "single" } else { "group" }.to_owned(),
        participant_ids: selected.iter().map(|contact| contact.id.clone()).collect(),
        title: (!single).then(|| {
            selected
                .iter()
                .filter_map(|contact| contact.full_name.as_deref())
                .collect::<Vec<_>>()
                .join(", ")
        }),
        message_text: None,
    })
}

/// The id of the chat in the answer to a create.
pub fn created_id(answer: &Value) -> Option<String> {
    ["id", "chatID"].into_iter().find_map(|key| {
        answer
            .get(key)
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_contact_is_named_by_the_first_thing_it_has() {
        let found = contacts(&json!({"items": [
            {"id": "@ana:x", "fullName": "Ana", "username": "ana.k", "phoneNumber": "+1555", "imgURL": "mxc://a"},
            {"userID": "@bo:x", "username": "bo"},
            {"id": "@c:x", "phoneNumber": "+1777", "email": "c@x.org"},
            {"id": "@d:x", "email": "d@x.org"},
            {"id": "@e:x"},
            {"fullName": "No id"},
            {"id": "  ", "fullName": "Blank id"},
        ]}));
        let rows: Vec<(&str, &str, &str)> = found
            .iter()
            .map(|c| (c.id.as_str(), c.title.as_str(), c.sub.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("@ana:x", "Ana", "ana.k"),
                ("@bo:x", "bo", "bo"),
                ("@c:x", "+1777", "+1777"),
                ("@d:x", "@d:x", "d@x.org"),
                ("@e:x", "@e:x", "@e:x"),
            ]
        );
        assert_eq!(found[0].img_url.as_deref(), Some("mxc://a"));
        assert_eq!(found[0].full_name.as_deref(), Some("Ana"));
        assert_eq!(found[1].full_name, None);
        // An answer that is not what was expected holds no contacts.
        assert!(contacts(&json!({"items": "nope"})).is_empty());
        assert!(contacts(&json!(null)).is_empty());
    }

    #[test]
    fn the_wording_of_the_counts() {
        assert_eq!(count_text(1), "1 contact");
        assert_eq!(count_text(12), "12 contacts");
        assert_eq!(selected_text(0), "");
        assert_eq!(selected_text(2), "2 selected");
    }

    fn account(value: serde_json::Value) -> Account {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_account_is_named_by_its_network_and_its_user() {
        let full = account(json!({"accountID": "wa-1", "network": "WhatsApp",
            "user": {"id": "u", "fullName": "Scott", "username": "scott"}}));
        assert_eq!(account_label(&full), "WhatsApp \u{b7} Scott");
        let bare = account(json!({"accountID": "sig-1", "user": {"id": "u", "username": "sy"}}));
        assert_eq!(account_label(&bare), "sig-1 \u{b7} sy");
        assert_eq!(
            account_label(&account(json!({"accountID": "x", "network": "Signal"}))),
            "Signal \u{b7} "
        );
    }

    #[test]
    fn the_dialog_starts_on_the_first_connected_account() {
        let accounts = [
            account(json!({"accountID": "a", "status": "disconnected"})),
            account(json!({"accountID": "b", "status": "connected"})),
            account(json!({"accountID": "c", "status": "connected"})),
        ];
        assert_eq!(first_account(&accounts).as_deref(), Some("b"));
        assert_eq!(first_account(&accounts[..1]).as_deref(), Some("a"));
        assert_eq!(first_account(&[]), None);
    }

    #[test]
    fn one_contact_makes_a_single_chat_and_more_make_a_named_group() {
        let found = contacts(&json!({"items": [
            {"id": "@ana:x", "fullName": "Ana"},
            {"id": "@bo:x", "username": "bo"},
            {"id": "@cy:x", "fullName": "Cy"},
        ]}));
        let single = request("wa-1", &found[..1]).unwrap();
        assert_eq!(
            (
                single.account_id.as_str(),
                single.chat_type.as_str(),
                single.title
            ),
            ("wa-1", "single", None)
        );
        assert_eq!(single.participant_ids, ["@ana:x"]);
        let group = request("wa-1", &found).unwrap();
        assert_eq!(group.chat_type, "group");
        assert_eq!(group.participant_ids, ["@ana:x", "@bo:x", "@cy:x"]);
        // Members without a full name are not in the title.
        assert_eq!(group.title.as_deref(), Some("Ana, Cy"));
        assert_eq!(group.message_text, None);
        assert!(request("wa-1", &[]).is_none());
        assert!(request("", &found).is_none());
    }

    #[test]
    fn the_new_chats_id_is_read_from_either_name() {
        assert_eq!(created_id(&json!({"id": "!a"})).as_deref(), Some("!a"));
        assert_eq!(created_id(&json!({"chatID": "!b"})).as_deref(), Some("!b"));
        assert_eq!(
            created_id(&json!({"id": "", "chatID": "!c"})).as_deref(),
            Some("!c")
        );
        assert_eq!(created_id(&json!({})), None);
    }
}
