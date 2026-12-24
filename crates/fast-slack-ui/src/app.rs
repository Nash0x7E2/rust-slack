use crate::assets::register_dynamic_asset;
use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::SlackTheme;
use fast_slack_core::{
    BackendCommand, BackendConfig, BackendHandle, BackendUpdate, CanvasBlock, ChannelKind,
    EmojiCategory, EmojiSkinTone, MessageReaction, SlackChannel, SlackMessage, UserProfile,
    WorkspaceInfo, spawn_backend_with_config,
};
use fast_slack_huddle::HuddleSnapshot;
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
    Huddle,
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
    pub typing_users: HashMap<String, HashSet<String>>, // channel_id -> user_ids
    pub active_huddle: Option<HuddleSnapshot>,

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

    // Typing debounce
    last_typing_sent: Option<Instant>,

    // Lightweight 120Hz frame-time telemetry
    last_frame_at: Option<Instant>,
    pub frame_times_ms: VecDeque<f64>,
    pub bench_scroll_active: bool,
}

impl SlackApp {
    pub fn new(
        initial_user_id: String,
        backend_config: BackendConfig,
        bench_scroll: bool,
        demo_send: Option<(u64, String)>,
        demo_tour: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let backend = spawn_backend_with_config(backend_config);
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
                TextInputEvent::Changed(text) => {
                    if !text.is_empty() {
                        this.maybe_send_typing();
                    }
                }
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
                TextInputEvent::Changed(_) => cx.notify(),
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
                TextInputEvent::Changed(_) => cx.notify(),
                TextInputEvent::Escape => this.close_emoji_picker(cx),
                TextInputEvent::Submitted(_) => {}
            }
        })
        .detach();

        cx.subscribe(&edit_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.submit_edit_message(text.clone(), cx),
                TextInputEvent::Escape => this.cancel_editing_message(cx),
                TextInputEvent::Changed(_) => cx.notify(),
            }
        })
        .detach();

        cx.subscribe(&new_channel_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(name) => this.submit_create_channel(name.clone(), cx),
                TextInputEvent::Escape => this.close_create_channel_modal(cx),
                TextInputEvent::Changed(_) => cx.notify(),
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

        // Optional `--demo-tour`: populates rich multi-screen DM history and drives aggressive
        // macOS-style 120Hz momentum flicks (high velocity + exponential deceleration) to
        // demonstrate zero-stutter native Metal scrolling.
        if demo_tour {
            cx.spawn(async move |this, cx| {
                // Wait for initial WSS hydration
                cx.background_executor().timer(Duration::from_millis(2200)).await;

                // Prepend believable earlier conversation history so there is ~3,600px of dense
                // scrollable content (avatars, markdown, code pills, mentions, reactions) while
                // preserving the real bottom messages (Huddle card + Activity Monitor snapshot).
                let _ = this.update(cx, |app, cx| {
                    if let Some(ch) = app.channels.iter_mut().find(|c| c.id == app.active_channel_id) {
                        let sample_history: &[(&str, &str, &str, &str)] = &[
                            ("deven", "9:12 AM", "Yesterday", "Morning! Just kicked off the native Rust prototype — evaluating `gpui` vs iced vs egui for macOS Metal."),
                            ("neevash", "9:14 AM", "Yesterday", "Definitely `gpui` — direct Metal shaders + CoreText means zero WebViews and true 120Hz ProMotion frame pacing."),
                            ("deven", "9:19 AM", "Yesterday", "Wired up `stream-chat-rs` over `/api/v2/connect` WSS. Auth handshake + channel watch are coming back in **<35ms**."),
                            ("neevash", "9:22 AM", "Yesterday", "Nice! Make sure timestamps handle both ISO-8601 strings and Unix nanosecond ints from the WS `connection.ok` payload."),
                            ("deven", "9:31 AM", "Yesterday", "Good catch — added a custom serde deserializer in `crates/stream-chat-rs/src/models.rs` with full unit tests."),
                            ("neevash", "9:45 AM", "Yesterday", "Just profiled the release binary with `otool -L`: links only 20 native macOS frameworks (`Metal`, `CoreText`, `CoreAudio`, `AppKit`). **0 WebKit libs**."),
                            ("deven", "10:02 AM", "Yesterday", "Matched the #design color tokens from live Slack Desktop 4.53: `#131E4F` top bar, `#131A38` sidebar, `#3950A7` active pill."),
                            ("neevash", "10:15 AM", "Yesterday", "Ported all 40 monochrome SVG icons into `SlackAssets` via `include_bytes!` — zero runtime disk I/O on cold start."),
                            ("deven", "10:28 AM", "Yesterday", "Huddles audio pipeline is compiling cleanly with `getstream 0.2.1` + `cpal` CoreAudio + lock-free `ringbuf` SPSC queues."),
                            ("neevash", "10:41 AM", "Yesterday", "Zero heap allocations on the real-time audio callback thread. Tested a 2-client voice call across us-east SFU — crystal clear."),
                            ("deven", "11:05 AM", "Yesterday", "Added inline Slack markdown rendering: `**bold**`, `` `code` `` coral pills, `@mentions`, and `#channel` badges with proper line wrapping."),
                            ("neevash", "11:18 AM", "Yesterday", "Also built `Cmd+K` Quick Switcher so jumping between #general, #engineering, #project-nitro, and Rust OSS is instant."),
                            ("deven", "11:44 AM", "Yesterday", "Canvas right-pane is synced live over `channel.updated` — clicking checkboxes updates both windows in real time."),
                            ("neevash", "12:10 PM", "Yesterday", "Ran `cargo clippy --workspace --all-targets -- -D warnings` — **0 warnings**, 21/21 unit tests green 🦀"),
                            ("deven", "1:20 PM", "Yesterday", "Just checked `footprint` vs `/Applications/Slack.app`: **58 MB** physical RAM vs **579 MB** across Slack's 7 Helper processes."),
                            ("neevash", "1:24 PM", "Yesterday", "And total RSS is **70.5 MB** vs **1,172.4 MB** — **16.6× lower** memory and `0.0%` idle CPU!"),
                            ("deven", "2:05 PM", "Yesterday", "Cold start is ridiculous too: first Metal frame paints in **50ms**, full workspace hydrated in **0.90s** vs **2.95s** on Electron."),
                            ("neevash", "2:18 PM", "Yesterday", "Bundled our X profile photos directly into `SlackAssets` so `gpui::img` renders them at full Retina crispness with zero network stall."),
                            ("deven", "3:02 PM", "Yesterday", "Let's test aggressive trackpad flick scrolling at 120Hz — zero blank frames, zero DOM layout thrash, zero GC pauses."),
                            ("neevash", "3:15 PM", "Yesterday", "Ready whenever you are @deven — fire up the benchmark recorder and let's capture this side by side 🚀"),
                        ];
                        let mut synthetic = Vec::with_capacity(sample_history.len());
                        for (idx, (uid, time, date, body)) in sample_history.iter().enumerate() {
                            let (name, init, col) = if *uid == "neevash" {
                                ("Neevash", "NV", 0x1E3A8A)
                            } else {
                                ("Deven Joshi", "DJ", 0x0F766E)
                            };
                            synthetic.push(SlackMessage {
                                id: format!("tour-hist-{idx}"),
                                channel_id: ch.id.clone(),
                                user_id: (*uid).to_string(),
                                author_name: name.to_string(),
                                author_initials: init.to_string(),
                                author_color: col,
                                text: (*body).to_string(),
                                timestamp_iso: String::new(),
                                display_time: (*time).to_string(),
                                date_label: (*date).to_string(),
                                parent_id: None,
                                reply_count: 0,
                                reactions: Vec::new(),
                                files: Vec::new(),
                                edited: false,
                                pending: false,
                            });
                        }
                        synthetic.append(&mut ch.messages);
                        ch.messages = synthetic;
                    }
                    app.feed_scroll.scroll_to_bottom();
                    cx.notify();
                });

                // Wait a brief moment for layout to compute full max_offset at bottom
                cx.background_executor().timer(Duration::from_millis(350)).await;

                let bottom_y: f32 = this
                    .read_with(cx, |app, _| {
                        let y: f32 = app.feed_scroll.offset().y.into();
                        if y < -100.0 { y } else { -2400.0 }
                    })
                    .unwrap_or(-2400.0);

                // Helper closure-like async step runner for authentic macOS momentum flick physics
                // Positive velocity moves offset toward 0.0 (scrolling UP through history);
                // Negative velocity moves offset toward bottom_y (scrolling DOWN toward latest).
                let flicks: &[(f32, f32, usize, u64)] = &[
                    // (initial_vel_px_per_sec, friction_per_120hz_frame, max_steps, pause_after_ms)
                    (7800.0, 0.962, 130, 120),   // 1. Hard aggressive upward flick!
                    (9200.0, 0.960, 115, 180),   // 2. Second whip all the way to top!
                    (-11800.0, 0.964, 150, 120), // 3. Massive fast downward whip back through history!
                    (8600.0, 0.955, 95, 90),     // 4. Quick snappy flick back up mid-feed!
                    (-10400.0, 0.962, 135, 300), // 5. Crisp final whip landing cleanly at bottom!
                ];

                let mut y = bottom_y;
                let dt: f32 = 1.0 / 120.0;
                for &(v0, decay, steps, pause_ms) in flicks {
                    let mut vel = v0;
                    for _ in 0..steps {
                        y = (y + vel * dt).clamp(bottom_y, 0.0);
                        vel *= decay;
                        if this
                            .update(cx, |app, cx| {
                                app.feed_scroll.set_offset(gpui::point(px(0.0), px(y)));
                                cx.notify();
                            })
                            .is_err()
                        {
                            return;
                        }
                        cx.background_executor()
                            .timer(Duration::from_micros(8333))
                            .await;
                        if vel.abs() < 40.0 || (vel > 0.0 && y >= -0.5) || (vel < 0.0 && y <= bottom_y + 0.5) {
                            break;
                        }
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(pause_ms))
                        .await;
                }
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

        Self {
            theme: SlackTheme::midnight_dark(),
            backend,
            focus_handle,
            current_user_id: initial_user_id,
            connection_id: None,
            status_error: None,
            workspaces: WorkspaceInfo::defaults(),
            active_workspace_id: "stream-hq".into(),
            active_nav: NavTab::Home,
            active_channel_id: "dm-neevash-deven".into(),
            nav_history: vec!["dm-neevash-deven".into()],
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
            typing_users: HashMap::new(),
            active_huddle: None,
            composer_input,
            thread_input,
            canvas_input,
            switcher_input,
            emoji_search_input,
            edit_input,
            new_channel_input,
            feed_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            last_typing_sent: None,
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
            } => {
                self.current_user_id = user_id;
                self.connection_id = Some(connection_id);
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
                // Keep active channel if present, otherwise pick dm-neevash-deven, dm-alice-bob, #general, or first channel
                if !self.channels.iter().any(|c| c.id == self.active_channel_id)
                    && let Some(first) = self
                        .channels
                        .iter()
                        .find(|c| c.id == "dm-neevash-deven")
                        .or_else(|| self.channels.iter().find(|c| c.id == "dm-alice-bob"))
                        .or_else(|| self.channels.iter().find(|c| c.name == "general"))
                        .or_else(|| self.channels.first())
                {
                    self.active_channel_id = first.id.clone();
                    self.active_workspace_id = first.workspace_id.clone();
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
                                if is_me {
                                    r.reacted_by_me = true;
                                }
                            } else {
                                if is_me && !r.reacted_by_me {
                                    return;
                                }
                                r.count = r.count.saturating_sub(1);
                                if is_me {
                                    r.reacted_by_me = false;
                                }
                            }
                        } else if added {
                            msg.reactions.push(MessageReaction {
                                kind: reaction.clone(),
                                count: 1,
                                reacted_by_me: is_me,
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
            BackendUpdate::TypingChanged {
                channel_id,
                user_id,
                is_typing,
            } => {
                let entry = self.typing_users.entry(channel_id).or_default();
                if is_typing {
                    entry.insert(user_id);
                } else {
                    entry.remove(&user_id);
                }
            }
            BackendUpdate::PresenceChanged { user_id, online } => {
                if let Some(u) = self.users.get_mut(&user_id) {
                    u.online = online;
                }
            }
            BackendUpdate::ChannelCanvasUpdated { channel_id, canvas } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.canvas = canvas;
                }
            }
            BackendUpdate::ChannelHuddleUsersUpdated { channel_id, users } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.active_huddle_users = users;
                }
            }
            BackendUpdate::HuddleSnapshot(snap) => {
                self.active_huddle = Some(snap);
            }
            BackendUpdate::HuddleLeft => {
                self.active_huddle = None;
                if self.right_pane == RightPane::Huddle {
                    self.right_pane = RightPane::None;
                }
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

    pub fn switch_profile(&mut self, user_id: String, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        if user_id == self.current_user_id {
            return;
        }
        self.current_user_id = user_id.clone();
        self.connection_id = None;
        self.channels.clear();
        self.typing_users.clear();
        self.active_huddle = None;
        self.backend.send(BackendCommand::Connect { user_id });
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

        self.backend.send(BackendCommand::SendTyping {
            channel_id: channel_id.clone(),
            is_typing: false,
        });
        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: None,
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
            let updated = ch.canvas.clone();
            self.backend.send(BackendCommand::UpdateCanvas {
                channel_id,
                canvas: updated,
            });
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
            let updated = ch.canvas.clone();
            self.backend.send(BackendCommand::UpdateCanvas {
                channel_id,
                canvas: updated,
            });
            cx.notify();
        }
    }

    pub fn toggle_huddle_for_active_channel(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if let Some(h) = &self.active_huddle
            && h.channel_id == channel_id
        {
            self.backend.send(BackendCommand::LeaveHuddle);
            return;
        }
        self.right_pane = RightPane::Huddle;
        self.backend
            .send(BackendCommand::StartOrJoinHuddle { channel_id });
        cx.notify();
    }

    fn maybe_send_typing(&mut self) {
        let now = Instant::now();
        if self
            .last_typing_sent
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(3))
        {
            return;
        }
        self.last_typing_sent = Some(now);
        self.backend.send(BackendCommand::SendTyping {
            channel_id: self.active_channel_id.clone(),
            is_typing: true,
        });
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
                "1" => {
                    self.select_workspace("stream-hq".into(), cx);
                    cx.stop_propagation();
                }
                "2" => {
                    self.select_workspace("rust-oss".into(), cx);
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
