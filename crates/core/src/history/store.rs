//! The local record of every message this machine has ever seen.
//!
//! Beeper serves a page at a time, clamps that page to 20 messages, and hands
//! back the same page on every visit. Reaching a thousand messages back costs
//! fifty round trips, every time. This store is what makes history local and
//! permanent. Beeper stays the source of truth for what exists; the store
//! only ever learns from it.
//!
//! The file and schema are the Electron app's, version 1, unchanged: the
//! same tables, the same FTS5 index, the same triggers. A message is stored
//! as the JSON Beeper sent, so nothing a newer Beeper adds is lost, and a
//! database written by either app opens in the other.
//!
//! A message Beeper no longer has is not deleted here. It is marked `gone`
//! and left out of every read. A later write of the same message does not
//! bring it back.

use crate::model::{Message, to_millis};
use crate::{Error, Result};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: u32 = 1;

/// How many messages opening a chat reads.
pub const OPEN_PAGE: usize = 200;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS chats (
  chatID         TEXT PRIMARY KEY,
  title          TEXT,
  lastSyncedAt   INTEGER,
  oldestSyncedTs INTEGER,
  complete       INTEGER DEFAULT 0
);

-- Keyed on (chatID, id), not id alone. Beeper message ids are normally
  -- globally unique, but a cache keyed only on id silently loses a message if
  -- that ever stops being true: the second chat's row overwrites the first
  -- chat's, and one of them then renders short. Every read is already scoped
  -- by chatID, so the composite key costs nothing and cannot lose one.
CREATE TABLE IF NOT EXISTS messages (
  id         TEXT NOT NULL,
  chatID     TEXT NOT NULL,
  ts         INTEGER NOT NULL,
  senderID   TEXT,
  senderName TEXT,
  text       TEXT,
  payload    TEXT NOT NULL,
  gone       INTEGER DEFAULT 0,
  PRIMARY KEY (chatID, id)
);

CREATE INDEX IF NOT EXISTS messages_chat_ts ON messages(chatID, ts, id);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(text, content='messages');

-- Triggers, not application code. The same writer that maintains the table
-- maintains the index, so the two cannot drift apart. A search index that has
-- drifted answers plausibly and wrongly rather than failing loudly.
CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts(rowid, text) VALUES (new.rowid, new.text);
END;

CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, text) VALUES('delete', old.rowid, old.text);
END;

CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
  INSERT INTO messages_fts(messages_fts, rowid, text) VALUES('delete', old.rowid, old.text);
  INSERT INTO messages_fts(rowid, text) VALUES (new.rowid, new.text);
END;
"#;

/// The query for an FTS5 match: the text as one quoted phrase, so nothing
/// the user typed is read as FTS syntax. Nothing for an empty query.
pub fn fts_query(raw: &str) -> Option<String> {
    let text = raw.trim();
    (!text.is_empty()).then(|| format!("\"{}\"", text.replace('"', "\"\"")))
}

