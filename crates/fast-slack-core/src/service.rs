use crate::model::*;
use crate::slack_service::run_slack_backend_loop;
use anyhow::Result;
use fast_slack_huddle::{HuddleSession, HuddleSnapshot};
use serde_json::json;
pub use slack_api_rs::SlackTokenMode;
use std::collections::HashMap;
use std::time::Duration;
use stream_chat_rs::{ChatEvent, StreamChatClient, StreamChatConfig, StreamCredentials};
use tokio::sync::mpsc;
use tracing::{error, info, warn};

#[derive(Debug, Clone)]
pub enum BackendConfig {
    Stream {
        user_id: String,
    },
    Slack {
        mode: SlackTokenMode,
        trace_wire: bool,
    },
}

#[derive(Debug, Clone)]
pub enum BackendCommand {
    Connect {
        user_id: String,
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
    SendTyping {
        channel_id: String,
        is_typing: bool,
    },
    LoadThread {
        channel_id: String,
        parent_message_id: String,
    },
    UpdateCanvas {
        channel_id: String,
        canvas: CanvasDoc,
    },
    StartOrJoinHuddle {
        channel_id: String,
    },
    LeaveHuddle,
    ToggleHuddleMic,
    ToggleHuddleDeafen,
    ToggleHuddleCamera,
}

#[derive(Debug, Clone)]
pub enum BackendUpdate {
    Connected {
        user_id: String,
        connection_id: String,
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
    ThreadRepliesLoaded {
        channel_id: String,
        parent_id: String,
        replies: Vec<SlackMessage>,
    },
    TypingChanged {
        channel_id: String,
        user_id: String,
        is_typing: bool,
    },
    PresenceChanged {
        user_id: String,
        online: bool,
    },
    ChannelCanvasUpdated {
        channel_id: String,
        canvas: CanvasDoc,
    },
    ChannelHuddleUsersUpdated {
        channel_id: String,
        users: Vec<String>,
    },
    HuddleSnapshot(HuddleSnapshot),
    HuddleLeft,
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

/// Spawn a dedicated multi-threaded Tokio runtime running the Stream Chat WS/REST
/// client and Stream Video SFU Huddle manager, keeping the GPUI main thread 100% non-blocking.
pub fn spawn_backend(initial_user_id: String) -> BackendHandle {
    spawn_backend_with_config(BackendConfig::Stream {
        user_id: initial_user_id,
    })
}

/// Spawn the background Tokio backend configured for either Stream Chat or the real Slack API.
pub fn spawn_backend_with_config(config: BackendConfig) -> BackendHandle {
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
                match config {
                    BackendConfig::Stream { user_id } => {
                        run_backend_loop(user_id, &mut cmd_rx, update_tx).await;
                    }
                    BackendConfig::Slack { mode, trace_wire } => {
                        run_slack_backend_loop(mode, trace_wire, &mut cmd_rx, update_tx).await;
                    }
                }
            });
        })
        .expect("spawn backend thread");

    BackendHandle { cmd_tx, update_rx }
}

