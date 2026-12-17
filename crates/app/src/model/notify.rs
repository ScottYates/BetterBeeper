//! The desktop notification for a message. Whether one is shown and what
//! it says are the core's rules (`notify.js` in the Electron app); this
//! joins them to a frame from Beeper, as `wireNotifications` in `main.js`
//! does.

use bb_core::model::{Chat, Message};
use bb_core::notify::{NotifyInput, notification_body, should_notify};
use bb_core::settings::Settings;
use serde_json::Value;

/// The most a notification says, in UTF-16 units as the Electron app
/// counts them.
pub const BODY_LIMIT: usize = 160;

/// The title for a chat that has none.
pub const NO_TITLE: &str = "Beeper";

/// A notification to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// The chat a click on it opens.
    pub chat_id: String,
    pub title: String,
    pub body: String,
    /// No sound with it.
    pub silent: bool,
}

/// The message a frame is about: the first entry it names as new, or its
/// first entry.
pub fn entry_of(frame: &Value) -> Option<&Value> {
    let entries = frame.get("entries")?.as_array()?;
    // As the Electron app compares them: the entry's id as text against
    // the names as they came, so a name that is a number matches nothing.
    let named = |entry: &&Value| {
        let id = match entry.get("id") {
            Some(Value::String(id)) => id.clone(),
            Some(Value::Number(id)) => id.to_string(),
            _ => return false,
        };
        frame
            .get("ids")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|named| named.as_str() == Some(id.as_str())))
    };
    entries.iter().find(named).or_else(|| entries.first())
}

/// Whether there is no point in asking Beeper about the chat: the
/// notifications are off, or the user is looking at the window and has not
/// asked to be notified anyway.
pub fn skip_early(settings: &Settings, looking: bool) -> bool {
    !settings.notify_enabled || (looking && !settings.notify_when_focused)
}

/// The notification for a message, or nothing when the settings, the chat
/// or the message say there is none. `looking` is whether the window is in
/// front.
pub fn toast(
    chat_id: &str,
    chat: Option<&Chat>,
    entry: &Value,
    settings: &Settings,
    looking: bool,
) -> Option<Toast> {
    let message: Message = serde_json::from_value(entry.clone()).ok()?;
    let allowed = should_notify(NotifyInput {
        prefs: Some(settings),
        window_focused: looking,
        window_visible: looking,
        chat,
        message_is_own: message.is_sender,
    });
    if !allowed {
        return None;
    }
    let title = chat
        .and_then(|chat| chat.title.as_deref())
        .filter(|title| !title.is_empty())
        .unwrap_or(NO_TITLE);
    let body = notification_body(&message, &settings.notify_preview);
    Some(Toast {
        chat_id: chat_id.to_owned(),
        title: title.to_owned(),
        body: bb_core::jsstr::utf16_prefix(&body, BODY_LIMIT).to_owned(),
        silent: !settings.notify_sound,
    })
}

/// What one chat notifies of. The app's own choice per chat, beside
/// Beeper's mute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatMode {
    /// Every message, as the settings say.
    #[default]
    All,
    /// Only messages that name the user.
    Mentions,
    /// Every message, without the sound.
    Quiet,
    /// Nothing.
    Off,
}

/// The setting the modes are kept under: chat id to the mode's word.
pub const MODES_KEY: &str = "chatNotify";

impl ChatMode {
    /// The word the settings keep. Nothing for the usual mode, which is
    /// not kept.
    pub fn word(self) -> Option<&'static str> {
        match self {
            ChatMode::All => None,
            ChatMode::Mentions => Some("mentions"),
            ChatMode::Quiet => Some("quiet"),
            ChatMode::Off => Some("off"),
        }
    }

    /// What the chat's menu says: the mode it is in. A click goes to
    /// the next one.
    pub fn label(self) -> &'static str {
        match self {
            ChatMode::All => "Notify: every message",
            ChatMode::Mentions => "Notify: when I am named",
            ChatMode::Quiet => "Notify: without sound",
            ChatMode::Off => "Notify: never",
        }
    }

    /// The mode a click on the entry goes to.
    pub fn next(self) -> ChatMode {
        match self {
            ChatMode::All => ChatMode::Mentions,
            ChatMode::Mentions => ChatMode::Quiet,
            ChatMode::Quiet => ChatMode::Off,
            ChatMode::Off => ChatMode::All,
        }
    }
}

