use crate::model::{
    CanvasDoc, ChannelKind, DraftEntry, SlackChannel, SlackMessage, UserProfile, WorkspaceInfo,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Hard per-channel message retention cap in SQLite (newest N messages kept on write).
pub const MAX_MESSAGES_PER_CHANNEL: usize = 200;

/// Current SQLite cache schema version.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Convenience result alias for [`OfflineStore`] operations.
pub type StorageResult<T> = std::result::Result<T, StorageError>;

/// Top-level messages plus thread reply map for a single channel.
pub type ChannelMessages = (Vec<SlackMessage>, HashMap<String, Vec<SlackMessage>>);

/// Errors returned by [`OfflineStore`].
#[derive(Debug)]
pub enum StorageError {
    Sqlite(rusqlite::Error),
    Serde(serde_json::Error),
    Io(std::io::Error),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(err) => write!(f, "sqlite error: {err}"),
            Self::Serde(err) => write!(f, "serialization error: {err}"),
            Self::Io(err) => write!(f, "i/o error: {err}"),
        }
    }
}

impl std::error::Error for StorageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(err) => Some(err),
            Self::Serde(err) => Some(err),
            Self::Io(err) => Some(err),
        }
    }
}

impl From<rusqlite::Error> for StorageError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sqlite(value)
    }
}

impl From<serde_json::Error> for StorageError {
    fn from(value: serde_json::Error) -> Self {
        Self::Serde(value)
    }
}

impl From<std::io::Error> for StorageError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

/// Queued outbound message persisted when sending while offline or retrying transient failures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxItem {
    pub id: i64,
    pub workspace_id: String,
    pub channel_id: String,
    pub text: String,
    pub parent_id: Option<String>,
    pub created_at: i64,
    pub attempts: u32,
}

/// Cold-start snapshot loaded from SQLite before network authentication completes.
#[derive(Debug, Clone)]
pub struct CachedWorkspace {
    pub workspace: Option<WorkspaceInfo>,
    pub users: HashMap<String, UserProfile>,
    pub channels: Vec<SlackChannel>,
    pub drafts: HashMap<String, String>,
    pub draft_entries: Vec<DraftEntry>,
    pub outbox: Vec<OutboxItem>,
}

impl CachedWorkspace {
    pub fn is_empty(&self) -> bool {
        self.workspace.is_none() && self.users.is_empty() && self.channels.is_empty()
    }
}

/// Local SQLite WAL-backed offline cache, draft store, and outbound send queue.
pub struct OfflineStore {
    conn: Connection,
}