async fn run_backend_loop(
    initial_user_id: String,
    cmd_rx: &mut mpsc::UnboundedReceiver<BackendCommand>,
    update_tx: async_channel::Sender<BackendUpdate>,
) {
    let creds = match StreamCredentials::load() {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("{e:#}"))).await;
            return;
        }
    };
    if let Ok(expected) = std::env::var("STREAM_EXPECTED_APP_ID")
        && !expected.is_empty()
        && let Some(app_id) = creds.app_id.as_deref()
        && app_id != expected
    {
        warn!(
            app_id,
            expected,
            "Loaded Stream credentials do not match STREAM_EXPECTED_APP_ID"
        );
    }

    let mut current_user_id = initial_user_id;
    let mut chat_client: Option<StreamChatClient> = None;
    let mut last_connection_id: Option<String> = None;
    let mut users_cache: HashMap<String, UserProfile> = HashMap::new();
    let mut channel_types: HashMap<String, String> = HashMap::new();
    let mut active_huddle: Option<HuddleSession> = None;
    let mut huddle_gen: u64 = 0;
    let (ws_fwd_tx, mut ws_fwd_rx) = mpsc::unbounded_channel::<ChatEvent>();
    let (huddle_join_tx, mut huddle_join_rx) =
        mpsc::unbounded_channel::<(u64, String, Result<HuddleSession>)>();

    // Kick off initial connection
    connect_and_sync(
        &creds,
        &current_user_id,
        &mut chat_client,
        &mut last_connection_id,
        &mut users_cache,
        &mut channel_types,
        &ws_fwd_tx,
        &update_tx,
    )
    .await;

    let mut huddle_poll = tokio::time::interval(Duration::from_millis(250));
    huddle_poll.tick().await;

    loop {
        tokio::select! {
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else { break };
                match cmd {
                    BackendCommand::Connect { user_id } => {
                        huddle_gen = huddle_gen.wrapping_add(1);
                        if let Some(h) = active_huddle.take() {
                            leave_huddle_async(h, &chat_client, &channel_types).await;
                            let _ = update_tx.send(BackendUpdate::HuddleLeft).await;
                        }
                        if let Some(old) = chat_client.take() {
                            old.shutdown();
                        }
                        last_connection_id = None;
                        channel_types.clear();
                        current_user_id = user_id;
                        connect_and_sync(
                            &creds,
                            &current_user_id,
                            &mut chat_client,
                            &mut last_connection_id,
                            &mut users_cache,
                            &mut channel_types,
                            &ws_fwd_tx,
                            &update_tx,
                        )
                        .await;
                    }
                    BackendCommand::SelectChannel { channel_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                let _ = client.mark_read(&ch_type, &channel_id).await;
                            });
                        }
                    }
                    BackendCommand::SendMessage { channel_id, text, parent_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .send_message(&ch_type, &channel_id, &text, parent_id.as_deref())
                                    .await
                                {
                                    warn!(error = %e, "send_message failed");
                                    let _ = tx.send(BackendUpdate::Error(format!("Send failed: {e}"))).await;
                                }
                            });
                        }
                    }
                    BackendCommand::ToggleReaction { channel_id: _, message_id, reaction_type, currently_reacted } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            tokio::spawn(async move {
                                let res = if currently_reacted {
                                    client.delete_reaction(&message_id, &reaction_type).await
                                } else {
                                    client.send_reaction(&message_id, &reaction_type).await
                                };
                                if let Err(e) = res {
                                    warn!(error = %e, "toggle reaction failed");
                                }
                            });
                        }
                    }
                    BackendCommand::SendTyping { channel_id, is_typing } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            let ev_type = if is_typing { "typing.start" } else { "typing.stop" };
                            tokio::spawn(async move {
                                let _ = client
                                    .send_channel_event(&ch_type, &channel_id, json!({ "type": ev_type }))
                                    .await;
                            });
                        }
                    }
                    BackendCommand::LoadThread { channel_id, parent_message_id } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            let uid = current_user_id.clone();
                            let users = users_cache.clone();
                            tokio::spawn(async move {
                                match client.get_replies(&parent_message_id, 50).await {
                                    Ok(msgs) => {
                                        let replies = msgs
                                            .iter()
                                            .map(|m| SlackMessage::from_stream(m, &channel_id, &uid, &users))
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
                                        warn!(error = %e, "get_replies failed");
                                    }
                                }
                            });
                        }
                    }
                    BackendCommand::UpdateCanvas { channel_id, canvas } => {
                        if let Some(client) = &chat_client {
                            let client = client.clone();
                            let tx = update_tx.clone();
                            let ch_type = channel_type_for(&channel_types, &channel_id);
                            tokio::spawn(async move {
                                if let Err(e) = client
                                    .update_channel_partial(
                                        &ch_type,
                                        &channel_id,
                                        json!({ "canvas": canvas }),
                                    )
                                    .await
                                {
                                    warn!(error = %e, "update canvas failed");
                                    let _ = tx.send(BackendUpdate::Error(format!("Canvas sync failed: {e}"))).await;
                                }
                            });
                        }
                    }
                    BackendCommand::StartOrJoinHuddle { channel_id } => {
                        huddle_gen = huddle_gen.wrapping_add(1);
                        let join_gen = huddle_gen;
                        if let Some(old) = active_huddle.take() {
                            leave_huddle_async(old, &chat_client, &channel_types).await;
                        }
                        let creds = creds.clone();
                        let uid = current_user_id.clone();
                        let join_tx = huddle_join_tx.clone();
                        tokio::spawn(async move {
                            let res = HuddleSession::join(&creds, &uid, &channel_id, true).await;
                            let _ = join_tx.send((join_gen, channel_id, res));
                        });
                    }
                    BackendCommand::LeaveHuddle => {
                        huddle_gen = huddle_gen.wrapping_add(1);
                        if let Some(h) = active_huddle.take() {
                            leave_huddle_async(h, &chat_client, &channel_types).await;
                            let _ = update_tx.send(BackendUpdate::HuddleLeft).await;
                        }
                    }
                    BackendCommand::ToggleHuddleMic => {
                        if let Some(h) = &active_huddle {
                            h.toggle_mic_muted();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                    BackendCommand::ToggleHuddleDeafen => {
                        if let Some(h) = &active_huddle {
                            h.toggle_deafened();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                    BackendCommand::ToggleHuddleCamera => {
                        if let Some(h) = &active_huddle {
                            h.toggle_camera();
                            let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                        }
                    }
                    BackendCommand::EditMessage { .. }
                    | BackendCommand::DeleteMessage { .. }
                    | BackendCommand::LoadOlderMessages { .. }
                    | BackendCommand::JoinChannel { .. }
                    | BackendCommand::CreateChannel { .. }
                    | BackendCommand::OpenDm { .. } => {}
                }
            }
            maybe_join = huddle_join_rx.recv() => {
                let Some((join_gen, channel_id, res)) = maybe_join else { continue };
                match res {
                    Ok(session) if join_gen == huddle_gen => {
                        let snap = session.snapshot().await;
                        let uids: Vec<String> = snap.participants.iter().map(|p| p.user_id.clone()).collect();
                        spawn_announce_huddle_state(&chat_client, &channel_types, &channel_id, uids);
                        let _ = update_tx.send(BackendUpdate::HuddleSnapshot(snap)).await;
                        active_huddle = Some(session);
                    }
                    Ok(stale_session) => {
                        tokio::spawn(async move {
                            let _ = stale_session.leave().await;
                        });
                    }
                    Err(e) if join_gen == huddle_gen => {
                        error!(error = %e, "failed to join Stream Video Huddle");
                        let _ = update_tx.send(BackendUpdate::Error(format!("Huddle failed: {e:#}"))).await;
                    }
                    Err(_) => {}
                }
            }
            maybe_ev = ws_fwd_rx.recv() => {
                let Some(ev) = maybe_ev else { continue };
                if let Some(new_cid) = ev.connection_id.as_deref()
                    && last_connection_id.as_deref().is_some_and(|old| old != new_cid)
                {
                    info!(new_cid, "WS reconnected with new connection_id; re-watching channels");
                    last_connection_id = Some(new_cid.to_owned());
                    if let Some(client) = &chat_client {
                        match sync_initial_channels(client, &current_user_id, &mut users_cache, &mut channel_types).await {
                            Ok(channels) => {
                                let _ = update_tx
                                    .send(BackendUpdate::SyncedState {
                                        users: users_cache.clone(),
                                        channels,
                                    })
                                    .await;
                            }
                            Err(e) => warn!(error = %e, "re-sync channels after WS reconnect failed"),
                        }
                    }
                }
                handle_ws_event(ev, &current_user_id, &mut users_cache, &update_tx).await;
            }
            _ = huddle_poll.tick(), if active_huddle.is_some() => {
                if let Some(h) = &active_huddle {
                    let _ = update_tx.send(BackendUpdate::HuddleSnapshot(h.snapshot().await)).await;
                }
            }
        }
    }

    if let Some(h) = active_huddle {
        let _ = h.leave().await;
    }
    if let Some(c) = chat_client {
        c.shutdown();
    }
}

