use crate::assets::register_dynamic_asset;
use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::SlackTheme;
use fast_slack_core::{
    BackendCommand, BackendHandle, BackendUpdate, CanvasBlock, ChannelKind, EmojiCategory,
    EmojiSkinTone, MessageReaction, SlackChannel, SlackMessage, SlackTokenMode, UserProfile,
    WorkspaceInfo, spawn_backend,
};
use gpui::{
    Context, Entity, FocusHandle, Focusable, KeyDownEvent, ScrollHandle, Window, div, prelude::*,
    px,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Dms,
    Activity,
    Canvases,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightPane {
    None,
    Thread(String), // parent message id
    Canvas,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiPickerTarget {
    Composer,
    ThreadComposer,
    Reaction {
        channel_id: String,
        message_id: String,
    },
}

pub struct SlackApp {
    pub theme: SlackTheme,
    pub backend: BackendHandle,
    pub focus_handle: FocusHandle,

    // Identity & connection
    pub current_user_id: String,
    pub connection_id: Option<String>,
    pub is_bot_mode: bool,
    pub status_error: Option<String>,

    // Workspaces & navigation
    pub workspaces: Vec<WorkspaceInfo>,
    pub active_workspace_id: String,
    pub active_nav: NavTab,
    pub active_channel_id: String,
    pub nav_history: Vec<String>,
    pub nav_cursor: usize,

    // Popovers & overlays
    pub workspace_menu_open: bool,
    pub profile_menu_open: bool,
    pub quick_switcher_open: bool,
    pub show_perf_hud: bool,
    pub emoji_picker_target: Option<EmojiPickerTarget>,
    pub emoji_category: EmojiCategory,
    pub emoji_skin_tone: EmojiSkinTone,
    pub create_channel_open: bool,
    pub new_channel_private: bool,

    // Inline message edit state: (channel_id, message_id)
    pub editing_message: Option<(String, String)>,

    // Collapsible sidebar sections
    pub starred_open: bool,
    pub channels_open: bool,
    pub dms_open: bool,

    // Right contextual split pane
    pub right_pane: RightPane,

    // Live synced state
    pub users: HashMap<String, UserProfile>,
    pub channels: Vec<SlackChannel>,
    pub custom_emojis: HashMap<String, String>,

    // Inputs & scroll handles
    pub composer_input: Entity<SlackTextInput>,
    pub thread_input: Entity<SlackTextInput>,
    pub canvas_input: Entity<SlackTextInput>,
    pub switcher_input: Entity<SlackTextInput>,
    pub emoji_search_input: Entity<SlackTextInput>,
    pub edit_input: Entity<SlackTextInput>,
    pub new_channel_input: Entity<SlackTextInput>,
    pub feed_scroll: ScrollHandle,
    pub sidebar_scroll: ScrollHandle,

    // Lightweight 120Hz frame-time telemetry
    last_frame_at: Option<Instant>,
    pub frame_times_ms: VecDeque<f64>,
    pub bench_scroll_active: bool,
}

impl SlackApp {
    pub fn new(
        token_mode: SlackTokenMode,
        trace_wire: bool,
        bench_scroll: bool,
        demo_send: Option<(u64, String)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let backend = spawn_backend(token_mode, trace_wire);
        let focus_handle = cx.focus_handle();

        let composer_input =
            cx.new(|cx| SlackTextInput::new("Message #general", true, cx));
        let thread_input = cx.new(|cx| SlackTextInput::new("Reply in thread...", true, cx));
        let canvas_input =
            cx.new(|cx| SlackTextInput::new("Add a checklist item to Canvas...", false, cx));
        let switcher_input =
            cx.new(|cx| SlackTextInput::new("Jump to channel, DM, or search messages...", false, cx));
        let emoji_search_input =
            cx.new(|cx| SlackTextInput::new("Search all 1,850+ emojis (e.g. crab, rocket)...", false, cx));
        let edit_input = cx.new(|cx| SlackTextInput::new("Edit message...", true, cx));
        let new_channel_input = cx.new(|cx| SlackTextInput::new("e.g. rust-testing", false, cx));

        // Subscribe to composer events
        cx.subscribe(&composer_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.send_channel_message(text.clone(), cx),
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Escape => {}
            }
        })
        .detach();

        cx.subscribe(&thread_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(text) = ev {
                this.send_thread_reply(text.clone(), cx);
            }
        })
        .detach();

        cx.subscribe(&canvas_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            if let TextInputEvent::Submitted(text) = ev {
                this.append_canvas_checkbox(text.clone(), cx);
            }
        })
        .detach();

        cx.subscribe(&switcher_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Escape => this.close_quick_switcher(cx),
                TextInputEvent::Submitted(query) => {
                    if let Some(ch_id) = this.first_matching_channel(query) {
                        this.select_channel(ch_id, cx);
                        this.close_quick_switcher(cx);
                    }
                }
            }
        })
        .detach();

        cx.subscribe(&emoji_search_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Escape => this.close_emoji_picker(cx),
                TextInputEvent::Submitted(_) => {}
            }
        })
        .detach();

        cx.subscribe(&edit_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.submit_edit_message(text.clone(), cx),
                TextInputEvent::Escape => this.cancel_editing_message(cx),
                TextInputEvent::Changed => cx.notify(),
            }
        })
        .detach();

        cx.subscribe(&new_channel_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(name) => this.submit_create_channel(name.clone(), cx),
                TextInputEvent::Escape => this.close_create_channel_modal(cx),
                TextInputEvent::Changed => cx.notify(),
            }
        })
        .detach();

        // Event-driven background listener: zero polling, wakes GPUI only when backend emits!
        let rx = backend.update_rx.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(update) = rx.recv().await {
                let alive = this
                    .update(cx, |app, cx| {
                        app.apply_backend_update(update, cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // Optional `--demo-send <delay_ms>:<text>`: types smoothly into the real GPUI composer
        // character-by-character (lighting up the Send button and triggering real typing events)
        // before sending live over Stream Chat WSS.
        if let Some((delay_ms, text)) = demo_send {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                for ch in text.chars() {
                    let s = ch.to_string();
                    let ok = this
                        .update(cx, |app, cx| {
                            app.composer_input.update(cx, |inp, cx| inp.insert_str(&s, cx));
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        return;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(36))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(260))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let msg = app.composer_input.read(cx).value().trim().to_string();
                    if !msg.is_empty() {
                        app.composer_input.update(cx, |inp, cx| inp.clear(cx));
                        app.send_channel_message(msg, cx);
                    }
                });
            })
            .detach();
        }

        // In `--bench-scroll` mode, drive a 120Hz scroll pump after initial layout/WSS sync
        // and report actual GPUI Render::render frame-to-frame deltas from `frame_times_ms`.
        if bench_scroll {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(800)).await;
                let _ = this.update(cx, |app, _| {
                    app.frame_times_ms.clear();
                    app.last_frame_at = None;
                });
                for frame in 0..180usize {
                    let ok = this
                        .update(cx, |app, cx| {
                            let offset_y = -(((frame as f32) * 19.0) % 1200.0);
                            app.feed_scroll.set_offset(gpui::point(px(0.0), px(offset_y)));
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_micros(8333)).await;
                }
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let mut latencies_ms: Vec<f64> = this
                    .read_with(cx, |app, _| app.frame_times_ms.iter().copied().collect())
                    .unwrap_or_default();
                latencies_ms.sort_by(|a, b| a.total_cmp(b));
                if !latencies_ms.is_empty() {
                    let n = latencies_ms.len();
                    let p50 = latencies_ms[n / 2];
                    let p95 = latencies_ms[((n * 95) / 100).min(n - 1)];
                    let p99 = latencies_ms[((n * 99) / 100).min(n - 1)];
                    let avg = latencies_ms.iter().sum::<f64>() / n as f64;
                    let fps = if avg > 0.0 { 1000.0 / avg } else { 0.0 };
                    println!(
                        "BENCH_RESULT frames={n} avg_ms={avg:.2} p50_ms={p50:.2} p95_ms={p95:.2} p99_ms={p99:.2} est_fps={fps:.1}"
                    );
                    let _ = std::io::Write::flush(&mut std::io::stdout());
                }
                std::process::exit(0);
            })
            .detach();
        }

        let placeholder_ws = WorkspaceInfo::placeholder();
        let placeholder_ws_id = placeholder_ws.id.clone();

        Self {
            theme: SlackTheme::midnight_dark(),
            backend,
            focus_handle,
            current_user_id: String::new(),
            connection_id: None,
            is_bot_mode: token_mode == SlackTokenMode::Bot,
            status_error: None,
            workspaces: vec![placeholder_ws],
            active_workspace_id: placeholder_ws_id,
            active_nav: NavTab::Home,
            active_channel_id: String::new(),
            nav_history: Vec::new(),
            nav_cursor: 0,
            workspace_menu_open: false,
            profile_menu_open: false,
            quick_switcher_open: false,
            show_perf_hud: bench_scroll,
            emoji_picker_target: None,
            emoji_category: EmojiCategory::Frequent,
            emoji_skin_tone: EmojiSkinTone::Default,
            create_channel_open: false,
            new_channel_private: false,
            editing_message: None,
            starred_open: true,
            channels_open: true,
            dms_open: true,
            right_pane: RightPane::None,
            users: HashMap::new(),
            channels: Vec::new(),
            custom_emojis: HashMap::new(),
            composer_input,
            thread_input,
            canvas_input,
            switcher_input,
            emoji_search_input,
            edit_input,
            new_channel_input,
            feed_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            last_frame_at: None,
            frame_times_ms: VecDeque::with_capacity(240),
            bench_scroll_active: bench_scroll,
        }
    }

    fn apply_backend_update(&mut self, update: BackendUpdate, cx: &mut Context<Self>) {
        match update {
            BackendUpdate::Connected {
                user_id,
                connection_id,
                is_bot,
            } => {
                self.current_user_id = user_id;
                self.connection_id = Some(connection_id);
                self.is_bot_mode = is_bot;
                self.status_error = None;
            }
            BackendUpdate::WorkspacesUpdated(workspaces) => {
                if !workspaces.is_empty() {
                    self.active_workspace_id = workspaces[0].id.clone();
                    self.workspaces = workspaces;
                }
            }
            BackendUpdate::SyncedState { users, channels } => {
                self.users = users;
                self.channels = channels;
                if !self.channels.iter().any(|c| c.id == self.active_channel_id)
                    && let Some(first) = self
                        .channels
                        .iter()
                        .find(|c| c.name == "general")
                        .or_else(|| {
                            self.channels
                                .iter()
                                .find(|c| c.kind == ChannelKind::Public && c.is_member)
                        })
                        .or_else(|| self.channels.first())
                {
                    self.active_channel_id = first.id.clone();
                    self.active_workspace_id = first.workspace_id.clone();
                    self.nav_history = vec![first.id.clone()];
                    self.nav_cursor = 0;
                }
                self.sync_composer_placeholder(cx);
                self.feed_scroll.scroll_to_bottom();
            }
            BackendUpdate::ChannelMessagesLoaded {
                channel_id,
                messages,
                has_more,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.messages = messages;
                    ch.has_more_history = has_more;
                    if channel_id == self.active_channel_id {
                        self.feed_scroll.scroll_to_bottom();
                    }
                }
            }
            BackendUpdate::ChannelHistoryPrepended {
                channel_id,
                messages,
                has_more,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let existing_ids: HashSet<String> =
                        ch.messages.iter().map(|m| m.id.clone()).collect();
                    let mut older: Vec<SlackMessage> = messages
                        .into_iter()
                        .filter(|m| !existing_ids.contains(&m.id))
                        .collect();
                    older.append(&mut ch.messages);
                    ch.messages = older;
                    ch.has_more_history = has_more;
                }
            }
            BackendUpdate::MessageDeleted {
                channel_id,
                message_id,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.messages.retain(|m| m.id != message_id);
                    for replies in ch.threads.values_mut() {
                        replies.retain(|m| m.id != message_id);
                    }
                }
            }
            BackendUpdate::CustomEmojisLoaded(map) => {
                self.custom_emojis = map;
            }
            BackendUpdate::RemoteAssetLoaded { key, bytes } => {
                register_dynamic_asset(key, bytes);
            }
            BackendUpdate::ChannelUpserted(new_ch) => {
                let cid = new_ch.id.clone();
                if let Some(existing) = self.channels.iter_mut().find(|c| c.id == cid) {
                    *existing = new_ch;
                } else {
                    self.channels.push(new_ch);
                    self.channels.sort_by_cached_key(|c| c.name.to_lowercase());
                }
                self.select_channel(cid, cx);
            }
            BackendUpdate::ChannelRenamed {
                channel_id,
                new_name,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.name = new_name;
                    if channel_id == self.active_channel_id {
                        self.sync_composer_placeholder(cx);
                    }
                }
            }
            BackendUpdate::ChannelJoined { channel_id } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.is_member = true;
                }
            }
            BackendUpdate::MessageReceived {
                channel_id,
                message,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let from_other_user = message.user_id != self.current_user_id;
                    if let Some(parent_id) = &message.parent_id {
                        let replies = ch.threads.entry(parent_id.clone()).or_default();
                        if !replies.iter().any(|m| m.id == message.id) {
                            // Remove matching optimistic pending message (also handles Slack emoji normalization e.g. 🦀 -> :crab:)
                            if let Some(pos) = replies.iter().position(|m| {
                                m.pending && m.user_id == message.user_id && m.text == message.text
                            }).or_else(|| {
                                replies.iter().position(|m| m.pending && m.user_id == message.user_id)
                            }) {
                                replies.remove(pos);
                            }
                            replies.push(message.clone());
                        }
                        if let Some(parent) = ch.messages.iter_mut().find(|m| m.id == *parent_id) {
                            parent.reply_count = parent.reply_count.max(replies.len() as u32);
                        }
                    } else {
                        if let Some(pos) = ch.messages.iter().position(|m| {
                            m.pending && m.user_id == message.user_id && m.text == message.text
                        }).or_else(|| {
                            ch.messages.iter().position(|m| m.pending && m.user_id == message.user_id)
                        }) {
                            ch.messages.remove(pos);
                        }
                        if let Some(existing) = ch.messages.iter_mut().find(|m| m.id == message.id) {
                            *existing = message;
                        } else {
                            ch.messages.push(message);
                        }
                    }

                    if channel_id != self.active_channel_id {
                        if from_other_user {
                            ch.unread_count = ch.unread_count.saturating_add(1);
                        }
                    } else {
                        self.feed_scroll.scroll_to_bottom();
                    }
                }
            }
            BackendUpdate::MessageUpdated {
                channel_id,
                message,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    if let Some(existing) = ch.messages.iter_mut().find(|m| m.id == message.id) {
                        *existing = message.clone();
                    }
                    if let Some(pid) = &message.parent_id
                        && let Some(replies) = ch.threads.get_mut(pid)
                        && let Some(existing) = replies.iter_mut().find(|m| m.id == message.id)
                    {
                        *existing = message;
                    }
                }
            }
            BackendUpdate::ReactionToggled {
                channel_id,
                message_id,
                reaction,
                user_id,
                added,
            } => {
                let is_me = user_id == self.current_user_id;
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let apply = |msg: &mut SlackMessage| {
                        if let Some(r) = msg.reactions.iter_mut().find(|r| r.kind == reaction) {
                            if added {
                                if is_me && r.reacted_by_me {
                                    return;
                                }
                                r.count = r.count.saturating_add(1);
                                if !user_id.is_empty() && !r.user_ids.iter().any(|u| u == &user_id) {
                                    r.user_ids.push(user_id.clone());
                                }
                                if is_me {
                                    r.reacted_by_me = true;
                                }
                            } else {
                                if is_me && !r.reacted_by_me {
                                    return;
                                }
                                r.count = r.count.saturating_sub(1);
                                r.user_ids.retain(|u| u != &user_id);
                                if is_me {
                                    r.reacted_by_me = false;
                                }
                            }
                        } else if added {
                            let user_ids = if user_id.is_empty() {
                                Vec::new()
                            } else {
                                vec![user_id.clone()]
                            };
                            msg.reactions.push(MessageReaction {
                                kind: reaction.clone(),
                                count: 1,
                                reacted_by_me: is_me,
                                user_ids,
                            });
                            msg.reactions.sort_by(|a, b| a.kind.cmp(&b.kind));
                        }
                        msg.reactions.retain(|r| r.count > 0);
                    };

                    if let Some(msg) = ch.messages.iter_mut().find(|m| m.id == message_id) {
                        apply(msg);
                    }
                    for replies in ch.threads.values_mut() {
                        if let Some(msg) = replies.iter_mut().find(|m| m.id == message_id) {
                            apply(msg);
                        }
                    }
                }
            }
            BackendUpdate::ThreadRepliesLoaded {
                channel_id,
                parent_id,
                replies,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.threads.insert(parent_id, replies);
                }
            }
            BackendUpdate::PresenceChanged { user_id, online } => {
                if let Some(u) = self.users.get_mut(&user_id) {
                    u.online = online;
                }
            }
            BackendUpdate::ChannelLeft { .. }
            | BackendUpdate::ChannelArchived { .. }
            | BackendUpdate::ChannelTopicUpdated { .. }
            | BackendUpdate::ConnectionStatusChanged(_)
            | BackendUpdate::SearchResultsLoaded { .. }
            | BackendUpdate::PinsLoaded { .. }
            | BackendUpdate::ChannelMembersLoaded { .. }
            | BackendUpdate::ScheduledMessagesLoaded { .. }
            | BackendUpdate::PermalinkLoaded { .. }
            | BackendUpdate::ActivityReceived(_)
            | BackendUpdate::DraftsLoaded { .. }
            | BackendUpdate::OutboxQueued { .. }
            | BackendUpdate::FileUploaded { .. }
            | BackendUpdate::UserStatusUpdated { .. }
            | BackendUpdate::WorkspaceSwitched { .. }
            | BackendUpdate::WorkspaceAccountsUpdated(_)
            | BackendUpdate::AuthRequired { .. } => {
                // Wave 0 contract stubs; wired into UI views in Wave 2.
            }
            BackendUpdate::Error(err) => {
                self.status_error = Some(err);
            }
        }
        cx.notify();
    }

    pub fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = SlackTheme::from_preset(self.theme.preset.next());
        let t = self.theme;
        for inp in [
            &self.composer_input,
            &self.thread_input,
            &self.canvas_input,
            &self.switcher_input,
            &self.emoji_search_input,
            &self.edit_input,
            &self.new_channel_input,
        ] {
            inp.update(cx, |i, cx| {
                i.set_colors(t.text_primary, t.text_muted, t.link_blue, cx);
            });
        }
        cx.notify();
    }

    pub fn active_workspace(&self) -> &WorkspaceInfo {
        self.workspaces
            .iter()
            .find(|w| w.id == self.active_workspace_id)
            .unwrap_or(&self.workspaces[0])
    }

    pub fn active_channel(&self) -> Option<&SlackChannel> {
        self.channels.iter().find(|c| c.id == self.active_channel_id)
    }

    pub fn current_user_profile(&self) -> Cow<'_, UserProfile> {
        self.users
            .get(&self.current_user_id)
            .map(Cow::Borrowed)
            .unwrap_or_else(|| Cow::Owned(UserProfile::fallback(&self.current_user_id)))
    }

    pub fn select_workspace(&mut self, workspace_id: String, cx: &mut Context<Self>) {
        self.active_workspace_id = workspace_id.clone();
        self.workspace_menu_open = false;
        if let Some(first) = self.channels.iter().find(|c| c.workspace_id == workspace_id) {
            let cid = first.id.clone();
            self.select_channel(cid, cx);
        }
        cx.notify();
    }

    pub fn select_channel(&mut self, channel_id: String, cx: &mut Context<Self>) {
        if self.active_channel_id != channel_id {
            self.active_channel_id = channel_id.clone();
            self.nav_history.truncate(self.nav_cursor + 1);
            self.nav_history.push(channel_id.clone());
            self.nav_cursor = self.nav_history.len().saturating_sub(1);
            if matches!(self.right_pane, RightPane::Thread(_)) {
                self.right_pane = RightPane::None;
            }
        }
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.unread_count = 0;
            self.active_workspace_id = ch.workspace_id.clone();
        }
        self.backend.send(BackendCommand::SelectChannel { channel_id });
        self.sync_composer_placeholder(cx);
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn navigate_back(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor > 0 {
            self.nav_cursor -= 1;
            self.apply_nav_cursor(cx);
        }
    }

    pub fn navigate_forward(&mut self, cx: &mut Context<Self>) {
        if self.nav_cursor + 1 < self.nav_history.len() {
            self.nav_cursor += 1;
            self.apply_nav_cursor(cx);
        }
    }

    fn apply_nav_cursor(&mut self, cx: &mut Context<Self>) {
        if let Some(cid) = self.nav_history.get(self.nav_cursor).cloned() {
            self.active_channel_id = cid.clone();
            if matches!(self.right_pane, RightPane::Thread(_)) {
                self.right_pane = RightPane::None;
            }
            if let Some(ch) = self.channels.iter_mut().find(|c| c.id == cid) {
                ch.unread_count = 0;
                self.active_workspace_id = ch.workspace_id.clone();
            }
            self.backend.send(BackendCommand::SelectChannel { channel_id: cid });
            self.sync_composer_placeholder(cx);
            self.feed_scroll.scroll_to_bottom();
            cx.notify();
        }
    }

    pub fn switch_token_mode(&mut self, mode: SlackTokenMode, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        self.connection_id = None;
        self.channels.clear();
        self.active_channel_id.clear();
        self.status_error = None;
        self.backend.send(BackendCommand::Reconnect { mode });
        cx.notify();
    }

    fn sync_composer_placeholder(&self, cx: &mut Context<Self>) {
        let placeholder = match self.active_channel() {
            Some(ch) => match ch.kind {
                ChannelKind::Public => format!("Message #{}", ch.name),
                ChannelKind::Private => format!("Message 🔒 {}", ch.name),
                ChannelKind::Dm => format!("Message {}", ch.name),
            },
            None => "Message...".into(),
        };
        self.composer_input.update(cx, |inp, cx| {
            inp.set_placeholder(placeholder, cx);
        });
    }

    pub fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_switcher_open = true;
        let fh = self.switcher_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn close_quick_switcher(&mut self, cx: &mut Context<Self>) {
        self.quick_switcher_open = false;
        self.switcher_input.update(cx, |inp, cx| inp.clear(cx));
        cx.notify();
    }

    pub fn toggle_active_channel_star(&mut self, cx: &mut Context<Self>) {
        if let Some(ch) = self
            .channels
            .iter_mut()
            .find(|c| c.id == self.active_channel_id)
        {
            ch.starred = !ch.starred;
            cx.notify();
        }
    }

    pub fn toggle_canvas_pane(&mut self, cx: &mut Context<Self>) {
        self.right_pane = if self.right_pane == RightPane::Canvas {
            RightPane::None
        } else {
            RightPane::Canvas
        };
        cx.notify();
    }

    pub fn send_channel_message(&mut self, text: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        let optimistic = self.make_optimistic_message(&channel_id, &text, None);

        // Instant optimistic echo for sub-8ms perceived latency
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.messages.push(optimistic);
        }

        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: None,
            reply_broadcast: false,
        });
        self.feed_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn send_thread_reply(&mut self, text: String, cx: &mut Context<Self>) {
        let RightPane::Thread(parent_id) = &self.right_pane else {
            return;
        };
        let parent_id = parent_id.clone();
        let channel_id = self.active_channel_id.clone();
        let optimistic =
            self.make_optimistic_message(&channel_id, &text, Some(parent_id.clone()));

        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.threads
                .entry(parent_id.clone())
                .or_default()
                .push(optimistic);
        }

        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: Some(parent_id),
            reply_broadcast: false,
        });
        cx.notify();
    }

    fn make_optimistic_message(
        &self,
        channel_id: &str,
        text: &str,
        parent_id: Option<String>,
    ) -> SlackMessage {
        let me = self.current_user_profile();
        let prefix = if parent_id.is_some() {
            "pending-reply"
        } else {
            "pending"
        };
        SlackMessage {
            id: format!(
                "{prefix}-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
            ),
            channel_id: channel_id.to_string(),
            user_id: me.id.clone(),
            author_name: me.name.clone(),
            author_initials: me.initials.clone(),
            author_color: me.avatar_color,
            text: text.to_string(),
            timestamp_iso: chrono::Utc::now().to_rfc3339(),
            display_time: chrono::Local::now().format("%-I:%M %p").to_string(),
            date_label: "Today".into(),
            parent_id,
            reply_count: 0,
            reactions: Vec::new(),
            files: Vec::new(),
            unfurls: Vec::new(),
            blocks: Vec::new(),
            edited: false,
            pending: true,
        }
    }

    pub fn open_emoji_picker(
        &mut self,
        target: EmojiPickerTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.emoji_picker_target = Some(target);
        self.emoji_search_input.update(cx, |i, cx| i.clear(cx));
        let fh = self.emoji_search_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn close_emoji_picker(&mut self, cx: &mut Context<Self>) {
        self.emoji_picker_target = None;
        self.emoji_search_input.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    pub fn pick_emoji(
        &mut self,
        shortcode: String,
        glyph: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self.emoji_picker_target.take() else {
            return;
        };
        self.emoji_search_input.update(cx, |i, cx| i.clear(cx));

        match target {
            EmojiPickerTarget::Composer => {
                let to_insert = if glyph.starts_with(':') {
                    format!("{glyph} ")
                } else {
                    glyph
                };
                self.composer_input.update(cx, |inp, cx| {
                    inp.insert_str(&to_insert, cx);
                });
                let fh = self.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
            EmojiPickerTarget::ThreadComposer => {
                let to_insert = if glyph.starts_with(':') {
                    format!("{glyph} ")
                } else {
                    glyph
                };
                self.thread_input.update(cx, |inp, cx| {
                    inp.insert_str(&to_insert, cx);
                });
                let fh = self.thread_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
            EmojiPickerTarget::Reaction {
                channel_id,
                message_id,
            } => {
                let currently_reacted = self
                    .channels
                    .iter()
                    .find(|c| c.id == channel_id)
                    .and_then(|c| {
                        c.messages
                            .iter()
                            .chain(c.threads.values().flatten())
                            .find(|m| m.id == message_id)
                    })
                    .is_some_and(|m| {
                        m.reactions
                            .iter()
                            .any(|r| r.kind == shortcode && r.reacted_by_me)
                    });
                self.backend.send(BackendCommand::ToggleReaction {
                    channel_id,
                    message_id,
                    reaction_type: shortcode,
                    currently_reacted,
                });
            }
        }
        cx.notify();
    }

    pub fn start_editing_message(
        &mut self,
        message_id: String,
        current_text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_message = Some((self.active_channel_id.clone(), message_id));
        self.edit_input
            .update(cx, |inp, cx| inp.set_value(current_text, cx));
        let fh = self.edit_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn cancel_editing_message(&mut self, cx: &mut Context<Self>) {
        self.editing_message = None;
        self.edit_input.update(cx, |inp, cx| inp.clear(cx));
        cx.notify();
    }

    pub fn submit_edit_message(&mut self, new_text: String, cx: &mut Context<Self>) {
        let Some((channel_id, message_id)) = self.editing_message.take() else {
            return;
        };
        let trimmed = new_text.trim().to_string();
        if trimmed.is_empty() {
            cx.notify();
            return;
        }
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            if let Some(m) = ch.messages.iter_mut().find(|m| m.id == message_id) {
                m.text = trimmed.clone();
                m.edited = true;
            }
            for replies in ch.threads.values_mut() {
                if let Some(m) = replies.iter_mut().find(|m| m.id == message_id) {
                    m.text = trimmed.clone();
                    m.edited = true;
                }
            }
        }
        self.backend.send(BackendCommand::EditMessage {
            channel_id,
            message_id,
            text: trimmed,
        });
        cx.notify();
    }

    pub fn delete_message(&mut self, message_id: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.messages.retain(|m| m.id != message_id);
            for replies in ch.threads.values_mut() {
                replies.retain(|m| m.id != message_id);
            }
        }
        self.backend.send(BackendCommand::DeleteMessage {
            channel_id,
            message_id,
        });
        cx.notify();
    }

    pub fn load_older_messages(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.backend
            .send(BackendCommand::LoadOlderMessages { channel_id });
        cx.notify();
    }

    pub fn join_active_channel(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.backend.send(BackendCommand::JoinChannel { channel_id });
        cx.notify();
    }

    pub fn open_create_channel_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create_channel_open = true;
        self.new_channel_private = false;
        self.new_channel_input.update(cx, |i, cx| i.clear(cx));
        let fh = self.new_channel_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn close_create_channel_modal(&mut self, cx: &mut Context<Self>) {
        self.create_channel_open = false;
        self.new_channel_input.update(cx, |i, cx| i.clear(cx));
        cx.notify();
    }

    pub fn submit_create_channel(&mut self, raw_name: String, cx: &mut Context<Self>) {
        let slug: String = raw_name
            .trim()
            .trim_start_matches('#')
            .to_lowercase()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        if slug.is_empty() {
            return;
        }
        let is_private = self.new_channel_private;
        self.close_create_channel_modal(cx);
        self.backend.send(BackendCommand::CreateChannel {
            name: slug,
            is_private,
        });
    }

    pub fn open_dm_with_user(&mut self, user_id: String, cx: &mut Context<Self>) {
        if let Some(existing) = self.channels.iter().find(|c| {
            c.kind == ChannelKind::Dm
                && c.dm_peer_id(&self.current_user_id) == Some(user_id.as_str())
        }) {
            let cid = existing.id.clone();
            self.select_channel(cid, cx);
            return;
        }
        self.backend.send(BackendCommand::OpenDm { user_id });
        cx.notify();
    }

    pub fn open_thread(&mut self, parent_message_id: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.right_pane = RightPane::Thread(parent_message_id.clone());
        self.backend.send(BackendCommand::LoadThread {
            channel_id,
            parent_message_id,
        });
        cx.notify();
    }

    pub fn toggle_reaction(
        &mut self,
        message_id: String,
        reaction_type: String,
        currently_reacted: bool,
        cx: &mut Context<Self>,
    ) {
        let channel_id = self.active_channel_id.clone();
        self.backend.send(BackendCommand::ToggleReaction {
            channel_id,
            message_id,
            reaction_type,
            currently_reacted,
        });
        cx.notify();
    }

    pub fn toggle_canvas_checkbox(&mut self, block_index: usize, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id)
            && let Some(block) = ch.canvas.blocks.get_mut(block_index)
        {
            block.checked = !block.checked;
            cx.notify();
        }
    }

    pub fn append_canvas_checkbox(&mut self, text: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.canvas.blocks.push(CanvasBlock {
                kind: "checkbox".into(),
                text,
                checked: false,
            });
            cx.notify();
        }
    }

    fn handle_global_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if mods.platform {
            match key {
                "k" => {
                    if self.quick_switcher_open {
                        self.close_quick_switcher(cx);
                    } else {
                        self.open_quick_switcher(window, cx);
                    }
                    cx.stop_propagation();
                }
                "[" => {
                    self.navigate_back(cx);
                    cx.stop_propagation();
                }
                "]" => {
                    self.navigate_forward(cx);
                    cx.stop_propagation();
                }
                _ => {}
            }
        } else if key == "escape" {
            if self.quick_switcher_open {
                self.close_quick_switcher(cx);
            }
            if self.emoji_picker_target.is_some() {
                self.close_emoji_picker(cx);
            }
            if self.create_channel_open {
                self.close_create_channel_modal(cx);
            }
            if self.editing_message.is_some() {
                self.cancel_editing_message(cx);
            }
            self.workspace_menu_open = false;
            self.profile_menu_open = false;
            cx.notify();
        }
    }

    fn record_frame_timing(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame_at {
            let dt_ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if dt_ms < 200.0 {
                if self.frame_times_ms.len() >= 240 {
                    self.frame_times_ms.pop_front();
                }
                self.frame_times_ms.push_back(dt_ms);
            }
        }
        self.last_frame_at = Some(now);
    }

    pub fn avg_frame_ms(&self) -> f64 {
        if self.frame_times_ms.is_empty() {
            return 8.3;
        }
        self.frame_times_ms.iter().sum::<f64>() / self.frame_times_ms.len() as f64
    }
}

