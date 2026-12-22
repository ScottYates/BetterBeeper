//! What a thread draws: day separators and message rows. Ported from
//! `thread.js` (`renderAll`, `messageNode`, `collapsedNode`,
//! `messageSummary`, `metaNode`, `reactionsNode`, `attachmentsNode`,
//! `replyQuoteNode`, `chatSubtitle`, `renderableFrom`).

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use bb_core::bridge_placeholder::split_bridge_placeholder;
use bb_core::entities::clip_text;
use bb_core::jsstr::utf16_prefix;
use bb_core::media_kind::{MediaKind, media_kind};
use bb_core::model::{Attachment, Chat, Message, parse_date};
use bb_core::read_receipts::{delivery_text, delivery_time, self_reader_ids};
use bb_core::rich_text::{RichText, render};
use bb_core::send_status::{SendState, send_state};
use bb_core::state::State;
use chrono::{DateTime, FixedOffset};
use serde_json::Value;

use super::format::{day_key, day_label, file_size, full_time, hue_for, initials, message_time};

pub const DELETED_TEXT: &str = "This message was deleted";
pub const MISSING_TEXT: &str = "Attachment could not be downloaded";
pub const EMPTY_TEXT: &str = "No messages here yet.";
pub const UNREAD_LINE: &str = "New messages";
pub const RETRY_LABEL: &str = "Retry";
pub const DISCARD_LABEL: &str = "Delete";
pub const JUMP_TIP: &str = "Go to the newest message";
/// Who wrote a message of the user's own, in text copied with names.
pub const OWN_NAME: &str = "Me";
pub const UNKNOWN_NAME: &str = "Unknown";

/// The count on the button that goes to the newest message.
pub fn unseen_label(count: usize) -> String {
    if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    }
}
pub const EARLIER_TEXT: &str = "Scroll up for earlier messages";
pub const LOADING_TEXT: &str = "Loading messages\u{2026}";
pub const FAILED_TEXT: &str = "Could not load messages. Beeper may still be indexing this chat.";

#[derive(Clone, Debug, PartialEq)]
pub enum ThreadItem {
    Day(String),
    Message(Box<MessageRow>),
}

impl ThreadItem {
    /// What tells this item from any other, for matching one drawing of the
    /// thread with the next.
    pub fn key(&self) -> String {
        match self {
            ThreadItem::Day(label) => format!("day:{label}"),
            ThreadItem::Message(row) => format!("msg:{}", row.id),
        }
    }

    pub fn signature(&self) -> u64 {
        match self {
            ThreadItem::Day(label) => {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                label.hash(&mut hasher);
                hasher.finish()
            }
            ThreadItem::Message(row) => row.signature,
        }
    }
}

/// The message the "New messages" line goes above in a chat that was
/// opened with `unread` messages not read. They are counted back over the
/// messages of others from `newest`, the newest one there was then.
/// `complete` says that no older messages are left to load: with fewer
/// loaded than were unread, the line then goes above the oldest, and
/// until then there is none.
pub fn first_unread(
    items: &[ThreadItem],
    unread: u32,
    newest: Option<&str>,
    complete: bool,
) -> Option<String> {
    if unread == 0 {
        return None;
    }
    let others: Vec<&String> = items
        .iter()
        .rev()
        .filter_map(|item| match item {
            ThreadItem::Message(row) if !row.outgoing => Some(&row.id),
            _ => None,
        })
        .skip_while(|id| Some(id.as_str()) != newest)
        .take(unread as usize)
        .collect();
    (others.len() == unread as usize || complete)
        .then(|| others.last().map(|id| (*id).clone()))
        .flatten()
}

/// How many messages of others stand after the item with key `seen`, the
/// last one that was in view at the end of the chat.
pub fn unseen_after(items: &[ThreadItem], seen: Option<&str>) -> usize {
    let Some(at) = seen.and_then(|seen| items.iter().position(|item| item.key() == seen)) else {
        return 0;
    };
    items[at + 1..]
        .iter()
        .filter(|item| matches!(item, ThreadItem::Message(row) if !row.outgoing))
        .count()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text(RichText),
    /// The sender's words, under a note that an attachment is missing.
    TextWithMissing(RichText),
    Missing,
    Deleted,
    /// A message with nothing to show but its kind, such as `[location]`.
    Kind(String),
    /// Hidden on this device: one line that says what it was.
    Collapsed(String),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentRow {
    pub kind: MediaKind,
    pub name: String,
    pub size: String,
    /// The attachment as Beeper sent it, for asking where its file is.
    pub source: String,
    /// The picture's size in pixels, when Beeper gave one.
    pub pixels: Option<(u32, u32)>,
    pub open: OpenAction,
}

/// What clicking an attachment does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenAction {
    /// Pictures, video and sound open in the system's app for them.
    Launch,
    /// Anything else is shown in its folder. Opening it would run whatever
    /// the file is, and a message is not a trusted source of programs.
    Reveal,
    /// A file that is a picture by its bytes is shown in the app's own
    /// viewer, whatever it is called. The app only reads it. No message
    /// says this of a file: it is found when the file is looked at.
    View,
    /// A file that is a picture by its bytes, of a kind the viewer does
    /// not draw and under a name that is not a picture's, is copied
    /// under a name with this ending, and the copy is launched. Found
    /// when the file is looked at, as `View` is.
    Copy(&'static str),
}

/// What clicking an attachment of this kind and type does.
/// The file endings that are pictures, video or sound.
const MEDIA: [&str; 25] = [
    "png", "jpg", "jpeg", "jfif", "gif", "apng", "webp", "bmp", "heic", "heif", "avif", "tif",
    "tiff", "mp4", "mov", "m4v", "webm", "mkv", "avi", "mp3", "m4a", "ogg", "oga", "opus", "wav",
];

/// A file name's ending, in lower case, read the way Windows reads the
/// name: trailing dots and spaces do not count.
fn ending(name: &str) -> String {
    name.trim_end_matches(['.', ' '])
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn open_action(kind: MediaKind, mime: &str, name: &str) -> OpenAction {
    let mime = mime.to_ascii_lowercase();
    // A name that ends like a program is never launched, whatever the
    // message says its type is.
    let extension = ending(name);
    let media_type = matches!(kind, MediaKind::Image | MediaKind::Video)
        || mime.starts_with("audio/")
        || mime.starts_with("video/")
        || mime.starts_with("image/");
    let media_name = extension.is_empty() || MEDIA.contains(&extension.as_str());
    if media_type && media_name {
        OpenAction::Launch
    } else {
        OpenAction::Reveal
    }
}

/// What a file is, by its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sniffed {
    /// A picture the app's viewer draws: PNG, JPEG, BMP, or a WebP
    /// that does not move.
    Viewable,
    /// A picture the app does not draw in its viewer, with the ending
    /// such a file has. HEIC and AVIF have no decoder here. A GIF and a
    /// WebP that moves would be unpacked without a limit.
    Other(&'static str),
    /// Not known to be a picture.
    Unknown,
}

/// How many of a file's first bytes `sniff` wants.
pub const SNIFFED_BYTES: usize = 32;

/// Says what a file is from its first bytes. With fewer than
/// `SNIFFED_BYTES` of them it says what it still can.
pub fn sniff(head: &[u8]) -> Sniffed {
    if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        return Sniffed::Other("gif");
    }
    if head.len() < 12 {
        return Sniffed::Unknown;
    }
    if head.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        || head.starts_with(&[0xff, 0xd8, 0xff])
        // A BMP says its own length next, and then has four bytes of
        // nothing. "BM" alone could begin any words.
        || (head.starts_with(b"BM") && head[6..10] == [0, 0, 0, 0])
    {
        return Sniffed::Viewable;
    }
    if head.starts_with(b"RIFF") && &head[8..12] == b"WEBP" {
        // The plain kinds hold one picture. The extended kind says in
        // its flags whether it moves.
        let still = match head.get(12..16) {
            Some(b"VP8 " | b"VP8L") => true,
            Some(b"VP8X") => head.get(20).is_some_and(|flags| flags & 0x02 == 0),
            _ => false,
        };
        return if still {
            Sniffed::Viewable
        } else {
            Sniffed::Other("webp")
        };
    }
    if &head[4..8] == b"ftyp" {
        return match &head[8..12] {
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1" => {
                Sniffed::Other("heic")
            }
            b"avif" | b"avis" => Sniffed::Other("avif"),
            _ => Sniffed::Unknown,
        };
    }
    Sniffed::Unknown
}