fn channel_type_for(channel_types: &HashMap<String, String>, channel_id: &str) -> String {
    channel_types
        .get(channel_id)
        .cloned()
        .unwrap_or_else(|| "messaging".to_string())
}

async fn leave_huddle_async(
    h: HuddleSession,
    chat_client: &Option<StreamChatClient>,
    channel_types: &HashMap<String, String>,
) {
    let ch = h.channel_id().to_string();
    let remaining: Vec<String> = h
        .snapshot()
        .await
        .participants
        .into_iter()
        .filter(|p| !p.is_local)
        .map(|p| p.user_id)
        .collect();
    let client = chat_client.clone();
    let ch_type = channel_type_for(channel_types, &ch);
    tokio::spawn(async move {
        if let Err(e) = h.leave().await {
            warn!(error = %e, "leave huddle error");
        }
        if let Some(client) = client {
            let _ = client
                .update_channel_partial(&ch_type, &ch, json!({ "active_huddle_users": remaining }))
                .await;
        }
    });
}

fn spawn_announce_huddle_state(
    chat_client: &Option<StreamChatClient>,
    channel_types: &HashMap<String, String>,
    channel_id: &str,
    users: Vec<String>,
) {
    if let Some(client) = chat_client.clone() {
        let ch_type = channel_type_for(channel_types, channel_id);
        let channel_id = channel_id.to_owned();
        tokio::spawn(async move {
            let _ = client
                .update_channel_partial(
                    &ch_type,
                    &channel_id,
                    json!({ "active_huddle_users": users }),
                )
                .await;
        });
    }
}

