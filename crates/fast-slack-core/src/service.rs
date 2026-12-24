use crate::model::*;
pub use slack_api_rs::SlackTokenMode;
use slack_api_rs::{SlackApiClient, SlackCredentials, SlackSocketEvent};
use std::collections::{HashMap, HashSet};
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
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
    },
    RemoveWorkspace {
        workspace_id: String,
    },
    RetryOutbox,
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

/// Spawn a dedicated multi-threaded Tokio runtime running the Slack Web API & Socket Mode
/// client, keeping the GPUI main thread 100% non-blocking.
pub fn spawn_backend(mode: SlackTokenMode, trace_wire: bool) -> BackendHandle {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<BackendCommand>();
    let (update_tx, update_rx) = async_channel::unbounded::<BackendUpdate>();

    std::thread::Builder::new()
        .name("fast-slack-backend".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("build tokio runtime");

            rt.block_on(async move {
                let mut current_mode = mode;
                while let Some(next_mode) =
                    run_slack_session(current_mode, trace_wire, &mut cmd_rx, &update_tx).await
                {
                    current_mode = next_mode;
                }
            });
        })
        .expect("spawn backend thread");

    BackendHandle { cmd_tx, update_rx }
}

/// Run a single authenticated Slack session; returns `Some(new_mode)` if a reconnect
/// was requested via `BackendCommand::Reconnect`, or `None` when the app exits.
async fn run_slack_session(
    mode: SlackTokenMode,
    trace_wire: bool,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) -> Option<SlackTokenMode> {
    let creds = match SlackCredentials::load(mode, trace_wire) {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("{e:#}"))).await;
            return wait_for_reconnect(cmd_rx).await;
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
            return wait_for_reconnect(cmd_rx).await;
        }
    };

    let auth = match client.auth_test().await {
        Ok(a) => a,
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Slack auth.test failed: {e:#}"
                )))
                .await;
            return wait_for_reconnect(cmd_rx).await;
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

    let _ = update_tx
        .send(BackendUpdate::WorkspacesUpdated(vec![workspace]))
        .await;

    let mut ws_rx = client.subscribe();
    let (ws_fwd_tx, mut ws_fwd_rx) = mpsc::unbounded_channel::<SlackSocketEvent>();
    tokio::spawn(async move {
        loop {
            match ws_rx.recv().await {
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
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Slack Socket Mode connect failed: {e:#}"
                )))
                .await;
            client.shutdown();
            return wait_for_reconnect(cmd_rx).await;
        }
    }

    let mut users_cache: HashMap<String, UserProfile> = HashMap::new();
    match client.list_users().await {
        Ok(users) => {
            let mut avatar_jobs: Vec<(String, String)> = Vec::new();
            let mut presence_ids: Vec<String> = Vec::new();
            for u in &users {
                let profile = UserProfile::from_slack(u);
                if let Some(url) = profile.avatar_url.clone() {
                    avatar_jobs.push((u.id.clone(), url));
                }
                if !u.deleted && !u.is_bot && u.id != "USLACKBOT" {
                    presence_ids.push(u.id.clone());
                }
                users_cache.insert(u.id.clone(), profile);
            }

            let avatar_client = client.clone();
            let avatar_tx = update_tx.clone();
            tokio::spawn(async move {
                for (uid, url) in avatar_jobs.into_iter().take(40) {
                    if let Ok(bytes) = avatar_client.download_bytes(&url, false).await {
                        let _ = avatar_tx
                            .send(BackendUpdate::RemoteAssetLoaded {
                                key: format!("remote/avatar/{uid}"),
                                bytes,
                            })
                            .await;
                    }
                }
            });

            let pres_client = client.clone();
            let pres_tx = update_tx.clone();
            tokio::spawn(async move {
                for uid in presence_ids.into_iter().take(20) {
                    if let Ok(online) = pres_client.get_user_presence(&uid).await {
                        let _ = pres_tx
                            .send(BackendUpdate::PresenceChanged {
                                user_id: uid,
                                online,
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

    {
        let emoji_client = client.clone();
        let emoji_tx = update_tx.clone();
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

    let mut loaded_history: HashSet<String> = HashSet::new();
    let mut history_cursors: HashMap<String, String> = HashMap::new();
    let mut latest_ts_by_channel: HashMap<String, String> = HashMap::new();
    let (cursor_tx, mut cursor_rx) = mpsc::unbounded_channel::<(String, Option<String>)>();

    match client
        .list_conversations("public_channel,private_channel,im,mpim")
        .await
    {
        Ok(convs) => {
            let mut channels = Vec::with_capacity(convs.len());
            let mut eager_fetches = 0usize;
            for conv in &convs {
                if conv.is_archived {
                    continue;
                }
                let can_read_history = conv.is_im || conv.is_mpim || conv.is_member;
                let (history, has_more) = if can_read_history && eager_fetches < 8 {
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
                    conv,
                    &workspace_id,
                    &current_user_id,
                    self_bot_id.as_deref(),
                    &users_cache,
                    &history,
                );
                ch.has_more_history = has_more;
                channels.push(ch);
            }
            channels.sort_by_cached_key(|c| c.name.to_lowercase());
            let _ = update_tx
                .send(BackendUpdate::SyncedState {
                    users: users_cache.clone(),
                    channels,
                })
                .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!(
                    "Slack conversations.list failed: {e:#}"
                )))
                .await;
        }
    }

    loop {
        tokio::select! {
            maybe_cur = cursor_rx.recv() => {
                if let Some((ch_id, cur_opt)) = maybe_cur {
                    match cur_opt {
                        Some(cur) => { history_cursors.insert(ch_id, cur); }
                        None => { history_cursors.remove(&ch_id); }
                    }
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    client.shutdown();
                    return None;
                };
                match cmd {
                    BackendCommand::Reconnect { mode: next_mode } => {
                        client.shutdown();
                        return Some(next_mode);
                    }
                    BackendCommand::SelectChannel { channel_id } => {
                        if !loaded_history.contains(&channel_id) {
                            loaded_history.insert(channel_id.clone());
                            let c = client.clone();
                            let tx = update_tx.clone();
                            let cur_tx = cursor_tx.clone();
                            let uid = current_user_id.clone();
                            let bid = self_bot_id.clone();
                            let users = users_cache.clone();
                            let ch_id = channel_id.clone();
                            tokio::spawn(async move {
                                match c.conversations_history_page(&ch_id, 40, None).await {
                                    Ok(page) => {
                                        let _ = cur_tx.send((ch_id.clone(), page.next_cursor));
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
                                        let _ = tx
                                            .send(BackendUpdate::ChannelMessagesLoaded {
                                                channel_id: ch_id,
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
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
                            let cur_tx = cursor_tx.clone();
                            let uid = current_user_id.clone();
                            let bid = self_bot_id.clone();
                            let users = users_cache.clone();
                            tokio::spawn(async move {
                                match c.conversations_history_page(&channel_id, 40, Some(&cursor)).await {
                                    Ok(page) => {
                                        let _ = cur_tx.send((channel_id.clone(), page.next_cursor));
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
                                        let _ = tx
                                            .send(BackendUpdate::ChannelHistoryPrepended {
                                                channel_id,
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
                                    }
                                    Err(e) => {
                                        warn!(error = %e, "LoadOlderMessages failed");
                                    }
                                }
                            });
                        }
                    }
                    BackendCommand::SendMessage { channel_id, text, parent_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c.post_message(&channel_id, &text, parent_id.as_deref()).await {
                                Ok(resp) => {
                                    if let Some(msg) = resp.message {
                                        let slack_msg = SlackMessage::from_slack(
                                            &msg,
                                            &channel_id,
                                            &uid,
                                            bid.as_deref(),
                                            &users,
                                        );
                                        let _ = tx
                                            .send(BackendUpdate::MessageReceived {
                                                channel_id,
                                                message: slack_msg,
                                            })
                                            .await;
                                    }
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack chat.postMessage failed");
                                    let _ = tx
                                        .send(BackendUpdate::Error(format!("Slack send failed: {e}")))
                                        .await;
                                }
                            }
                        });
                    }
                    BackendCommand::EditMessage { channel_id, message_id, text } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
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
                    BackendCommand::DeleteMessage { channel_id, message_id } => {
                        let c = client.clone();
                        let tx = update_tx.clone();
                        tokio::spawn(async move {
                            match c.delete_message(&channel_id, &message_id).await {
                                Ok(()) => {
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
                        let cur_tx = cursor_tx.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        loaded_history.insert(channel_id.clone());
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
                                        let _ = cur_tx.send((channel_id.clone(), page.next_cursor));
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
                                        let _ = tx
                                            .send(BackendUpdate::ChannelMessagesLoaded {
                                                channel_id,
                                                messages,
                                                has_more: page.has_more,
                                            })
                                            .await;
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
                        let ws_id = workspace_id.clone();
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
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
                                    let _ = tx.send(BackendUpdate::ChannelUpserted(ch)).await;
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
                                c.remove_reaction(&channel_id, &message_id, &reaction_type).await
                            } else {
                                c.add_reaction(&channel_id, &message_id, &reaction_type).await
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
                                        .send(BackendUpdate::Error(format!("Slack reaction failed: {e}")))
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
                        let uid = current_user_id.clone();
                        let bid = self_bot_id.clone();
                        let users = users_cache.clone();
                        tokio::spawn(async move {
                            match c
                                .conversations_replies(&channel_id, &parent_message_id, 50)
                                .await
                            {
                                Ok(raw) => {
                                    let replies = raw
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
                                    let _ = tx
                                        .send(BackendUpdate::ThreadRepliesLoaded {
                                            channel_id,
                                            parent_id: parent_message_id,
                                            replies,
                                        })
                                        .await;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack conversations.replies failed");
                                }
                            }
                        });
                    }
                    BackendCommand::UploadFile { .. }
                    | BackendCommand::SearchMessages { .. }
                    | BackendCommand::PinMessage { .. }
                    | BackendCommand::UnpinMessage { .. }
                    | BackendCommand::LoadPins { .. }
                    | BackendCommand::LoadChannelMembers { .. }
                    | BackendCommand::InviteToChannel { .. }
                    | BackendCommand::LeaveChannel { .. }
                    | BackendCommand::SetChannelTopic { .. }
                    | BackendCommand::ScheduleMessage { .. }
                    | BackendCommand::LoadScheduledMessages { .. }
                    | BackendCommand::DeleteScheduledMessage { .. }
                    | BackendCommand::GetPermalink { .. }
                    | BackendCommand::SetStatus { .. }
                    | BackendCommand::SetPresence { .. }
                    | BackendCommand::OpenGroupDm { .. }
                    | BackendCommand::SaveDraft { .. }
                    | BackendCommand::SwitchWorkspace { .. }
                    | BackendCommand::AddWorkspace { .. }
                    | BackendCommand::RemoveWorkspace { .. }
                    | BackendCommand::RetryOutbox => {
                        debug!("Wave 0 command stub received; pending Wave 2 service wiring");
                    }
                }
            }
            maybe_ev = ws_fwd_rx.recv() => {
                let Some(ev) = maybe_ev else { continue };
                match ev {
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
                        let _ = update_tx.send(BackendUpdate::ChannelUpserted(ch)).await;
                    }
                    SlackSocketEvent::ChannelRenamed {
                        channel_id,
                        new_name,
                    } => {
                        let _ = update_tx
                            .send(BackendUpdate::ChannelRenamed {
                                channel_id,
                                new_name,
                            })
                            .await;
                    }
                    SlackSocketEvent::Hello { .. } | SlackSocketEvent::Disconnect { .. } => {}
                }
            }
        }
    }
}

async fn wait_for_reconnect(
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
) -> Option<SlackTokenMode> {
    while let Some(cmd) = cmd_rx.recv().await {
        if let BackendCommand::Reconnect { mode } = cmd {
            return Some(mode);
        }
    }
    None
}