impl Focusable for SlackApp {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SlackApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.record_frame_timing(window, cx);
        let t = self.theme;

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.top_bar_bg)
            .text_color(t.text_primary)
            // Top bar (integrated macOS titlebar + search + status)
            .child(self.render_top_bar(cx))
            // Main horizontal Slack shell
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    // Far-left Workspace & App Switcher rail
                    .child(self.render_rail(cx))
                    // Rounded inner container (signature modern Slack shell!)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .mr_1()
                            .mb_1()
                            .rounded_lg()
                            .overflow_hidden()
                            .border_1()
                            .border_color(t.rail_border)
                            .flex()
                            .flex_row()
                            // Conversation sidebar (channels, groups, DMs, huddle mini-bar)
                            .child(self.render_sidebar(cx))
                            // Center message stage + composer
                            .child(self.render_message_stage(window, cx))
                            // Optional right contextual pane (Thread / Canvas / Huddle Stage)
                            .when(self.right_pane != RightPane::None, |d| {
                                d.child(self.render_right_pane(cx))
                            }),
                    ),
            )
            // Popovers & overlays
            .when(self.workspace_menu_open, |d| {
                d.child(self.render_workspace_popover(cx))
            })
            .when(self.profile_menu_open, |d| {
                d.child(self.render_profile_popover(cx))
            })
            .when(self.quick_switcher_open, |d| {
                d.child(self.render_quick_switcher(cx))
            })
            .when(self.emoji_picker_target.is_some(), |d| {
                d.child(self.render_emoji_picker(cx))
            })
            .when(self.create_channel_open, |d| {
                d.child(self.render_create_channel_modal(cx))
            })
    }
}