#[allow(clippy::too_many_arguments)]
async fn connect_and_sync(
    creds: &StreamCredentials,
    user_id: &str,
    chat_client: &mut Option<StreamChatClient>,
    last_connection_id: &mut Option<String>,
    users_cache: &mut HashMap<String, UserProfile>,
    channel_types: &mut HashMap<String, String>,
    ws_fwd_tx: &mpsc::UnboundedSender<ChatEvent>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    let token = match creds.mint_user_token(user_id) {
        Ok(t) => t,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("Token error: {e}"))).await;
            return;
        }
    };

    let client = match StreamChatClient::new(StreamChatConfig::new(&creds.api_key, user_id, token)) {
        Ok(c) => c,
        Err(e) => {
            let _ = update_tx.send(BackendUpdate::Error(format!("Client init error: {e}"))).await;
            return;
        }
    };

    let mut rx = client.subscribe();
    let fwd = ws_fwd_tx.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if fwd.send(ev).is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    warn!(skipped, "WS event receiver lagged; continuing");
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    match client.connect_ws().await {
        Ok(conn_id) => {
            info!(user = %user_id, conn = %conn_id, "backend connected to Stream Chat");
            *last_connection_id = Some(conn_id.clone());
            let _ = update_tx
                .send(BackendUpdate::Connected {
                    user_id: user_id.to_string(),
                    connection_id: conn_id,
                })
                .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!("WS connect error: {e:#}")))
                .await;
            return;
        }
    }

    match sync_initial_channels(&client, user_id, users_cache, channel_types).await {
        Ok(channels) => {
            let _ = update_tx
                .send(BackendUpdate::SyncedState {
                    users: users_cache.clone(),
                    channels,
                })
                .await;
        }
        Err(e) => {
            let _ = update_tx
                .send(BackendUpdate::Error(format!("Channel sync error: {e:#}")))
                .await;
        }
    }

    *chat_client = Some(client);
}