impl OfflineStore {
    /// Default macOS Application Support cache database path:
    /// `~/Library/Application Support/fast_slack/cache.db`.
    pub fn default_db_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("fast_slack")
            .join("cache.db")
    }

    /// Open (or create) the cache database at [`Self::default_db_path`].
    pub fn open_default() -> StorageResult<Self> {
        Self::open_at(Self::default_db_path())
    }

    /// Open (or create) the cache database at an explicit filesystem path.
    pub fn open_at(path: impl AsRef<Path>) -> StorageResult<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::init(conn)
    }

    /// Open an isolated in-memory SQLite database (intended for tests).
    pub fn open_in_memory() -> StorageResult<Self> {
        let conn = Connection::open_in_memory()?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> StorageResult<Self> {
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -1024;
             PRAGMA mmap_size = 0;
             PRAGMA temp_store = MEMORY;
             PRAGMA busy_timeout = 5000;",
        )?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    fn migrate(&self) -> StorageResult<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_version (
                version INTEGER PRIMARY KEY NOT NULL,
                applied_at INTEGER NOT NULL
            );",
        )?;

        let current = self.schema_version()?;
        if current < 1 {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS workspaces (
                    workspace_id TEXT PRIMARY KEY NOT NULL,
                    name TEXT NOT NULL,
                    short_name TEXT NOT NULL,
                    domain TEXT NOT NULL,
                    accent_hex INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );

                CREATE TABLE IF NOT EXISTS users (
                    workspace_id TEXT NOT NULL,
                    user_id TEXT NOT NULL,
                    name TEXT NOT NULL,
                    handle TEXT NOT NULL,
                    title TEXT NOT NULL,
                    status_emoji TEXT NOT NULL,
                    status_text TEXT NOT NULL,
                    avatar_color INTEGER NOT NULL,
                    avatar_url TEXT,
                    initials TEXT NOT NULL,
                    online INTEGER NOT NULL DEFAULT 0,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (workspace_id, user_id)
                );

                CREATE TABLE IF NOT EXISTS channels (
                    workspace_id TEXT NOT NULL,
                    channel_id TEXT NOT NULL,
                    cid TEXT NOT NULL,
                    name TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    topic TEXT NOT NULL,
                    starred INTEGER NOT NULL DEFAULT 0,
                    is_member INTEGER NOT NULL DEFAULT 0,
                    has_more_history INTEGER NOT NULL DEFAULT 0,
                    unread_count INTEGER NOT NULL DEFAULT 0,
                    member_ids_json TEXT NOT NULL,
                    canvas_json TEXT NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (workspace_id, channel_id)
                );

                CREATE TABLE IF NOT EXISTS messages (
                    workspace_id TEXT NOT NULL,
                    channel_id TEXT NOT NULL,
                    ts TEXT NOT NULL,
                    ts_micros INTEGER NOT NULL,
                    parent_id TEXT,
                    user_id TEXT NOT NULL,
                    payload_json TEXT NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (workspace_id, channel_id, ts)
                );

                CREATE INDEX IF NOT EXISTS idx_messages_ws_ch_ts
                    ON messages (workspace_id, channel_id, ts);

                CREATE INDEX IF NOT EXISTS idx_messages_ws_ch_order
                    ON messages (workspace_id, channel_id, ts_micros DESC, ts DESC);

                CREATE TABLE IF NOT EXISTS drafts (
                    workspace_id TEXT NOT NULL,
                    channel_id TEXT NOT NULL,
                    text TEXT NOT NULL,
                    updated_at INTEGER NOT NULL,
                    PRIMARY KEY (workspace_id, channel_id)
                );

                CREATE TABLE IF NOT EXISTS outbox (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    workspace_id TEXT NOT NULL,
                    channel_id TEXT NOT NULL,
                    text TEXT NOT NULL,
                    parent_id TEXT,
                    created_at INTEGER NOT NULL,
                    attempts INTEGER NOT NULL DEFAULT 0
                );

                CREATE INDEX IF NOT EXISTS idx_outbox_ws_id
                    ON outbox (workspace_id, id ASC);",
            )?;
            tx.execute(
                "INSERT OR REPLACE INTO schema_version (version, applied_at) VALUES (?1, ?2)",
                params![CURRENT_SCHEMA_VERSION, now_unix_secs()],
            )?;
            tx.commit()?;
        }

        Ok(())
    }

    /// Return the active schema version applied to this database.
    pub fn schema_version(&self) -> StorageResult<u32> {
        let ver: u32 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |row| row.get(0),
        )?;
        Ok(ver)
    }

    /// Return the active SQLite journal mode (e.g. `"wal"` for file-backed databases).
    pub fn journal_mode(&self) -> StorageResult<String> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode)
    }

    /// Persist or update workspace metadata.
    pub fn save_workspace(&self, workspace: &WorkspaceInfo) -> StorageResult<()> {
        self.conn.execute(
            "INSERT INTO workspaces (workspace_id, name, short_name, domain, accent_hex, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(workspace_id) DO UPDATE SET
                 name = excluded.name,
                 short_name = excluded.short_name,
                 domain = excluded.domain,
                 accent_hex = excluded.accent_hex,
                 updated_at = excluded.updated_at",
            params![
                workspace.id,
                workspace.name,
                workspace.short_name,
                workspace.domain,
                i64::from(workspace.accent_hex),
                now_unix_secs(),
            ],
        )?;
        Ok(())
    }

    /// List all cached workspaces ordered by most recently updated first.
    pub fn list_workspaces(&self) -> StorageResult<Vec<WorkspaceInfo>> {
        let mut stmt = self.conn.prepare(
            "SELECT workspace_id, name, short_name, domain, accent_hex
             FROM workspaces
             ORDER BY updated_at DESC, workspace_id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let accent: i64 = row.get(4)?;
            Ok(WorkspaceInfo {
                id: row.get(0)?,
                name: row.get(1)?,
                short_name: row.get(2)?,
                domain: row.get(3)?,
                accent_hex: accent.max(0) as u32,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Batch upsert user profiles for a workspace.
    pub fn upsert_users<'a>(
        &self,
        workspace_id: &str,
        users: impl IntoIterator<Item = &'a UserProfile>,
    ) -> StorageResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let now = now_unix_secs();
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO users (
                    workspace_id, user_id, name, handle, title, status_emoji, status_text,
                    avatar_color, avatar_url, initials, online, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(workspace_id, user_id) DO UPDATE SET
                     name = excluded.name,
                     handle = excluded.handle,
                     title = excluded.title,
                     status_emoji = excluded.status_emoji,
                     status_text = excluded.status_text,
                     avatar_color = excluded.avatar_color,
                     avatar_url = excluded.avatar_url,
                     initials = excluded.initials,
                     online = excluded.online,
                     updated_at = excluded.updated_at",
            )?;
            for user in users {
                stmt.execute(params![
                    workspace_id,
                    user.id,
                    user.name,
                    user.handle,
                    user.title,
                    user.status_emoji,
                    user.status_text,
                    i64::from(user.avatar_color),
                    user.avatar_url,
                    user.initials,
                    i64::from(user.online),
                    now,
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    /// Batch upsert channels for a workspace.
    ///
    /// Any embedded `messages` or `threads` on a channel are also persisted and pruned to
    /// [`MAX_MESSAGES_PER_CHANNEL`]; channels with empty `messages`/`threads` preserve their
    /// previously cached messages in SQLite.
    pub fn upsert_channels<'a>(
        &self,
        workspace_id: &str,
        channels: impl IntoIterator<Item = &'a SlackChannel>,
    ) -> StorageResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let now = now_unix_secs();
        let mut count = 0usize;
        {
            let mut ch_stmt = tx.prepare_cached(
                "INSERT INTO channels (
                    workspace_id, channel_id, cid, name, kind, topic, starred, is_member,
                    has_more_history, unread_count, member_ids_json, canvas_json, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(workspace_id, channel_id) DO UPDATE SET
                     cid = excluded.cid,
                     name = excluded.name,
                     kind = excluded.kind,
                     topic = excluded.topic,
                     starred = excluded.starred,
                     is_member = excluded.is_member,
                     has_more_history = excluded.has_more_history,
                     unread_count = excluded.unread_count,
                     member_ids_json = excluded.member_ids_json,
                     canvas_json = excluded.canvas_json,
                     updated_at = excluded.updated_at",
            )?;
            let mut msg_stmt = tx.prepare_cached(
                "INSERT INTO messages (
                    workspace_id, channel_id, ts, ts_micros, parent_id, user_id, payload_json, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(workspace_id, channel_id, ts) DO UPDATE SET
                     ts_micros = excluded.ts_micros,
                     parent_id = excluded.parent_id,
                     user_id = excluded.user_id,
                     payload_json = excluded.payload_json,
                     updated_at = excluded.updated_at",
            )?;

            for ch in channels {
                let member_ids_json = serde_json::to_string(&ch.member_ids)?;
                let canvas_json = serde_json::to_string(&ch.canvas)?;
                ch_stmt.execute(params![
                    workspace_id,
                    ch.id,
                    ch.cid,
                    ch.name,
                    channel_kind_to_str(ch.kind),
                    ch.topic,
                    i64::from(ch.starred),
                    i64::from(ch.is_member),
                    i64::from(ch.has_more_history),
                    i64::from(ch.unread_count),
                    member_ids_json,
                    canvas_json,
                    now,
                ])?;

                let mut wrote_messages = false;
                for msg in &ch.messages {
                    let payload_json = serde_json::to_string(msg)?;
                    msg_stmt.execute(params![
                        workspace_id,
                        ch.id,
                        msg.id,
                        parse_slack_ts_micros(&msg.id),
                        msg.parent_id,
                        msg.user_id,
                        payload_json,
                        now,
                    ])?;
                    wrote_messages = true;
                }
                for replies in ch.threads.values() {
                    for msg in replies {
                        let payload_json = serde_json::to_string(msg)?;
                        msg_stmt.execute(params![
                            workspace_id,
                            ch.id,
                            msg.id,
                            parse_slack_ts_micros(&msg.id),
                            msg.parent_id,
                            msg.user_id,
                            payload_json,
                            now,
                        ])?;
                        wrote_messages = true;
                    }
                }
                if wrote_messages {
                    prune_channel_messages_tx(&tx, workspace_id, &ch.id, MAX_MESSAGES_PER_CHANNEL)?;
                }
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    /// Upsert messages for a channel and auto-prune to the newest [`MAX_MESSAGES_PER_CHANNEL`].
    pub fn upsert_messages<'a>(
        &self,
        workspace_id: &str,
        channel_id: &str,
        messages: impl IntoIterator<Item = &'a SlackMessage>,
    ) -> StorageResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let now = now_unix_secs();
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO messages (
                    workspace_id, channel_id, ts, ts_micros, parent_id, user_id, payload_json, updated_at
                 )
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(workspace_id, channel_id, ts) DO UPDATE SET
                     ts_micros = excluded.ts_micros,
                     parent_id = excluded.parent_id,
                     user_id = excluded.user_id,
                     payload_json = excluded.payload_json,
                     updated_at = excluded.updated_at",
            )?;
            for msg in messages {
                let payload_json = serde_json::to_string(msg)?;
                stmt.execute(params![
                    workspace_id,
                    channel_id,
                    msg.id,
                    parse_slack_ts_micros(&msg.id),
                    msg.parent_id,
                    msg.user_id,
                    payload_json,
                    now,
                ])?;
                count += 1;
            }
        }
        if count > 0 {
            prune_channel_messages_tx(&tx, workspace_id, channel_id, MAX_MESSAGES_PER_CHANNEL)?;
        }
        tx.commit()?;
        Ok(count)
    }

    /// Upsert a single message (e.g. from Socket Mode) and enforce the 200-message cap.
    pub fn upsert_message(
        &self,
        workspace_id: &str,
        channel_id: &str,
        message: &SlackMessage,
    ) -> StorageResult<()> {
        let _ = self.upsert_messages(workspace_id, channel_id, std::iter::once(message))?;
        Ok(())
    }

    /// Delete a single cached message by `(workspace_id, channel_id, message_id)`.
    pub fn delete_message(
        &self,
        workspace_id: &str,
        channel_id: &str,
        message_id: &str,
    ) -> StorageResult<bool> {
        let deleted = self.conn.execute(
            "DELETE FROM messages WHERE workspace_id = ?1 AND channel_id = ?2 AND ts = ?3",
            params![workspace_id, channel_id, message_id],
        )?;
        Ok(deleted > 0)
    }

    /// Explicitly prune a channel's cached messages to at most `keep_limit` newest rows.
    pub fn prune_channel_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
        keep_limit: usize,
    ) -> StorageResult<usize> {
        let tx = self.conn.unchecked_transaction()?;
        let removed = prune_channel_messages_tx(&tx, workspace_id, channel_id, keep_limit)?;
        tx.commit()?;
        Ok(removed)
    }

    /// Load top-level messages and thread replies for a single channel, oldest first.
    pub fn load_channel_messages(
        &self,
        workspace_id: &str,
        channel_id: &str,
    ) -> StorageResult<ChannelMessages> {
        let mut stmt = self.conn.prepare(
            "SELECT payload_json
             FROM messages
             WHERE workspace_id = ?1 AND channel_id = ?2
             ORDER BY ts_micros ASC, ts ASC",
        )?;
        let rows = stmt.query_map(params![workspace_id, channel_id], |row| {
            row.get::<_, String>(0)
        })?;

        let mut top_level = Vec::new();
        let mut threads: HashMap<String, Vec<SlackMessage>> = HashMap::new();
        for row in rows {
            let json = row?;
            let msg: SlackMessage = serde_json::from_str(&json)?;
            if let Some(parent_id) = &msg.parent_id {
                threads.entry(parent_id.clone()).or_default().push(msg);
            } else {
                top_level.push(msg);
            }
        }
        Ok((top_level, threads))
    }

    /// Save or update a channel composer draft. Empty text removes the draft.
    pub fn save_draft(
        &self,
        workspace_id: &str,
        channel_id: &str,
        text: &str,
    ) -> StorageResult<()> {
        if text.is_empty() {
            let _ = self.delete_draft(workspace_id, channel_id)?;
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO drafts (workspace_id, channel_id, text, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(workspace_id, channel_id) DO UPDATE SET
                 text = excluded.text,
                 updated_at = excluded.updated_at",
            params![workspace_id, channel_id, text, now_unix_secs()],
        )?;
        Ok(())
    }

    /// Delete a saved composer draft for `(workspace_id, channel_id)`.
    pub fn delete_draft(&self, workspace_id: &str, channel_id: &str) -> StorageResult<bool> {
        let deleted = self.conn.execute(
            "DELETE FROM drafts WHERE workspace_id = ?1 AND channel_id = ?2",
            params![workspace_id, channel_id],
        )?;
        Ok(deleted > 0)
    }

    /// Load all draft entries for a workspace ordered by most recently updated first.
    pub fn load_draft_entries(&self, workspace_id: &str) -> StorageResult<Vec<DraftEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT workspace_id, channel_id, text, updated_at
             FROM drafts
             WHERE workspace_id = ?1
             ORDER BY updated_at DESC, channel_id ASC",
        )?;
        let rows = stmt.query_map(params![workspace_id], |row| {
            Ok(DraftEntry {
                workspace_id: row.get(0)?,
                channel_id: row.get(1)?,
                text: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Enqueue an outbound message to be flushed when connectivity resumes.
    pub fn enqueue_outbox(
        &self,
        workspace_id: &str,
        channel_id: &str,
        text: &str,
        parent_id: Option<&str>,
    ) -> StorageResult<OutboxItem> {
        let created_at = now_unix_secs();
        self.conn.execute(
            "INSERT INTO outbox (workspace_id, channel_id, text, parent_id, created_at, attempts)
             VALUES (?1, ?2, ?3, ?4, ?5, 0)",
            params![workspace_id, channel_id, text, parent_id, created_at],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(OutboxItem {
            id,
            workspace_id: workspace_id.to_string(),
            channel_id: channel_id.to_string(),
            text: text.to_string(),
            parent_id: parent_id.map(str::to_string),
            created_at,
            attempts: 0,
        })
    }

    /// Load pending outbox items for a workspace in strict FIFO insertion order.
    pub fn pending_outbox(&self, workspace_id: &str) -> StorageResult<Vec<OutboxItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, channel_id, text, parent_id, created_at, attempts
             FROM outbox
             WHERE workspace_id = ?1
             ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![workspace_id], |row| {
            let attempts: i64 = row.get(6)?;
            Ok(OutboxItem {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                channel_id: row.get(2)?,
                text: row.get(3)?,
                parent_id: row.get(4)?,
                created_at: row.get(5)?,
                attempts: attempts.max(0) as u32,
            })
        })?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Count pending outbox items for a workspace.
    pub fn outbox_count(&self, workspace_id: &str) -> StorageResult<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM outbox WHERE workspace_id = ?1",
            params![workspace_id],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Remove a successfully sent outbox item by its id.
    pub fn mark_outbox_sent(&self, id: i64) -> StorageResult<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }

    /// Delete an outbox item by id (cancelled or permanently failed).
    pub fn delete_outbox_item(&self, id: i64) -> StorageResult<bool> {
        self.mark_outbox_sent(id)
    }

    /// Increment the delivery attempt counter for an outbox item and return the updated count.
    pub fn increment_outbox_attempt(&self, id: i64) -> StorageResult<u32> {
        let updated = self.conn.execute(
            "UPDATE outbox SET attempts = attempts + 1 WHERE id = ?1",
            params![id],
        )?;
        if updated == 0 {
            return Ok(0);
        }
        let attempts: i64 = self.conn.query_row(
            "SELECT attempts FROM outbox WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;
        Ok(attempts.max(0) as u32)
    }

    /// Fast cold-start read hydrating workspace info, users, channels + recent messages,
    /// drafts, and pending outbox items in a minimal set of indexed queries.
    pub fn load_cached_workspace(&self, workspace_id: &str) -> StorageResult<CachedWorkspace> {
        let workspace = self
            .conn
            .query_row(
                "SELECT workspace_id, name, short_name, domain, accent_hex
                 FROM workspaces
                 WHERE workspace_id = ?1",
                params![workspace_id],
                |row| {
                    let accent: i64 = row.get(4)?;
                    Ok(WorkspaceInfo {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        short_name: row.get(2)?,
                        domain: row.get(3)?,
                        accent_hex: accent.max(0) as u32,
                    })
                },
            )
            .optional()?;

        let mut users = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT user_id, name, handle, title, status_emoji, status_text,
                        avatar_color, avatar_url, initials, online
                 FROM users
                 WHERE workspace_id = ?1",
            )?;
            let rows = stmt.query_map(params![workspace_id], |row| {
                let avatar_color: i64 = row.get(6)?;
                let online: i64 = row.get(9)?;
                Ok(UserProfile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    handle: row.get(2)?,
                    title: row.get(3)?,
                    status_emoji: row.get(4)?,
                    status_text: row.get(5)?,
                    avatar_color: avatar_color.max(0) as u32,
                    avatar_url: row.get(7)?,
                    initials: row.get(8)?,
                    online: online != 0,
                })
            })?;
            for row in rows {
                let user = row?;
                users.insert(user.id.clone(), user);
            }
        }

        // Load all cached messages for the workspace in one pass instead of N+1 per channel.
        type ChannelMsgBuckets = (Vec<SlackMessage>, HashMap<String, Vec<SlackMessage>>);
        let mut messages_by_channel: HashMap<String, ChannelMsgBuckets> = HashMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT channel_id, payload_json
                 FROM messages
                 WHERE workspace_id = ?1
                 ORDER BY channel_id ASC, ts_micros ASC, ts ASC",
            )?;
            let rows = stmt.query_map(params![workspace_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (channel_id, payload_json) = row?;
                let msg: SlackMessage = serde_json::from_str(&payload_json)?;
                let entry = messages_by_channel.entry(channel_id).or_default();
                if let Some(parent_id) = &msg.parent_id {
                    entry.1.entry(parent_id.clone()).or_default().push(msg);
                } else {
                    entry.0.push(msg);
                }
            }
        }

        let mut channels = Vec::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT channel_id, cid, name, kind, topic, starred, is_member,
                        has_more_history, unread_count, member_ids_json, canvas_json
                 FROM channels
                 WHERE workspace_id = ?1
                 ORDER BY name COLLATE NOCASE ASC, channel_id ASC",
            )?;
            let rows = stmt.query_map(params![workspace_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                    row.get::<_, i64>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, String>(10)?,
                ))
            })?;
            for row in rows {
                let (
                    id,
                    cid,
                    name,
                    kind_str,
                    topic,
                    starred,
                    is_member,
                    has_more_history,
                    unread_count,
                    member_ids_json,
                    canvas_json,
                ) = row?;
                let member_ids: Vec<String> = serde_json::from_str(&member_ids_json)?;
                let canvas: CanvasDoc = serde_json::from_str(&canvas_json)
                    .unwrap_or_else(|_| CanvasDoc::default_for(&name));
                let (messages, threads) = messages_by_channel.remove(&id).unwrap_or_default();
                channels.push(SlackChannel {
                    id,
                    cid,
                    name,
                    kind: channel_kind_from_str(&kind_str),
                    workspace_id: workspace_id.to_string(),
                    topic,
                    starred: starred != 0,
                    is_member: is_member != 0,
                    has_more_history: has_more_history != 0,
                    unread_count: unread_count.max(0) as u32,
                    last_read_ts: None,
                    member_count: member_ids.len() as u32,
                    member_ids,
                    messages,
                    threads,
                    canvas,
                });
            }
        }

        let draft_entries = self.load_draft_entries(workspace_id)?;
        let drafts = draft_entries
            .iter()
            .map(|d| (d.channel_id.clone(), d.text.clone()))
            .collect();
        let outbox = self.pending_outbox(workspace_id)?;

        Ok(CachedWorkspace {
            workspace,
            users,
            channels,
            drafts,
            draft_entries,
            outbox,
        })
    }
}