/// The mode a chat is in. A word that is none of the modes is the usual
/// one.
pub fn mode_of(modes: &serde_json::Map<String, Value>, chat_id: &str) -> ChatMode {
    match modes.get(chat_id).and_then(Value::as_str) {
        Some("mentions") => ChatMode::Mentions,
        Some("quiet") => ChatMode::Quiet,
        Some("off") => ChatMode::Off,
        _ => ChatMode::All,
    }
}

/// The modes with one chat's set.
pub fn with_mode(
    modes: &serde_json::Map<String, Value>,
    chat_id: &str,
    mode: ChatMode,
) -> serde_json::Map<String, Value> {
    let mut modes = modes.clone();
    match mode.word() {
        Some(word) => modes.insert(chat_id.to_owned(), Value::from(word)),
        None => modes.remove(chat_id),
    };
    modes
}

/// Letters written with a mark, by the plain letter each counts as
/// when names are compared.
const PLAIN: &[(char, &str)] = &[
    (
        'a',
        "\u{e0}\u{e1}\u{e2}\u{e3}\u{e4}\u{e5}\u{101}\u{103}\u{105}",
    ),
    ('c', "\u{e7}\u{107}\u{109}\u{10b}\u{10d}"),
    ('d', "\u{10f}\u{111}"),
    (
        'e',
        "\u{e8}\u{e9}\u{ea}\u{eb}\u{113}\u{115}\u{117}\u{119}\u{11b}",
    ),
    ('g', "\u{11d}\u{11f}\u{121}\u{123}"),
    ('h', "\u{125}\u{127}"),
    (
        'i',
        "\u{ec}\u{ed}\u{ee}\u{ef}\u{129}\u{12b}\u{12d}\u{12f}\u{131}",
    ),
    ('j', "\u{135}"),
    ('k', "\u{137}"),
    ('l', "\u{13a}\u{13c}\u{13e}\u{140}\u{142}"),
    ('n', "\u{f1}\u{144}\u{146}\u{148}\u{149}"),
    (
        'o',
        "\u{f2}\u{f3}\u{f4}\u{f5}\u{f6}\u{f8}\u{14d}\u{14f}\u{151}",
    ),
    ('r', "\u{155}\u{157}\u{159}"),
    ('s', "\u{15b}\u{15d}\u{15f}\u{161}"),
    ('t', "\u{163}\u{165}\u{167}"),
    (
        'u',
        "\u{f9}\u{fa}\u{fb}\u{fc}\u{169}\u{16b}\u{16d}\u{16f}\u{171}\u{173}",
    ),
    ('w', "\u{175}"),
    ('y', "\u{fd}\u{ff}\u{177}"),
    ('z', "\u{17a}\u{17c}\u{17e}"),
    ('\u{3b1}', "\u{3ac}"),
    ('\u{3b5}', "\u{3ad}"),
    ('\u{3b7}', "\u{3ae}"),
    ('\u{3b9}', "\u{3af}\u{3ca}\u{390}"),
    ('\u{3bf}', "\u{3cc}"),
    ('\u{3c5}', "\u{3cd}\u{3cb}\u{3b0}"),
    ('\u{3c9}', "\u{3ce}"),
    ('\u{3c3}', "\u{3c2}"),
];

/// A text as names are compared in it: small letters, marks left off
/// whether they are written as part of a letter or after it, and the
/// letters that change with their place or their case made one.
fn folded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            // Marks that follow the letter they belong to.
            '\u{300}'..='\u{36f}' => {}
            '\u{df}' => out.push_str("ss"),
            c if c.is_ascii() => out.push(c),
            c => out.push(
                PLAIN
                    .iter()
                    .find(|(_, marked)| marked.contains(c))
                    .map_or(c, |(plain, _)| *plain),
            ),
        }
    }
    out
}