async fn sync_initial_channels(
    client: &StreamChatClient,
    user_id: &str,
    users_cache: &mut HashMap<String, UserProfile>,
    channel_types: &mut HashMap<String, String>,
) -> Result<Vec<SlackChannel>> {
    let resp = client
        .query_channels(json!({ "members": { "$in": [user_id] } }), 50, 30)
        .await?;

    for ch in &resp.channels {
        for m in &ch.members {
            if let Some(u) = &m.user {
                users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
            }
        }
        for msg in &ch.messages {
            if let Some(u) = &msg.user {
                users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
            }
        }
    }

    let mut channels: Vec<SlackChannel> = resp
        .channels
        .iter()
        .map(|c| SlackChannel::from_stream(c, user_id, users_cache))
        .collect();
    for ch in &channels {
        channel_types.insert(ch.id.clone(), ch.channel_type.clone());
    }
    channels.sort_by_cached_key(|a| a.name.to_lowercase());
    Ok(channels)
}

async fn handle_ws_event(
    mut ev: ChatEvent,
    current_user_id: &str,
    users_cache: &mut HashMap<String, UserProfile>,
    update_tx: &async_channel::Sender<BackendUpdate>,
) {
    if let Some(u) = &ev.user {
        users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
    }

    let channel_id = ev
        .channel_id
        .take()
        .or_else(|| {
            ev.cid
                .as_deref()
                .and_then(|c| c.split_once(':').map(|(_, id)| id.to_string()))
        })
        .unwrap_or_default();

    match ev.event_type.as_str() {
        "message.new" | "notification.message_new" => {
            if let Some(msg) = &ev.message {
                if let Some(u) = &msg.user {
                    users_cache.insert(u.id.clone(), UserProfile::from_stream(u));
                }
                let slack_msg =
                    SlackMessage::from_stream(msg, &channel_id, current_user_id, users_cache);
                let _ = update_tx
                    .send(BackendUpdate::MessageReceived {
                        channel_id,
                        message: slack_msg,
                    })
                    .await;
            }
        }
        "message.updated" | "reaction.new" | "reaction.deleted" | "reaction.updated" => {
            if let Some(msg) = &ev.message {
                let slack_msg =
                    SlackMessage::from_stream(msg, &channel_id, current_user_id, users_cache);
                let _ = update_tx
                    .send(BackendUpdate::MessageUpdated {
                        channel_id,
                        message: slack_msg,
                    })
                    .await;
            }
        }
        "typing.start" | "typing.stop" => {
            if let Some(u) = &ev.user
                && u.id != current_user_id
            {
                let _ = update_tx
                    .send(BackendUpdate::TypingChanged {
                        channel_id,
                        user_id: u.id.clone(),
                        is_typing: ev.event_type == "typing.start",
                    })
                    .await;
            }
        }
        "user.presence.changed" => {
            if let Some(u) = &ev.user {
                let _ = update_tx
                    .send(BackendUpdate::PresenceChanged {
                        user_id: u.id.clone(),
                        online: u.online,
                    })
                    .await;
            }
        }
        "channel.updated" => {
            if let Some(ch) = &ev.channel {
                let cid = if channel_id.is_empty() {
                    ch.id.clone()
                } else {
                    channel_id
                };
                if let Some(canvas) = ch.custom_value("canvas").and_then(CanvasDoc::from_json) {
                    let _ = update_tx
                        .send(BackendUpdate::ChannelCanvasUpdated {
                            channel_id: cid.clone(),
                            canvas,
                        })
                        .await;
                }
                if let Some(users) = parse_string_array(ch.custom_value("active_huddle_users")) {
                    let _ = update_tx
                        .send(BackendUpdate::ChannelHuddleUsersUpdated {
                            channel_id: cid,
                            users,
                        })
                        .await;
                }
            }
        }
        _ => {}
    }
}
