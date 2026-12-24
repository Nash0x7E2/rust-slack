use crate::keychain::{StoredCredentials, WorkspaceStore};
use crate::model::*;
use crate::notify::{DesktopNotifier, should_notify, text_mentions_user};
use crate::storage::OfflineStore;
pub use slack_api_rs::SlackTokenMode;
use slack_api_rs::oauth::{OAuthConfig, run_loopback_oauth, verify_credentials};
use slack_api_rs::{
    DEFAULT_MAX_THUMB_BYTES, SlackApiClient, SlackCredentials, SlackPinItem, SlackSocketEvent,
    slack_ts_to_rfc3339,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, MissedTickBehavior};
use tracing::{debug, info, warn};

const MAX_BOOT_UNREAD_INFO_CALLS: usize = 12;
const MAX_BOOT_EAGER_HISTORY_CALLS: usize = 8;
const MAX_DM_PRESENCE_POLL_PEERS: usize = 15;
const MAX_TRACKED_MEDIA_KEYS: usize = 2048;
const MAX_TRACKED_OWN_MESSAGES: usize = 512;
const MAX_MEDIA_DOWNLOADS_PER_BATCH: usize = 16;
const PRESENCE_POLL_INTERVAL: Duration = Duration::from_secs(60);
const OFFLINE_RECONNECT_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub enum BackendCommand {
    Reconnect {
        mode: SlackTokenMode,
    },
    SelectChannel {
        channel_id: String,
    },
    SendMessage {
        channel_id: String,
        text: String,
        parent_id: Option<String>,
        reply_broadcast: bool,
    },
    EditMessage {
        channel_id: String,
        message_id: String,
        text: String,
    },
    DeleteMessage {
        channel_id: String,
        message_id: String,
    },
    LoadOlderMessages {
        channel_id: String,
    },
    JoinChannel {
        channel_id: String,
    },
    CreateChannel {
        name: String,
        is_private: bool,
    },
    OpenDm {
        user_id: String,
    },
    ToggleReaction {
        channel_id: String,
        message_id: String,
        reaction_type: String,
        currently_reacted: bool,
    },
    LoadThread {
        channel_id: String,
        parent_message_id: String,
    },
    UploadFile {
        channel_id: String,
        filename: String,
        bytes: Vec<u8>,
        thread_ts: Option<String>,
        initial_comment: Option<String>,
    },
    SearchMessages {
        query: String,
        count: u32,
        page: u32,
    },
    PinMessage {
        channel_id: String,
        message_id: String,
    },
    UnpinMessage {
        channel_id: String,
        message_id: String,
    },
    LoadPins {
        channel_id: String,
    },
    LoadChannelMembers {
        channel_id: String,
    },
    InviteToChannel {
        channel_id: String,
        user_ids: Vec<String>,
    },
    LeaveChannel {
        channel_id: String,
    },
    SetChannelTopic {
        channel_id: String,
        topic: String,
        purpose: Option<String>,
    },
    ScheduleMessage {
        channel_id: String,
        text: String,
        post_at: i64,
        thread_ts: Option<String>,
    },
    LoadScheduledMessages {
        channel_id: Option<String>,
    },
    DeleteScheduledMessage {
        channel_id: String,
        scheduled_message_id: String,
    },
    GetPermalink {
        channel_id: String,
        message_id: String,
    },
    SetStatus {
        status_text: String,
        status_emoji: String,
        status_expiration: i64,
    },
    SetPresence {
        away: bool,
    },
    OpenGroupDm {
        user_ids: Vec<String>,
    },
    SaveDraft {
        workspace_id: String,
        channel_id: String,
        text: String,
    },
    SwitchWorkspace {
        workspace_id: String,
    },
    AddWorkspace {
        account: WorkspaceAccount,
        app_token: String,
        api_token: String,
        secondary_api_token: Option<String>,
    },
    RemoveWorkspace {
        workspace_id: String,
    },
    RetryOutbox,
    StartOAuth {
        client_id: String,
        client_secret: String,
        app_token: String,
    },
    SetWindowFocused {
        focused: bool,
    },
    SetNotificationsMuted {
        muted: bool,
    },
    SignOut,
    RefreshUserProfile {
        user_id: String,
    },
}