/// Whether a letter is of a writing that puts no spaces between words:
/// Japanese, Chinese, Korean (whose endings join the name) and Thai.
fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{e00}'..='\u{e7f}'
        | '\u{3040}'..='\u{30ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}'
        | '\u{20000}'..='\u{2a6df}')
}

/// Whether a text names the user. Beeper does not say who a message
/// mentions, so the text is read for the user's names.
///
/// - Case and marks on letters do not count.
/// - A name stands as a word of its own, with or without an @ before
///   it. Inside a longer word, a mail address or a site's address it is
///   no mention.
/// - In writing without spaces the name is found wherever it stands.
/// - Names of fewer than three letters (two in writing without spaces)
///   are not looked for: they would be found too often to mean
///   anything.
pub fn names_me(text: &str, names: &[String]) -> bool {
    let text = folded(text);
    names.iter().any(|name| {
        let name = folded(name.trim().trim_start_matches('@'));
        let joined = name.chars().any(unspaced);
        if name.chars().count() < if joined { 2 } else { 3 } {
            return false;
        }
        if joined {
            return text.contains(&name);
        }
        let word = |c: char| c.is_alphanumeric() || c == '_';
        text.match_indices(&name).any(|(at, found)| {
            let mut before = text[..at].chars().rev();
            let mut after = text[at + found.len()..].chars();
            let (b1, b2) = (before.next(), before.next());
            let (a1, a2) = (after.next(), after.next());
            let joins_before = match b1 {
                Some('.') => b2.is_some_and(word),
                Some(c) => word(c),
                None => false,
            };
            let joins_after = match a1 {
                Some('.') => a2.is_some_and(word),
                Some('@') => a2.is_some_and(word),
                Some(c) => word(c),
                None => false,
            };
            !joins_before && !joins_after
        })
    })
}

/// Words before a name that are not the name: a title is passed over.
const TITLES: [&str; 9] = ["dr", "mr", "mrs", "ms", "miss", "mx", "prof", "sir", "rev"];
/// First words that are part of a family name or no name at all. A full
/// name that starts with one gives no short name.
const SMALL_WORDS: [&str; 18] = [
    "the", "a", "an", "de", "la", "le", "el", "van", "von", "der", "den", "da", "di", "du", "al",
    "bin", "ibn", "st",
];

/// The name a person is called by, from their full name: its first
/// word, after any title. Nothing when the full name is one word or
/// starts with a small word.
fn short_name(full: &str) -> Option<&str> {
    let mut words = full.split_whitespace().peekable();
    let plain = |word: &str| {
        word.trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase()
    };
    while words
        .peek()
        .is_some_and(|word| TITLES.contains(&plain(word).as_str()))
    {
        words.next();
    }
    let first = words.next()?;
    let first = first.trim_matches(|c: char| !c.is_alphanumeric());
    (!first.is_empty() && first != full.trim() && !SMALL_WORDS.contains(&plain(first).as_str()))
        .then_some(first)
}

/// The names the user goes by: the full name, the name they are called
/// by and the user name of each of their accounts.
pub fn my_names(accounts: &[bb_core::model::Account]) -> Vec<String> {
    let mut names = Vec::new();
    for user in accounts.iter().filter_map(|account| account.user.as_ref()) {
        if let Some(full) = user.full_name.as_deref() {
            names.push(full.to_owned());
            names.extend(short_name(full).map(str::to_owned));
        }
        names.extend(user.username.clone());
    }
    names.retain(|name| !name.trim().is_empty());
    names.sort();
    names.dedup();
    names
}