/// Whether a file that starts with these bytes is a picture the app's
/// viewer draws.
pub fn picture_bytes(head: &[u8]) -> bool {
    sniff(head) == Sniffed::Viewable
}

/// What may be done with the file an attachment turned out to be. The
/// message's name for it is only a claim; the file on disk is what would
/// be launched, so its own name decides. What the file's bytes are comes
/// before that. A picture the viewer draws is shown in the app, which
/// only reads it, so its name does not matter. A picture of another
/// kind goes to the system's app: under its own name when that ends
/// like media, and otherwise as a copy the app names.
pub fn checked_action(action: OpenAction, path: &std::path::Path, sniffed: Sniffed) -> OpenAction {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let media_name = MEDIA.contains(&ending(&name).as_str());
    match sniffed {
        Sniffed::Viewable => OpenAction::View,
        Sniffed::Other(_) if media_name => OpenAction::Launch,
        Sniffed::Other(ending) => OpenAction::Copy(ending),
        Sniffed::Unknown if action == OpenAction::Launch && media_name => OpenAction::Launch,
        Sniffed::Unknown => OpenAction::Reveal,
    }
}

/// The picture endings the viewer can draw.
const VIEWABLE: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff"];

/// Whether a click on this file opens it in the app's own viewer. Other
/// media goes to the system's app for it.
pub fn shown_in_viewer(path: &std::path::Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    VIEWABLE.contains(&ending(&name).as_str())
}

/// The shortest side a picture in a thread is drawn with.
pub const PICTURE_MIN: f32 = 48.0;