impl fmt::Debug for BackendCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Reconnect { mode } => f.debug_struct("Reconnect").field("mode", mode).finish(),
            Self::SelectChannel { channel_id } => f
                .debug_struct("SelectChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::SendMessage {
                channel_id,
                text,
                parent_id,
                reply_broadcast,
            } => f
                .debug_struct("SendMessage")
                .field("channel_id", channel_id)
                .field("text_len", &text.len())
                .field("parent_id", parent_id)
                .field("reply_broadcast", reply_broadcast)
                .finish(),
            Self::EditMessage {
                channel_id,
                message_id,
                text,
            } => f
                .debug_struct("EditMessage")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .field("text_len", &text.len())
                .finish(),
            Self::DeleteMessage {
                channel_id,
                message_id,
            } => f
                .debug_struct("DeleteMessage")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .finish(),
            Self::LoadOlderMessages { channel_id } => f
                .debug_struct("LoadOlderMessages")
                .field("channel_id", channel_id)
                .finish(),
            Self::JoinChannel { channel_id } => f
                .debug_struct("JoinChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::CreateChannel { name, is_private } => f
                .debug_struct("CreateChannel")
                .field("name", name)
                .field("is_private", is_private)
                .finish(),
            Self::OpenDm { user_id } => f
                .debug_struct("OpenDm")
                .field("user_id", user_id)
                .finish(),
            Self::ToggleReaction {
                channel_id,
                message_id,
                reaction_type,
                currently_reacted,
            } => f
                .debug_struct("ToggleReaction")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .field("reaction_type", reaction_type)
                .field("currently_reacted", currently_reacted)
                .finish(),
            Self::LoadThread {
                channel_id,
                parent_message_id,
            } => f
                .debug_struct("LoadThread")
                .field("channel_id", channel_id)
                .field("parent_message_id", parent_message_id)
                .finish(),
            Self::UploadFile {
                channel_id,
                filename,
                bytes,
                thread_ts,
                initial_comment,
            } => f
                .debug_struct("UploadFile")
                .field("channel_id", channel_id)
                .field("filename", filename)
                .field("bytes_len", &bytes.len())
                .field("thread_ts", thread_ts)
                .field("has_comment", &initial_comment.is_some())
                .finish(),
            Self::SearchMessages { query, count, page } => f
                .debug_struct("SearchMessages")
                .field("query", query)
                .field("count", count)
                .field("page", page)
                .finish(),
            Self::PinMessage {
                channel_id,
                message_id,
            } => f
                .debug_struct("PinMessage")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .finish(),
            Self::UnpinMessage {
                channel_id,
                message_id,
            } => f
                .debug_struct("UnpinMessage")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .finish(),
            Self::LoadPins { channel_id } => f
                .debug_struct("LoadPins")
                .field("channel_id", channel_id)
                .finish(),
            Self::LoadChannelMembers { channel_id } => f
                .debug_struct("LoadChannelMembers")
                .field("channel_id", channel_id)
                .finish(),
            Self::InviteToChannel {
                channel_id,
                user_ids,
            } => f
                .debug_struct("InviteToChannel")
                .field("channel_id", channel_id)
                .field("user_ids", user_ids)
                .finish(),
            Self::LeaveChannel { channel_id } => f
                .debug_struct("LeaveChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::SetChannelTopic {
                channel_id,
                topic,
                purpose,
            } => f
                .debug_struct("SetChannelTopic")
                .field("channel_id", channel_id)
                .field("topic", topic)
                .field("purpose", purpose)
                .finish(),
            Self::ScheduleMessage {
                channel_id,
                text,
                post_at,
                thread_ts,
            } => f
                .debug_struct("ScheduleMessage")
                .field("channel_id", channel_id)
                .field("text_len", &text.len())
                .field("post_at", post_at)
                .field("thread_ts", thread_ts)
                .finish(),
            Self::LoadScheduledMessages { channel_id } => f
                .debug_struct("LoadScheduledMessages")
                .field("channel_id", channel_id)
                .finish(),
            Self::DeleteScheduledMessage {
                channel_id,
                scheduled_message_id,
            } => f
                .debug_struct("DeleteScheduledMessage")
                .field("channel_id", channel_id)
                .field("scheduled_message_id", scheduled_message_id)
                .finish(),
            Self::GetPermalink {
                channel_id,
                message_id,
            } => f
                .debug_struct("GetPermalink")
                .field("channel_id", channel_id)
                .field("message_id", message_id)
                .finish(),
            Self::SetStatus {
                status_text,
                status_emoji,
                status_expiration,
            } => f
                .debug_struct("SetStatus")
                .field("status_text", status_text)
                .field("status_emoji", status_emoji)
                .field("status_expiration", status_expiration)
                .finish(),
            Self::SetPresence { away } => {
                f.debug_struct("SetPresence").field("away", away).finish()
            }
            Self::OpenGroupDm { user_ids } => f
                .debug_struct("OpenGroupDm")
                .field("user_ids", user_ids)
                .finish(),
            Self::SaveDraft {
                workspace_id,
                channel_id,
                text,
            } => f
                .debug_struct("SaveDraft")
                .field("workspace_id", workspace_id)
                .field("channel_id", channel_id)
                .field("text_len", &text.len())
                .finish(),
            Self::SwitchWorkspace { workspace_id } => f
                .debug_struct("SwitchWorkspace")
                .field("workspace_id", workspace_id)
                .finish(),
            Self::AddWorkspace { account, .. } => f
                .debug_struct("AddWorkspace")
                .field("account", account)
                .field("app_token", &"[REDACTED]")
                .field("api_token", &"[REDACTED]")
                .field("secondary_api_token", &"[REDACTED]")
                .finish(),
            Self::RemoveWorkspace { workspace_id } => f
                .debug_struct("RemoveWorkspace")
                .field("workspace_id", workspace_id)
                .finish(),
            Self::RetryOutbox => f.write_str("RetryOutbox"),
            Self::StartOAuth { client_id, .. } => f
                .debug_struct("StartOAuth")
                .field("client_id", client_id)
                .field("client_secret", &"[REDACTED]")
                .field("app_token", &"[REDACTED]")
                .finish(),
            Self::SetWindowFocused { focused } => f
                .debug_struct("SetWindowFocused")
                .field("focused", focused)
                .finish(),
            Self::SetNotificationsMuted { muted } => f
                .debug_struct("SetNotificationsMuted")
                .field("muted", muted)
                .finish(),
            Self::SignOut => f.write_str("SignOut"),
            Self::RefreshUserProfile { user_id } => f
                .debug_struct("RefreshUserProfile")
                .field("user_id", user_id)
                .finish(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum BackendUpdate {
    Connected {
        user_id: String,
        connection_id: String,
        is_bot: bool,
    },
    WorkspacesUpdated(Vec<WorkspaceInfo>),
    SyncedState {
        users: HashMap<String, UserProfile>,
        channels: Vec<SlackChannel>,
    },
    ChannelMessagesLoaded {
        channel_id: String,
        messages: Vec<SlackMessage>,
        has_more: bool,
    },
    ChannelHistoryPrepended {
        channel_id: String,
        messages: Vec<SlackMessage>,
        has_more: bool,
    },
    MessageReceived {
        channel_id: String,
        message: SlackMessage,
    },
    MessageUpdated {
        channel_id: String,
        message: SlackMessage,
    },
    MessageDeleted {
        channel_id: String,
        message_id: String,
    },
    ReactionToggled {
        channel_id: String,
        message_id: String,
        reaction: String,
        user_id: String,
        added: bool,
    },
    ThreadRepliesLoaded {
        channel_id: String,
        parent_id: String,
        replies: Vec<SlackMessage>,
    },
    PresenceChanged {
        user_id: String,
        online: bool,
    },
    UserProfileUpdated(UserProfile),
    CustomEmojisLoaded(HashMap<String, String>),
    RemoteAssetLoaded {
        key: String,
        bytes: Vec<u8>,
    },
    ChannelUpserted(SlackChannel),
    ChannelRenamed {
        channel_id: String,
        new_name: String,
    },
    ChannelJoined {
        channel_id: String,
    },
    ChannelLeft {
        channel_id: String,
    },
    ChannelArchived {
        channel_id: String,
    },
    ChannelTopicUpdated {
        channel_id: String,
        topic: String,
    },
    ConnectionStatusChanged(ConnectionStatus),
    SearchResultsLoaded {
        query: String,
        hits: Vec<SearchHit>,
        total: u32,
        page: u32,
    },
    PinsLoaded {
        channel_id: String,
        pins: Vec<PinnedMessage>,
    },
    ChannelMembersLoaded {
        channel_id: String,
        members: Vec<ChannelMember>,
    },
    ScheduledMessagesLoaded {
        messages: Vec<ScheduledMessage>,
    },
    PermalinkLoaded {
        channel_id: String,
        message_id: String,
        permalink: String,
    },
    ActivityReceived(ActivityItem),
    DraftsLoaded {
        drafts: Vec<DraftEntry>,
    },
    OutboxQueued {
        local_id: String,
        channel_id: String,
        text: String,
        queued_count: usize,
    },
    FileUploaded {
        channel_id: String,
        file_id: String,
        filename: String,
    },
    UserStatusUpdated {
        user_id: String,
        status_text: String,
        status_emoji: String,
    },
    WorkspaceSwitched {
        workspace_id: String,
    },
    WorkspaceAccountsUpdated(Vec<WorkspaceAccount>),
    AuthRequired {
        reason: Option<String>,
    },
    Error(String),
}

#[derive(Clone)]
pub struct BackendHandle {
    pub cmd_tx: mpsc::UnboundedSender<BackendCommand>,
    pub update_rx: async_channel::Receiver<BackendUpdate>,
}

impl BackendHandle {
    pub fn send(&self, cmd: BackendCommand) {
        let _ = self.cmd_tx.send(cmd);
    }
}

/// Shared non-blocking handles preserved across workspace switches and reconnects.
#[derive(Clone)]
struct BackendContext {
    store: Option<Arc<Mutex<OfflineStore>>>,
    workspace_store: Option<Arc<WorkspaceStore>>,
    notifier: DesktopNotifier,
    window_focused: Arc<AtomicBool>,
    trace_wire: bool,
    cmd_tx: mpsc::UnboundedSender<BackendCommand>,
}

impl BackendContext {
    fn open(trace_wire: bool, cmd_tx: mpsc::UnboundedSender<BackendCommand>) -> Self {
        let store = match OfflineStore::open_default() {
            Ok(s) => Some(Arc::new(Mutex::new(s))),
            Err(e) => {
                warn!(error = %e, "SQLite offline store unavailable; continuing without local cache");
                None
            }
        };
        let workspace_store = match WorkspaceStore::new() {
            Ok(ws) => Some(Arc::new(ws)),
            Err(e) => {
                warn!(error = %e, "WorkspaceStore unavailable; falling back to env/creds.env");
                None
            }
        };
        Self {
            store,
            workspace_store,
            notifier: DesktopNotifier::new(),
            window_focused: Arc::new(AtomicBool::new(false)),
            trace_wire,
            cmd_tx,
        }
    }

    fn with_store<T>(&self, f: impl FnOnce(&OfflineStore) -> T) -> Option<T> {
        let arc = self.store.as_ref()?;
        match arc.lock() {
            Ok(guard) => Some(f(&guard)),
            Err(e) => {
                warn!(error = %e, "offline store lock poisoned");
                None
            }
        }
    }

    fn load_accounts(&self) -> Vec<WorkspaceAccount> {
        let Some(ws) = &self.workspace_store else {
            return Vec::new();
        };
        match ws.load_accounts() {
            Ok(accts) => accts,
            Err(e) => {
                warn!(error = %e, "failed to read saved workspace accounts");
                Vec::new()
            }
        }
    }
}

#[derive(Debug, Clone)]
enum SessionTarget {
    Default {
        mode: SlackTokenMode,
    },
    Workspace {
        workspace_id: String,
        mode: Option<SlackTokenMode>,
    },
    /// User explicitly clicked Sign Out — wait on onboarding screen without auto-loading `.slack/creds.env`.
    SignedOut,
}

#[derive(Debug, Clone)]
struct ChannelRuntimeMeta {
    name: String,
    kind: ChannelKind,
    unread_count: u32,
    dm_peer_id: Option<String>,
    is_member: bool,
}

enum SessionInternalEvent {
    CursorUpdated {
        channel_id: String,
        cursor: Option<String>,
    },
    LatestTs {
        channel_id: String,
        ts: String,
    },
    PresencePolled {
        user_id: String,
        online: bool,
    },
    ChannelMetaUpserted {
        channel_id: String,
        meta: ChannelRuntimeMeta,
    },
    UserStatusChanged {
        user_id: String,
        status_text: String,
        status_emoji: String,
    },
}

/// Bounded FIFO deduplication set preventing session-long memory growth.
struct BoundedKeySet {
    cap: usize,
    order: VecDeque<String>,
    set: HashSet<String>,
}

impl BoundedKeySet {
    fn new(cap: usize) -> Self {
        let cap = cap.max(1);
        Self {
            cap,
            order: VecDeque::with_capacity(cap.min(256)),
            set: HashSet::with_capacity(cap.min(256)),
        }
    }

    /// Insert `key`. Returns `true` if newly inserted, `false` if already present.
    fn insert(&mut self, key: String) -> bool {
        if !self.set.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        true
    }

    fn contains(&self, key: &str) -> bool {
        self.set.contains(key)
    }
}

/// Spawn a dedicated single-threaded Tokio runtime running the Slack Web API & Socket Mode
/// client, keeping the GPUI main thread 100% non-blocking with minimal thread/RAM overhead.
pub fn spawn_backend(mode: SlackTokenMode, trace_wire: bool) -> BackendHandle {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (update_tx, update_rx) = async_channel::unbounded::<BackendUpdate>();
    let cmd_tx_for_ctx = cmd_tx.clone();

    std::thread::Builder::new()
        .name("fast-slack-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("build tokio runtime");

            rt.block_on(async move {
                let ctx = BackendContext::open(trace_wire, cmd_tx_for_ctx);
                let mut target = SessionTarget::Default { mode };
                while let Some(next_target) =
                    run_slack_session(&ctx, target, &mut cmd_rx, &update_tx).await
                {
                    target = next_target;
                }
            });
        })
        .expect("spawn backend thread");

    BackendHandle { cmd_tx, update_rx }
}

/// Run a single Slack session (starting with instant SQLite cold-start hydration before
/// network authentication). Returns `Some(next_target)` on workspace switch or reconnect,
/// or `None` when the app exits.
async fn run_slack_session(
    ctx: &BackendContext,
    target: SessionTarget,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Option<SessionTarget> {
    // 1. Emit saved multi-workspace accounts from Keychain registry immediately.
    let accounts = ctx.load_accounts();
    let _ = update_tx
        .send(BackendUpdate::WorkspaceAccountsUpdated(accounts.clone()))
        .await;

    if matches!(target, SessionTarget::SignedOut) {
        let _ = update_tx
            .send(BackendUpdate::ConnectionStatusChanged(
                ConnectionStatus::Offline { queued: 0 },
            ))
            .await;
        let _ = update_tx
            .send(BackendUpdate::AuthRequired { reason: None })
            .await;
        return wait_for_auth_or_session_change(ctx, None, cmd_rx, update_tx).await;
    }

    // 2. Cold-start SQLite hydration BEFORE network auth so UI renders cached data in <50ms.
    let preferred_ws_id = resolve_hydration_workspace_id(ctx, &target, &accounts);
    let mut cached_outbox_count = 0usize;
    if let Some(ref ws_id) = preferred_ws_id {
        let updates = ctx
            .with_store(|store| build_cold_start_updates(store, ws_id, &accounts))
            .unwrap_or_default();
        for upd in updates {
            match &upd {
                BackendUpdate::SyncedState { channels, .. } => {
                    let unread: u32 = channels.iter().map(|c| c.unread_count).sum();
                    ctx.notifier.set_dock_badge(unread);
                }
                BackendUpdate::ConnectionStatusChanged(ConnectionStatus::Offline { queued }) => {
                    cached_outbox_count = *queued;
                }
                _ => {}
            }
            let _ = update_tx.send(upd).await;
        }
    } else if !accounts.is_empty() {
        let ws_infos: Vec<WorkspaceInfo> = accounts.iter().map(|a| a.to_workspace_info()).collect();
        let _ = update_tx
            .send(BackendUpdate::WorkspacesUpdated(ws_infos))
            .await;
    }

    // 3. Resolve credentials (macOS Keychain via WorkspaceStore -> .slack/creds.env fallback).
    let creds = match resolve_credentials(ctx, &target, &accounts) {
        Ok(Some(c)) => c,
        Ok(None) => {
            let _ = update_tx
                .send(BackendUpdate::AuthRequired { reason: None })
                .await;
            let _ = update_tx
                .send(BackendUpdate::ConnectionStatusChanged(
                    ConnectionStatus::Offline {
                        queued: cached_outbox_count,
                    },
                ))
                .await;
            return wait_for_auth_or_session_change(
                ctx,
                preferred_ws_id.as_deref(),
                cmd_rx,
                update_tx,
            )
            .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::AuthRequired {
                    reason: Some(format!("{e:#}")),
                })
                .await;
            return wait_for_auth_or_session_change(
                ctx,
                preferred_ws_id.as_deref(),
                cmd_rx,
                update_tx,
            )
            .await;
        }
    };

    let client = match SlackApiClient::new(creds) {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Slack client init error: {e:#}"
                )))
                .await;
            return wait_for_auth_or_session_change(
                ctx,
                preferred_ws_id.as_deref(),
                cmd_rx,
                update_tx,
            )
            .await;
        }
    };

    // 4. Network authentication (`auth.test`) — distinguish auth errors vs offline/network.
    let auth = match client.auth_test().await {
        Ok(a) => a,
        Err(e) => {
            client.shutdown();
            if is_auth_error(&e) {
                let _ = update_tx
                    .send(BackendUpdate::AuthRequired {
                        reason: Some(format!("Slack authentication failed: {e:#}")),
                    })
                    .await;
                return wait_for_auth_or_session_change(
                    ctx,
                    preferred_ws_id.as_deref(),
                    cmd_rx,
                    update_tx,
                )
                .await;
            }
            warn!(error = %e, "Slack auth.test failed (offline/transient); entering offline mode");
            return run_offline_session(
                ctx,
                &target,
                preferred_ws_id.as_deref(),
                cmd_rx,
                update_tx,
            )
            .await;
        }
    };

    let current_user_id = auth.user_id.clone();
    let self_bot_id = auth.bot_id.clone();
    let is_bot = client.creds().is_bot_token;
    let workspace = WorkspaceInfo::from_slack(&auth);
    let workspace_id = workspace.id.clone();

    info!(
        workspace = %workspace.name,
        team_id = %workspace.id,
        user_id = %current_user_id,
        is_bot,
        "Authenticated to Slack workspace"
    );

    // Persist workspace metadata to SQLite and hydrate drafts if workspace_id differed from cold guess.
    if let Some(Err(e)) = ctx.with_store(|s| s.save_workspace(&workspace)) {
        warn!(error = %e, "failed to save workspace in SQLite");
    }
    if preferred_ws_id.as_deref() != Some(workspace_id.as_str())
        && let Some(Ok(drafts)) = ctx.with_store(|s| s.load_draft_entries(&workspace_id))
    {
        let _ = update_tx.send(BackendUpdate::DraftsLoaded { drafts }).await;
    }

    let merged_workspaces = build_workspace_list(&accounts, Some(&workspace));
    let _ = update_tx
        .send(BackendUpdate::WorkspacesUpdated(merged_workspaces))
        .await;

    // 5. Connect Socket Mode with dedicated shutdown signal to prevent leaked Tokio tasks.
    let (session_shutdown_tx, session_shutdown_rx) = watch::channel(false);
    let mut ws_rx = client.subscribe();
    let (ws_fwd_tx, mut ws_fwd_rx) = mpsc::unbounded_channel::<SlackSocketEvent>();
    let mut ws_fwd_shutdown = session_shutdown_rx.clone();
    let ws_fwd_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = ws_fwd_shutdown.changed() => break,
                res = ws_rx.recv() => {
                    match res {
                        Ok(ev) => {
                            if ws_fwd_tx.send(ev).is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            warn!(skipped, "Slack Socket Mode receiver lagged; continuing");
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    match client.connect_socket_mode().await {
        Ok(conn_id) => {
            let _ = update_tx
                .send(BackendUpdate::Connected {
                    user_id: current_user_id.clone(),
                    connection_id: conn_id,
                    is_bot,
                })
                .await;
            let _ = update_tx
                .send(BackendUpdate::ConnectionStatusChanged(
                    ConnectionStatus::Connected,
                ))
                .await;
        }
        Err(e) => {
            cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
            if is_auth_error(&e) {
                let _ = update_tx
                    .send(BackendUpdate::AuthRequired {
                        reason: Some(format!("Socket Mode auth failed: {e:#}")),
                    })
                    .await;
                return wait_for_auth_or_session_change(
                    ctx,
                    Some(&workspace_id),
                    cmd_rx,
                    update_tx,
                )
                .await;
            }
            warn!(error = %e, "Slack Socket Mode connect failed; entering offline mode");
            return run_offline_session(ctx, &target, Some(&workspace_id), cmd_rx, update_tx).await;
        }
    }

    let mut socket_connected = true;
    let requested_media = Arc::new(Mutex::new(BoundedKeySet::new(MAX_TRACKED_MEDIA_KEYS)));
    let mut own_message_ids = BoundedKeySet::new(MAX_TRACKED_OWN_MESSAGES);

    // 6. Users sync + SQLite persistence + avatar/initial presence background fetches.
    let mut users_cache: HashMap<String, UserProfile> = HashMap::new();
    let mut bot_user_ids: HashSet<String> = HashSet::new();
    match client.list_users().await {
        Ok(users) => {
            let mut avatar_jobs: Vec<(String, String)> = Vec::new();
            let mut presence_ids: Vec<String> = Vec::new();
            for u in &users {
                if u.is_bot || u.id == "USLACKBOT" {
                    bot_user_ids.insert(u.id.clone());
                }
                let profile = UserProfile::from_slack(u);
                if let (Some(url), Some(asset_key)) =
                    (profile.avatar_url.clone(), profile.avatar_asset_key())
                {
                    avatar_jobs.push((asset_key, url));
                }
                if !u.deleted && !u.is_bot && u.id != "USLACKBOT" {
                    presence_ids.push(u.id.clone());
                }
                users_cache.insert(u.id.clone(), profile);
            }

            let avatar_client = client.clone();
            let avatar_tx = update_tx.clone();
            let avatar_shutdown = session_shutdown_rx.clone();
            tokio::spawn(async move {
                for (asset_key, url) in avatar_jobs.into_iter().take(40) {
                    if *avatar_shutdown.borrow() {
                        break;
                    }
                    if let Ok(bytes) = avatar_client.download_bytes(&url, false).await {
                        let _ = avatar_tx
                            .send(BackendUpdate::RemoteAssetLoaded {
                                key: asset_key,
                                bytes,
                            })
                            .await;
                    }
                }
            });

            let pres_client = client.clone();
            let pres_tx = update_tx.clone();
            let pres_shutdown = session_shutdown_rx.clone();
            tokio::spawn(async move {
                for uid in presence_ids.into_iter().take(20) {
                    if *pres_shutdown.borrow() {
                        break;
                    }
                    // `UserProfile::from_slack` initializes `online: true`; only emit when away
                    // so startup does not trigger redundant UI repaints.
                    if let Ok(false) = pres_client.get_user_presence(&uid).await {
                        let _ = pres_tx
                            .send(BackendUpdate::PresenceChanged {
                                user_id: uid,
                                online: false,
                            })
                            .await;
                    }
                }
            });
        }
        Err(e) => {
            warn!(error = %e, "Slack users.list failed; falling back to auth identity");
        }
    }
    users_cache.entry(current_user_id.clone()).or_insert_with(|| {
        let mut p = UserProfile::fallback(&current_user_id);
        if !auth.user.is_empty() {
            p.name = auth.user.clone();
            p.handle = auth.user.clone();
        }
        p.online = true;
        p
    });

    if let Some(Err(e)) = ctx.with_store(|s| s.upsert_users(&workspace_id, users_cache.values())) {
        warn!(error = %e, "failed to persist users to SQLite");
    }
    let mut users_cache = Arc::new(users_cache);

    // 7. Custom emojis fetch (background, cancellable).
    {
        let emoji_client = client.clone();
        let emoji_tx = update_tx.clone();
        let emoji_shutdown = session_shutdown_rx.clone();
        tokio::spawn(async move {
            match emoji_client.list_emojis().await {
                Ok(map) => {
                    info!(count = map.len(), "Loaded Slack workspace custom emojis");
                    let image_jobs: Vec<(String, String)> = map
                        .iter()
                        .filter(|(_, v)| v.starts_with("http://") || v.starts_with("https://"))
                        .take(60)
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    let _ = emoji_tx.send(BackendUpdate::CustomEmojisLoaded(map)).await;
                    for (name, url) in image_jobs {
                        if *emoji_shutdown.borrow() {
                            break;
                        }
                        if let Ok(bytes) = emoji_client.download_bytes(&url, false).await {
                            let _ = emoji_tx
                                .send(BackendUpdate::RemoteAssetLoaded {
                                    key: format!("remote/emoji/{name}"),
                                    bytes,
                                })
                                .await;
                        }
                    }
                }
                Err(e) => {
                    debug!(error = %e, "Slack emoji.list unavailable (optional emoji:read scope)");
                }
            }
        });
    }

    // 8. Conversations, accurate unread hydration (capped), eager history, SQLite sync, media thumbs.
    let mut loaded_history: HashSet<String> = HashSet::new();
    let mut history_cursors: HashMap<String, String> = HashMap::new();
    let mut latest_ts_by_channel: HashMap<String, String> = HashMap::new();
    let mut channel_meta: HashMap<String, ChannelRuntimeMeta> = HashMap::new();
    let mut active_channel_id: Option<String> = None;
    let (internal_tx, mut internal_rx) = mpsc::unbounded_channel::<SessionInternalEvent>();

    match client
        .list_conversations("public_channel,private_channel,im,mpim")
        .await
    {
        Ok(convs) => {
            let mut channels = Vec::with_capacity(convs.len());
            let mut eager_fetches = 0usize;
            let mut unread_info_fetches = 0usize;
            let mut initial_media_messages: Vec<SlackMessage> = Vec::new();

            for conv in &convs {
                if conv.is_archived {
                    continue;
                }
                let can_read_history = conv.is_im || conv.is_mpim || conv.is_member;

                // Hydrate accurate `unread_count_display` via `conversations.info` (capped to avoid rate limits).
                let mut conv_effective = conv.clone();
                if can_read_history && unread_info_fetches < MAX_BOOT_UNREAD_INFO_CALLS {
                    unread_info_fetches += 1;
                    if let Ok(info_conv) = client.conversation_info(&conv.id).await {
                        conv_effective.unread_count_display = info_conv.unread_count_display;
                        if !info_conv.topic.value.is_empty() {
                            conv_effective.topic = info_conv.topic;
                        }
                        if !info_conv.purpose.value.is_empty() {
                            conv_effective.purpose = info_conv.purpose;
                        }
                    }
                }

                let (history, has_more) =
                    if can_read_history && eager_fetches < MAX_BOOT_EAGER_HISTORY_CALLS {
                        eager_fetches += 1;
                        match client.conversations_history_page(&conv.id, 30, None).await {
                            Ok(page) => {
                                loaded_history.insert(conv.id.clone());
                                if let Some(cur) = page.next_cursor {
                                    history_cursors.insert(conv.id.clone(), cur);
                                }
                                if let Some(last) = page.messages.last() {
                                    latest_ts_by_channel.insert(conv.id.clone(), last.ts.clone());
                                }
                                (page.messages, page.has_more)
                            }
                            Err(e) => {
                                warn!(channel = %conv.id, error = %e, "initial Slack conversations.history skipped");
                                (Vec::new(), false)
                            }
                        }
                    } else {
                        (Vec::new(), false)
                    };

                let mut ch = SlackChannel::from_slack(
                    &conv_effective,
                    &workspace_id,
                    &current_user_id,
                    self_bot_id.as_deref(),
                    &users_cache,
                    &history,
                );
                ch.has_more_history = has_more;
                for m in &ch.messages {
                    if m.user_id == current_user_id {
                        own_message_ids.insert(m.id.clone());
                    }
                    if has_downloadable_media(m) {
                        initial_media_messages.push(m.clone());
                    }
                }
                channel_meta.insert(
                    ch.id.clone(),
                    ChannelRuntimeMeta {
                        name: ch.name.clone(),
                        kind: ch.kind,
                        unread_count: ch.unread_count,
                        dm_peer_id: ch.dm_peer_id(&current_user_id).map(str::to_string),
                        is_member: ch.is_member,
                    },
                );
                channels.push(ch);
            }
            channels.sort_by_cached_key(|c| c.name.to_lowercase());
            if let Some(first) = channels.first() {
                active_channel_id = Some(first.id.clone());
            }

            if let Some(Err(e)) = ctx.with_store(|s| s.upsert_channels(&workspace_id, &channels)) {
                warn!(error = %e, "failed to persist channels to SQLite");
            }
            update_dock_badge(&ctx.notifier, &channel_meta);

            let _ = update_tx
                .send(BackendUpdate::SyncedState {
                    users: (*users_cache).clone(),
                    channels,
                })
                .await;

            if !initial_media_messages.is_empty() {
                spawn_media_asset_downloads(
                    client.clone(),
                    update_tx.clone(),
                    initial_media_messages,
                    requested_media.clone(),
                    session_shutdown_rx.clone(),
                );
            }
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Slack conversations.list failed: {e:#}"
                )))
                .await;
        }
    }

    // 9. Flush any pending offline outbox messages automatically on boot connect.
    spawn_flush_outbox(
        ctx.clone(),
        client.clone(),
        update_tx.clone(),
        workspace_id.clone(),
        current_user_id.clone(),
        self_bot_id.clone(),
        users_cache.clone(),
        requested_media.clone(),
        session_shutdown_rx.clone(),
    );

    // 10. Lightweight 60-second timer refreshing presence ONLY for visible DM peers.
    let mut presence_timer = tokio::time::interval_at(
        Instant::now() + PRESENCE_POLL_INTERVAL,
        PRESENCE_POLL_INTERVAL,
    );
    presence_timer.set_missed_tick_behavior(MissedTickBehavior::Delay);

    // 11. Main session event loop.
    loop {
        tokio::select! {
            _ = presence_timer.tick() => {
                if !socket_connected {
                    continue;
                }
                let dm_peers = collect_dm_presence_peers(
                    &channel_meta,
                    &current_user_id,
                    &bot_user_ids,
                    MAX_DM_PRESENCE_POLL_PEERS,
                );
                if dm_peers.is_empty() {
                    continue;
                }
                let c = client.clone();
                let tx = update_tx.clone();
                let int_tx = internal_tx.clone();
                let current_online: HashMap<String, bool> = dm_peers
                    .iter()
                    .filter_map(|uid| users_cache.get(uid).map(|u| (uid.clone(), u.online)))
                    .collect();
                let shutdown = session_shutdown_rx.clone();
                tokio::spawn(async move {
                    for uid in dm_peers {
                        if *shutdown.borrow() {
                            break;
                        }
                        if let Ok(online) = c.get_user_presence(&uid).await
                            && current_online.get(&uid).copied() != Some(online)
                        {
                            let _ = int_tx.send(SessionInternalEvent::PresencePolled {
                                user_id: uid.clone(),
                                online,
                            });
                            let _ = tx
                                .send(BackendUpdate::PresenceChanged {
                                    user_id: uid,
                                    online,
                                })
                                .await;
                        }
                    }
                });
            }
            maybe_internal = internal_rx.recv() => {
                let Some(ev) = maybe_internal else { continue };
                match ev {
                    SessionInternalEvent::CursorUpdated { channel_id, cursor } => {
                        match cursor {
                            Some(cur) => { history_cursors.insert(channel_id, cur); }
                            None => { history_cursors.remove(&channel_id); }
                        }
                    }
                    SessionInternalEvent::LatestTs { channel_id, ts } => {
                        latest_ts_by_channel.insert(channel_id, ts);
                    }
                    SessionInternalEvent::PresencePolled { user_id, online } => {
                        if let Some(u) = Arc::make_mut(&mut users_cache).get_mut(&user_id) {
                            u.online = online;
                        }
                    }
                    SessionInternalEvent::ChannelMetaUpserted { channel_id, meta } => {
                        channel_meta.insert(channel_id, meta);
                        update_dock_badge(&ctx.notifier, &channel_meta);
                    }
                    SessionInternalEvent::UserStatusChanged { user_id, status_text, status_emoji } => {
                        if let Some(u) = Arc::make_mut(&mut users_cache).get_mut(&user_id) {
                            u.status_text = status_text;
                            u.status_emoji = status_emoji;
                            let snapshot = u.clone();
                            let _ = ctx.with_store(|s| s.upsert_users(&workspace_id, std::iter::once(&snapshot)));
                        }
                    }
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                    return None;
                };
                match cmd {
                    BackendCommand::Reconnect { mode: next_mode } => {
                        cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                        let saved = ctx.load_accounts();
                        if saved.iter().any(|a| a.team_id == workspace_id) {
                            return Some(SessionTarget::Workspace {
                                workspace_id,
                                mode: Some(next_mode),
                            });
                        }
                        return Some(SessionTarget::Default { mode: next_mode });
                    }
                    BackendCommand::SwitchWorkspace { workspace_id: target_ws } => {
                        cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                        let _ = update_tx
                            .send(BackendUpdate::WorkspaceSwitched {
                                workspace_id: target_ws.clone(),
                            })
                            .await;
                        return Some(SessionTarget::Workspace {
                            workspace_id: target_ws,
                            mode: None,
                        });
                    }
                    BackendCommand::AddWorkspace {
                        account,
                        app_token,
                        api_token,
                        secondary_api_token,
                    } => {
                        match handle_add_workspace(
                            ctx,
                            account,
                            app_token,
                            api_token,
                            secondary_api_token,
                            update_tx,
                        )
                        .await
                        {
                            Ok(new_ws_id) => {
                                cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                                return Some(SessionTarget::Workspace {
                                    workspace_id: new_ws_id,
                                    mode: None,
                                });
                            }
                            Err(msg) => {
                                let _ = update_tx.send(BackendUpdate::Error(msg)).await;
                            }
                        }
                    }
                    BackendCommand::StartOAuth {
                        client_id,
                        client_secret,
                        app_token,
                    } => {
                        spawn_oauth_login(
                            ctx.clone(),
                            update_tx.clone(),
                            client_id,
                            client_secret,
                            app_token,
                        );
                    }
                    BackendCommand::RemoveWorkspace {
                        workspace_id: remove_ws,
                    } => {
                        if let Some(next) = handle_remove_workspace(
                            ctx,
                            &remove_ws,
                            Some(&workspace_id),
                            update_tx,
                        )
                        .await
                        {
                            cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                            return Some(next);
                        }
                    }
                    BackendCommand::SetWindowFocused { focused } => {
                        ctx.window_focused.store(focused, Ordering::Relaxed);
                    }
                    BackendCommand::SetNotificationsMuted { muted } => {
                        ctx.notifier.set_muted(muted);
                    }
                    BackendCommand::SaveDraft {
                        workspace_id: draft_ws,
                        channel_id,
                        text,
                    } => {
                        let effective_ws = if draft_ws.is_empty() {
                            workspace_id.as_str()
                        } else {
                            draft_ws.as_str()
                        };
                        if let Some(Err(e)) =
                            ctx.with_store(|s| s.save_draft(effective_ws, &channel_id, &text))
                        {
                            warn!(error = %e, "failed to persist draft in SQLite");
                        }
                    }
                    BackendCommand::RetryOutbox => {
                        spawn_flush_outbox(
                            ctx.clone(),
                            client.clone(),
                            update_tx.clone(),
                            workspace_id.clone(),
                            current_user_id.clone(),
                            self_bot_id.clone(),
                            users_cache.clone(),
                            requested_media.clone(),
                            session_shutdown_rx.clone(),
                        );
                    }
                    BackendCommand::SelectChannel { channel_id } => {
                        active_channel_id = Some(channel_id.clone());
                        if let Some(meta) = channel_meta.get_mut(&channel_id)
                            && meta.unread_count > 0
                        {
                            meta.unread_count = 0;
                            update_dock_badge(&ctx.notifier, &channel_meta);
                        }
                        if !loaded_history.contains(&channel_id) {
                            loaded_history.insert(channel_id.clone());
                            let c = client.clone();
                            let tx = update_tx.clone();
                            let int_tx = internal_tx.clone();
                            let ctx_c = ctx.clone();
                            let ws_id = workspace_id.clone();
                            let uid = current_user_id.clone();
                            let bid = self_bot_id.clone();
                            let users = users_cache.clone();
                            let ch_id = channel_id.clone();
                            let media_set = requested_media.clone();
                            let shutdown = session_shutdown_rx.clone();
                            tokio::spawn(async move {
                                match c.conversations_history_page(&ch_id, 40, None).await {
                                    Ok(page) => {
                                        let _ = int_tx.send(SessionInternalEvent::CursorUpdated {
                                            channel_id: ch_id.clone(),
                                            cursor: page.next_cursor,
                                        });
                                        let newest_ts = page.messages.last().map(|m| m.ts.clone());
                                        if let Some(ref ts) = newest_ts {
                                            let _ = int_tx.send(SessionInternalEvent::LatestTs {
                                                channel_id: ch_id.clone(),
                                                ts: ts.clone(),
                                            });
                                        }
                                        let messages: Vec<SlackMessage> = page
                                            .messages
                                            .iter()
                                            .filter(|m| m.parent_ts().is_none() && !m.ts.is_empty())
                                            .map(|m| {
                                                SlackMessage::from_slack(
                                                    m,
                                                    &ch_id,
                                                    &uid,
                                                    bid.as_deref(),
                                                    &users,
                                                )
                                            })
                                            .collect();
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_messages(&ws_id, &ch_id, &messages)
                                        });
                                        let media_msgs: Vec<SlackMessage> = messages
                                            .iter()
                                            .filter(|m| has_downloadable_media(m))
                                            .cloned()
                                            .collect();
                                        let _ = tx
                                            .send(BackendUpdate::ChannelMessagesLoaded {
                                                channel_id: ch_id.clone(),
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
                                        if !media_msgs.is_empty() {
                                            spawn_media_asset_downloads(
                                                c.clone(),
                                                tx,
                                                media_msgs,
                                                media_set,
                                                shutdown,
                                            );
                                        }
                                        if let Some(ts) = newest_ts {
                                            let _ = c.mark_conversation(&ch_id, &ts).await;
                                        }
                                    }
                                    Err(e) => {
                                        warn!(channel = %ch_id, error = %e, "Slack conversations.history failed");
                                        let _ = tx
                                            .send(BackendUpdate::Error(format!(
                                                "Cannot load history for {ch_id}: {e}"
                                            )))
                                            .await;
                                    }
                                }
                            });
                        } else if let Some(ts) = latest_ts_by_channel.get(&channel_id).cloned() {
                            let c = client.clone();
                            tokio::spawn(async move {
                                let _ = c.mark_conversation(&channel_id, &ts).await;
                            });
                        }
                    }
                    BackendCommand::LoadOlderMessages { channel_id } => {
                        if let Some(cursor) = history_cursors.get(&channel_id).cloned() {
                            let c = client.clone();
                            let tx = update_tx.clone();
                            let int_tx = internal_tx.clone();
                            let ctx_c = ctx.clone();
                            let ws_id = workspace_id.clone();
                            let uid = current_user_id.clone();
                            let bid = self_bot_id.clone();
                            let users = users_cache.clone();
                            let media_set = requested_media.clone();
                            let shutdown = session_shutdown_rx.clone();
                            tokio::spawn(async move {
                                match c
                                    .conversations_history_page(&channel_id, 40, Some(&cursor))
                                    .await
                                {
                                    Ok(page) => {
                                        let _ = int_tx.send(SessionInternalEvent::CursorUpdated {
                                            channel_id: channel_id.clone(),
                                            cursor: page.next_cursor,
                                        });
                                        let messages: Vec<SlackMessage> = page
                                            .messages
                                            .iter()
                                            .filter(|m| m.parent_ts().is_none() && !m.ts.is_empty())
                                            .map(|m| {
                                                SlackMessage::from_slack(
                                                    m,
                                                    &channel_id,
                                                    &uid,
                                                    bid.as_deref(),
                                                    &users,
                                                )
                                            })
                                            .collect();
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_messages(&ws_id, &channel_id, &messages)
                                        });
                                        let media_msgs: Vec<SlackMessage> = messages
                                            .iter()
                                            .filter(|m| has_downloadable_media(m))
                                            .cloned()
                                            .collect();
                                        let _ = tx
                                            .send(BackendUpdate::ChannelHistoryPrepended {
                                                channel_id,
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
                                        if !media_msgs.is_empty() {
                                            spawn_media_asset_downloads(
                                                c,
                                                tx,
                                                media_msgs,
                                                media_set,
                                                shutdown,
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        warn!(error = %e, "LoadOlderMessages failed");
                                    }
                                }
                            });
                        }
                    }
                    BackendCommand::SendMessage {
                        channel_id,
                        text,
                        parent_id,
                        reply_broadcast,
                    } => {
                        if !socket_connected {
                            enqueue_and_notify_outbox(
                                ctx,
                                &workspace_id,
                                &channel_id,
                                &text,
                                parent_id.as_deref(),
                                update_tx,
                            )
                            .await;
                            continue;
                        }
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        tokio::spawn(async move {
                            match c
                                .post_message_with_broadcast(
                                    &channel_id,
                                    &text,
                                    parent_id.as_deref(),
                                    reply_broadcast,
                                )
                                .await
                            {
                                Ok(resp) => {
                                    if let Some(msg) = resp.message {
                                        let slack_msg = SlackMessage::from_slack(
                                            &msg,
                                            &channel_id,
                                            &uid,
                                            bid.as_deref(),
                                            &users,
                                        );
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_message(&ws_id, &channel_id, &slack_msg)
                                        });
                                        let has_media = has_downloadable_media(&slack_msg);
                                        let msg_for_media = slack_msg.clone();
                                        let _ = tx
                                            .send(BackendUpdate::MessageReceived {
                                                channel_id,
                                                message: slack_msg,
                                            })
                                            .await;
                                        if has_media {
                                            spawn_media_asset_downloads(
                                                c,
                                                tx,
                                                vec![msg_for_media],
                                                media_set,
                                                shutdown,
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    if is_network_or_transient_error(&e) {
                                        warn!(error = %e, "Slack send network failure; queueing to offline outbox");
                                        enqueue_and_notify_outbox(
                                            &ctx_c,
                                            &ws_id,
                                            &channel_id,
                                            &text,
                                            parent_id.as_deref(),
                                            &tx,
                                        )
                                        .await;
                                    } else {
                                        warn!(error = %e, "Slack chat.postMessage failed");
                                        let _ = tx
                                            .send(BackendUpdate::Error(format!(
                                                "Slack send failed: {e}"
                                            )))
                                            .await;
                                    }
                                }
                            }
                        });
                    }
                    BackendCommand::EditMessage {
                        channel_id,
                        message_id,
                        text,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.update_message(&channel_id, &message_id, &text).await {
                                Ok(resp) => {
                                    if let Some(mut msg) = resp.message {
                                        if msg.ts.is_empty() {
                                            msg.ts = message_id.clone();
                                        }
                                        let mut slack_msg = SlackMessage::from_slack(
                                            &msg,
                                            &channel_id,
                                            &uid,
                                            bid.as_deref(),
                                            &users,
                                        );
                                        slack_msg.edited = true;
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_message(&ws_id, &channel_id, &slack_msg)
                                        });
                                        let _ = tx
                                            .send(BackendUpdate::MessageUpdated {
                                                channel_id,
                                                message: slack_msg,
                                            })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.update failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!("Edit failed: {e}")))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::DeleteMessage {
                        channel_id,
                        message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        tokio::spawn(async move {
                            match c.delete_message(&channel_id, &message_id).await {
                                Ok(()) => {
                                    let _ = ctx_c.with_store(|s| {
                                        s.delete_message(&ws_id, &channel_id, &message_id)
                                    });
                                    let _ = tx
                                        .send(BackendUpdate::MessageDeleted {
                                            channel_id,
                                            message_id,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.delete failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!("Delete failed: {e}")))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::JoinChannel { channel_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        loaded_history.insert(channel_id.clone());
                        if let Some(meta) = channel_meta.get_mut(&channel_id) {
                            meta.is_member = true;
                        }
                        tokio::spawn(async move {
                            match c.join_conversation(&channel_id).await {
                                Ok(_) => {
                                    let _ = tx
                                        .send(BackendUpdate::ChannelJoined {
                                            channel_id: channel_id.clone(),
                                        })
                                        .await;
                                    if let Ok(page) =
                                        c.conversations_history_page(&channel_id, 40, None).await
                                    {
                                        let _ = int_tx.send(SessionInternalEvent::CursorUpdated {
                                            channel_id: channel_id.clone(),
                                            cursor: page.next_cursor,
                                        });
                                        let messages: Vec<SlackMessage> = page
                                            .messages
                                            .iter()
                                            .filter(|m| m.parent_ts().is_none() && !m.ts.is_empty())
                                            .map(|m| {
                                                SlackMessage::from_slack(
                                                    m,
                                                    &channel_id,
                                                    &uid,
                                                    bid.as_deref(),
                                                    &users,
                                                )
                                            })
                                            .collect();
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_messages(&ws_id, &channel_id, &messages)
                                        });
                                        let media_msgs: Vec<SlackMessage> = messages
                                            .iter()
                                            .filter(|m| has_downloadable_media(m))
                                            .cloned()
                                            .collect();
                                        let _ = tx
                                            .send(BackendUpdate::ChannelMessagesLoaded {
                                                channel_id,
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
                                        if !media_msgs.is_empty() {
                                            spawn_media_asset_downloads(
                                                c,
                                                tx,
                                                media_msgs,
                                                media_set,
                                                shutdown,
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.join failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!("Join failed: {e}")))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::CreateChannel { name, is_private } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.create_conversation(&name, is_private).await {
                                Ok(conv) => {
                                    let mut ch = SlackChannel::from_slack(
                                        &conv,
                                        &ws_id,
                                        &uid,
                                        bid.as_deref(),
                                        &users,
                                        &[],
                                    );
                                    ch.is_member = true;
                                    let _ = ctx_c.with_store(|s| {
                                        s.upsert_channels(&ws_id, std::iter::once(&ch))
                                    });
                                    let _ = int_tx.send(SessionInternalEvent::ChannelMetaUpserted {
                                        channel_id: ch.id.clone(),
                                        meta: ChannelRuntimeMeta {
                                            name: ch.name.clone(),
                                            kind: ch.kind,
                                            unread_count: 0,
                                            dm_peer_id: None,
                                            is_member: true,
                                        },
                                    });
                                    let _ = tx.send(BackendUpdate::ChannelUpserted(ch)).await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.create failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Create channel failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::OpenDm { user_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        tokio::spawn(async move {
                            match c.open_dm(&user_id).await {
                                Ok(mut conv) => {
                                    conv.is_im = true;
                                    if conv.user.is_none() {
                                        conv.user = Some(user_id);
                                    }
                                    let history = c
                                        .conversations_history(&conv.id, 30)
                                        .await
                                        .unwrap_or_default();
                                    let ch = SlackChannel::from_slack(
                                        &conv,
                                        &ws_id,
                                        &uid,
                                        bid.as_deref(),
                                        &users,
                                        &history,
                                    );
                                    let _ = ctx_c.with_store(|s| {
                                        s.upsert_channels(&ws_id, std::iter::once(&ch))
                                    });
                                    let media_msgs: Vec<SlackMessage> = ch
                                        .messages
                                        .iter()
                                        .filter(|m| has_downloadable_media(m))
                                        .cloned()
                                        .collect();
                                    let _ = int_tx.send(SessionInternalEvent::ChannelMetaUpserted {
                                        channel_id: ch.id.clone(),
                                        meta: ChannelRuntimeMeta {
                                            name: ch.name.clone(),
                                            kind: ch.kind,
                                            unread_count: ch.unread_count,
                                            dm_peer_id: ch.dm_peer_id(&uid).map(str::to_string),
                                            is_member: true,
                                        },
                                    });
                                    let _ = tx.send(BackendUpdate::ChannelUpserted(ch)).await;
                                    if !media_msgs.is_empty() {
                                        spawn_media_asset_downloads(
                                            c,
                                            tx,
                                            media_msgs,
                                            media_set,
                                            shutdown,
                                        );
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.open failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!("Open DM failed: {e}")))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::OpenGroupDm { user_ids } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        tokio::spawn(async move {
                            match c.open_group_dm(&user_ids).await {
                                Ok(mut conv) => {
                                    if user_ids.len() > 1 {
                                        conv.is_mpim = true;
                                    } else {
                                        conv.is_im = true;
                                        if conv.user.is_none() {
                                            conv.user = user_ids.first().cloned();
                                        }
                                    }
                                    let history = c
                                        .conversations_history(&conv.id, 30)
                                        .await
                                        .unwrap_or_default();
                                    let mut ch = SlackChannel::from_slack(
                                        &conv,
                                        &ws_id,
                                        &uid,
                                        bid.as_deref(),
                                        &users,
                                        &history,
                                    );
                                    if ch.member_ids.is_empty() {
                                        ch.member_ids.push(uid.clone());
                                        for peer in &user_ids {
                                            if !ch.member_ids.contains(peer) {
                                                ch.member_ids.push(peer.clone());
                                            }
                                        }
                                    }
                                    if conv.is_mpim
                                        && (ch.name.starts_with("mpdm-") || ch.name == ch.id)
                                    {
                                        let peer_names: Vec<String> = user_ids
                                            .iter()
                                            .filter(|id| id.as_str() != uid.as_str())
                                            .map(|id| {
                                                users
                                                    .get(id)
                                                    .map(|u| u.name.clone())
                                                    .unwrap_or_else(|| id.clone())
                                            })
                                            .collect();
                                        if !peer_names.is_empty() {
                                            ch.name = peer_names.join(", ");
                                        }
                                    }
                                    let _ = ctx_c.with_store(|s| {
                                        s.upsert_channels(&ws_id, std::iter::once(&ch))
                                    });
                                    let media_msgs: Vec<SlackMessage> = ch
                                        .messages
                                        .iter()
                                        .filter(|m| has_downloadable_media(m))
                                        .cloned()
                                        .collect();
                                    let _ = int_tx.send(SessionInternalEvent::ChannelMetaUpserted {
                                        channel_id: ch.id.clone(),
                                        meta: ChannelRuntimeMeta {
                                            name: ch.name.clone(),
                                            kind: ch.kind,
                                            unread_count: ch.unread_count,
                                            dm_peer_id: ch.dm_peer_id(&uid).map(str::to_string),
                                            is_member: true,
                                        },
                                    });
                                    let _ = tx.send(BackendUpdate::ChannelUpserted(ch)).await;
                                    if !media_msgs.is_empty() {
                                        spawn_media_asset_downloads(
                                            c,
                                            tx,
                                            media_msgs,
                                            media_set,
                                            shutdown,
                                        );
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.open (Group DM) failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Open group DM failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::ToggleReaction {
                        channel_id,
                        message_id,
                        reaction_type,
                        currently_reacted,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let uid = current_user_id.clone();
                        tokio::spawn(async move {
                            let res = if currently_reacted {
                                c.remove_reaction(&channel_id, &message_id, &reaction_type)
                                    .await
                            } else {
                                c.add_reaction(&channel_id, &message_id, &reaction_type)
                                    .await
                            };
                            match res {
                                Ok(()) => {
                                    let _ = tx
                                        .send(BackendUpdate::ReactionToggled {
                                            channel_id,
                                            message_id,
                                            reaction: reaction_type,
                                            user_id: uid,
                                            added: !currently_reacted,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack reaction toggle failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Slack reaction failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::LoadThread {
                        channel_id,
                        parent_message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        tokio::spawn(async move {
                            match c
                                .conversations_replies(&channel_id, &parent_message_id, 50)
                                .await
                            {
                                Ok(raw) => {
                                    let replies: Vec<SlackMessage> = raw
                                        .iter()
                                        .map(|m| {
                                            SlackMessage::from_slack(
                                                m,
                                                &channel_id,
                                                &uid,
                                                bid.as_deref(),
                                                &users,
                                            )
                                        })
                                        .collect();
                                    let _ = ctx_c.with_store(|s| {
                                        s.upsert_messages(&ws_id, &channel_id, &replies)
                                    });
                                    let media_msgs: Vec<SlackMessage> = replies
                                        .iter()
                                        .filter(|m| has_downloadable_media(m))
                                        .cloned()
                                        .collect();
                                    let _ = tx
                                        .send(BackendUpdate::ThreadRepliesLoaded {
                                            channel_id,
                                            parent_id: parent_message_id,
                                            replies,
                                        })
                                        .await;
                                    if !media_msgs.is_empty() {
                                        spawn_media_asset_downloads(
                                            c,
                                            tx,
                                            media_msgs,
                                            media_set,
                                            shutdown,
                                        );
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.replies failed");
                                }
                            }
                        });
                    }
                    BackendCommand::UploadFile {
                        channel_id,
                        filename,
                        bytes,
                        thread_ts,
                        initial_comment,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_c = ctx.clone();
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        let media_set = requested_media.clone();
                        let shutdown = session_shutdown_rx.clone();
                        tokio::spawn(async move {
                            match c
                                .upload_file(
                                    &channel_id,
                                    &filename,
                                    bytes,
                                    thread_ts.as_deref(),
                                    initial_comment.as_deref(),
                                )
                                .await
                            {
                                Ok(file_id) => {
                                    let _ = tx
                                        .send(BackendUpdate::FileUploaded {
                                            channel_id: channel_id.clone(),
                                            file_id: file_id.clone(),
                                            filename,
                                        })
                                        .await;
                                    // Refresh latest messages so uploaded file appears even if
                                    // the workspace lacks `file_share` Socket Mode events.
                                    tokio::time::sleep(Duration::from_millis(350)).await;
                                    if *shutdown.borrow() {
                                        return;
                                    }
                                    let fetched = if let Some(ref parent) = thread_ts {
                                        c.conversations_replies(&channel_id, parent, 10)
                                            .await
                                            .ok()
                                    } else {
                                        c.conversations_history(&channel_id, 5).await.ok()
                                    };
                                    if let Some(raw_msgs) = fetched
                                        && let Some(found) = raw_msgs.iter().rev().find(|m| {
                                            m.files.iter().any(|f| f.id == file_id)
                                        })
                                    {
                                        let slack_msg = SlackMessage::from_slack(
                                            found,
                                            &channel_id,
                                            &uid,
                                            bid.as_deref(),
                                            &users,
                                        );
                                        let _ = ctx_c.with_store(|s| {
                                            s.upsert_message(&ws_id, &channel_id, &slack_msg)
                                        });
                                        let has_media = has_downloadable_media(&slack_msg);
                                        let msg_for_media = slack_msg.clone();
                                        let _ = tx
                                            .send(BackendUpdate::MessageReceived {
                                                channel_id,
                                                message: slack_msg,
                                            })
                                            .await;
                                        if has_media {
                                            spawn_media_asset_downloads(
                                                c,
                                                tx,
                                                vec![msg_for_media],
                                                media_set,
                                                shutdown,
                                            );
                                        }
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack file upload failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "File upload failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::SearchMessages { query, count, page } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        let ch_names: HashMap<String, String> = channel_meta
                            .iter()
                            .map(|(k, v)| (k.clone(), v.name.clone()))
                            .collect();
                        tokio::spawn(async move {
                            match c.search_messages(&query, count, page).await {
                                Ok(resp) => {
                                    let hits: Vec<SearchHit> = resp
                                        .messages
                                        .matches
                                        .into_iter()
                                        .map(|m| {
                                            let author_label = m.author_label().to_string();
                                            let uid = m.user.unwrap_or_default();
                                            let username = users
                                                .get(&uid)
                                                .map(|u| u.name.clone())
                                                .unwrap_or(author_label);
                                            let channel_name = if !m.channel.name.is_empty() {
                                                m.channel.name
                                            } else {
                                                ch_names
                                                    .get(&m.channel.id)
                                                    .cloned()
                                                    .unwrap_or_else(|| m.channel.id.clone())
                                            };
                                            let timestamp_iso = slack_ts_to_rfc3339(&m.ts);
                                            let (display_time, _) =
                                                format_timestamp(&timestamp_iso);
                                            SearchHit {
                                                channel_id: m.channel.id,
                                                channel_name,
                                                message_id: m.ts,
                                                user_id: uid,
                                                username,
                                                text: m.text,
                                                permalink: m.permalink,
                                                timestamp_iso,
                                                display_time,
                                            }
                                        })
                                        .collect();
                                    let _ = tx
                                        .send(BackendUpdate::SearchResultsLoaded {
                                            query,
                                            hits,
                                            total: resp.messages.total,
                                            page: resp.messages.paging.page.max(page),
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack search.messages failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Search failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::PinMessage {
                        channel_id,
                        message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.add_pin(&channel_id, &message_id).await {
                                Ok(()) => {
                                    if let Ok(items) = c.list_pins(&channel_id).await {
                                        let pins = map_pin_items(&channel_id, items, &users);
                                        let _ = tx
                                            .send(BackendUpdate::PinsLoaded { channel_id, pins })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack pins.add failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Pin message failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::UnpinMessage {
                        channel_id,
                        message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.remove_pin(&channel_id, &message_id).await {
                                Ok(()) => {
                                    if let Ok(items) = c.list_pins(&channel_id).await {
                                        let pins = map_pin_items(&channel_id, items, &users);
                                        let _ = tx
                                            .send(BackendUpdate::PinsLoaded { channel_id, pins })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack pins.remove failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Unpin message failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::LoadPins { channel_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.list_pins(&channel_id).await {
                                Ok(items) => {
                                    let pins = map_pin_items(&channel_id, items, &users);
                                    let _ = tx
                                        .send(BackendUpdate::PinsLoaded { channel_id, pins })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack pins.list failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Load pins failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::LoadChannelMembers { channel_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        let bots = bot_user_ids.clone();
                        tokio::spawn(async move {
                            match c.conversation_members(&channel_id, 500).await {
                                Ok(ids) => {
                                    let members = map_channel_members(ids, &users, &bots);
                                    let _ = tx
                                        .send(BackendUpdate::ChannelMembersLoaded {
                                            channel_id,
                                            members,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.members failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Load members failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::InviteToChannel {
                        channel_id,
                        user_ids,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let users = users_cache.clone();
                        let bots = bot_user_ids.clone();
                        tokio::spawn(async move {
                            match c.invite_to_conversation(&channel_id, &user_ids).await {
                                Ok(()) => {
                                    if let Ok(ids) = c.conversation_members(&channel_id, 500).await
                                    {
                                        let members = map_channel_members(ids, &users, &bots);
                                        let _ = tx
                                            .send(BackendUpdate::ChannelMembersLoaded {
                                                channel_id,
                                                members,
                                            })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.invite failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Invite to channel failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::LeaveChannel { channel_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        if let Some(meta) = channel_meta.get_mut(&channel_id) {
                            meta.is_member = false;
                            meta.unread_count = 0;
                        }
                        update_dock_badge(&ctx.notifier, &channel_meta);
                        tokio::spawn(async move {
                            match c.leave_conversation(&channel_id).await {
                                Ok(()) => {
                                    let _ = tx
                                        .send(BackendUpdate::ChannelLeft { channel_id })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.leave failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Leave channel failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::SetChannelTopic {
                        channel_id,
                        topic,
                        purpose,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c.set_conversation_topic(&channel_id, &topic).await {
                                Ok(()) => {
                                    if let Some(p) = purpose
                                        && let Err(e) =
                                            c.set_conversation_purpose(&channel_id, &p).await
                                    {
                                        warn!(error = %e, "Slack conversations.setPurpose failed");
                                    }
                                    let _ = tx
                                        .send(BackendUpdate::ChannelTopicUpdated {
                                            channel_id,
                                            topic,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.setTopic failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Update topic failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::ScheduleMessage {
                        channel_id,
                        text,
                        post_at,
                        thread_ts,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c
                                .schedule_message(&channel_id, &text, post_at, thread_ts.as_deref())
                                .await
                            {
                                Ok(created) => {
                                    let messages = match c.list_scheduled_messages(None).await {
                                        Ok(list) => list
                                            .into_iter()
                                            .map(map_scheduled_message)
                                            .collect(),
                                        Err(_) => vec![map_scheduled_message(created)],
                                    };
                                    let _ = tx
                                        .send(BackendUpdate::ScheduledMessagesLoaded { messages })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.scheduleMessage failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Schedule message failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::LoadScheduledMessages { channel_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c.list_scheduled_messages(channel_id.as_deref()).await {
                                Ok(list) => {
                                    let messages =
                                        list.into_iter().map(map_scheduled_message).collect();
                                    let _ = tx
                                        .send(BackendUpdate::ScheduledMessagesLoaded { messages })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.scheduledMessages.list failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Load scheduled messages failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::DeleteScheduledMessage {
                        channel_id,
                        scheduled_message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c
                                .delete_scheduled_message(&channel_id, &scheduled_message_id)
                                .await
                            {
                                Ok(()) => {
                                    if let Ok(list) = c.list_scheduled_messages(None).await {
                                        let messages =
                                            list.into_iter().map(map_scheduled_message).collect();
                                        let _ = tx
                                            .send(BackendUpdate::ScheduledMessagesLoaded {
                                                messages,
                                            })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.deleteScheduledMessage failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Cancel scheduled message failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::GetPermalink {
                        channel_id,
                        message_id,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c.get_permalink(&channel_id, &message_id).await {
                                Ok(permalink) => {
                                    let _ = tx
                                        .send(BackendUpdate::PermalinkLoaded {
                                            channel_id,
                                            message_id,
                                            permalink,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.getPermalink failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Copy link failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::SetStatus {
                        status_text,
                        status_emoji,
                        status_expiration,
                    } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let uid = current_user_id.clone();
                        tokio::spawn(async move {
                            match c
                                .set_user_status(&status_text, &status_emoji, status_expiration)
                                .await
                            {
                                Ok(()) => {
                                    let _ = int_tx.send(SessionInternalEvent::UserStatusChanged {
                                        user_id: uid.clone(),
                                        status_text: status_text.clone(),
                                        status_emoji: status_emoji.clone(),
                                    });
                                    let _ = tx
                                        .send(BackendUpdate::UserStatusUpdated {
                                            user_id: uid,
                                            status_text,
                                            status_emoji,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack users.profile.set failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Set status failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::SetPresence { away } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let int_tx = internal_tx.clone();
                        let uid = current_user_id.clone();
                        let presence = if away { "away" } else { "auto" };
                        tokio::spawn(async move {
                            match c.set_user_presence(presence).await {
                                Ok(()) => {
                                    let _ = int_tx.send(SessionInternalEvent::PresencePolled {
                                        user_id: uid.clone(),
                                        online: !away,
                                    });
                                    let _ = tx
                                        .send(BackendUpdate::PresenceChanged {
                                            user_id: uid,
                                            online: !away,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack users.setPresence failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!(
                                            "Set presence failed: {e}"
                                        )))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::SignOut => {
                        if let Some(ref ws_store) = ctx.workspace_store {
                            let _ = ws_store.remove_account(&workspace_id);
                        }
                        let updated_accounts = ctx.load_accounts();
                        let _ = update_tx
                            .send(BackendUpdate::WorkspaceAccountsUpdated(updated_accounts))
                            .await;
                        ctx.notifier.set_dock_badge(0);
                        cleanup_session(&client, &session_shutdown_tx, &ws_fwd_handle);
                        return Some(SessionTarget::SignedOut);
                    }
                    BackendCommand::RefreshUserProfile { user_id } => {
                        if user_id.is_empty() || user_id == "USLACK" || user_id == "USLACKBOT" {
                            continue;
                        }
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let ctx_clone = ctx.clone();
                        let ws_id = workspace_id.clone();
                        tokio::spawn(async move {
                            if let Ok(api_user) = c.get_user_info(&user_id).await {
                                let mut profile = UserProfile::from_slack(&api_user);
                                if let Ok(online) = c.get_user_presence(&user_id).await {
                                    profile.online = online;
                                }
                                let _ = ctx_clone.with_store(|s| {
                                    s.upsert_users(&ws_id, std::iter::once(&profile))
                                });
                                let avatar_job = profile
                                    .avatar_url
                                    .clone()
                                    .zip(profile.avatar_asset_key());
                                let _ = tx.send(BackendUpdate::UserProfileUpdated(profile)).await;
                                if let Some((url, asset_key)) = avatar_job
                                    && let Ok(bytes) = c.download_bytes(&url, false).await
                                {
                                    let _ = tx
                                        .send(BackendUpdate::RemoteAssetLoaded {
                                            key: asset_key,
                                            bytes,
                                        })
                                        .await;
                                }
                            }
                        });
                    }
                }
            }
            maybe_ev = ws_fwd_rx.recv() => {
                let Some(ev) = maybe_ev else { continue };
                match ev {
                    SlackSocketEvent::Hello { .. } => {
                        let was_disconnected = !socket_connected;
                        socket_connected = true;
                        let _ = update_tx
                            .send(BackendUpdate::ConnectionStatusChanged(
                                ConnectionStatus::Connected,
                            ))
                            .await;
                        if was_disconnected {
                            spawn_flush_outbox(
                                ctx.clone(),
                                client.clone(),
                                update_tx.clone(),
                                workspace_id.clone(),
                                current_user_id.clone(),
                                self_bot_id.clone(),
                                users_cache.clone(),
                                requested_media.clone(),
                                session_shutdown_rx.clone(),
                            );
                        }
                    }
                    SlackSocketEvent::Disconnect { .. } => {
                        socket_connected = false;
                        let queued = ctx
                            .with_store(|s| s.outbox_count(&workspace_id).unwrap_or(0))
                            .unwrap_or(0);
                        let status = if queued > 0 {
                            ConnectionStatus::Offline { queued }
                        } else {
                            ConnectionStatus::Reconnecting
                        };
                        let _ = update_tx
                            .send(BackendUpdate::ConnectionStatusChanged(status))
                            .await;
                    }
                    SlackSocketEvent::Message {
                        channel,
                        message,
                        is_edit,
                    } => {
                        latest_ts_by_channel.insert(channel.clone(), message.ts.clone());
                        let mut slack_msg = SlackMessage::from_slack(
                            &message,
                            &channel,
                            &current_user_id,
                            self_bot_id.as_deref(),
                            &users_cache,
                        );
                        if is_edit {
                            slack_msg.edited = true;
                        }
                        if slack_msg.user_id == current_user_id {
                            own_message_ids.insert(slack_msg.id.clone());
                        }
                        let _ = ctx.with_store(|s| s.upsert_message(&workspace_id, &channel, &slack_msg));

                        if has_downloadable_media(&slack_msg) {
                            spawn_media_asset_downloads(
                                client.clone(),
                                update_tx.clone(),
                                vec![slack_msg.clone()],
                                requested_media.clone(),
                                session_shutdown_rx.clone(),
                            );
                        }

                        if !is_edit {
                            let meta = channel_meta.get(&channel);
                            let is_dm = meta.map(|m| m.kind == ChannelKind::Dm).unwrap_or(false);
                            let channel_name = meta
                                .map(|m| m.name.clone())
                                .unwrap_or_else(|| channel.clone());
                            let is_from_me = slack_msg.user_id == current_user_id;
                            let mentions_me =
                                text_mentions_user(&slack_msg.text, &current_user_id);

                            if let Some(activity) = build_activity_item_for_message(
                                &slack_msg,
                                &current_user_id,
                                &channel_name,
                                is_dm,
                            ) {
                                let _ = update_tx
                                    .send(BackendUpdate::ActivityReceived(activity))
                                    .await;
                            }

                            if !is_from_me && active_channel_id.as_deref() != Some(channel.as_str())
                            {
                                if let Some(m) = channel_meta.get_mut(&channel) {
                                    m.unread_count = m.unread_count.saturating_add(1);
                                }
                                update_dock_badge(&ctx.notifier, &channel_meta);
                            }

                            if should_notify(
                                is_dm,
                                mentions_me,
                                is_from_me,
                                ctx.window_focused.load(Ordering::Relaxed),
                                ctx.notifier.is_muted(),
                            ) {
                                let title = if is_dm {
                                    slack_msg.author_name.clone()
                                } else {
                                    format!("{} in #{channel_name}", slack_msg.author_name)
                                };
                                let subtitle = workspace.name.as_str();
                                let _ = ctx.notifier.notify_channel_message(
                                    &channel,
                                    &title,
                                    subtitle,
                                    &slack_msg.text,
                                );
                            }
                        }

                        let update = if is_edit {
                            BackendUpdate::MessageUpdated {
                                channel_id: channel,
                                message: slack_msg,
                            }
                        } else {
                            BackendUpdate::MessageReceived {
                                channel_id: channel,
                                message: slack_msg,
                            }
                        };
                        let _ = update_tx.send(update).await;
                    }
                    SlackSocketEvent::MessageDeleted {
                        channel,
                        deleted_ts,
                    } => {
                        let _ = ctx.with_store(|s| {
                            s.delete_message(&workspace_id, &channel, &deleted_ts)
                        });
                        let _ = update_tx
                            .send(BackendUpdate::MessageDeleted {
                                channel_id: channel,
                                message_id: deleted_ts,
                            })
                            .await;
                    }
                    SlackSocketEvent::ReactionAdded {
                        channel,
                        item_ts,
                        reaction,
                        user,
                    } => {
                        if user != current_user_id && own_message_ids.contains(&item_ts) {
                            let actor_name = users_cache
                                .get(&user)
                                .map(|u| u.name.clone())
                                .unwrap_or_else(|| user.clone());
                            let channel_name = channel_meta
                                .get(&channel)
                                .map(|m| m.name.clone())
                                .unwrap_or_else(|| channel.clone());
                            let now_iso = chrono::Utc::now().to_rfc3339();
                            let (display_time, _) = format_timestamp(&now_iso);
                            let _ = update_tx
                                .send(BackendUpdate::ActivityReceived(ActivityItem {
                                    id: format!("react:{channel}:{item_ts}:{user}:{reaction}"),
                                    kind: ActivityKind::Reaction,
                                    channel_id: channel.clone(),
                                    channel_name,
                                    message_id: item_ts.clone(),
                                    parent_id: None,
                                    actor_id: user.clone(),
                                    actor_name,
                                    preview_text: format!("reacted with :{reaction}:"),
                                    reaction: Some(reaction.clone()),
                                    timestamp_iso: now_iso,
                                    display_time,
                                    unread: true,
                                }))
                                .await;
                        }
                        let _ = update_tx
                            .send(BackendUpdate::ReactionToggled {
                                channel_id: channel,
                                message_id: item_ts,
                                reaction,
                                user_id: user,
                                added: true,
                            })
                            .await;
                    }
                    SlackSocketEvent::ReactionRemoved {
                        channel,
                        item_ts,
                        reaction,
                        user,
                    } => {
                        let _ = update_tx
                            .send(BackendUpdate::ReactionToggled {
                                channel_id: channel,
                                message_id: item_ts,
                                reaction,
                                user_id: user,
                                added: false,
                            })
                            .await;
                    }
                    SlackSocketEvent::ChannelCreated { channel } => {
                        let ch = SlackChannel::from_slack(
                            &channel,
                            &workspace_id,
                            &current_user_id,
                            self_bot_id.as_deref(),
                            &users_cache,
                            &[],
                        );
                        let _ = ctx.with_store(|s| {
                            s.upsert_channels(&workspace_id, std::iter::once(&ch))
                        });
                        channel_meta.insert(
                            ch.id.clone(),
                            ChannelRuntimeMeta {
                                name: ch.name.clone(),
                                kind: ch.kind,
                                unread_count: 0,
                                dm_peer_id: ch.dm_peer_id(&current_user_id).map(str::to_string),
                                is_member: ch.is_member,
                            },
                        );
                        let _ = update_tx.send(BackendUpdate::ChannelUpserted(ch)).await;
                    }
                    SlackSocketEvent::ChannelRenamed {
                        channel_id,
                        new_name,
                    } => {
                        if let Some(meta) = channel_meta.get_mut(&channel_id) {
                            meta.name = new_name.clone();
                        }
                        let _ = update_tx
                            .send(BackendUpdate::ChannelRenamed {
                                channel_id,
                                new_name,
                            })
                            .await;
                    }
                    SlackSocketEvent::ChannelArchived { channel_id } => {
                        channel_meta.remove(&channel_id);
                        update_dock_badge(&ctx.notifier, &channel_meta);
                        let _ = update_tx
                            .send(BackendUpdate::ChannelArchived { channel_id })
                            .await;
                    }
                    SlackSocketEvent::MemberJoinedChannel {
                        channel_id,
                        user_id,
                    } => {
                        if user_id == current_user_id {
                            if let Some(meta) = channel_meta.get_mut(&channel_id) {
                                meta.is_member = true;
                            }
                            let _ = update_tx
                                .send(BackendUpdate::ChannelJoined { channel_id })
                                .await;
                        }
                    }
                    SlackSocketEvent::MemberLeftChannel {
                        channel_id,
                        user_id,
                    } => {
                        if user_id == current_user_id {
                            if let Some(meta) = channel_meta.get_mut(&channel_id) {
                                meta.is_member = false;
                                meta.unread_count = 0;
                            }
                            update_dock_badge(&ctx.notifier, &channel_meta);
                            let _ = update_tx
                                .send(BackendUpdate::ChannelLeft { channel_id })
                                .await;
                        }
                    }
                    SlackSocketEvent::UserChanged { user } => {
                        let mut profile = UserProfile::from_slack(&user);
                        if let Some(existing) = users_cache.get(&profile.id) {
                            profile.online = existing.online;
                        }
                        Arc::make_mut(&mut users_cache).insert(profile.id.clone(), profile.clone());
                        let _ = ctx.with_store(|s| {
                            s.upsert_users(&workspace_id, std::iter::once(&profile))
                        });
                        let avatar_job =
                            profile.avatar_url.clone().zip(profile.avatar_asset_key());
                        let _ = update_tx
                            .send(BackendUpdate::UserProfileUpdated(profile))
                            .await;
                        if let Some((url, asset_key)) = avatar_job {
                            let c = client.clone();
                            let tx = update_tx.clone();
                            tokio::spawn(async move {
                                if let Ok(bytes) = c.download_bytes(&url, false).await {
                                    let _ = tx
                                        .send(BackendUpdate::RemoteAssetLoaded {
                                            key: asset_key,
                                            bytes,
                                        })
                                        .await;
                                }
                            });
                        }
                    }
                }
            }
        }
    }
}

/// Offline mode loop when network is unavailable at startup: keeps cached SQLite state usable,
/// queues outbound messages into the persistent outbox, saves drafts, and retries automatically.
async fn run_offline_session(
    ctx: &BackendContext,
    target: &SessionTarget,
    workspace_id: Option<&str>,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Option<SessionTarget> {
    let ws_key = workspace_id.unwrap_or("offline").to_string();
    let queued = ctx
        .with_store(|s| s.outbox_count(&ws_key).unwrap_or(0))
        .unwrap_or(0);
    let _ = update_tx
        .send(BackendUpdate::ConnectionStatusChanged(
            ConnectionStatus::Offline { queued },
        ))
        .await;

    let mut retry_timer = tokio::time::interval_at(
        Instant::now() + OFFLINE_RECONNECT_INTERVAL,
        OFFLINE_RECONNECT_INTERVAL,
    );
    retry_timer.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = retry_timer.tick() => {
                let _ = update_tx
                    .send(BackendUpdate::ConnectionStatusChanged(
                        ConnectionStatus::Reconnecting,
                    ))
                    .await;
                return Some(target.clone());
            }
            maybe_cmd = cmd_rx.recv() => {
                let cmd = maybe_cmd?;
                match cmd {
                    BackendCommand::Reconnect { mode } => {
                        return Some(SessionTarget::Default { mode });
                    }
                    BackendCommand::RetryOutbox => {
                        let _ = update_tx
                            .send(BackendUpdate::ConnectionStatusChanged(
                                ConnectionStatus::Reconnecting,
                            ))
                            .await;
                        return Some(target.clone());
                    }
                    BackendCommand::SwitchWorkspace { workspace_id: next_ws } => {
                        let _ = update_tx
                            .send(BackendUpdate::WorkspaceSwitched {
                                workspace_id: next_ws.clone(),
                            })
                            .await;
                        return Some(SessionTarget::Workspace {
                            workspace_id: next_ws,
                            mode: None,
                        });
                    }
                    BackendCommand::AddWorkspace {
                        account,
                        app_token,
                        api_token,
                        secondary_api_token,
                    } => {
                        match handle_add_workspace(
                            ctx,
                            account,
                            app_token,
                            api_token,
                            secondary_api_token,
                            update_tx,
                        )
                        .await
                        {
                            Ok(new_ws_id) => {
                                return Some(SessionTarget::Workspace {
                                    workspace_id: new_ws_id,
                                    mode: None,
                                });
                            }
                            Err(msg) => {
                                let _ = update_tx.send(BackendUpdate::Error(msg)).await;
                            }
                        }
                    }
                    BackendCommand::StartOAuth {
                        client_id,
                        client_secret,
                        app_token,
                    } => {
                        spawn_oauth_login(
                            ctx.clone(),
                            update_tx.clone(),
                            client_id,
                            client_secret,
                            app_token,
                        );
                    }
                    BackendCommand::RemoveWorkspace { workspace_id: remove_ws } => {
                        if let Some(next) = handle_remove_workspace(
                            ctx,
                            &remove_ws,
                            workspace_id,
                            update_tx,
                        )
                        .await
                        {
                            return Some(next);
                        }
                    }
                    BackendCommand::SignOut => {
                        if let Some(ws_id) = workspace_id
                            && let Some(ref ws_store) = ctx.workspace_store
                        {
                            let _ = ws_store.remove_account(ws_id);
                        }
                        let updated_accounts = ctx.load_accounts();
                        let _ = update_tx
                            .send(BackendUpdate::WorkspaceAccountsUpdated(updated_accounts))
                            .await;
                        return Some(SessionTarget::SignedOut);
                    }
                    BackendCommand::SendMessage {
                        channel_id,
                        text,
                        parent_id,
                        ..
                    } => {
                        enqueue_and_notify_outbox(
                            ctx,
                            &ws_key,
                            &channel_id,
                            &text,
                            parent_id.as_deref(),
                            update_tx,
                        )
                        .await;
                    }
                    BackendCommand::SaveDraft {
                        workspace_id: draft_ws,
                        channel_id,
                        text,
                    } => {
                        let effective_ws = if draft_ws.is_empty() {
                            ws_key.as_str()
                        } else {
                            draft_ws.as_str()
                        };
                        let _ = ctx.with_store(|s| s.save_draft(effective_ws, &channel_id, &text));
                    }
                    BackendCommand::SetWindowFocused { focused } => {
                        ctx.window_focused.store(focused, Ordering::Relaxed);
                    }
                    BackendCommand::SetNotificationsMuted { muted } => {
                        ctx.notifier.set_muted(muted);
                    }
                    _ => {
                        debug!("ignoring online-only command while offline");
                    }
                }
            }
        }
    }
}

/// Wait for sign-in (`AddWorkspace` / `StartOAuth`), workspace switch, or explicit reconnect.
async fn wait_for_auth_or_session_change(
    ctx: &BackendContext,
    active_ws: Option<&str>,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Option<SessionTarget> {
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            BackendCommand::Reconnect { mode } => {
                return Some(SessionTarget::Default { mode });
            }
            BackendCommand::SwitchWorkspace { workspace_id } => {
                let _ = update_tx
                    .send(BackendUpdate::WorkspaceSwitched {
                        workspace_id: workspace_id.clone(),
                    })
                    .await;
                return Some(SessionTarget::Workspace {
                    workspace_id,
                    mode: None,
                });
            }
            BackendCommand::AddWorkspace {
                account,
                app_token,
                api_token,
                secondary_api_token,
            } => {
                match handle_add_workspace(
                    ctx,
                    account,
                    app_token,
                    api_token,
                    secondary_api_token,
                    update_tx,
                )
                .await
                {
                    Ok(new_ws_id) => {
                        return Some(SessionTarget::Workspace {
                            workspace_id: new_ws_id,
                            mode: None,
                        });
                    }
                    Err(msg) => {
                        let _ = update_tx.send(BackendUpdate::Error(msg)).await;
                    }
                }
            }
            BackendCommand::StartOAuth {
                client_id,
                client_secret,
                app_token,
            } => {
                spawn_oauth_login(
                    ctx.clone(),
                    update_tx.clone(),
                    client_id,
                    client_secret,
                    app_token,
                );
            }
            BackendCommand::RemoveWorkspace { workspace_id } => {
                if let Some(next) =
                    handle_remove_workspace(ctx, &workspace_id, active_ws, update_tx).await
                {
                    return Some(next);
                }
            }
            BackendCommand::SaveDraft {
                workspace_id,
                channel_id,
                text,
            } => {
                let effective_ws = if workspace_id.is_empty() {
                    active_ws.unwrap_or("default")
                } else {
                    workspace_id.as_str()
                };
                let _ = ctx.with_store(|s| s.save_draft(effective_ws, &channel_id, &text));
            }
            BackendCommand::SetWindowFocused { focused } => {
                ctx.window_focused.store(focused, Ordering::Relaxed);
            }
            BackendCommand::SetNotificationsMuted { muted } => {
                ctx.notifier.set_muted(muted);
            }
            _ => {}
        }
    }
    None
}

fn cleanup_session(
    client: &SlackApiClient,
    session_shutdown_tx: &watch::Sender<bool>,
    ws_fwd_handle: &tokio::task::JoinHandle<()>,
) {
    let _ = session_shutdown_tx.send(true);
    client.shutdown();
    ws_fwd_handle.abort();
}

fn resolve_hydration_workspace_id(
    ctx: &BackendContext,
    target: &SessionTarget,
    accounts: &[WorkspaceAccount],
) -> Option<String> {
    if let SessionTarget::Workspace { workspace_id, .. } = target
        && !workspace_id.is_empty()
    {
        return Some(workspace_id.clone());
    }
    if let Some(first) = accounts.first()
        && !first.team_id.is_empty()
    {
        return Some(first.team_id.clone());
    }
    ctx.with_store(|store| {
        store
            .list_workspaces()
            .ok()
            .and_then(|list| list.into_iter().next())
            .map(|ws| ws.id)
    })
    .flatten()
}

fn build_cold_start_updates(
    store: &OfflineStore,
    workspace_id: &str,
    accounts: &[WorkspaceAccount],
) -> Vec<BackendUpdate> {
    let Ok(cached) = store.load_cached_workspace(workspace_id) else {
        return Vec::new();
    };
    let mut updates = Vec::new();
    let workspaces = build_workspace_list(accounts, cached.workspace.as_ref());
    if !workspaces.is_empty() {
        updates.push(BackendUpdate::WorkspacesUpdated(workspaces));
    }
    updates.push(BackendUpdate::DraftsLoaded {
        drafts: cached.draft_entries,
    });
    if !cached.users.is_empty() || !cached.channels.is_empty() {
        updates.push(BackendUpdate::SyncedState {
            users: cached.users,
            channels: cached.channels,
        });
    }
    if !cached.outbox.is_empty() {
        updates.push(BackendUpdate::ConnectionStatusChanged(
            ConnectionStatus::Offline {
                queued: cached.outbox.len(),
            },
        ));
    }
    updates
}

fn build_workspace_list(
    accounts: &[WorkspaceAccount],
    active: Option<&WorkspaceInfo>,
) -> Vec<WorkspaceInfo> {
    let mut list: Vec<WorkspaceInfo> = accounts.iter().map(|a| a.to_workspace_info()).collect();
    if let Some(ws) = active {
        if let Some(existing) = list.iter_mut().find(|item| item.id == ws.id) {
            *existing = ws.clone();
        } else {
            list.push(ws.clone());
        }
    }
    list
}

fn resolve_credentials(
    ctx: &BackendContext,
    target: &SessionTarget,
    accounts: &[WorkspaceAccount],
) -> Result<Option<SlackCredentials>, String> {
    match target {
        SessionTarget::Workspace { workspace_id, mode } => {
            if let Some(ref store) = ctx.workspace_store {
                match store.load_credentials_for(workspace_id, *mode, ctx.trace_wire) {
                    Ok(Some(creds)) => return Ok(Some(creds)),
                    Ok(None) => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            let fallback_mode = mode.unwrap_or(SlackTokenMode::Auto);
            Ok(SlackCredentials::load(fallback_mode, ctx.trace_wire).ok())
        }
        SessionTarget::SignedOut => Ok(None),
        SessionTarget::Default { mode } => {
            if let Some(ref store) = ctx.workspace_store {
                for acct in accounts {
                    let mode_override = match mode {
                        SlackTokenMode::Auto => None,
                        explicit => Some(*explicit),
                    };
                    if let Ok(Some(creds)) =
                        store.load_credentials_for(&acct.team_id, mode_override, ctx.trace_wire)
                    {
                        return Ok(Some(creds));
                    }
                }
            }
            Ok(SlackCredentials::load(*mode, ctx.trace_wire).ok())
        }
    }
}

async fn handle_add_workspace(
    ctx: &BackendContext,
    account: WorkspaceAccount,
    app_token: String,
    api_token: String,
    secondary_api_token: Option<String>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Result<String, String> {
    let app_token = app_token.trim().to_string();
    let api_token = api_token.trim().to_string();
    let secondary_api_token = secondary_api_token
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let is_bot = api_token.starts_with("xoxb-");

    let verified = verify_credentials(&app_token, &api_token, is_bot)
        .await
        .map_err(|e| format!("Credential verification failed: {e:#}"))?;

    let team_id = if !verified.team_id.is_empty() {
        verified.team_id.clone()
    } else {
        account.team_id.clone()
    };
    if team_id.is_empty() {
        return Err("Slack auth.test did not return a workspace team_id".into());
    }

    let final_account = WorkspaceAccount {
        team_id: team_id.clone(),
        team_name: if !verified.team_name.is_empty() {
            verified.team_name
        } else {
            account.team_name
        },
        domain: if !verified.domain.is_empty() {
            verified.domain
        } else {
            account.domain
        },
        default_mode: if verified.is_bot {
            SlackTokenMode::Bot
        } else {
            SlackTokenMode::User
        },
        user_id: Some(verified.user_id),
        accent_hex: account.accent_hex,
    };

    let Some(ref ws_store) = ctx.workspace_store else {
        return Err("macOS Keychain workspace store is unavailable".into());
    };

    let existing = ws_store
        .load_stored_credentials(&team_id)
        .ok()
        .flatten();
    let stored = merge_stored_credentials(existing, app_token, api_token, secondary_api_token)
        .map_err(|e| format!("Invalid workspace credentials: {e}"))?;

    let accounts = ws_store
        .save_workspace(final_account, &stored)
        .map_err(|e| format!("Failed to save workspace to Keychain: {e}"))?;

    let _ = update_tx
        .send(BackendUpdate::WorkspaceAccountsUpdated(accounts.clone()))
        .await;
    let _ = update_tx
        .send(BackendUpdate::WorkspacesUpdated(
            accounts.iter().map(|a| a.to_workspace_info()).collect(),
        ))
        .await;
    let _ = update_tx
        .send(BackendUpdate::WorkspaceSwitched {
            workspace_id: team_id.clone(),
        })
        .await;

    Ok(team_id)
}

fn merge_stored_credentials(
    existing: Option<StoredCredentials>,
    app_token: String,
    api_token: String,
    secondary_api_token: Option<String>,
) -> Result<StoredCredentials, crate::keychain::KeychainError> {
    let mut user_token = existing.as_ref().and_then(|e| e.user_token.clone());
    let mut bot_token = existing.as_ref().and_then(|e| e.bot_token.clone());
    for tok in std::iter::once(api_token).chain(secondary_api_token) {
        if tok.starts_with("xoxp-") {
            user_token = Some(tok);
        } else if tok.starts_with("xoxb-") {
            bot_token = Some(tok);
        }
    }
    StoredCredentials::new(app_token, user_token, bot_token)
}

async fn handle_remove_workspace(
    ctx: &BackendContext,
    remove_ws: &str,
    active_ws: Option<&str>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Option<SessionTarget> {
    let Some(ref ws_store) = ctx.workspace_store else {
        let _ = update_tx
            .send(BackendUpdate::Error(
                "Workspace store unavailable".to_string(),
            ))
            .await;
        return None;
    };

    match ws_store.remove_account(remove_ws) {
        Ok(accounts) => {
            let _ = update_tx
                .send(BackendUpdate::WorkspaceAccountsUpdated(accounts.clone()))
                .await;
            let _ = update_tx
                .send(BackendUpdate::WorkspacesUpdated(
                    accounts.iter().map(|a| a.to_workspace_info()).collect(),
                ))
                .await;
            if active_ws == Some(remove_ws) {
                if let Some(first) = accounts.first() {
                    let _ = update_tx
                        .send(BackendUpdate::WorkspaceSwitched {
                            workspace_id: first.team_id.clone(),
                        })
                        .await;
                    return Some(SessionTarget::Workspace {
                        workspace_id: first.team_id.clone(),
                        mode: None,
                    });
                }
                let _ = update_tx
                    .send(BackendUpdate::AuthRequired {
                        reason: Some("Workspace removed. Sign in to connect.".into()),
                    })
                    .await;
                return Some(SessionTarget::Default {
                    mode: SlackTokenMode::Auto,
                });
            }
            None
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Remove workspace failed: {e}"
                )))
                .await;
            None
        }
    }
}

fn spawn_oauth_login(
    ctx: BackendContext,
    update_tx: async_channel::Sender<BackendUpdate>,
    client_id: String,
    client_secret: String,
    app_token: String,
) {
    tokio::spawn(async move {
        let config = OAuthConfig::new(client_id, client_secret).with_app_token(app_token.clone());
        match run_loopback_oauth(&config).await {
            Ok(oauth) => {
                let Some((api_token, is_bot)) = oauth
                    .preferred_api_token()
                    .map(|(tok, bot)| (tok.to_string(), bot))
                else {
                    let _ = update_tx
                        .send(BackendUpdate::Error(
                            "Slack OAuth did not return a user or bot token".into(),
                        ))
                        .await;
                    return;
                };
                let secondary_api_token = if is_bot {
                    oauth.user_token.filter(|s| !s.is_empty())
                } else {
                    oauth.bot_token.filter(|s| !s.is_empty())
                };
                let account = WorkspaceAccount {
                    team_id: oauth.team_id,
                    team_name: oauth.team_name,
                    domain: String::new(),
                    default_mode: if is_bot {
                        SlackTokenMode::Bot
                    } else {
                        SlackTokenMode::User
                    },
                    user_id: oauth.user_id.or(oauth.bot_user_id),
                    accent_hex: 0,
                };
                let _ = ctx.cmd_tx.send(BackendCommand::AddWorkspace {
                    account,
                    app_token,
                    api_token,
                    secondary_api_token,
                });
            }
            Err(e) => {
                warn!(error = %e, "Slack OAuth loopback flow failed");
                let _ = update_tx
                    .send(BackendUpdate::Error(format!("OAuth sign-in failed: {e:#}")))
                    .await;
            }
        }
    });
}

async fn enqueue_and_notify_outbox(
    ctx: &BackendContext,
    workspace_id: &str,
    channel_id: &str,
    text: &str,
    parent_id: Option<&str>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    let enqueued = ctx.with_store(|s| {
        let item = s.enqueue_outbox(workspace_id, channel_id, text, parent_id)?;
        let count = s.outbox_count(workspace_id)?;
        Ok::<_, crate::storage::StorageError>((item, count))
    });
    match enqueued {
        Some(Ok((item, queued_count))) => {
            let _ = update_tx
                .send(BackendUpdate::OutboxQueued {
                    local_id: format!("outbox-{}", item.id),
                    channel_id: channel_id.to_string(),
                    text: text.to_string(),
                    queued_count,
                })
                .await;
            let _ = update_tx
                .send(BackendUpdate::ConnectionStatusChanged(
                    ConnectionStatus::Offline {
                        queued: queued_count,
                    },
                ))
                .await;
        }
        Some(Err(e)) => {
            warn!(error = %e, "failed to enqueue offline outbox item");
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Offline queue write failed: {e}"
                )))
                .await;
        }
        None => {
            let _ = update_tx
                .send(BackendUpdate::Error(
                    "Offline: message could not be sent (local cache unavailable)".into(),
                ))
                .await;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_flush_outbox(
    ctx: BackendContext,
    client: SlackApiClient,
    update_tx: async_channel::Sender<BackendUpdate>,
    workspace_id: String,
    current_user_id: String,
    self_bot_id: Option<String>,
    users_cache: Arc<HashMap<String, UserProfile>>,
    requested_media: Arc<Mutex<BoundedKeySet>>,
    shutdown: watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        let items = match ctx.with_store(|s| s.pending_outbox(&workspace_id)) {
            Some(Ok(items)) if !items.is_empty() => items,
            _ => return,
        };
        info!(count = items.len(), "Flushing pending offline outbox items");
        let mut hit_network_error = false;
        for item in items {
            if *shutdown.borrow() {
                return;
            }
            match client
                .post_message(&item.channel_id, &item.text, item.parent_id.as_deref())
                .await
            {
                Ok(resp) => {
                    let _ = ctx.with_store(|s| s.mark_outbox_sent(item.id));
                    if let Some(msg) = resp.message {
                        let slack_msg = SlackMessage::from_slack(
                            &msg,
                            &item.channel_id,
                            &current_user_id,
                            self_bot_id.as_deref(),
                            &users_cache,
                        );
                        let _ = ctx.with_store(|s| {
                            s.upsert_message(&workspace_id, &item.channel_id, &slack_msg)
                        });
                        let has_media = has_downloadable_media(&slack_msg);
                        let msg_for_media = slack_msg.clone();
                        let _ = update_tx
                            .send(BackendUpdate::MessageReceived {
                                channel_id: item.channel_id.clone(),
                                message: slack_msg,
                            })
                            .await;
                        if has_media {
                            spawn_media_asset_downloads(
                                client.clone(),
                                update_tx.clone(),
                                vec![msg_for_media],
                                requested_media.clone(),
                                shutdown.clone(),
                            );
                        }
                    }
                }
                Err(e) => {
                    let attempts = ctx
                        .with_store(|s| s.increment_outbox_attempt(item.id).unwrap_or(1))
                        .unwrap_or(1);
                    if is_network_or_transient_error(&e) {
                        warn!(outbox_id = item.id, attempts, error = %e, "outbox flush paused on network error");
                        hit_network_error = true;
                        break;
                    }
                    warn!(outbox_id = item.id, error = %e, "dropping permanently rejected outbox message");
                    let _ = ctx.with_store(|s| s.delete_outbox_item(item.id));
                    let _ = update_tx
                        .send(BackendUpdate::Error(format!(
                            "Queued message failed: {e}"
                        )))
                        .await;
                }
            }
        }

        let remaining = ctx
            .with_store(|s| s.outbox_count(&workspace_id).unwrap_or(0))
            .unwrap_or(0);
        if hit_network_error || remaining > 0 {
            let _ = update_tx
                .send(BackendUpdate::ConnectionStatusChanged(
                    ConnectionStatus::Offline { queued: remaining },
                ))
                .await;
        } else {
            let _ = update_tx
                .send(BackendUpdate::ConnectionStatusChanged(
                    ConnectionStatus::Connected,
                ))
                .await;
        }
    });
}

fn has_downloadable_media(msg: &SlackMessage) -> bool {
    msg.files
        .iter()
        .any(|f| f.is_image && f.thumb_url.is_some() && f.thumb_asset_key.is_some())
        || msg
            .unfurls
            .iter()
            .any(|u| u.image_url.is_some() || u.thumb_url.is_some())
        || msg.blocks.iter().any(|b| {
            matches!(
                b,
                BlockCard::Image { .. }
                    | BlockCard::Section {
                        accessory_image_url: Some(_),
                        ..
                    }
            )
        })
}

fn collect_media_jobs(messages: &[SlackMessage]) -> Vec<(String, String, bool)> {
    let mut jobs = Vec::new();
    for msg in messages {
        for att in &msg.files {
            if att.is_image
                && let (Some(url), Some(key)) = (&att.thumb_url, &att.thumb_asset_key)
                && (url.starts_with("https://") || url.starts_with("http://"))
            {
                jobs.push((key.clone(), url.clone(), is_slack_private_host(url)));
            }
        }
        for unfurl in &msg.unfurls {
            for url in unfurl.image_url.iter().chain(unfurl.thumb_url.iter()) {
                if url.starts_with("https://") || url.starts_with("http://") {
                    jobs.push((unfurl_asset_key(url), url.clone(), is_slack_private_host(url)));
                }
            }
        }
        for block in &msg.blocks {
            match block {
                BlockCard::Image { image_url, .. }
                    if image_url.starts_with("https://") || image_url.starts_with("http://") =>
                {
                    jobs.push((
                        unfurl_asset_key(image_url),
                        image_url.clone(),
                        is_slack_private_host(image_url),
                    ));
                }
                BlockCard::Section {
                    accessory_image_url: Some(url),
                    ..
                } if url.starts_with("https://") || url.starts_with("http://") => {
                    jobs.push((unfurl_asset_key(url), url.clone(), is_slack_private_host(url)));
                }
                _ => {}
            }
        }
    }
    jobs
}

fn spawn_media_asset_downloads(
    client: SlackApiClient,
    update_tx: async_channel::Sender<BackendUpdate>,
    messages: Vec<SlackMessage>,
    requested_media: Arc<Mutex<BoundedKeySet>>,
    shutdown: watch::Receiver<bool>,
) {
    let raw_jobs = collect_media_jobs(&messages);
    if raw_jobs.is_empty() {
        return;
    }

    let mut deduped = Vec::new();
    if let Ok(mut guard) = requested_media.lock() {
        for job in raw_jobs {
            if deduped.len() >= MAX_MEDIA_DOWNLOADS_PER_BATCH {
                break;
            }
            if guard.insert(job.0.clone()) {
                deduped.push(job);
            }
        }
    }
    if deduped.is_empty() {
        return;
    }

    tokio::spawn(async move {
        for (key, url, use_slack_auth) in deduped {
            if *shutdown.borrow() {
                break;
            }
            let downloaded = if use_slack_auth {
                client
                    .download_private_thumb(&url, DEFAULT_MAX_THUMB_BYTES)
                    .await
            } else {
                client
                    .download_bytes_bounded(&url, false, DEFAULT_MAX_THUMB_BYTES)
                    .await
            };
            match downloaded {
                Ok(bytes) if !bytes.is_empty() => {
                    let _ = update_tx
                        .send(BackendUpdate::RemoteAssetLoaded { key, bytes })
                        .await;
                }
                Ok(_) => {}
                Err(e) => {
                    debug!(key = %key, error = %e, "media thumbnail download skipped");
                }
            }
        }
    });
}

fn is_slack_private_host(url: &str) -> bool {
    // Only send Bearer tokens over HTTPS to verified Slack hostnames (never plaintext HTTP).
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port.split(':').next().unwrap_or("").to_ascii_lowercase();
    host == "files.slack.com"
        || host.ends_with(".files.slack.com")
        || host == "slack.com"
        || host.ends_with(".slack.com")
}

fn map_pin_items(
    channel_id: &str,
    items: Vec<SlackPinItem>,
    users: &HashMap<String, UserProfile>,
) -> Vec<PinnedMessage> {
    items
        .into_iter()
        .filter_map(|item| {
            let msg = item.message?;
            let author_id = msg.author_id();
            let author_name = users
                .get(&author_id)
                .map(|u| u.name.clone())
                .or_else(|| msg.username.filter(|s| !s.is_empty()))
                .unwrap_or_else(|| author_id.clone());
            let timestamp_iso = slack_ts_to_rfc3339(&msg.ts);
            let (display_time, _) = format_timestamp(&timestamp_iso);
            Some(PinnedMessage {
                channel_id: if item.channel.is_empty() {
                    channel_id.to_string()
                } else {
                    item.channel
                },
                message_id: msg.ts,
                author_id,
                author_name,
                text: msg.text,
                timestamp_iso,
                display_time,
                pinned_by: item.created_by,
                pinned_at: item.created,
            })
        })
        .collect()
}

fn map_channel_members(
    ids: Vec<String>,
    users: &HashMap<String, UserProfile>,
    bots: &HashSet<String>,
) -> Vec<ChannelMember> {
    let mut members: Vec<ChannelMember> = ids
        .into_iter()
        .map(|uid| {
            let profile = users
                .get(&uid)
                .cloned()
                .unwrap_or_else(|| UserProfile::fallback(&uid));
            ChannelMember {
                is_bot: bots.contains(&uid) || profile.title == "Slack App",
                user_id: profile.id,
                name: profile.name,
                handle: profile.handle,
                title: profile.title,
                avatar_color: profile.avatar_color,
                initials: profile.initials,
                online: profile.online,
            }
        })
        .collect();
    members.sort_by_cached_key(|m| m.name.to_lowercase());
    members
}

fn map_scheduled_message(api: slack_api_rs::ScheduledMessageApi) -> ScheduledMessage {
    ScheduledMessage {
        id: api.id,
        channel_id: api.channel_id,
        text: api.text,
        post_at: api.post_at,
        date_created: api.date_created,
    }
}

fn build_activity_item_for_message(
    msg: &SlackMessage,
    current_user_id: &str,
    channel_name: &str,
    is_dm: bool,
) -> Option<ActivityItem> {
    if msg.user_id == current_user_id {
        return None;
    }
    let mentions_me = text_mentions_user(&msg.text, current_user_id);
    if !is_dm && !mentions_me {
        return None;
    }
    let kind = if is_dm {
        ActivityKind::DirectMessage
    } else {
        ActivityKind::Mention
    };
    Some(ActivityItem {
        id: format!("msg:{}:{}", msg.channel_id, msg.id),
        kind,
        channel_id: msg.channel_id.clone(),
        channel_name: channel_name.to_string(),
        message_id: msg.id.clone(),
        parent_id: msg.parent_id.clone(),
        actor_id: msg.user_id.clone(),
        actor_name: msg.author_name.clone(),
        preview_text: msg.text.clone(),
        reaction: None,
        timestamp_iso: msg.timestamp_iso.clone(),
        display_time: msg.display_time.clone(),
        unread: true,
    })
}

fn collect_dm_presence_peers(
    channel_meta: &HashMap<String, ChannelRuntimeMeta>,
    current_user_id: &str,
    bot_user_ids: &HashSet<String>,
    cap: usize,
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut peers = Vec::new();
    for meta in channel_meta.values() {
        if meta.kind != ChannelKind::Dm {
            continue;
        }
        if let Some(ref peer_id) = meta.dm_peer_id
            && peer_id != current_user_id
            && !bot_user_ids.contains(peer_id)
            && seen.insert(peer_id.clone())
        {
            peers.push(peer_id.clone());
            if peers.len() >= cap {
                break;
            }
        }
    }
    peers
}

fn update_dock_badge(notifier: &DesktopNotifier, channel_meta: &HashMap<String, ChannelRuntimeMeta>) {
    let total_unread: u32 = channel_meta
        .values()
        .map(|m| m.unread_count)
        .fold(0u32, u32::saturating_add);
    notifier.set_dock_badge(total_unread);
}

fn is_auth_error(err: &impl fmt::Display) -> bool {
    let msg = format!("{err:#}").to_ascii_lowercase();
    msg.contains("invalid_auth")
        || msg.contains("token_revoked")
        || msg.contains("account_inactive")
        || msg.contains("not_authed")
        || msg.contains("token_expired")
}

fn is_network_or_transient_error(err: &impl fmt::Display) -> bool {
    let msg = format!("{err:#}").to_ascii_lowercase();
    msg.contains("dns error")
        || msg.contains("connection refused")
        || msg.contains("connection reset")
        || msg.contains("timed out")
        || msg.contains("network is unreachable")
        || msg.contains("broken pipe")
        || msg.contains("http error (5")
        || msg.contains("error sending request")
        || msg.contains("tcp connect error")
        || msg.contains("failed to lookup address")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_command_debug_redacts_all_secrets() {
        let add_cmd = BackendCommand::AddWorkspace {
            account: WorkspaceAccount {
                team_id: "T01".into(),
                team_name: "Lab".into(),
                domain: "lab.slack.com".into(),
                default_mode: SlackTokenMode::User,
                user_id: Some("U01".into()),
                accent_hex: 0x4A154B,
            },
            app_token: "xapp-1-SUPER-SECRET-APP".into(),
            api_token: "xoxp-SUPER-SECRET-USER".into(),
            secondary_api_token: Some("xoxb-SUPER-SECRET-BOT".into()),
        };
        let add_dbg = format!("{add_cmd:?}");
        assert!(!add_dbg.contains("SUPER-SECRET"));
        assert!(add_dbg.contains("[REDACTED]"));

        let oauth_cmd = BackendCommand::StartOAuth {
            client_id: "12345.67890".into(),
            client_secret: "TOP_SECRET_OAUTH_VALUE".into(),
            app_token: "xapp-1-SECRET-APP-2".into(),
        };
        let oauth_dbg = format!("{oauth_cmd:?}");
        assert!(!oauth_dbg.contains("TOP_SECRET_OAUTH_VALUE"));
        assert!(!oauth_dbg.contains("SECRET-APP-2"));
        assert!(oauth_dbg.contains("12345.67890"));
    }

    #[test]
    fn slack_private_host_check_never_leaks_bearer_to_external_domains() {
        assert!(is_slack_private_host(
            "https://files.slack.com/files-tmb/T01-F01/img_360.png"
        ));
        assert!(is_slack_private_host("https://workspace.slack.com/files/F01"));
        assert!(!is_slack_private_host("http://files.slack.com/insecure.png"));
        assert!(!is_slack_private_host("https://github.com/avatar.png"));
        assert!(!is_slack_private_host("https://evil-slack.com/img.png"));
        assert!(!is_slack_private_host("https://slack.com.evil.org/img.png"));
    }

    #[test]
    fn merge_stored_credentials_preserves_other_token_slot() {
        let existing = StoredCredentials::new(
            "xapp-1-old",
            None,
            Some("xoxb-existing-bot".into()),
        )
        .expect("valid existing");
        let merged = merge_stored_credentials(
            Some(existing),
            "xapp-1-new".into(),
            "xoxp-new-user".into(),
            None,
        )
        .expect("merged");
        assert_eq!(merged.app_token, "xapp-1-new");
        assert_eq!(merged.user_token.as_deref(), Some("xoxp-new-user"));
        assert_eq!(merged.bot_token.as_deref(), Some("xoxb-existing-bot"));
    }

    #[test]
    fn cold_start_hydration_emits_workspace_drafts_state_and_outbox_status() {
        let store = OfflineStore::open_in_memory().expect("in-memory sqlite");
        let ws = WorkspaceInfo {
            id: "T123".into(),
            name: "Rust Testing".into(),
            short_name: "RT".into(),
            domain: "rust-testing.slack.com".into(),
            accent_hex: 0x4A154B,
        };
        store.save_workspace(&ws).expect("save ws");
        store
            .upsert_users("T123", std::iter::once(&UserProfile::fallback("U01")))
            .expect("save user");
        store
            .save_draft("T123", "C01", "draft in progress")
            .expect("save draft");
        store
            .enqueue_outbox("T123", "C01", "queued offline message", None)
            .expect("enqueue outbox");

        let updates = build_cold_start_updates(&store, "T123", &[]);
        assert!(updates.iter().any(|u| matches!(u, BackendUpdate::WorkspacesUpdated(v) if v.len() == 1 && v[0].id == "T123")));
        assert!(updates.iter().any(|u| matches!(u, BackendUpdate::DraftsLoaded { drafts } if drafts.len() == 1 && drafts[0].text == "draft in progress")));
        assert!(updates.iter().any(|u| matches!(u, BackendUpdate::SyncedState { users, .. } if users.contains_key("U01"))));
        assert!(updates.iter().any(|u| matches!(u, BackendUpdate::ConnectionStatusChanged(ConnectionStatus::Offline { queued: 1 }))));
    }

    #[test]
    fn activity_detection_captures_mentions_and_dms_and_ignores_self() {
        let base_msg = SlackMessage {
            id: "1735060200.000100".into(),
            channel_id: "C01".into(),
            user_id: "U_OTHER".into(),
            author_name: "Alice".into(),
            author_initials: "AL".into(),
            author_color: 0x1264A3,
            text: "Hey <@U_ME> check this out".into(),
            timestamp_iso: "2026-01-01T00:00:00Z".into(),
            display_time: "12:00 PM".into(),
            date_label: "Today".into(),
            parent_id: None,
            reply_count: 0,
            reactions: vec![],
            files: vec![],
            unfurls: vec![],
            blocks: vec![],
            edited: false,
            pending: false,
            is_system: false,
        };
        let mention = build_activity_item_for_message(&base_msg, "U_ME", "general", false)
            .expect("mention activity");
        assert_eq!(mention.kind, ActivityKind::Mention);

        let mut dm_msg = base_msg.clone();
        dm_msg.text = "plain hello".into();
        let dm = build_activity_item_for_message(&dm_msg, "U_ME", "Alice", true)
            .expect("dm activity");
        assert_eq!(dm.kind, ActivityKind::DirectMessage);

        assert!(build_activity_item_for_message(&dm_msg, "U_ME", "general", false).is_none());

        let mut self_msg = base_msg;
        self_msg.user_id = "U_ME".into();
        assert!(build_activity_item_for_message(&self_msg, "U_ME", "general", true).is_none());
    }
}