/// `toast`, held to what the chat's own mode allows. `me` is the names
/// the user goes by.
pub fn toast_for(
    chat_id: &str,
    chat: Option<&Chat>,
    entry: &Value,
    settings: &Settings,
    looking: bool,
    me: &[String],
) -> Option<Toast> {
    let mode = mode_of(&settings.chat_notify, chat_id);
    if mode == ChatMode::Off {
        return None;
    }
    let mut toast = toast(chat_id, chat, entry, settings, looking)?;
    match mode {
        ChatMode::Mentions => {
            let text = entry.get("text").and_then(Value::as_str).unwrap_or("");
            // The words alone: a name inside a tag is no mention.
            names_me(&bb_core::rich_text::readable_line(text), me).then_some(toast)
        }
        ChatMode::Quiet => {
            toast.silent = true;
            Some(toast)
        }
        ChatMode::All | ChatMode::Off => Some(toast),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chat(value: Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn settings(change: impl FnOnce(&mut Settings)) -> Settings {
        let mut settings = Settings::default();
        change(&mut settings);
        settings
    }

    #[test]
    fn a_frame_is_about_the_entry_it_names_as_new() {
        let frame = json!({"ids": ["m2"], "entries": [{"id": "m1"}, {"id": "m2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "m2");
        // An entry's id that is a number is read as text.
        let frame = json!({"ids": ["2"], "entries": [{"id": 1}, {"id": 2}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], 2);
        // A name that is a number matches nothing, as in the Electron app.
        let frame = json!({"ids": [2], "entries": [{"id": "1"}, {"id": "2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "1");
        // No names, or none that match: the first entry.
        let frame = json!({"ids": ["zz"], "entries": [{"id": "m1"}, {"id": "m2"}]});
        assert_eq!(entry_of(&frame).unwrap()["id"], "m1");
        assert_eq!(
            entry_of(&json!({"entries": [{"id": "m1"}]})).unwrap()["id"],
            "m1"
        );
        assert!(entry_of(&json!({"entries": []})).is_none());
        assert!(entry_of(&json!({})).is_none());
    }

    #[test]
    fn a_chat_can_notify_of_less_than_everything() {
        let team = chat(json!({"id": "c1", "title": "Team"}));
        let me = vec![
            "Scott Yates".to_owned(),
            "Scott".to_owned(),
            "beernutz".to_owned(),
        ];
        let plain = json!({"id": "m1", "senderName": "Ana", "text": "lunch at noon?"});
        let named = json!({"id": "m2", "senderName": "Ana", "text": "@scott can you look?"});
        let with = |word: &str| {
            settings(|s| {
                s.chat_notify.insert("c1".into(), json!(word));
            })
        };
        let shown = |entry: &Value, settings: &Settings| {
            toast_for("c1", Some(&team), entry, settings, false, &me)
        };
        // The usual mode, and a word that is no mode: everything.
        assert!(shown(&plain, &Settings::default()).is_some());
        assert!(shown(&plain, &with("loud")).is_some());
        // Only when named.
        assert!(shown(&plain, &with("mentions")).is_none());
        assert!(shown(&named, &with("mentions")).is_some());
        // Without the sound.
        let quiet = shown(&plain, &with("quiet")).unwrap();
        assert!(quiet.silent);
        assert!(!shown(&plain, &Settings::default()).unwrap().silent);
        // Never.
        assert!(shown(&named, &with("off")).is_none());
        // Another chat is not touched by this one's mode.
        assert!(toast_for("c2", Some(&team), &plain, &with("off"), false, &me).is_some());
        // The settings still have the last word.
        let off = settings(|s| {
            s.notify_enabled = false;
            s.chat_notify.insert("c1".into(), json!("quiet"));
        });
        assert!(shown(&named, &off).is_none());
    }

    #[test]
    fn a_text_names_the_user_when_a_name_stands_in_it_as_a_word() {
        let me = vec![
            "Scott Yates".to_owned(),
            "Scott".to_owned(),
            "@beernutz".to_owned(),
        ];
        for text in [
            "Scott, are you there?",
            "ask @scott",
            "that was SCOTT YATES",
            "(beernutz)",
            "hey @beernutz!",
        ] {
            assert!(names_me(text, &me), "{text}");
        }
        for text in [
            "",
            "Scotty did it",
            "mascott",
            "a scottish play",
            "beernutz2",
            "nobody",
        ] {
            assert!(!names_me(text, &me), "{text}");
        }
        // Short names are not looked for, and no names find nothing.
        assert!(!names_me("al is here", &["Al".to_owned()]));
        assert!(!names_me("anything", &[]));
    }

    #[test]
    fn a_name_inside_an_address_or_a_longer_name_is_no_mention() {
        let me = vec!["Scott".to_owned()];
        for text in [
            "mail scott@example.com",
            "see scott.yates.dev",
            "from bob.scott today",
            "scott_y said",
        ] {
            assert!(!names_me(text, &me), "{text}");
        }
        // The end of a sentence is still a mention.
        for text in [
            "ask Scott.",
            "Scott. Are you there?",
            "(scott)",
            "scott's turn",
            "@scott:",
        ] {
            assert!(names_me(text, &me), "{text}");
        }
    }

    #[test]
    fn names_are_found_whatever_way_their_letters_are_written() {
        let named = |text: &str, name: &str| names_me(text, &[name.to_owned()]);
        // An accent written as one letter or as two, and none at all.
        assert!(named("hola Jos\u{e9}!", "Jose\u{301}"));
        assert!(named("hola Jose\u{301}!", "Jos\u{e9}"));
        assert!(named("hola jose", "Jos\u{e9}"));
        // Capitals that do not come back the same.
        assert!(named("STRASSE 5", "Stra\u{df}e"));
        assert!(named(
            "\u{39d}\u{399}\u{39a}\u{39f}\u{3a3} \u{3b5}\u{3b4}\u{3ce}",
            "\u{39d}\u{3af}\u{3ba}\u{3bf}\u{3c3}"
        ));
        // Writing without spaces between words: the name is found
        // wherever it stands, and may be two letters.
        assert!(named(
            "\u{592a}\u{90ce}\u{3055}\u{3093}\u{3001}\u{898b}\u{3066}",
            "\u{592a}\u{90ce}"
        ));
        assert!(named(
            "@\u{5c71}\u{7530}\u{592a}\u{90ce}\u{3055}\u{3093}",
            "\u{5c71}\u{7530}\u{592a}\u{90ce}"
        ));
        assert!(!named(
            "\u{82b1}\u{5b50}\u{3055}\u{3093}",
            "\u{592a}\u{90ce}"
        ));
        assert!(!named("\u{592a}", "\u{592a}"));
    }

    #[test]
    fn a_title_or_a_small_word_at_the_front_of_a_name_is_not_taken_for_the_name() {
        let names = |full: &str| {
            let accounts: Vec<bb_core::model::Account> = serde_json::from_value(json!([
                {"accountID": "a", "user": {"id": "1", "fullName": full}},
            ]))
            .unwrap();
            my_names(&accounts)
        };
        assert_eq!(names("The Rock"), ["The Rock"]);
        assert_eq!(names("Dr. Scott Yates"), ["Dr. Scott Yates", "Scott"]);
        assert_eq!(names("mr scott yates"), ["mr scott yates", "scott"]);
        assert_eq!(names("De La Cruz"), ["De La Cruz"]);
        assert_eq!(names("Scott"), ["Scott"]);
        assert!(!names_me("the weather", &names("The Rock")));
        assert!(!names_me("thanks dr. jones", &names("Dr. Scott Yates")));
        assert!(names_me("thanks scott", &names("Dr. Scott Yates")));
    }

    #[test]
    fn the_modes_go_round_and_only_the_unusual_ones_are_kept() {
        let mut mode = ChatMode::All;
        let mut round = Vec::new();
        for _ in 0..4 {
            mode = mode.next();
            round.push(mode);
        }
        assert_eq!(
            round,
            [
                ChatMode::Mentions,
                ChatMode::Quiet,
                ChatMode::Off,
                ChatMode::All
            ]
        );
        let none = serde_json::Map::new();
        let kept = with_mode(&none, "c1", ChatMode::Quiet);
        assert_eq!(Value::Object(kept.clone()), json!({"c1": "quiet"}));
        assert_eq!(mode_of(&kept, "c1"), ChatMode::Quiet);
        assert_eq!(mode_of(&kept, "c2"), ChatMode::All);
        assert!(with_mode(&kept, "c1", ChatMode::All).is_empty());
        assert_eq!(ChatMode::Off.label(), "Notify: never");
    }

    #[test]
    fn the_names_of_the_user_come_from_their_accounts() {
        let accounts: Vec<bb_core::model::Account> = serde_json::from_value(json!([
            {"accountID": "a", "user": {"id": "1", "fullName": "Scott Yates", "username": "beernutz"}},
            {"accountID": "b", "user": {"id": "2", "fullName": "Scott Yates"}},
            {"accountID": "c"},
        ]))
        .unwrap();
        assert_eq!(my_names(&accounts), ["Scott", "Scott Yates", "beernutz"]);
    }

    #[test]
    fn a_message_from_someone_else_gets_a_notification() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "senderName": "Sam", "text": "on my way"});
        let plain = Settings::default();
        assert_eq!(
            toast("c1", Some(&sam), &entry, &plain, false),
            Some(Toast {
                chat_id: "c1".into(),
                title: "Sam".into(),
                body: "Sam: on my way".into(),
                silent: false,
            })
        );
        // The sound setting and the preview setting.
        let quiet = settings(|s| {
            s.notify_sound = false;
            s.notify_preview = "none".into();
        });
        let shown = toast("c1", Some(&sam), &entry, &quiet, false).unwrap();
        assert_eq!((shown.body.as_str(), shown.silent), ("New message", true));
        // A chat without a title, or one Beeper did not give.
        let untitled = chat(json!({"id": "c1", "title": ""}));
        let shown = toast("c1", Some(&untitled), &entry, &plain, false).unwrap();
        assert_eq!(shown.title, "Beeper");
        assert_eq!(
            toast("c1", None, &entry, &plain, false).unwrap().title,
            "Beeper"
        );
    }

    #[test]
    fn the_settings_the_chat_and_the_sender_can_each_say_no() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "senderName": "Sam", "text": "hi"});
        let plain = Settings::default();
        // Looking at the window.
        assert!(toast("c1", Some(&sam), &entry, &plain, true).is_none());
        let anyway = settings(|s| s.notify_when_focused = true);
        assert!(toast("c1", Some(&sam), &entry, &anyway, true).is_some());
        // Turned off.
        let off = settings(|s| s.notify_enabled = false);
        assert!(toast("c1", Some(&sam), &entry, &off, false).is_none());
        // A muted chat.
        let muted = chat(json!({"id": "c1", "title": "Sam", "isMuted": true}));
        assert!(toast("c1", Some(&muted), &entry, &plain, false).is_none());
        let muted_too = settings(|s| s.notify_muted_chats = true);
        assert!(toast("c1", Some(&muted), &entry, &muted_too, false).is_some());
        // The user's own message.
        let own = json!({"id": "m1", "text": "hi", "isSender": true});
        assert!(toast("c1", Some(&sam), &own, &plain, false).is_none());
    }

    #[test]
    fn a_long_message_is_cut_at_160() {
        let sam = chat(json!({"id": "c1", "title": "Sam"}));
        let entry = json!({"id": "m1", "text": "x".repeat(400)});
        let shown = toast("c1", Some(&sam), &entry, &Settings::default(), false).unwrap();
        assert_eq!(shown.body.len(), 160);
        // Counted as the Electron app counts: a character outside the
        // basic plane is two, and one that would be cut in half is left out.
        let wide = format!("{}\u{1F600}!", "x".repeat(159));
        let entry = json!({"id": "m1", "text": wide});
        let shown = toast("c1", Some(&sam), &entry, &Settings::default(), false).unwrap();
        assert_eq!(shown.body, "x".repeat(159));
    }

    #[test]
    fn the_early_check_saves_asking_about_the_chat() {
        let plain = Settings::default();
        assert!(!skip_early(&plain, false));
        assert!(skip_early(&plain, true));
        assert!(!skip_early(
            &settings(|s| s.notify_when_focused = true),
            true
        ));
        assert!(skip_early(&settings(|s| s.notify_enabled = false), false));
    }
}