/// The size a picture is drawn at: no wider or taller than `max`, never
/// enlarged, in its own proportions. A picture of unknown size gets a
/// 4:3 box.
pub fn picture_box(pixels: Option<(u32, u32)>, max: f32) -> (f32, f32) {
    let (w, h) = match pixels {
        Some((w, h)) if w > 0 && h > 0 => (w as f32, h as f32),
        _ => return (max, (max * 0.75).round()),
    };
    let shrink = (max / w).min(max / h).min(1.0);
    // A sliver is widened to something that can be seen and clicked.
    let side = |length: f32| (length * shrink).round().clamp(PICTURE_MIN.min(max), max);
    (side(w), side(h))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionChip {
    /// The reaction itself, for adding or taking away ours.
    pub key: String,
    pub label: String,
    pub mine: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaBit {
    Edited,
    Status {
        state: SendState,
        label: &'static str,
    },
    Seen {
        text: String,
        title: String,
    },
    /// A bubble of this app's whose send failed: it can be taken away,
    /// and sent again when it has text.
    Failed {
        retry: bool,
    },
    /// The links of the message, by address.
    Links {
        title: String,
        first_url: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyQuote {
    /// The message that is answered. A click on the quote goes to it.
    pub message_id: String,
    pub text: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MessageRow {
    pub id: String,
    pub outgoing: bool,
    /// The first message of a run by one sender, or of a day.
    pub first_of_run: bool,
    /// The sender's name, where the Electron app writes it above the bubble.
    pub author: Option<String>,
    pub initials: String,
    pub hue: u16,
    /// The network the message came by, when it is not the chat's own.
    pub network: Option<bb_core::state::NetworkMeta>,
    pub reply: Option<ReplyQuote>,
    pub body: Body,
    pub attachments: Vec<AttachmentRow>,
    pub time: String,
    pub full_time: String,
    pub reactions: Vec<ReactionChip>,
    pub meta: Vec<MetaBit>,
    /// The user starred it.
    pub starred: bool,
    /// Changes when anything the row draws changes.
    pub signature: u64,
}

pub fn status_label(state: SendState) -> &'static str {
    match state {
        SendState::Pending => "\u{23F3} sending\u{2026}",
        SendState::Sent => "\u{2713}",
        SendState::Failed => "\u{2715} failed",
    }
}

fn is_image(attachment: &Attachment) -> bool {
    attachment.type_.as_deref() == Some("img")
        || attachment
            .mime_type
            .as_deref()
            .is_some_and(|mime| mime.to_ascii_lowercase().starts_with("image/"))
}

fn kind_label(message: &Message) -> Option<String> {
    message
        .type_
        .as_deref()
        .filter(|kind| !kind.is_empty())
        .map(|kind| format!("[{}]", kind.to_lowercase()))
}

fn attachment_name(attachment: &Attachment) -> Option<&str> {
    attachment
        .file_name
        .as_deref()
        .filter(|name| !name.is_empty())
}

/// One line that says what a message is, for a message shown collapsed.
pub fn message_summary(message: &Message) -> String {
    let text = message.text.as_deref().unwrap_or("").trim();
    if !text.is_empty() {
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        return utf16_prefix(&flat, 120).to_owned();
    }
    if let Some(first) = message.attachments.first() {
        if is_image(first) {
            return "Photo".to_owned();
        }
        return attachment_name(first).unwrap_or("Attachment").to_owned();
    }
    kind_label(message).unwrap_or_else(|| "Message".to_owned())
}

/// The line under the chat's name in the thread header.
pub fn subtitle(chat: &Chat) -> String {
    let text = |value: Option<&str>| value.filter(|v| !v.is_empty()).map(str::to_owned);
    let mut parts = vec![
        text(chat.network.as_deref())
            .or_else(|| text(chat.account_id.as_deref()))
            .unwrap_or_else(|| "Beeper".to_owned()),
    ];
    if chat.type_.as_deref() == Some("group") {
        let total = chat
            .participants
            .as_ref()
            .and_then(|p| p.total)
            .filter(|n| *n > 0);
        parts.push(match total {
            Some(total) => format!("{total} members"),
            None => "Group".to_owned(),
        });
    } else if let Some(phone) = chat
        .people()
        .iter()
        .find(|person| !person.is_self)
        .and_then(|person| text(person.phone_number.as_deref()))
    {
        parts.push(phone);
    }
    if chat.is_read_only {
        parts.push("read-only".to_owned());
    }
    if let Some(seconds) = chat.message_expiry_seconds.filter(|s| *s > 0) {
        parts.push(format!("disappearing ({seconds}s)"));
    }
    parts.join(" \u{b7} ")
}

/// The messages a thread shows: not hidden by Beeper, and not deleted on
/// this device.
pub fn renderable<'a>(messages: &'a [Message], state: &State) -> Vec<&'a Message> {
    messages
        .iter()
        .filter(|m| !m.is_hidden && !state.is_message_deleted(&m.id))
        .collect()
}

fn body_of(message: &Message, state: &State) -> Body {
    if state.is_message_hidden(&message.id) {
        return Body::Collapsed(message_summary(message));
    }
    let split = split_bridge_placeholder(message.text.as_deref().unwrap_or(""));
    if !message.is_deleted && !split.text.is_empty() {
        let rich = render(&split.text, None);
        return if split.missing {
            Body::TextWithMissing(rich)
        } else {
            Body::Text(rich)
        };
    }
    if message.is_deleted {
        Body::Deleted
    } else if split.missing {
        Body::Missing
    } else if message.attachments.is_empty() {
        Body::Kind(kind_label(message).unwrap_or_default())
    } else {
        Body::None
    }
}

fn reply_of(message: &Message, by_id: &HashMap<&str, &Message>) -> Option<ReplyQuote> {
    let linked = message
        .linked_message_id
        .as_deref()
        .filter(|id| !id.is_empty())?;
    let original = by_id.get(linked);
    // The quote is one line. A note the bridge left in the text is not the
    // sender's words: it is dropped, or named when it is all there is.
    let text = match original {
        None => "Original message".to_owned(),
        Some(m) => {
            let split = split_bridge_placeholder(m.text.as_deref().unwrap_or(""));
            let words = bb_core::rich_text::readable(&split.text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if !words.is_empty() {
                words
            } else if split.missing {
                MISSING_TEXT.to_owned()
            } else {
                m.type_
                    .as_deref()
                    .filter(|kind| !kind.is_empty())
                    .unwrap_or("Original message")
                    .to_owned()
            }
        }
    };
    let who = original
        .and_then(|m| m.sender_name.as_deref())
        .filter(|name| !name.is_empty());
    let clipped = clip_text(&text, 90);
    Some(ReplyQuote {
        message_id: linked.to_owned(),
        text: match who {
            Some(who) => format!("{who}: {clipped}"),
            None => clipped,
        },
        title: clip_text(&text, 300),
    })
}

/// The reactions of a message, one for each emoji, in the order the
/// emoji first come. Beeper sends one entry for each person; older
/// lists had one for each emoji with a count. The same person giving
/// the same emoji twice in the list is counted once, and so are our
/// own entries, under whichever of our ids they stand.
fn reactions_of(reactions: &[bb_core::model::Reaction], own: &[String]) -> Vec<ReactionChip> {
    /// One emoji's reactions while they are counted.
    struct Counted<'a> {
        key: &'a str,
        shown: Option<&'a str>,
        count: u32,
        mine: bool,
        who: Vec<&'a str>,
    }
    let ours = |id: &str| own.iter().any(|o| o == id);
    let mut chips: Vec<Counted> = Vec::new();
    for reaction in reactions {
        let key = reaction.key().unwrap_or_default();
        let who = reaction
            .participant_id
            .as_deref()
            .filter(|id| !id.is_empty());
        let mine = reaction.is_self.unwrap_or_else(|| {
            who.is_some_and(ours)
                || reaction
                    .user_ids
                    .as_ref()
                    .is_some_and(|ids| ids.iter().any(|id| ours(id)))
        });
        // An entry with no emoji is not one with another like it.
        let found = (!key.is_empty())
            .then(|| chips.iter().position(|chip| chip.key == key))
            .flatten();
        let ix = found.unwrap_or_else(|| {
            chips.push(Counted {
                key,
                shown: reaction.key(),
                count: 0,
                mine: false,
                who: Vec::new(),
            });
            chips.len() - 1
        });
        let chip = &mut chips[ix];
        // An entry for one person. Ours is one person whatever id it
        // carries; an entry that counts several people is added as is.
        let single = reaction.count().is_none() && reaction.user_ids.is_none();
        if single && mine {
            if !chip.mine {
                chip.count += 1;
            }
        } else {
            match who {
                Some(who) if chip.who.contains(&who) => {}
                Some(who) => {
                    chip.who.push(who);
                    chip.count += reaction.count().unwrap_or(1);
                }
                None => chip.count += reaction.count().unwrap_or(1),
            }
        }
        chip.mine |= mine;
    }
    chips
        .into_iter()
        .map(|chip| ReactionChip {
            label: format!("{} {}", chip.shown.unwrap_or("?"), chip.count),
            key: chip.key.to_owned(),
            mine: chip.mine,
        })
        .collect()
}

fn meta_of(message: &Message, chat: &Chat, zone: FixedOffset) -> Vec<MetaBit> {
    let mut bits = Vec::new();
    if message.edited_timestamp.is_some() {
        bits.push(MetaBit::Edited);
    }
    let delivery = message
        .is_sender
        .then(|| delivery_time(message, &self_reader_ids(chat, message)))
        .flatten();
    let sent = message.timestamp.as_ref().map(|ts| ts.as_js_string());
    let receipt = match &delivery {
        Some(when) => delivery_text(Some(when), sent.as_deref(), &zone),
        None => String::new(),
    };
    if message.is_sender {
        let state = send_state(message);
        if receipt.is_empty() || state != SendState::Sent {
            bits.push(MetaBit::Status {
                state,
                label: status_label(state),
            });
        }
        if bb_core::send_status::is_local_failure(message) {
            // Not sent again when it may have gone out: that could show
            // it twice. It can still be taken away.
            bits.push(MetaBit::Failed {
                retry: !bb_core::send_status::may_have_sent(message)
                    && message
                        .text
                        .as_deref()
                        .is_some_and(|text| !text.trim().is_empty()),
            });
        }
    }
    if !receipt.is_empty() {
        let at = delivery.as_deref().and_then(parse_date);
        bits.push(MetaBit::Seen {
            text: receipt,
            title: format!("Read by them at {}", full_time(at, zone)),
        });
    }
    if !message.links.is_empty() {
        let field = |link: &Value, name: &str| {
            link.get(name)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let title = message
            .links
            .iter()
            .map(|link| {
                field(link, "url")
                    .or_else(|| field(link, "title"))
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(", ");
        let first_url = message.links.iter().find_map(|link| field(link, "url"));
        bits.push(MetaBit::Links { title, first_url });
    }
    bits
}

/// The items of a thread, oldest first.
/// The user's own id in a chat: the one on the message's account, or
/// failing that the one the chat marks as the user among its people.
pub fn own_id<'a>(state: &'a State, chat: &'a Chat, account_id: Option<&str>) -> Option<&'a str> {
    account_id
        .and_then(|id| state.self_user_id_for(id))
        .or_else(|| {
            chat.people()
                .iter()
                .find(|person| person.is_self && !person.id.is_empty())
                .map(|person| person.id.as_str())
        })
}

/// Every id known to be the user's in a chat, the surest first: those
/// Beeper was seen to list our reactions under, those the chat marks
/// as the user among its people, and the one on the message's account.
pub fn own_ids(state: &State, chat: &Chat, account_id: Option<&str>) -> Vec<String> {
    let mut ids: Vec<String> = state.learned_own_ids().to_vec();
    let marked = chat
        .people()
        .iter()
        .filter(|person| person.is_self && !person.id.is_empty())
        .map(|person| person.id.clone());
    let account = account_id
        .and_then(|id| state.self_user_id_for(id))
        .map(str::to_owned);
    for id in marked.chain(account) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// An attachment as the thread and the gallery show it.
pub fn attachment_row(a: &Attachment) -> AttachmentRow {
    let side = |name: &str| {
        a.extra
            .get("size")
            .and_then(|size| size.get(name))
            .and_then(Value::as_f64)
            .filter(|n| *n >= 1.0)
            .map(|n| n as u32)
    };
    let kind = media_kind(a);
    let name = attachment_name(a).unwrap_or("Attachment").to_owned();
    AttachmentRow {
        open: open_action(
            kind,
            a.mime_type.as_deref().unwrap_or(""),
            attachment_name(a).unwrap_or(""),
        ),
        kind,
        name,
        size: file_size(a.file_size),
        source: serde_json::to_string(a).unwrap_or_default(),
        pixels: side("width").zip(side("height")),
    }
}

pub fn items(
    chat: &Chat,
    messages: &[Message],
    state: &State,
    now: DateTime<FixedOffset>,
) -> Vec<ThreadItem> {
    let zone = *now.offset();
    let is_single = chat.type_.as_deref() == Some("single");
    let mut by_id: HashMap<&str, &Message> = HashMap::new();
    for message in messages {
        by_id.entry(message.id.as_str()).or_insert(message);
    }

    let chat_network = state.network_name_for(chat.network.as_deref(), chat.account_id.as_deref());
    // Where reactions travel as text messages, those are read: each
    // is shown on the message it quotes, and not as a bubble.
    let as_text = crate::model::sms_reactions::by_text(&chat_network)
        .then(|| crate::model::sms_reactions::folded(messages));
    let mut out = Vec::new();
    let mut last_day = None;
    let mut previous: Option<&Message> = None;
    for message in renderable(messages, state) {
        if as_text
            .as_ref()
            .is_some_and(|folded| folded.hidden.contains(&message.id))
        {
            continue;
        }
        let ts = message.timestamp.as_ref().map(|ts| ts.millis());
        let day = ts.map(|ts| day_key(ts, zone));
        if day != last_day || out.is_empty() {
            if let Some(ts) = ts.filter(|ts| *ts != 0) {
                out.push(ThreadItem::Day(day_label(Some(ts), now)));
            }
            last_day = day;
            previous = None;
        }
        let first_of_run = previous.is_none_or(|p| p.sender_id != message.sender_id);
        let own = own_ids(state, chat, message.account_id.as_deref());
        let sender = message.sender_name.as_deref().filter(|n| !n.is_empty());
        let sender_id = message.sender_id.as_deref().filter(|n| !n.is_empty());
        let author = (!message.is_sender && first_of_run && !is_single)
            .then(|| sender.or(sender_id).unwrap_or("Unknown").to_owned());
        let hidden = state.is_message_hidden(&message.id);
        let mut row = MessageRow {
            id: message.id.clone(),
            outgoing: message.is_sender,
            first_of_run,
            author,
            initials: initials(sender.unwrap_or("?")),
            hue: hue_for(sender_id.or(sender).unwrap_or("?")),
            network: network_of(message, &chat_network, state),
            reply: reply_of(message, &by_id),
            body: body_of(message, state),
            // A collapsed message shows only its one line.
            attachments: if hidden {
                Vec::new()
            } else {
                message.attachments.iter().map(attachment_row).collect()
            },
            time: if hidden {
                String::new()
            } else {
                message_time(ts, zone)
            },
            full_time: if hidden {
                String::new()
            } else {
                full_time(ts, zone)
            },
            reactions: if hidden {
                Vec::new()
            } else {
                match &as_text {
                    Some(folded) => reactions_of(&folded.reactions_of(message), &own),
                    None => reactions_of(&message.reactions, &own),
                }
            },
            meta: if hidden {
                Vec::new()
            } else {
                meta_of(message, chat, zone)
            },
            starred: state.is_starred(&message.id),
            signature: 0,
        };
        row.signature = signature_of(&row);
        out.push(ThreadItem::Message(Box::new(row)));
        previous = Some(message);
    }
    out
}

/// The badge for a message that came by another network than the chat as
/// a whole. In a chat on one network the heading says which already.
fn network_of(
    message: &Message,
    chat_network: &str,
    state: &State,
) -> Option<bb_core::state::NetworkMeta> {
    if message.is_sender {
        return None;
    }
    let account = message.account_id.as_deref();
    let network = state.network_name_for(None, account);
    (!network.is_empty() && network != chat_network).then(|| state.network_meta(None, account))
}

fn signature_of(row: &MessageRow) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    // Every field is drawn, and all of them print, so the printed form
    // covers the row.
    format!("{row:?}").hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Friday 2026-12-11, 18:00 UTC.
    fn now() -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339("2026-12-11T18:00:00Z").unwrap()
    }

    fn msg(value: Value) -> Message {
        serde_json::from_value(value).unwrap()
    }

    fn chat(value: Value) -> Chat {
        serde_json::from_value(value).unwrap()
    }

    fn single() -> Chat {
        chat(
            json!({"id": "d", "type": "single", "participants": {"items": [
            {"id": "@me:x", "isSelf": true}, {"id": "@them:x"}]}}),
        )
    }

    fn only_row(message: Value, state: &State) -> MessageRow {
        let list = [msg(message)];
        match items(&single(), &list, state, now()).pop().unwrap() {
            ThreadItem::Message(row) => *row,
            other => panic!("not a message: {other:?}"),
        }
    }

    #[test]
    fn a_message_from_another_network_than_the_chats_carries_that_networks_badge() {
        let mut state = State::new();
        state.set_accounts(
            serde_json::from_value(json!([
                {"accountID": "sig", "network": "Signal"},
                {"accountID": "wa", "network": "WhatsApp"},
            ]))
            .unwrap(),
        );
        let c = chat(json!({"id": "g", "type": "group", "accountID": "sig"}));
        let list = [
            msg(
                json!({"id": "1", "senderID": "a", "text": "hi", "accountID": "sig",
                "timestamp": "2026-12-10T22:00:00Z"}),
            ),
            msg(
                json!({"id": "2", "senderID": "b", "text": "yo", "accountID": "wa",
                "timestamp": "2026-12-10T22:01:00Z"}),
            ),
            msg(json!({"id": "3", "senderID": "c", "text": "no account",
                "timestamp": "2026-12-10T22:02:00Z"})),
            msg(
                json!({"id": "4", "senderID": "me", "isSender": true, "text": "mine",
                "accountID": "wa", "timestamp": "2026-12-10T22:03:00Z"}),
            ),
        ];
        let badges: Vec<Option<String>> = items(&c, &list, &state, now())
            .into_iter()
            .filter_map(|item| match item {
                ThreadItem::Message(row) => Some(row.network.map(|badge| badge.name)),
                ThreadItem::Day(_) => None,
            })
            .collect();
        // The chat's own network is not said again; a message that names
        // none gets none; the user's own has no picture to put one on.
        assert_eq!(badges, [None, Some("WhatsApp".to_owned()), None, None]);
    }

    #[test]
    fn the_first_unread_message_is_counted_back_over_those_of_others() {
        let c = chat(json!({"id": "g", "type": "group"}));
        let at = |n: u32| format!("2026-12-10T22:{n:02}:00Z");
        let list = [
            msg(json!({"id": "1", "senderID": "a", "text": "one", "timestamp": at(0)})),
            msg(json!({"id": "2", "senderID": "a", "text": "two", "timestamp": at(1)})),
            msg(
                json!({"id": "3", "senderID": "me", "isSender": true, "text": "mine", "timestamp": at(2)}),
            ),
            msg(json!({"id": "4", "senderID": "a", "text": "four", "timestamp": at(3)})),
        ];
        let got = items(&c, &list, &State::new(), now());
        let newest = Some("4");
        assert_eq!(first_unread(&got, 0, newest, true), None);
        assert_eq!(first_unread(&got, 1, newest, true).as_deref(), Some("4"));
        // My own message between them is not one of the unread.
        assert_eq!(first_unread(&got, 2, newest, true).as_deref(), Some("2"));
        // More unread than are loaded. With older messages still to load
        // the first unread one is not here yet. With none, the line goes
        // above the oldest.
        assert_eq!(first_unread(&got, 9, newest, false), None);
        assert_eq!(first_unread(&got, 9, newest, true).as_deref(), Some("1"));
        assert_eq!(first_unread(&[], 3, newest, true), None);
        // Counted back from the newest message there was at the opening,
        // not from one that came later.
        assert_eq!(first_unread(&got, 1, Some("2"), true).as_deref(), Some("2"));
        // That message is gone: nothing can be counted.
        assert_eq!(first_unread(&got, 1, Some("x"), true), None);
    }

    #[test]
    fn the_messages_not_yet_seen_are_those_of_others_after_the_last_seen_one() {
        let c = chat(json!({"id": "g", "type": "group"}));
        let at = |n: u32| format!("2026-12-10T22:{n:02}:00Z");
        let list = [
            msg(json!({"id": "1", "senderID": "a", "text": "one", "timestamp": at(0)})),
            msg(json!({"id": "2", "senderID": "a", "text": "two", "timestamp": at(1)})),
            msg(
                json!({"id": "3", "senderID": "me", "isSender": true, "text": "mine", "timestamp": at(2)}),
            ),
            msg(json!({"id": "4", "senderID": "a", "text": "four", "timestamp": at(3)})),
        ];
        let got = items(&c, &list, &State::new(), now());
        assert_eq!(unseen_after(&got, Some("msg:1")), 2);
        assert_eq!(unseen_after(&got, Some("msg:4")), 0);
        // The last seen one is gone: nothing is counted.
        assert_eq!(unseen_after(&got, Some("msg:x")), 0);
        assert_eq!(unseen_after(&got, None), 0);
    }

    #[test]
    fn days_and_runs_are_marked() {
        let c = chat(json!({"id": "g", "type": "group"}));
        let list = [
            msg(
                json!({"id": "1", "senderID": "a", "senderName": "Ana", "text": "hi", "timestamp": "2026-12-10T22:00:00Z"}),
            ),
            msg(
                json!({"id": "2", "senderID": "a", "senderName": "Ana", "text": "there", "timestamp": "2026-12-10T22:01:00Z"}),
            ),
            msg(
                json!({"id": "3", "senderID": "b", "text": "yo", "timestamp": "2026-12-11T09:00:00Z"}),
            ),
            msg(
                json!({"id": "4", "senderID": "me", "isSender": true, "text": "ok", "timestamp": "2026-12-11T09:01:00Z"}),
            ),
            msg(
                json!({"id": "5", "senderID": "me", "isSender": true, "text": "bye", "timestamp": "2026-12-11T09:02:00Z"}),
            ),
        ];
        let got = items(&c, &list, &State::new(), now());
        let shape: Vec<String> = got
            .iter()
            .map(|i| match i {
                ThreadItem::Day(label) => format!("day:{label}"),
                ThreadItem::Message(m) => format!("{}:{}:{:?}", m.id, m.first_of_run, m.author),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "day:Yesterday",
                "1:true:Some(\"Ana\")",
                "2:false:None",
                "day:Today",
                "3:true:Some(\"b\")",
                "4:true:None",
                "5:false:None",
            ]
        );
    }

    #[test]
    fn a_new_day_starts_a_new_run_for_the_same_sender() {
        let c = chat(json!({"id": "g", "type": "group"}));
        let list = [
            msg(
                json!({"id": "1", "senderID": "a", "senderName": "Ana", "text": "late", "timestamp": "2026-12-10T23:59:00Z"}),
            ),
            msg(
                json!({"id": "2", "senderID": "a", "senderName": "Ana", "text": "early", "timestamp": "2026-12-11T00:01:00Z"}),
            ),
        ];
        let got = items(&c, &list, &State::new(), now());
        let ThreadItem::Message(second) = &got[3] else {
            panic!()
        };
        assert!(second.first_of_run);
        assert_eq!(second.author.as_deref(), Some("Ana"));
    }

    #[test]
    fn a_direct_chat_names_nobody() {
        let row = only_row(
            json!({"id": "1", "senderID": "a", "senderName": "Ana Lee", "text": "hi", "timestamp": "2026-12-11T09:00:00Z"}),
            &State::new(),
        );
        assert_eq!(row.author, None);
        assert_eq!(row.time, "9:00 AM");
        assert_eq!(row.full_time, "Fri, Dec 11, 9:00 AM");
        assert_eq!((row.initials.as_str(), row.hue), ("AL", hue_for("a")));
        assert!(!row.outgoing);
    }

    #[test]
    fn a_sender_with_no_name_is_shown_by_id_or_as_unknown() {
        let c = chat(json!({"id": "g", "type": "group"}));
        let list = [msg(
            json!({"id": "1", "text": "x", "timestamp": "2026-12-11T09:00:00Z"}),
        )];
        let ThreadItem::Message(row) = &items(&c, &list, &State::new(), now())[1] else {
            panic!()
        };
        assert_eq!(row.author.as_deref(), Some("Unknown"));
    }

    #[test]
    fn the_body_follows_the_electron_order() {
        let plain = State::new();
        let body = |m: Value, state: &State| only_row(m, state).body;
        assert!(matches!(
            body(json!({"id": "1", "text": "hello"}), &plain),
            Body::Text(_)
        ));
        assert_eq!(
            body(
                json!({"id": "1", "text": "gone", "isDeleted": true}),
                &plain
            ),
            Body::Deleted
        );
        assert_eq!(
            body(json!({"id": "1", "type": "LOCATION"}), &plain),
            Body::Kind("[location]".into())
        );
        assert_eq!(body(json!({"id": "1"}), &plain), Body::Kind(String::new()));
        assert_eq!(
            body(
                json!({"id": "1", "attachments": [{"id": "a", "fileName": "a.pdf"}]}),
                &plain
            ),
            Body::None
        );
        assert!(matches!(
            body(
                json!({"id": "1", "text": "Failed to download attachment\n\nhere's a deer"}),
                &plain
            ),
            Body::TextWithMissing(_)
        ));
        assert_eq!(
            body(
                json!({"id": "1", "text": "Failed to download attachment\n\n"}),
                &plain
            ),
            Body::Missing
        );
        let mut hidden = State::new();
        hidden.set_message_hidden("1", true);
        assert_eq!(
            body(json!({"id": "1", "text": "  a\n\n b  "}), &hidden),
            Body::Collapsed("a b".into())
        );
    }

    #[test]
    fn messages_deleted_here_or_hidden_by_beeper_are_not_listed() {
        let mut state = State::new();
        state.set_message_deleted("1", true);
        let list = [
            msg(json!({"id": "1", "text": "x", "timestamp": "2026-12-11T09:00:00Z"})),
            msg(
                json!({"id": "2", "text": "y", "isHidden": true, "timestamp": "2026-12-11T09:00:00Z"}),
            ),
        ];
        assert!(items(&single(), &list, &state, now()).is_empty());
    }

    #[test]
    fn summaries() {
        assert_eq!(
            message_summary(&msg(json!({"id": "1", "text": "x".repeat(300)}))).len(),
            120
        );
        assert_eq!(
            message_summary(&msg(
                json!({"id": "1", "attachments": [{"id": "a", "type": "img"}]})
            )),
            "Photo"
        );
        assert_eq!(
            message_summary(&msg(
                json!({"id": "1", "attachments": [{"id": "a", "mimeType": "IMAGE/png"}]})
            )),
            "Photo"
        );
        assert_eq!(
            message_summary(&msg(
                json!({"id": "1", "attachments": [{"id": "a", "fileName": "a.pdf"}]})
            )),
            "a.pdf"
        );
        assert_eq!(
            message_summary(&msg(json!({"id": "1", "attachments": [{"id": "a"}]}))),
            "Attachment"
        );
        assert_eq!(
            message_summary(&msg(json!({"id": "1", "type": "STICKER"}))),
            "[sticker]"
        );
        assert_eq!(message_summary(&msg(json!({"id": "1"}))), "Message");
    }

    #[test]
    fn meta_bits_for_an_outgoing_message() {
        let bits = |m: Value| only_row(m, &State::new()).meta;
        assert_eq!(
            bits(json!({"id": "1", "text": "x", "isSender": true})),
            vec![MetaBit::Status {
                state: SendState::Sent,
                label: "\u{2713}"
            }]
        );
        assert_eq!(
            bits(json!({"id": "local-1", "text": "x", "isSender": true, "sendStatus": "pending"})),
            vec![MetaBit::Status {
                state: SendState::Pending,
                label: "\u{23F3} sending\u{2026}"
            }]
        );
        // A bubble of this app's that failed can be sent again or taken
        // away. One with no text has nothing to send again.
        let failed = MetaBit::Status {
            state: SendState::Failed,
            label: "\u{2715} failed",
        };
        assert_eq!(
            bits(json!({"id": "local-1", "text": "x", "isSender": true, "sendStatus": "failed"})),
            vec![failed.clone(), MetaBit::Failed { retry: true }]
        );
        assert_eq!(
            bits(json!({"id": "local-1", "text": "", "isSender": true, "sendStatus": "failed"})),
            vec![failed.clone(), MetaBit::Failed { retry: false }]
        );
        // A send that got no answer may have gone out: it is not sent again.
        assert_eq!(
            bits(json!({"id": "local-1", "text": "x", "isSender": true,
                "sendStatus": "failed_unsure"})),
            vec![failed.clone(), MetaBit::Failed { retry: false }]
        );
        // A failure Beeper reports on a real message is not this app's
        // bubble: it cannot be taken away here.
        assert_eq!(
            bits(json!({"id": "9", "text": "x", "isSender": true,
                "sendStatus": {"status": "FAIL_RETRIABLE"}})),
            vec![failed]
        );
        assert_eq!(
            bits(json!({"id": "1", "text": "x", "editedTimestamp": "2026-12-11T09:00:00Z"})),
            vec![MetaBit::Edited]
        );
        assert!(bits(json!({"id": "1", "text": "x"})).is_empty());
    }

    #[test]
    fn a_read_receipt_takes_the_place_of_the_sent_tick() {
        let row = only_row(
            json!({"id": "1", "text": "x", "isSender": true, "senderID": "@me:x",
                "timestamp": "2026-12-11T09:00:00Z", "seen": {"@them:x": "2026-12-11T09:05:00Z", "@me:x": "2026-12-11T09:00:01Z"}}),
            &State::new(),
        );
        assert_eq!(
            row.meta,
            vec![MetaBit::Seen {
                text: "\u{2713}\u{2713} 9:05 AM".into(),
                title: "Read by them at Fri, Dec 11, 9:05 AM".into()
            }]
        );
        // Someone else's message never carries a receipt.
        let incoming = only_row(
            json!({"id": "1", "text": "x", "senderID": "@them:x", "seen": {"@me:x": "2026-12-11T09:05:00Z"}}),
            &State::new(),
        );
        assert!(incoming.meta.is_empty());
    }

    #[test]
    fn links_are_listed_by_address() {
        let row = only_row(
            json!({"id": "1", "text": "x", "links": [{"title": "No address"}, {"url": "https://a.example", "title": "A"}]}),
            &State::new(),
        );
        assert_eq!(
            row.meta,
            vec![MetaBit::Links {
                title: "No address, https://a.example".into(),
                first_url: Some("https://a.example".into())
            }]
        );
    }

    #[test]
    fn reactions_as_beeper_sends_them_are_counted_by_emoji() {
        let mut state = State::new();
        state.set_accounts(
            serde_json::from_value(json!([{"accountID": "acc", "user": {"id": "@me:x"}}])).unwrap(),
        );
        // One entry for each person and emoji.
        let row = only_row(
            json!({"id": "1", "accountID": "acc", "text": "x", "reactions": [
                {"id": "@them:x\u{1F44D}", "reactionKey": "\u{1F44D}", "participantID": "@them:x"},
                {"id": "@me:x\u{2764}", "reactionKey": "\u{2764}", "participantID": "@me:x"},
                {"id": "@me:x\u{1F44D}", "reactionKey": "\u{1F44D}", "participantID": "@me:x"},
                {"id": "@her:x\u{1F44D}", "reactionKey": "\u{1F44D}", "participantID": "@her:x"},
                // The same person and emoji twice is one reaction.
                {"id": "dup", "reactionKey": "\u{2764}", "participantID": "@me:x", "isSelf": true},
            ]}),
            &state,
        );
        assert_eq!(
            row.reactions,
            vec![
                ReactionChip {
                    key: "\u{1F44D}".into(),
                    label: "\u{1F44D} 3".into(),
                    mine: true
                },
                ReactionChip {
                    key: "\u{2764}".into(),
                    label: "\u{2764} 1".into(),
                    mine: true
                },
            ]
        );
    }

    #[test]
    fn our_reaction_is_known_by_the_chat_when_the_account_does_not_say_who_we_are() {
        let state = State::new();
        let chat: Chat = serde_json::from_value(json!({"id": "c", "participants": {"items": [
            {"id": "@them:x"}, {"id": "@me:x", "isSelf": true}]}}))
        .unwrap();
        assert_eq!(own_id(&state, &chat, Some("acc")), Some("@me:x"));
        assert_eq!(own_id(&state, &chat, None), Some("@me:x"));
        let nobody: Chat = serde_json::from_value(json!({"id": "c"})).unwrap();
        assert_eq!(own_id(&state, &nobody, Some("acc")), None);
    }

    #[test]
    fn our_own_entries_for_an_emoji_count_as_one_person() {
        let mut state = State::new();
        state.set_accounts(
            serde_json::from_value(json!([{"accountID": "acc", "user": {"id": "@me:x"}}])).unwrap(),
        );
        // Ours as the app added it, and ours again as Beeper lists it,
        // under an id that was learned to be ours.
        assert!(state.learn_own_id("@secret-self:beeper"));
        assert!(!state.learn_own_id("@secret-self:beeper"));
        assert!(!state.learn_own_id(""));
        let row = only_row(
            json!({"id": "1", "accountID": "acc", "text": "x", "reactions": [
                {"reactionKey": "\u{1F44D}", "participantID": "@me:x", "isSelf": true},
                {"reactionKey": "\u{1F44D}", "participantID": "@secret-self:beeper"},
                {"reactionKey": "\u{1F44D}", "participantID": "@them:x"},
            ]}),
            &state,
        );
        assert_eq!(
            row.reactions,
            vec![ReactionChip {
                key: "\u{1F44D}".into(),
                label: "\u{1F44D} 2".into(),
                mine: true
            }]
        );
        let chat: Chat = serde_json::from_value(json!({"id": "c", "participants": {"items": [
            {"id": "@chat-self:x", "isSelf": true}]}}))
        .unwrap();
        assert_eq!(
            own_ids(&state, &chat, Some("acc")),
            ["@secret-self:beeper", "@chat-self:x", "@me:x"]
        );
    }

    #[test]
    fn on_google_voice_a_reaction_sent_as_text_is_a_chip_on_the_message_it_quotes() {
        let state = State::new();
        let list: Vec<Message> = [
            json!({"id": "1", "text": "lunch at noon?", "isSender": true, "senderID": "@me:x"}),
            json!({"id": "2", "text": "\u{2764}\u{FE0F} to \"lunch at noon?\"", "senderID": "@them:x"}),
            json!({"id": "3", "text": "\u{1F44D} to \"something else\"", "senderID": "@them:x"}),
        ]
        .into_iter()
        .map(msg)
        .collect();
        let rows = |network: &str| -> Vec<(String, Vec<String>)> {
            let chat = chat(json!({"id": "d", "type": "single", "network": network,
                "participants": {"items": [{"id": "@me:x", "isSelf": true}, {"id": "@them:x"}]}}));
            items(&chat, &list, &state, now())
                .into_iter()
                .filter_map(|item| match item {
                    ThreadItem::Message(row) => Some((
                        row.id.clone(),
                        row.reactions
                            .iter()
                            .map(|chip| chip.label.clone())
                            .collect(),
                    )),
                    _ => None,
                })
                .collect()
        };
        // The text that carried the reaction is not shown; one that
        // quotes nothing in the chat is.
        assert_eq!(
            rows("Google Voice"),
            [
                ("1".to_owned(), vec!["\u{2764}\u{FE0F} 1".to_owned()]),
                ("3".to_owned(), vec![]),
            ]
        );
        // On another network such a text is a message like any other.
        assert_eq!(rows("Signal").len(), 3);
        assert!(rows("Signal").iter().all(|(_, chips)| chips.is_empty()));
    }

    #[test]
    fn a_starred_message_says_so_in_its_row() {
        let mut state = State::new();
        assert!(!only_row(json!({"id": "1", "text": "x"}), &state).starred);
        assert!(state.set_starred(["1".to_owned()].into()));
        assert!(!state.set_starred(["1".to_owned()].into()));
        let starred = only_row(json!({"id": "1", "text": "x"}), &state);
        assert!(starred.starred);
        assert!(!only_row(json!({"id": "2", "text": "x"}), &state).starred);
        // The star is part of what the row draws.
        let plain = only_row(json!({"id": "1", "text": "x"}), &State::new());
        assert_ne!(plain.signature, starred.signature);
    }

    #[test]
    fn reaction_chips() {
        let mut state = State::new();
        state.set_accounts(
            serde_json::from_value(json!([{"accountID": "acc", "user": {"id": "@me:x"}}])).unwrap(),
        );
        let row = only_row(
            json!({"id": "1", "accountID": "acc", "text": "x", "reactions": [
                {"reactionKey": "\u{1F44D}", "userIDs": ["@me:x", "@them:x"]},
                {"key": "\u{2764}", "count": 5, "isSelf": false, "userIDs": ["@me:x"]},
                {"userIDs": ["@them:x"]},
                {},
            ]}),
            &state,
        );
        assert_eq!(
            row.reactions,
            vec![
                ReactionChip {
                    key: "\u{1F44D}".into(),
                    label: "\u{1F44D} 2".into(),
                    mine: true
                },
                ReactionChip {
                    key: "\u{2764}".into(),
                    label: "\u{2764} 5".into(),
                    mine: false
                },
                ReactionChip {
                    key: String::new(),
                    label: "? 1".into(),
                    mine: false
                },
                ReactionChip {
                    key: String::new(),
                    label: "? 1".into(),
                    mine: false
                },
            ]
        );
    }

    #[test]
    fn a_reply_quotes_the_message_it_answers() {
        let list = [
            msg(
                json!({"id": "1", "senderName": "Ana", "text": "Tom &amp; Jerry at 5?", "timestamp": "2026-12-11T09:00:00Z"}),
            ),
            msg(
                json!({"id": "2", "linkedMessageID": "1", "text": "yes", "timestamp": "2026-12-11T09:01:00Z"}),
            ),
            msg(
                json!({"id": "3", "linkedMessageID": "not-loaded", "text": "what?", "timestamp": "2026-12-11T09:02:00Z"}),
            ),
            msg(json!({"id": "4", "type": "LOCATION", "timestamp": "2026-12-11T09:03:00Z"})),
            msg(
                json!({"id": "5", "linkedMessageID": "4", "text": "where", "timestamp": "2026-12-11T09:04:00Z"}),
            ),
        ];
        let got = items(&single(), &list, &State::new(), now());
        let reply = |ix: usize| match &got[ix] {
            ThreadItem::Message(row) => row.reply.clone(),
            _ => panic!(),
        };
        assert_eq!(reply(1), None);
        assert_eq!(reply(2).unwrap().text, "Ana: Tom & Jerry at 5?");
        assert_eq!(reply(3).unwrap().text, "Original message");
        assert_eq!(reply(2).unwrap().message_id, "1");
        assert_eq!(reply(3).unwrap().message_id, "not-loaded");
        assert_eq!(reply(5).unwrap().text, "LOCATION");
    }

    #[test]
    fn a_reply_quote_is_one_line_without_the_bridge_note() {
        let list = [
            msg(
                json!({"id": "1", "senderName": "Tom", "text": "Failed to download attachment\n\nhere is\n the   map",
                "timestamp": "2026-12-11T09:00:00Z"}),
            ),
            msg(
                json!({"id": "2", "linkedMessageID": "1", "text": "thanks", "timestamp": "2026-12-11T09:01:00Z"}),
            ),
            msg(
                json!({"id": "3", "senderName": "Tom", "text": "Failed to download attachment\n\n", "timestamp": "2026-12-11T09:02:00Z"}),
            ),
            msg(
                json!({"id": "4", "linkedMessageID": "3", "text": "which?", "timestamp": "2026-12-11T09:03:00Z"}),
            ),
        ];
        let got = items(&single(), &list, &State::new(), now());
        let reply = |ix: usize| match &got[ix] {
            ThreadItem::Message(row) => row.reply.clone().unwrap().text,
            _ => panic!(),
        };
        assert_eq!(reply(2), "Tom: here is the map");
        assert_eq!(reply(4), "Tom: Attachment could not be downloaded");
    }

    #[test]
    fn attachments_are_rows_with_a_name_and_a_size() {
        let row = only_row(
            json!({"id": "1", "attachments": [
                {"id": "a", "fileName": "plan.pdf", "fileSize": 1536, "mimeType": "application/pdf"},
                {"id": "b", "type": "img", "mimeType": "image/png"},
            ]}),
            &State::new(),
        );
        let shown: Vec<(MediaKind, &str, &str, OpenAction)> = row
            .attachments
            .iter()
            .map(|a| (a.kind, a.name.as_str(), a.size.as_str(), a.open))
            .collect();
        assert_eq!(
            shown,
            vec![
                (MediaKind::File, "plan.pdf", "1.5 KB", OpenAction::Reveal),
                (MediaKind::Image, "Attachment", "", OpenAction::Launch),
            ]
        );
        assert!(row.attachments[0].source.contains("plan.pdf"));
        assert_eq!(row.attachments[1].pixels, None);
    }

    #[test]
    fn only_pictures_video_and_sound_are_opened_and_never_a_program() {
        assert_eq!(
            open_action(MediaKind::Image, "image/png", "a.png"),
            OpenAction::Launch
        );
        // Windows drops a trailing dot or space, so the name is judged
        // without them.
        assert_eq!(open_action(MediaKind::Image, "", ""), OpenAction::Launch);
        assert_eq!(
            open_action(MediaKind::Image, "image/png", "holiday.exe."),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::Image, "image/png", "holiday.exe . "),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::Image, "image/png", "photo.png."),
            OpenAction::Launch
        );
        assert_eq!(
            open_action(MediaKind::Video, "video/mp4", "clip.MP4"),
            OpenAction::Launch
        );
        assert_eq!(
            open_action(MediaKind::File, "audio/ogg", "voice.ogg"),
            OpenAction::Launch
        );
        assert_eq!(
            open_action(MediaKind::File, "application/pdf", "plan.pdf"),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::File, "", "setup.exe"),
            OpenAction::Reveal
        );
        // A program that says it is a picture is still not launched.
        assert_eq!(
            open_action(MediaKind::Image, "image/png", "holiday.png.exe"),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::Video, "video/mp4", "clip.bat"),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::Image, "image/svg+xml", "drawing.svg"),
            OpenAction::Reveal
        );
        assert_eq!(
            open_action(MediaKind::File, "audio/mpeg", "song.html"),
            OpenAction::Reveal
        );
    }

    #[test]
    fn a_picture_is_known_by_its_first_bytes() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1];
        let webp = *b"RIFF\x24\x00\x00\x00WEBPVP8 ";
        let bmp = *b"BM\x46\x00\x00\x00\x00\x00\x00\x00\x36\x00";
        for head in [&png[..], &jpeg[..], &webp[..], &bmp[..]] {
            assert!(picture_bytes(head), "{head:?}");
        }
        // A GIF is not: the viewer has no limits for one. It is known
        // as a GIF all the same.
        let gif = b"GIF89a\x01\x00\x01\x00\x00\x00";
        assert!(!picture_bytes(gif));
        assert_eq!(sniff(gif), Sniffed::Other("gif"));
        // A WebP that moves is unpacked without a limit too. One that
        // says it does not move is drawn.
        let webp_x = |flags: u8| {
            let mut head = b"RIFF\x24\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00".to_vec();
            head.extend([flags, 0, 0, 0]);
            head
        };
        assert_eq!(sniff(&webp_x(0x10)), Sniffed::Viewable);
        assert_eq!(sniff(&webp_x(0x12)), Sniffed::Other("webp"));
        // Cut off before it says whether it moves: not drawn.
        assert_eq!(sniff(&webp_x(0)[..20]), Sniffed::Other("webp"));
        // Pictures the app cannot draw are known for what they are.
        let boxed = |brand: &[u8; 4]| {
            let mut head = b"\x00\x00\x00\x18ftyp".to_vec();
            head.extend(brand);
            head.extend([0; 8]);
            head
        };
        assert_eq!(sniff(&boxed(b"heic")), Sniffed::Other("heic"));
        assert_eq!(sniff(&boxed(b"mif1")), Sniffed::Other("heic"));
        assert_eq!(sniff(&boxed(b"avif")), Sniffed::Other("avif"));
        // A video in the same wrapping is not a picture.
        assert_eq!(sniff(&boxed(b"isom")), Sniffed::Unknown);
        // A program, a sound file in the same wrapping as WebP, words,
        // and files too short to tell.
        assert!(!picture_bytes(
            b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00"
        ));
        assert!(!picture_bytes(b"RIFF\x24\x00\x00\x00WAVEfmt "));
        assert!(!picture_bytes(b"these are words"));
        assert!(!picture_bytes(b"BM"));
        assert!(!picture_bytes(&png[..4]));
        assert!(!picture_bytes(b""));
    }

    #[test]
    fn a_file_that_is_a_picture_is_viewed_in_the_app_whatever_its_name() {
        use std::path::Path;
        // The app only reads a picture, so the name does not matter: not
        // a missing ending, not an unknown one, not a program's.
        for name in ["/m/3f9a", "/m/photo.jfif", "/m/photo.exe", "/m/photo.png"] {
            for claimed in [OpenAction::Launch, OpenAction::Reveal] {
                assert_eq!(
                    checked_action(claimed, Path::new(name), Sniffed::Viewable),
                    OpenAction::View,
                    "{name}"
                );
            }
        }
        // A picture the app cannot draw goes to the system's app. Under
        // its own name when that ends like a picture's. Otherwise as a
        // copy under a name the app gives it: never under a program's.
        let heic = Sniffed::Other("heic");
        for claimed in [OpenAction::Launch, OpenAction::Reveal] {
            assert_eq!(
                checked_action(claimed, Path::new("/m/photo.heic"), heic),
                OpenAction::Launch
            );
            for name in ["/m/3f9a", "/m/photo.exe", "/m/photo.hei"] {
                assert_eq!(
                    checked_action(claimed, Path::new(name), heic),
                    OpenAction::Copy("heic"),
                    "{name}"
                );
            }
        }
        // Anything else goes by its name, as before.
        let path = Path::new;
        assert_eq!(
            checked_action(OpenAction::Launch, path("/m/clip.mp4"), Sniffed::Unknown),
            OpenAction::Launch
        );
        assert_eq!(
            checked_action(OpenAction::Launch, path("/m/3f9a"), Sniffed::Unknown),
            OpenAction::Reveal
        );
        assert_eq!(
            checked_action(OpenAction::Launch, path("/m/photo.exe"), Sniffed::Unknown),
            OpenAction::Reveal
        );
        assert_eq!(
            checked_action(OpenAction::Reveal, path("/m/clip.mp4"), Sniffed::Unknown),
            OpenAction::Reveal
        );
    }

    #[test]
    fn a_picture_is_fitted_without_being_stretched() {
        assert_eq!(picture_box(Some((1600, 1200)), 320.0), (320.0, 240.0));
        assert_eq!(picture_box(Some((600, 1200)), 320.0), (160.0, 320.0));
        assert_eq!(picture_box(Some((100, 50)), 320.0), (100.0, 50.0));
        assert_eq!(picture_box(None, 320.0), (320.0, 240.0));
        assert_eq!(picture_box(Some((0, 10)), 320.0), (320.0, 240.0));
        assert_eq!(picture_box(Some((10000, 1)), 320.0), (320.0, 48.0));
    }

    #[test]
    fn a_picture_row_carries_its_size_in_pixels() {
        let row = only_row(
            json!({"id": "1", "attachments": [
                {"id": "a", "type": "img", "mimeType": "image/jpeg", "fileName": "p.jpg", "size": {"width": 800, "height": 600}}]}),
            &State::new(),
        );
        assert_eq!(row.attachments[0].pixels, Some((800, 600)));
        assert_eq!(row.attachments[0].open, OpenAction::Launch);
    }

    #[test]
    fn a_change_to_what_a_row_draws_changes_its_signature() {
        let base = json!({"id": "1", "text": "x", "timestamp": "2026-12-11T09:00:00Z"});
        let mut reacted = base.clone();
        reacted["reactions"] = json!([{"key": "+", "count": 1}]);
        let a = only_row(base.clone(), &State::new());
        let b = only_row(reacted, &State::new());
        let again = only_row(base, &State::new());
        assert_ne!(a.signature, b.signature);
        assert_eq!(a.signature, again.signature);
    }

    #[test]
    fn subtitles() {
        assert_eq!(
            subtitle(&chat(
                json!({"id": "g", "type": "group", "network": "Signal", "participants": {"total": 7}})
            )),
            "Signal \u{b7} 7 members"
        );
        assert_eq!(
            subtitle(&chat(
                json!({"id": "g", "type": "group", "accountID": "wa-1"})
            )),
            "wa-1 \u{b7} Group"
        );
        assert_eq!(
            subtitle(&chat(
                json!({"id": "d", "type": "single", "isReadOnly": true, "messageExpirySeconds": 3600,
                "participants": {"items": [{"id": "me", "isSelf": true}, {"id": "x", "phoneNumber": "+1 555 0100"}]}})
            )),
            "Beeper \u{b7} +1 555 0100 \u{b7} read-only \u{b7} disappearing (3600s)"
        );
        assert_eq!(
            subtitle(&chat(json!({"id": "d", "type": "single"}))),
            "Beeper"
        );
    }

    #[test]
    fn the_file_on_disk_decides_whether_it_is_launched() {
        use std::path::Path;
        let launch =
            |path: &str| checked_action(OpenAction::Launch, Path::new(path), Sniffed::Unknown);
        assert_eq!(launch("/m/a.png"), OpenAction::Launch);
        assert_eq!(launch("/m/clip.MP4"), OpenAction::Launch);
        // The message said picture; the file is a program.
        assert_eq!(launch("/m/a.exe"), OpenAction::Reveal);
        assert_eq!(launch("/m/a.png.lnk"), OpenAction::Reveal);
        assert_eq!(launch("/m/a.bat."), OpenAction::Reveal);
        // A file with no ending could be anything.
        assert_eq!(launch("/m/abcdef"), OpenAction::Reveal);
        assert_eq!(
            checked_action(OpenAction::Reveal, Path::new("/m/a.png"), Sniffed::Unknown),
            OpenAction::Reveal
        );
    }

    #[test]
    fn a_sliver_of_a_picture_is_still_big_enough_to_click() {
        let (w, h) = picture_box(Some((10_000, 1)), 320.0);
        assert!(w <= 320.0 && h >= 48.0, "{w}x{h}");
        let (w, h) = picture_box(Some((600, 12_000)), 320.0);
        assert!(h <= 320.0 && w >= 48.0, "{w}x{h}");
        let (w, h) = picture_box(Some((1, 1)), 320.0);
        assert!(w >= 48.0 && h >= 48.0, "{w}x{h}");
        assert_eq!(picture_box(Some((480, 300)), 320.0), (320.0, 200.0));
    }

    #[test]
    fn pictures_the_viewer_can_draw_open_in_it() {
        use std::path::Path;
        for name in [
            "a.png", "b.JPG", "c.jpeg", "d.gif", "e.webp", "f.bmp", "g.tiff", "h.png.",
        ] {
            assert!(
                shown_in_viewer(Path::new("/m").join(name).as_path()),
                "{name}"
            );
        }
        for name in [
            "a.heic",
            "b.avif",
            "c.mp4",
            "d.mp3",
            "e.exe",
            "f",
            "g.png.lnk",
            "h.svg",
        ] {
            assert!(
                !shown_in_viewer(Path::new("/m").join(name).as_path()),
                "{name}"
            );
        }
    }
}