fn prune_channel_messages_tx(
    tx: &rusqlite::Transaction<'_>,
    workspace_id: &str,
    channel_id: &str,
    keep_limit: usize,
) -> StorageResult<usize> {
    let deleted = tx.execute(
        "DELETE FROM messages
         WHERE workspace_id = ?1
           AND channel_id = ?2
           AND rowid NOT IN (
               SELECT rowid FROM messages
               WHERE workspace_id = ?1 AND channel_id = ?2
               ORDER BY ts_micros DESC, ts DESC
               LIMIT ?3
           )",
        params![workspace_id, channel_id, keep_limit as i64],
    )?;
    Ok(deleted)
}

fn channel_kind_to_str(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Public => "public",
        ChannelKind::Private => "private",
        ChannelKind::Dm => "dm",
    }
}

fn channel_kind_from_str(raw: &str) -> ChannelKind {
    match raw {
        "private" => ChannelKind::Private,
        "dm" => ChannelKind::Dm,
        _ => ChannelKind::Public,
    }
}

/// Convert a Slack timestamp like `"1735060200.000300"` into exact microseconds since epoch
/// for numeric chronological sorting independent of string padding.
fn parse_slack_ts_micros(ts: &str) -> i64 {
    let mut parts = ts.splitn(2, '.');
    let secs = parts
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let micros = match parts.next() {
        Some(frac) => {
            let mut val: i64 = 0;
            let mut digits = 0u32;
            for b in frac.bytes().take(6) {
                if b.is_ascii_digit() {
                    val = val * 10 + i64::from(b - b'0');
                    digits += 1;
                } else {
                    break;
                }
            }
            for _ in digits..6 {
                val *= 10;
            }
            val
        }
        None => 0,
    };
    secs.saturating_mul(1_000_000).saturating_add(micros)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BlockCard, MessageAttachment, MessageReaction, MessageUnfurl};

    fn sample_workspace() -> WorkspaceInfo {
        WorkspaceInfo {
            id: "T0123".into(),
            name: "Rust Testing".into(),
            short_name: "RT".into(),
            domain: "rust-testing.slack.com".into(),
            accent_hex: 0x1264A3,
        }
    }

    fn sample_user(id: &str, name: &str) -> UserProfile {
        UserProfile {
            id: id.into(),
            name: name.into(),
            handle: name.to_lowercase(),
            title: "Engineer".into(),
            status_emoji: ":crab:".into(),
            status_text: "Building".into(),
            avatar_color: 0x2BAC76,
            avatar_url: Some(format!("https://avatars.example/{id}.png")),
            initials: "ND".into(),
            online: true,
        }
    }

    fn sample_message(
        channel_id: &str,
        ts: &str,
        text: &str,
        parent_id: Option<&str>,
    ) -> SlackMessage {
        SlackMessage {
            id: ts.into(),
            channel_id: channel_id.into(),
            user_id: "U01".into(),
            author_name: "Nash".into(),
            author_initials: "ND".into(),
            author_color: 0x2BAC76,
            text: text.into(),
            timestamp_iso: "2026-01-01T12:00:00Z".into(),
            display_time: "12:00 PM".into(),
            date_label: "Today".into(),
            parent_id: parent_id.map(str::to_string),
            reply_count: 0,
            reactions: vec![MessageReaction {
                kind: "rocket".into(),
                count: 2,
                reacted_by_me: true,
                user_ids: vec!["U01".into(), "U02".into()],
            }],
            files: vec![MessageAttachment {
                id: "F01".into(),
                name: "trace.png".into(),
                mimetype: "image/png".into(),
                size: 2048,
                url: Some("https://files.slack.com/trace.png".into()),
                thumb_url: Some("https://files.slack.com/trace_360.png".into()),
                thumb_asset_key: Some("remote/thumb/F01".into()),
                is_image: true,
                width: Some(800),
                height: Some(600),
            }],
            unfurls: vec![MessageUnfurl {
                service_name: Some("GitHub".into()),
                title: Some("PR #42".into()),
                ..Default::default()
            }],
            blocks: vec![BlockCard::Header {
                text: "Release Notes".into(),
            }],
            edited: false,
            pending: false,
            is_system: false,
        }
    }

    fn sample_channel(id: &str, name: &str, kind: ChannelKind) -> SlackChannel {
        SlackChannel {
            id: id.into(),
            cid: format!("slack:{id}"),
            name: name.into(),
            kind,
            workspace_id: "T0123".into(),
            topic: "Native Rust Slack".into(),
            starred: true,
            is_member: true,
            has_more_history: true,
            unread_count: 3,
            last_read_ts: None,
            member_count: 2,
            member_ids: vec!["U01".into(), "U02".into()],
            messages: Vec::new(),
            threads: HashMap::new(),
            canvas: CanvasDoc::default_for(name),
        }
    }

    #[test]
    fn sqlite_wal_mode_and_cold_start_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "fast_slack_storage_test_{}_{}",
            std::process::id(),
            now_unix_secs()
        ));
        let db_path = dir.join("cache.db");
        let _ = std::fs::remove_dir_all(&dir);

        let store = OfflineStore::open_at(&db_path).expect("open file-backed sqlite db");
        assert_eq!(
            store.schema_version().expect("schema version"),
            CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            store.journal_mode().expect("journal mode").to_lowercase(),
            "wal"
        );

        let ws = sample_workspace();
        let u1 = sample_user("U01", "Nash");
        let u2 = sample_user("U02", "Deven");
        let mut ch = sample_channel("C01", "general", ChannelKind::Public);
        let root_msg = sample_message("C01", "1735060200.000100", "Hello world", None);
        let reply_msg = sample_message(
            "C01",
            "1735060205.000200",
            "Thread reply",
            Some("1735060200.000100"),
        );
        ch.messages.push(root_msg.clone());
        ch.threads
            .insert(root_msg.id, vec![reply_msg]);

        store.save_workspace(&ws).expect("save workspace");
        assert_eq!(
            store.upsert_users(&ws.id, [&u1, &u2]).expect("save users"),
            2
        );
        assert_eq!(
            store
                .upsert_channels(&ws.id, [&ch])
                .expect("save channels"),
            1
        );
        store
            .save_draft(&ws.id, "C01", "Work in progress")
            .expect("save draft");
        let queued = store
            .enqueue_outbox(&ws.id, "C01", "Queued offline", None)
            .expect("enqueue outbox");
        drop(store);

        // Re-open from disk to verify cold-start hydration across restarts.
        let reopened = OfflineStore::open_at(&db_path).expect("reopen sqlite db");
        let cached = reopened
            .load_cached_workspace(&ws.id)
            .expect("load cached workspace");
        assert_eq!(cached.workspace, Some(ws));
        assert_eq!(cached.users.len(), 2);
        assert_eq!(cached.users["U01"].name, "Nash");
        assert_eq!(cached.users["U02"].avatar_url.as_deref(), Some("https://avatars.example/U02.png"));
        assert_eq!(cached.channels.len(), 1);

        let loaded_ch = &cached.channels[0];
        assert_eq!(loaded_ch.id, "C01");
        assert_eq!(loaded_ch.name, "general");
        assert_eq!(loaded_ch.unread_count, 3);
        assert!(loaded_ch.starred);
        assert_eq!(loaded_ch.messages.len(), 1);
        assert_eq!(loaded_ch.messages[0].id, "1735060200.000100");
        assert_eq!(loaded_ch.messages[0].reactions[0].user_ids, vec!["U01", "U02"]);
        assert_eq!(loaded_ch.messages[0].files[0].width, Some(800));
        assert_eq!(loaded_ch.messages[0].unfurls[0].title.as_deref(), Some("PR #42"));
        assert_eq!(loaded_ch.threads["1735060200.000100"].len(), 1);
        assert_eq!(loaded_ch.threads["1735060200.000100"][0].text, "Thread reply");
        assert_eq!(cached.drafts.get("C01").map(String::as_str), Some("Work in progress"));
        assert_eq!(cached.outbox, vec![queued]);

        // Deleting a message removes it from cache.
        assert!(
            reopened
                .delete_message("T0123", "C01", "1735060205.000200")
                .expect("delete message")
        );
        let (msgs, threads) = reopened
            .load_channel_messages("T0123", "C01")
            .expect("load channel messages");
        assert_eq!(msgs.len(), 1);
        assert!(threads.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_prunes_to_200_newest_messages_per_channel() {
        let store = OfflineStore::open_in_memory().expect("open in-memory db");
        let ws = sample_workspace();
        store.save_workspace(&ws).expect("save ws");
        let ch1 = sample_channel("C01", "general", ChannelKind::Public);
        let ch2 = sample_channel("C02", "random", ChannelKind::Public);
        store
            .upsert_channels(&ws.id, [&ch1, &ch2])
            .expect("save channels");

        // Write 260 messages into C01 and 15 into C02.
        let batch_c1: Vec<SlackMessage> = (1..=260)
            .map(|i| {
                let ts = format!("{}.000000", 1_700_000_000 + i);
                sample_message("C01", &ts, &format!("msg-{i}"), None)
            })
            .collect();
        let batch_c2: Vec<SlackMessage> = (1..=15)
            .map(|i| {
                let ts = format!("{}.000000", 1_700_000_000 + i);
                sample_message("C02", &ts, &format!("other-{i}"), None)
            })
            .collect();

        store
            .upsert_messages(&ws.id, "C01", &batch_c1)
            .expect("upsert c1");
        store
            .upsert_messages(&ws.id, "C02", &batch_c2)
            .expect("upsert c2");

        let (c1_msgs, _) = store
            .load_channel_messages(&ws.id, "C01")
            .expect("load c1");
        let (c2_msgs, _) = store
            .load_channel_messages(&ws.id, "C02")
            .expect("load c2");

        assert_eq!(c1_msgs.len(), MAX_MESSAGES_PER_CHANNEL);
        assert_eq!(c1_msgs.first().map(|m| m.text.as_str()), Some("msg-61"));
        assert_eq!(c1_msgs.last().map(|m| m.text.as_str()), Some("msg-260"));
        // Pruning C01 must not affect C02.
        assert_eq!(c2_msgs.len(), 15);

        // Appending one more real-time message keeps count strictly at 200 and evicts msg-61.
        let newest = sample_message("C01", "1700000261.000000", "msg-261", None);
        store
            .upsert_message(&ws.id, "C01", &newest)
            .expect("upsert single");
        let (c1_msgs, _) = store
            .load_channel_messages(&ws.id, "C01")
            .expect("reload c1");
        assert_eq!(c1_msgs.len(), MAX_MESSAGES_PER_CHANNEL);
        assert_eq!(c1_msgs.first().map(|m| m.text.as_str()), Some("msg-62"));
        assert_eq!(c1_msgs.last().map(|m| m.text.as_str()), Some("msg-261"));
    }

    #[test]
    fn drafts_save_update_and_clear() {
        let store = OfflineStore::open_in_memory().expect("open in-memory db");
        store.save_draft("T01", "C01", "initial").expect("save");
        store.save_draft("T01", "C01", "updated").expect("update");
        store.save_draft("T01", "C02", "second").expect("save c2");

        let entries = store.load_draft_entries("T01").expect("load drafts");
        assert_eq!(entries.len(), 2);
        let map: HashMap<_, _> = entries
            .into_iter()
            .map(|d| (d.channel_id, d.text))
            .collect();
        assert_eq!(map.get("C01").map(String::as_str), Some("updated"));
        assert_eq!(map.get("C02").map(String::as_str), Some("second"));

        // Saving empty text clears the draft.
        store.save_draft("T01", "C01", "").expect("clear via empty");
        assert_eq!(store.load_draft_entries("T01").expect("load").len(), 1);

        // Explicit delete_draft clears remaining draft.
        assert!(store.delete_draft("T01", "C02").expect("delete"));
        assert!(!store.delete_draft("T01", "C02").expect("delete missing"));
        assert!(store.load_draft_entries("T01").expect("load").is_empty());
    }

    #[test]
    fn outbox_enqueue_fifo_retry_and_mark_sent() {
        let store = OfflineStore::open_in_memory().expect("open in-memory db");
        let item1 = store
            .enqueue_outbox("T01", "C01", "first offline msg", None)
            .expect("enqueue 1");
        let item2 = store
            .enqueue_outbox(
                "T01",
                "C01",
                "thread offline reply",
                Some("1735060200.000100"),
            )
            .expect("enqueue 2");
        let _other_ws = store
            .enqueue_outbox("T02", "C99", "other workspace", None)
            .expect("enqueue other ws");

        assert!(item1.id < item2.id);
        assert_eq!(store.outbox_count("T01").expect("count"), 2);

        let attempts_after_1 = store
            .increment_outbox_attempt(item1.id)
            .expect("inc attempt 1");
        let attempts_after_2 = store
            .increment_outbox_attempt(item1.id)
            .expect("inc attempt 2");
        assert_eq!(attempts_after_1, 1);
        assert_eq!(attempts_after_2, 2);

        let pending = store.pending_outbox("T01").expect("pending");
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].id, item1.id);
        assert_eq!(pending[0].attempts, 2);
        assert_eq!(pending[1].id, item2.id);
        assert_eq!(pending[1].parent_id.as_deref(), Some("1735060200.000100"));

        assert!(store.mark_outbox_sent(item1.id).expect("mark sent"));
        assert!(!store.mark_outbox_sent(item1.id).expect("already sent"));

        let remaining = store.pending_outbox("T01").expect("remaining");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, item2.id);
        assert_eq!(store.outbox_count("T02").expect("other ws count"), 1);
    }
}