/// A LIKE pattern that finds the text anywhere, with `%`, `_` and `\` in it
/// matched as themselves.
fn like_pattern(text: &str) -> String {
    let mut out = String::from("%");
    for ch in text.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

/// A stored payload as a message. A payload that is not JSON is shown as
/// text, so a damaged row is visible and not a crash.
fn parse_payload(payload: &str) -> Message {
    serde_json::from_str(payload).unwrap_or_else(|_| Message {
        text: Some(payload.to_owned()),
        ..Message::default()
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A page of messages, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub messages: Vec<Message>,
    /// Older messages are stored behind this page.
    pub has_more: bool,
}

/// The messages around a moment, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Around {
    pub messages: Vec<Message>,
    pub has_before: bool,
    pub has_after: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatStatus {
    /// The sync has walked this chat back to its first message.
    pub complete: bool,
    pub oldest_synced_ts: Option<i64>,
    pub last_synced_at: Option<i64>,
    /// Live messages, not counting the ones marked gone.
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub chat_id: String,
    pub id: String,
    pub text: String,
    pub ts: i64,
    pub sender_id: Option<String>,
    pub sender_name: Option<String>,
    /// Filled by the search across chats, not by the search inside one.
    pub chat_title: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub messages: u64,
    pub chats: u64,
    pub bytes: u64,
}

/// One row of a walk over the whole store.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepRow {
    pub rowid: i64,
    pub chat_id: String,
    pub message: Message,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reconciled {
    pub tombstoned: u64,
    pub written: u64,
}

/// Where a page of the messages with files ended: the next page starts
/// after this message. Several messages can share one time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilesBefore {
    pub ts: i64,
    pub id: String,
    pub chat_id: String,
}

#[derive(Debug)]
pub struct Store {
    db: Mutex<Connection>,
    file: PathBuf,
    recovered_from: Option<PathBuf>,
}

impl Store {
    /// Opens `<data_dir>/history.db`, creating it if need be.
    ///
    /// A file that is not a database is set aside under a new name and a
    /// fresh one is started; `on_recover` is told where the old one went and
    /// why. A database written by a newer schema is refused and left
    /// untouched, and so is one another process holds locked.
    pub fn open(data_dir: &Path, on_recover: impl FnOnce(&Path, &str)) -> Result<Store> {
        std::fs::create_dir_all(data_dir)?;
        let file = data_dir.join("history.db");
        let mut recovered_from = None;

        let probe = |file: &Path| -> rusqlite::Result<Connection> {
            let db = Connection::open(file)?;
            db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
            Ok(db)
        };
        let db = match probe(&file) {
            Ok(db) => db,
            Err(err) if is_corruption(&err) => {
                let aside = PathBuf::from(format!("{}.corrupt-{}", file.display(), now_ms()));
                std::fs::rename(&file, &aside)?;
                on_recover(&aside, &err.to_string());
                recovered_from = Some(aside);
                probe(&file)?
            }
            Err(err) => return Err(err.into()),
        };

        let version: u32 = db.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::other(format!(
                "The message history was written by a newer version of Better Beeper (schema {version}). This version reads schema {SCHEMA_VERSION}."
            )));
        }
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        db.execute_batch(SCHEMA)?;
        if version < SCHEMA_VERSION {
            db.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Store {
            db: Mutex::new(db),
            file,
            recovered_from,
        })
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Where a corrupt database was moved to when this one was opened.
    pub fn recovered_from(&self) -> Option<&Path> {
        self.recovered_from.as_deref()
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Writes messages as Beeper sent them. A message already stored is
    /// updated in place. Returns how many were written.
    ///
    /// `oldest_ts` records how far back the sync has reached for this chat.
    pub fn upsert_messages(
        &self,
        chat_id: &str,
        messages: &[Value],
        oldest_ts: Option<i64>,
    ) -> Result<u64> {
        if chat_id.is_empty() || messages.is_empty() {
            return Ok(0);
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        let mut written = 0;
        {
            let mut put = tx.prepare_cached(
                "INSERT INTO messages (id, chatID, ts, senderID, senderName, text, payload, gone)
                 VALUES (?, ?, ?, ?, ?, ?, ?, 0)
                 ON CONFLICT(chatID, id) DO UPDATE SET
                   ts         = excluded.ts,
                   senderID   = excluded.senderID,
                   senderName = excluded.senderName,
                   text       = excluded.text,
                   payload    = excluded.payload",
            )?;
            for message in messages {
                let id = match message.get("id") {
                    Some(Value::String(id)) if !id.is_empty() => id.clone(),
                    Some(Value::Number(id)) => id.to_string(),
                    _ => continue,
                };
                let text_of = |key: &str| message.get(key).and_then(Value::as_str);
                put.execute(params![
                    id,
                    chat_id,
                    message.get("timestamp").and_then(to_millis).unwrap_or(0),
                    text_of("senderID"),
                    text_of("senderName"),
                    text_of("text").unwrap_or(""),
                    message.to_string(),
                ])?;
                written += 1;
            }
            if let Some(oldest) = oldest_ts {
                tx.execute(
                    "INSERT INTO chats (chatID, oldestSyncedTs) VALUES (?, ?)
                     ON CONFLICT(chatID) DO UPDATE SET
                       oldestSyncedTs = MIN(COALESCE(chats.oldestSyncedTs, excluded.oldestSyncedTs), excluded.oldestSyncedTs)",
                    params![chat_id, oldest],
                )?;
            }
        }
        tx.commit()?;
        Ok(written)
    }

    /// Puts the current names on stored messages, in the column and in the
    /// payload, so the two agree. `names` maps sender ids to names. Returns
    /// how many messages changed.
    pub fn rename_senders(&self, chat_id: &str, names: &HashMap<String, String>) -> Result<u64> {
        let wanted: Vec<(&String, &String)> = names
            .iter()
            .filter(|(id, name)| !id.is_empty() && !name.is_empty())
            .collect();
        if chat_id.is_empty() || wanted.is_empty() {
            return Ok(0);
        }
        let mut db = self.db();
        let tx = db.transaction()?;
        let mut changed = 0;
        {
            let placeholders = vec!["?"; wanted.len()].join(",");
            let mut select = tx.prepare(&format!(
                "SELECT id, senderID, senderName, payload FROM messages
                  WHERE chatID = ? AND gone = 0 AND senderID IN ({placeholders})"
            ))?;
            let args = std::iter::once(chat_id).chain(wanted.iter().map(|(id, _)| id.as_str()));
            let stale: Vec<(String, String, String)> = select
                .query_map(params_from_iter(args), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })?
                .filter_map(|row| row.ok())
                .filter_map(|(id, sender_id, sender_name, payload)| {
                    let name = names.get(sender_id.as_deref()?)?;
                    (sender_name.as_deref() != Some(name)).then(|| (id, name.clone(), payload))
                })
                .collect();
            let mut update = tx.prepare(
                "UPDATE messages SET senderName = ?, payload = ? WHERE chatID = ? AND id = ?",
            )?;
            for (id, name, payload) in stale {
                let payload = match serde_json::from_str::<Value>(&payload) {
                    Ok(Value::Object(mut object)) => {
                        object.insert("senderName".into(), json!(name));
                        Value::Object(object).to_string()
                    }
                    _ => payload,
                };
                update.execute(params![name, payload, chat_id, id])?;
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    }

    fn older_rows(&self, chat_id: &str, before: Option<&str>, take: usize) -> Result<Vec<String>> {
        let db = self.db();
        let rows = match before.filter(|id| !id.is_empty()) {
            Some(before) => db
                .prepare_cached(
                    "SELECT m.payload FROM messages m
                      WHERE m.chatID = ?1 AND m.gone = 0
                        AND ( m.ts < (SELECT ts FROM messages WHERE chatID = ?1 AND id = ?2)
                           OR (m.ts = (SELECT ts FROM messages WHERE chatID = ?1 AND id = ?2) AND m.id < ?2) )
                      ORDER BY m.ts DESC, m.id DESC
                      LIMIT ?3",
                )?
                .query_map(params![chat_id, before, take as i64], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?,
            None => db
                .prepare_cached(
                    "SELECT payload FROM messages
                      WHERE chatID = ? AND gone = 0
                      ORDER BY ts DESC, id DESC
                      LIMIT ?",
                )?
                .query_map(params![chat_id, take as i64], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?,
        };
        Ok(rows)
    }

    /// Up to `limit` messages older than the message with id `before`, or the
    /// newest ones when there is no `before`. Oldest first.
    pub fn page(&self, chat_id: &str, before: Option<&str>, limit: usize) -> Result<Vec<Message>> {
        let rows = self.older_rows(chat_id, before, limit)?;
        Ok(rows
            .iter()
            .rev()
            .map(|payload| parse_payload(payload))
            .collect())
    }

    /// Every stored message of the chat, oldest first.
    pub fn all(&self, chat_id: &str) -> Result<Vec<Message>> {
        let db = self.db();
        let rows = db
            .prepare_cached(
                "SELECT payload FROM messages
                  WHERE chatID = ? AND gone = 0
                  ORDER BY ts ASC, id ASC",
            )?
            .query_map(params![chat_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(rows.iter().map(|payload| parse_payload(payload)).collect())
    }

    /// `page`, with whether anything older is stored behind it. The thread
    /// offers scroll-back from this, not from whether the sync has finished.
    pub fn page_with_more(
        &self,
        chat_id: &str,
        before: Option<&str>,
        limit: usize,
    ) -> Result<Page> {
        let limit = limit.max(1);
        let rows = self.older_rows(chat_id, before, limit + 1)?;
        Ok(Page {
            has_more: rows.len() > limit,
            messages: rows
                .iter()
                .take(limit)
                .rev()
                .map(|p| parse_payload(p))
                .collect(),
        })
    }

    /// The messages around a moment: up to `before` at or before it and up to
    /// `after` after it. This is how a search hit deep in history is opened.
    pub fn around(&self, chat_id: &str, ts: i64, before: usize, after: usize) -> Result<Around> {
        if chat_id.is_empty() {
            return Ok(Around::default());
        }
        let (before, after) = (before.max(1), after.max(1));
        let db = self.db();
        let read = |sql: &str, take: usize| -> Result<Vec<String>> {
            Ok(db
                .prepare_cached(sql)?
                .query_map(params![chat_id, ts, take as i64 + 1], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?)
        };
        let older = read(
            "SELECT payload FROM messages WHERE chatID = ? AND gone = 0 AND ts <= ?
              ORDER BY ts DESC, id DESC LIMIT ?",
            before,
        )?;
        let newer = read(
            "SELECT payload FROM messages WHERE chatID = ? AND gone = 0 AND ts > ?
              ORDER BY ts ASC, id ASC LIMIT ?",
            after,
        )?;
        let messages = older
            .iter()
            .take(before)
            .rev()
            .chain(newer.iter().take(after))
            .map(|payload| parse_payload(payload))
            .collect();
        Ok(Around {
            messages,
            has_before: older.len() > before,
            has_after: newer.len() > after,
        })
    }

    /// The newest `limit` messages, oldest first.
    pub fn newest(&self, chat_id: &str, limit: usize) -> Result<Vec<Message>> {
        self.page(chat_id, None, limit)
    }

    /// Settles a chat after a sync run.
    ///
    /// Only a run that walked the whole chat (`complete`) may conclude that a
    /// stored message Beeper did not hand back is gone. An interrupted run
    /// has seen part of the chat and marks nothing.
    pub fn reconcile(
        &self,
        chat_id: &str,
        seen_ids: &HashSet<String>,
        complete: bool,
        oldest_ts: Option<i64>,
    ) -> Result<Reconciled> {
        let mut tombstoned = 0;
        if complete {
            let mut db = self.db();
            let tx = db.transaction()?;
            {
                let ids: Vec<String> = tx
                    .prepare("SELECT id FROM messages WHERE chatID = ? AND gone = 0")?
                    .query_map([chat_id], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                let mut gone =
                    tx.prepare("UPDATE messages SET gone = 1 WHERE chatID = ? AND id = ?")?;
                for id in ids.iter().filter(|id| !seen_ids.contains(*id)) {
                    gone.execute(params![chat_id, id])?;
                    tombstoned += 1;
                }
            }
            tx.commit()?;
            drop(db);
            self.set_complete(chat_id, oldest_ts)?;
        }
        Ok(Reconciled {
            tombstoned,
            written: seen_ids.len() as u64,
        })
    }

    pub fn set_complete(&self, chat_id: &str, oldest_ts: Option<i64>) -> Result<()> {
        self.db().execute(
            "INSERT INTO chats (chatID, oldestSyncedTs, complete) VALUES (?, ?, 1)
             ON CONFLICT(chatID) DO UPDATE SET
               complete = 1,
               oldestSyncedTs = COALESCE(excluded.oldestSyncedTs, chats.oldestSyncedTs)",
            params![chat_id, oldest_ts],
        )?;
        Ok(())
    }

    /// Records when the chat was last synced; now, when no time is given.
    pub fn set_last_synced(&self, chat_id: &str, ts: Option<i64>) -> Result<()> {
        self.db().execute(
            "INSERT INTO chats (chatID, lastSyncedAt) VALUES (?, ?)
             ON CONFLICT(chatID) DO UPDATE SET lastSyncedAt = excluded.lastSyncedAt",
            params![chat_id, ts.unwrap_or_else(now_ms)],
        )?;
        Ok(())
    }

    pub fn set_title(&self, chat_id: &str, title: Option<&str>) -> Result<()> {
        self.db().execute(
            "INSERT INTO chats (chatID, title) VALUES (?, ?)
             ON CONFLICT(chatID) DO UPDATE SET title = excluded.title",
            params![chat_id, title],
        )?;
        Ok(())
    }

    pub fn chat_title(&self, chat_id: &str) -> Result<Option<String>> {
        if chat_id.is_empty() {
            return Ok(None);
        }
        let title = self
            .db()
            .query_row(
                "SELECT title FROM chats WHERE chatID = ?",
                [chat_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()?;
        Ok(title.flatten())
    }

    pub fn chat_status(&self, chat_id: &str) -> Result<ChatStatus> {
        let db = self.db();
        let row = db
            .query_row(
                "SELECT complete, oldestSyncedTs, lastSyncedAt FROM chats WHERE chatID = ?",
                [chat_id],
                |row| {
                    Ok((
                        row.get::<_, Option<i64>>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                    ))
                },
            )
            .optional()?
            .unwrap_or_default();
        let count: i64 = db.query_row(
            "SELECT count(*) FROM messages WHERE chatID = ? AND gone = 0",
            [chat_id],
            |row| row.get(0),
        )?;
        Ok(ChatStatus {
            complete: row.0.unwrap_or(0) != 0,
            oldest_synced_ts: row.1,
            last_synced_at: row.2,
            count: count as u64,
        })
    }

    pub fn is_complete(&self, chat_id: &str) -> Result<bool> {
        Ok(self.chat_status(chat_id)?.complete)
    }

    /// Rows after `rowid` in insertion order, gone ones included. Walking
    /// the whole store is done a batch at a time through this.
    pub fn after_rowid(&self, rowid: i64, limit: usize) -> Result<Vec<SweepRow>> {
        let db = self.db();
        let rows = db
            .prepare_cached("SELECT rowid, chatID, payload FROM messages WHERE rowid > ? ORDER BY rowid ASC LIMIT ?")?
            .query_map(params![rowid, limit as i64], |row| {
                Ok(SweepRow {
                    rowid: row.get(0)?,
                    chat_id: row.get(1)?,
                    message: parse_payload(&row.get::<_, String>(2)?),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn known_ids(&self, chat_id: &str) -> Result<Vec<String>> {
        let db = self.db();
        let ids = db
            .prepare_cached("SELECT id FROM messages WHERE chatID = ? AND gone = 0")?
            .query_map([chat_id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// How many stored messages of the chat are newer than this one.
    /// Nothing when the message is not stored, or is marked gone.
    pub fn newer_than(&self, chat_id: &str, message_id: &str) -> Result<Option<u64>> {
        let db = self.db();
        let at: Option<i64> = db
            .query_row(
                "SELECT ts FROM messages WHERE chatID = ? AND id = ? AND gone = 0",
                [chat_id, message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(ts) = at else {
            return Ok(None);
        };
        let newer: i64 = db.query_row(
            "SELECT COUNT(*) FROM messages
              WHERE chatID = ?1 AND gone = 0 AND (ts > ?2 OR (ts = ?2 AND id > ?3))",
            rusqlite::params![chat_id, ts, message_id],
            |row| row.get(0),
        )?;
        Ok(Some(newer.max(0) as u64))
    }

    /// The oldest stored message of the chat that is at this moment or
    /// after it. Nothing when every stored one is older.
    pub fn first_at_or_after(&self, chat_id: &str, ts: i64) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT id FROM messages WHERE chatID = ?1 AND gone = 0 AND ts >= ?2
                  ORDER BY ts ASC, id ASC LIMIT 1",
                rusqlite::params![chat_id, ts],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The stored messages that carry files, the newest first, with the
    /// chat each is in: of one chat, or of all. `before` holds the list
    /// to those after a message in that order, for the page after the
    /// one that ended there.
    pub fn with_files(
        &self,
        chat_id: Option<&str>,
        before: Option<&FilesBefore>,
        limit: usize,
    ) -> Result<Vec<(String, Message)>> {
        let db = self.db();
        let (ts, id, chat) = match before {
            Some(b) => (Some(b.ts), Some(b.id.as_str()), Some(b.chat_id.as_str())),
            None => (None, None, None),
        };
        let rows = db
            .prepare_cached(
                "SELECT chatID, payload FROM messages
                  WHERE gone = 0
                    AND (?1 IS NULL OR chatID = ?1)
                    AND (?2 IS NULL OR ts < ?2
                         OR (ts = ?2 AND (id < ?3 OR (id = ?3 AND chatID < ?4))))
                    AND json_array_length(payload, '$.attachments') > 0
                  ORDER BY ts DESC, id DESC, chatID DESC
                  LIMIT ?5",
            )?
            .query_map(params![chat_id, ts, id, chat, limit as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .map(|(chat, payload)| (chat, parse_payload(&payload)))
            .collect())
    }

    /// The short one-line texts we sent most often, in every chat, with
    /// how often: those sent at least `least` times, the most frequent
    /// first and the most recent first among equals. Spaces at the ends
    /// do not tell two texts apart.
    pub fn frequent_own_texts(&self, limit: usize, least: u64) -> Result<Vec<(String, u64)>> {
        let db = self.db();
        let rows = db
            .prepare_cached(
                "SELECT trim(text) AS said, COUNT(*) AS times, MAX(ts) AS last
                   FROM messages
                  WHERE gone = 0
                    AND text IS NOT NULL
                    AND json_extract(payload, '$.isSender') = 1
                    AND length(trim(text)) BETWEEN 2 AND 60
                    AND instr(text, char(10)) = 0
                    AND instr(text, char(13)) = 0
                  GROUP BY said
                 HAVING times >= ?1
                  ORDER BY times DESC, last DESC, said ASC
                  LIMIT ?2",
            )?
            .query_map(rusqlite::params![least as i64, limit as i64], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as u64))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// How many messages of the chat are stored, and the times of the
    /// oldest and the newest. Noughts for a chat with none.
    pub fn span(&self, chat_id: &str) -> Result<(u64, i64, i64)> {
        Ok(self.db().query_row(
            "SELECT COUNT(*), COALESCE(MIN(ts), 0), COALESCE(MAX(ts), 0)
               FROM messages WHERE chatID = ? AND gone = 0",
            [chat_id],
            |row| Ok((row.get::<_, i64>(0)? as u64, row.get(1)?, row.get(2)?)),
        )?)
    }

    /// The id and time of the oldest stored message.
    pub fn oldest_message(&self, chat_id: &str) -> Result<Option<(String, i64)>> {
        Ok(self
            .db()
            .query_row(
                "SELECT id, ts FROM messages WHERE chatID = ? AND gone = 0 ORDER BY ts ASC, id ASC LIMIT 1",
                [chat_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?)
    }

    /// Searches every stored message for the text as a phrase, newest first.
    ///
    /// `chat_ids` limits the search to those chats; an empty list finds
    /// nothing. If the index refuses the query, the text is searched for
    /// literally.
    pub fn search(
        &self,
        raw_query: &str,
        limit: usize,
        chat_ids: Option<&[String]>,
    ) -> Result<Vec<SearchHit>> {
        let Some(phrase) = fts_query(raw_query) else {
            return Ok(Vec::new());
        };
        let wanted: Option<Vec<&str>> = chat_ids.map(|ids| {
            ids.iter()
                .map(String::as_str)
                .filter(|id| !id.is_empty())
                .collect()
        });
        if wanted.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Vec::new());
        }
        let scoped = wanted.unwrap_or_default();
        let scope = if scoped.is_empty() {
            String::new()
        } else {
            format!(" AND m.chatID IN ({})", vec!["?"; scoped.len()].join(","))
        };
        let limit = limit.to_string();
        let db = self.db();
        let run = |sql: String, first: &str| -> rusqlite::Result<Vec<SearchHit>> {
            let args = std::iter::once(first)
                .chain(scoped.iter().copied())
                .chain([limit.as_str()]);
            db.prepare(&sql)?
                .query_map(params_from_iter(args), |row| {
                    Ok(SearchHit {
                        chat_id: row.get(0)?,
                        id: row.get(1)?,
                        text: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        ts: row.get(3)?,
                        sender_id: row.get(4)?,
                        sender_name: row.get(5)?,
                        chat_title: row.get::<_, Option<String>>(6)?.filter(|t| !t.is_empty()),
                    })
                })?
                .collect()
        };
        const COLUMNS: &str = "m.chatID, m.id, m.text, m.ts, m.senderID, m.senderName, c.title";
        let indexed = run(
            format!(
                "SELECT {COLUMNS} FROM messages_fts f
                   JOIN messages m ON m.rowid = f.rowid
                   LEFT JOIN chats c ON c.chatID = m.chatID
                  WHERE messages_fts MATCH ? AND m.gone = 0{scope}
                  ORDER BY m.ts DESC LIMIT CAST(? AS INTEGER)"
            ),
            &phrase,
        );
        let hits = match indexed {
            Ok(hits) => hits,
            Err(_) => run(
                format!(
                    "SELECT {COLUMNS} FROM messages m
                       LEFT JOIN chats c ON c.chatID = m.chatID
                      WHERE m.gone = 0 AND m.text LIKE ?{scope}
                      ORDER BY m.ts DESC LIMIT CAST(? AS INTEGER)"
                ),
                &format!("%{}%", raw_query.replace(['%', '_'], "")),
            )?,
        };
        Ok(hits)
    }

    /// Searches one chat for messages containing every word of the query,
    /// oldest first. A fragment of a word finds the word: "batt" finds
    /// "battery". At most the newest `limit` matches are returned.
    pub fn search_in_chat(
        &self,
        chat_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>> {
        let terms: Vec<String> = query.split_whitespace().map(like_pattern).collect();
        if chat_id.is_empty() || terms.is_empty() {
            return Ok(Vec::new());
        }
        let clause = vec!["text LIKE ? ESCAPE '\\'"; terms.len()].join(" AND ");
        let limit = limit.to_string();
        let args = std::iter::once(chat_id)
            .chain(terms.iter().map(String::as_str))
            .chain([limit.as_str()]);
        let db = self.db();
        let mut hits: Vec<SearchHit> = db
            .prepare(&format!(
                "SELECT chatID, id, text, ts, senderID, senderName FROM messages
                  WHERE chatID = ? AND gone = 0 AND {clause}
                  ORDER BY ts DESC, id DESC LIMIT CAST(? AS INTEGER)"
            ))?
            .query_map(params_from_iter(args), |row| {
                Ok(SearchHit {
                    chat_id: row.get(0)?,
                    id: row.get(1)?,
                    text: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    ts: row.get(3)?,
                    sender_id: row.get(4)?,
                    sender_name: row.get(5)?,
                    chat_title: None,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        hits.reverse();
        Ok(hits)
    }

    pub fn stats(&self) -> Result<Stats> {
        let db = self.db();
        let count =
            |sql: &str| -> rusqlite::Result<i64> { db.query_row(sql, [], |row| row.get(0)) };
        Ok(Stats {
            messages: count("SELECT count(*) FROM messages WHERE gone = 0")? as u64,
            chats: count("SELECT count(*) FROM chats")? as u64,
            bytes: std::fs::metadata(&self.file).map_or(0, |meta| meta.len()),
        })
    }
}

/// Whether opening failed because the file is not a usable database, as
/// opposed to being locked or unreadable.
fn is_corruption(err: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(
        err.sqlite_error_code(),
        Some(NotADatabase | DatabaseCorrupt)
    )
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
