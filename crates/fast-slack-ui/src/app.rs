use crate::activity_view::{
    detect_activity_item, render_activity_view, render_drafts_and_scheduled_view,
    render_schedule_send_popover, render_threads_view,
};
use crate::assets::{register_avatar_alias, register_dynamic_asset};
use crate::components::user_avatar;
use crate::auth_screen::{
    AuthClickCallback, AuthScreenCallbacks, AuthScreenState, AuthStatus, AuthTab,
    copy_manifest_to_clipboard, friendly_auth_error, render_auth_screen,
};
use crate::autocomplete::{AutocompletePopup, AutocompleteState, detect_autocomplete};
use crate::channel_details::{
    ChannelDetailsCallbacks, ChannelDetailsState, ChannelDetailsTab, render_channel_details_modal,
};
use crate::context_menu::{
    MessageContextAction, MessageContextMenuState, render_message_context_menu,
};
use crate::media_viewer::{
    LightboxMedia, pick_file_dialog, read_clipboard_png, render_media_lightbox,
};
use crate::status_modal::{
    GroupDmModalEvent, GroupDmModalState, StatusModalEvent, StatusModalState,
    render_group_dm_modal, render_status_modal,
};
use crate::text_input::{SlackTextInput, TextInputEvent};
use crate::theme::SlackTheme;
use fast_slack_core::{
    ActivityItem, BackendCommand, BackendHandle, BackendUpdate, CanvasBlock, ChannelKind,
    ChannelMember, ConnectionStatus, DraftEntry, EmojiCategory, EmojiSkinTone, MessageReaction,
    PinnedMessage, ScheduledMessage, SearchHit, SlackChannel, SlackMessage, SlackTokenMode,
    UserProfile, WorkspaceAccount, WorkspaceInfo, spawn_backend,
};
use gpui::{
    ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable, Hsla, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, ScrollHandle, Window, div, prelude::*, px, rgb,
    rgba,
};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;
const MAX_ACTIVITY_ITEMS: usize = 100;
const MAX_NAV_HISTORY: usize = 50;
const MAX_SEARCH_HITS: usize = 100;
const MAX_CACHED_CHANNEL_META: usize = 16;
const MAX_IN_MEMORY_MESSAGES: usize = 400;
const DEFAULT_SIDEBAR_WIDTH: f32 = 260.0;
const MIN_SIDEBAR_WIDTH: f32 = 180.0;
const MAX_SIDEBAR_WIDTH: f32 = 520.0;
const DEFAULT_RIGHT_PANE_WIDTH: f32 = 400.0;
const MIN_RIGHT_PANE_WIDTH: f32 = 260.0;
const MAX_RIGHT_PANE_WIDTH: f32 = 680.0;
const MIN_CENTER_STAGE_WIDTH: f32 = 300.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitterKind {
    Sidebar,
    RightPane,
}

#[derive(Debug, Clone, Copy)]
pub struct SplitterDrag {
    pub kind: SplitterKind,
    pub start_x: f32,
    pub start_width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Dms,
    Activity,
    Canvases,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterStage {
    Channel,
    Activity,
    Threads,
    Drafts,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RightPane {
    None,
    Thread(String), // parent message id
    Canvas,
    Search,
    Profile(String), // user id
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
    pub connection_status: ConnectionStatus,
    pub is_bot_mode: bool,
    pub window_focused: bool,
    pub notifications_muted: bool,
    pub status_error: Option<String>,
    pub status_notice: Option<String>,
    pub live_notification: Option<ActivityItem>,

    // Workspaces & navigation
    pub workspaces: Vec<WorkspaceInfo>,
    pub workspace_accounts: Vec<WorkspaceAccount>,
    pub active_workspace_id: String,
    pub active_nav: NavTab,
    pub center_stage: CenterStage,
    pub active_channel_id: String,
    pub nav_history: Vec<String>,
    pub nav_cursor: usize,

    // Popovers, modals & overlays
    pub workspace_menu_open: bool,
    pub profile_menu_open: bool,
    pub quick_switcher_open: bool,
    pub show_perf_hud: bool,
    pub emoji_picker_target: Option<EmojiPickerTarget>,
    pub emoji_category: EmojiCategory,
    pub emoji_skin_tone: EmojiSkinTone,
    pub create_channel_open: bool,
    pub new_channel_private: bool,
    pub auth_screen_open: bool,
    pub auth_screen: Option<AuthScreenState>,
    pub lightbox_media: Option<LightboxMedia>,
    pub context_menu: Option<MessageContextMenuState>,
    pub channel_details_open: bool,
    pub channel_details_tab: ChannelDetailsTab,
    pub editing_channel_topic: bool,
    pub schedule_popover_open: bool,
    pub status_modal_open: bool,
    pub status_modal: StatusModalState,
    pub group_dm_modal_open: bool,
    pub group_dm_modal: GroupDmModalState,

    // Message selection, editing & pagination
    pub editing_message: Option<(String, String)>,
    pub selected_message: Option<(String, String)>,
    pub loading_older_channel: Option<String>,
    pub pending_scroll_anchor_msg_id: Option<String>,
    pub scroll_to_anchor_msg_id: Option<String>,

    // Autocomplete, composer formatting & thread options
    pub composer_ac: AutocompleteState,
    pub composer_ac_dismissed: bool,
    pub thread_ac: AutocompleteState,
    pub thread_ac_dismissed: bool,
    pub thread_reply_broadcast: bool,
    pub formatting_bar_open: bool,
    pub unread_marker_ts: HashMap<String, String>,

    // Collapsible sidebar sections, DMs filter & resizable section splitters
    pub starred_open: bool,
    pub channels_open: bool,
    pub dms_open: bool,
    pub dms_unreads_only: bool,
    pub sidebar_width: f32,
    pub right_pane_width: f32,
    pub dragging_splitter: Option<SplitterDrag>,

    // Right contextual split pane & server search state
    pub right_pane: RightPane,
    pub search_query: String,
    pub search_hits: Vec<SearchHit>,
    pub search_total: u32,
    pub search_page: u32,
    pub search_loading: bool,
    pub search_error: Option<String>,

    // Live synced state
    pub users: HashMap<String, UserProfile>,
    pub channels: Vec<SlackChannel>,
    pub custom_emojis: HashMap<String, String>,
    pub channel_members: HashMap<String, Vec<ChannelMember>>,
    pub channel_pins: HashMap<String, Vec<PinnedMessage>>,
    pub loading_channel_members: bool,
    pub loading_channel_pins: bool,
    pub drafts: HashMap<String, DraftEntry>,
    pub scheduled_messages: Vec<ScheduledMessage>,
    pub activity_items: Vec<ActivityItem>,

    // Inputs & scroll handles
    pub composer_input: Entity<SlackTextInput>,
    pub thread_input: Entity<SlackTextInput>,
    pub canvas_input: Entity<SlackTextInput>,
    pub switcher_input: Entity<SlackTextInput>,
    pub emoji_search_input: Entity<SlackTextInput>,
    pub edit_input: Entity<SlackTextInput>,
    pub new_channel_input: Entity<SlackTextInput>,
    pub search_input: Entity<SlackTextInput>,
    pub topic_input: Entity<SlackTextInput>,
    pub status_input: Entity<SlackTextInput>,
    pub group_dm_search_input: Entity<SlackTextInput>,
    pub dm_filter_input: Entity<SlackTextInput>,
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
        demo_tour: bool,
        demo_profile: bool,
        demo_send: Option<(u64, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let backend = spawn_backend(token_mode, trace_wire);
        let focus_handle = cx.focus_handle();
        let initial_focused = window.is_window_active();
        backend.send(BackendCommand::SetWindowFocused {
            focused: initial_focused,
        });

        let composer_input = cx.new(|cx| SlackTextInput::new("Message #general", true, cx));
        let thread_input = cx.new(|cx| SlackTextInput::new("Reply in thread...", true, cx));
        let canvas_input =
            cx.new(|cx| SlackTextInput::new("Add a checklist item to Canvas...", false, cx));
        let switcher_input = cx.new(|cx| {
            SlackTextInput::new("Jump to channel, DM, or search messages...", false, cx)
        });
        let emoji_search_input = cx.new(|cx| {
            SlackTextInput::new("Search all 1,850+ emojis (e.g. crab, rocket)...", false, cx)
        });
        let edit_input = cx.new(|cx| SlackTextInput::new("Edit message...", true, cx));
        let new_channel_input = cx.new(|cx| SlackTextInput::new("e.g. rust-testing", false, cx));
        let search_input = cx.new(|cx| {
            SlackTextInput::new("Search messages (in:#ch from:@user)...", false, cx)
        });
        let topic_input = cx.new(|cx| SlackTextInput::new("Set a channel topic...", false, cx));
        let status_input = cx.new(|cx| SlackTextInput::new("What's your status?", false, cx));
        let group_dm_search_input =
            cx.new(|cx| SlackTextInput::new("Search people to message...", false, cx));
        let dm_filter_input = cx.new(|cx| {
            let mut inp = SlackTextInput::new("Find a DM…", false, cx);
            let t = SlackTheme::midnight_dark();
            inp.set_colors(t.sidebar_text_active, t.sidebar_text_muted, t.link_blue, cx);
            inp
        });

        // Observe macOS window activation immediately (even when idle) so desktop notifications
        // suppress whenever the window is focused.
        cx.observe_window_activation(window, |this: &mut Self, window, _cx| {
            this.sync_window_focus(window.is_window_active());
        })
        .detach();

        // Subscribe to main composer events (autocomplete, drafts, clipboard PNG paste, submit)
        cx.subscribe(&composer_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.send_channel_message(text.clone(), cx),
                TextInputEvent::Changed => {
                    this.composer_ac_dismissed = false;
                    this.sync_composer_autocomplete(cx);
                    this.on_composer_draft_changed(cx);
                    cx.notify();
                }
                TextInputEvent::Up => {
                    if let Some(popup) = this.active_composer_autocomplete(cx) {
                        this.composer_ac.move_up(popup.items.len());
                        cx.notify();
                    }
                }
                TextInputEvent::Down => {
                    if let Some(popup) = this.active_composer_autocomplete(cx) {
                        this.composer_ac.move_down(popup.items.len());
                        cx.notify();
                    }
                }
                TextInputEvent::Tab => {
                    this.accept_composer_autocomplete(cx);
                }
                TextInputEvent::Escape => {
                    if this.active_composer_autocomplete(cx).is_some() {
                        this.composer_ac_dismissed = true;
                        this.composer_input
                            .update(cx, |inp, _| inp.set_autocomplete_open(false));
                        cx.notify();
                    } else if this.schedule_popover_open {
                        this.schedule_popover_open = false;
                        cx.notify();
                    }
                }
                TextInputEvent::PasteImage => {
                    this.paste_clipboard_image(None, cx);
                }
            }
        })
        .detach();

        // Subscribe to thread composer events (autocomplete, clipboard PNG paste, submit)
        cx.subscribe(&thread_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.send_thread_reply(text.clone(), cx),
                TextInputEvent::Changed => {
                    this.thread_ac_dismissed = false;
                    this.sync_thread_autocomplete(cx);
                    cx.notify();
                }
                TextInputEvent::Up => {
                    if let Some(popup) = this.active_thread_autocomplete(cx) {
                        this.thread_ac.move_up(popup.items.len());
                        cx.notify();
                    }
                }
                TextInputEvent::Down => {
                    if let Some(popup) = this.active_thread_autocomplete(cx) {
                        this.thread_ac.move_down(popup.items.len());
                        cx.notify();
                    }
                }
                TextInputEvent::Tab => {
                    this.accept_thread_autocomplete(cx);
                }
                TextInputEvent::Escape => {
                    if this.active_thread_autocomplete(cx).is_some() {
                        this.thread_ac_dismissed = true;
                        this.thread_input
                            .update(cx, |inp, _| inp.set_autocomplete_open(false));
                        cx.notify();
                    }
                }
                TextInputEvent::PasteImage => {
                    let parent_ts = match &this.right_pane {
                        RightPane::Thread(pid) => Some(pid.clone()),
                        _ => None,
                    };
                    this.paste_clipboard_image(parent_ts, cx);
                }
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
                    } else if !query.trim().is_empty() {
                        let q = query.trim().to_string();
                        this.close_quick_switcher(cx);
                        this.submit_server_search(q, 1, cx);
                    }
                }
                _ => {}
            }
        })
        .detach();

        cx.subscribe(
            &emoji_search_input,
            |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Changed => cx.notify(),
                TextInputEvent::Escape => this.close_emoji_picker(cx),
                _ => {}
            },
        )
        .detach();

        cx.subscribe(&edit_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => this.submit_edit_message(text.clone(), cx),
                TextInputEvent::Escape => this.cancel_editing_message(cx),
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            }
        })
        .detach();

        cx.subscribe(
            &new_channel_input,
            |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Submitted(name) => this.submit_create_channel(name.clone(), cx),
                TextInputEvent::Escape => this.close_create_channel_modal(cx),
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            },
        )
        .detach();

        cx.subscribe(&search_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(query) => {
                    let trimmed = query.trim().to_string();
                    if !trimmed.is_empty() {
                        this.search_input
                            .update(cx, |inp, cx| inp.set_value(trimmed.clone(), cx));
                        this.submit_server_search(trimmed, 1, cx);
                    }
                }
                TextInputEvent::Escape => {
                    if this.right_pane == RightPane::Search {
                        this.right_pane = RightPane::None;
                        cx.notify();
                    }
                }
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            }
        })
        .detach();

        cx.subscribe(&topic_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(topic) => this.save_channel_topic(topic.clone(), cx),
                TextInputEvent::Escape => {
                    this.editing_channel_topic = false;
                    cx.notify();
                }
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            }
        })
        .detach();

        cx.subscribe(&status_input, |this: &mut Self, _, ev: &TextInputEvent, cx| {
            match ev {
                TextInputEvent::Submitted(text) => {
                    let trimmed = text.trim().to_string();
                    let emoji = if trimmed.is_empty() {
                        String::new()
                    } else {
                        this.status_modal.emoji_shortcode.clone()
                    };
                    let exp = if trimmed.is_empty() {
                        0
                    } else {
                        this.status_modal
                            .expiration
                            .to_unix_timestamp(chrono::Utc::now())
                    };
                    this.save_user_status(trimmed, emoji, exp, cx);
                }
                TextInputEvent::Escape => {
                    this.status_modal_open = false;
                    cx.notify();
                }
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            }
        })
        .detach();

        cx.subscribe(
            &group_dm_search_input,
            |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Escape => {
                    this.group_dm_modal_open = false;
                    this.group_dm_modal.clear();
                    cx.notify();
                }
                TextInputEvent::Changed => cx.notify(),
                _ => {}
            },
        )
        .detach();

        cx.subscribe(
            &dm_filter_input,
            |_this: &mut Self, _, ev: &TextInputEvent, cx| {
                if matches!(ev, TextInputEvent::Changed | TextInputEvent::Escape) {
                    cx.notify();
                }
            },
        )
        .detach();

        // Event-driven background listener: zero polling, coalesces queued updates into a
        // single GPUI frame so startup bursts don't allocate extra Metal swapchain buffers.
        let rx = backend.update_rx.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                while batch.len() < 64
                    && let Ok(more) = rx.try_recv()
                {
                    batch.push(more);
                }
                let alive = this
                    .update(cx, |app, cx| {
                        let mut changed = false;
                        for update in batch {
                            changed |= app.apply_backend_update(update, cx);
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // Optional `--demo-send <delay_ms>:<text>`
        if let Some((delay_ms, text)) = demo_send {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                for ch in text.chars() {
                    let s = ch.to_string();
                    let ok = this
                        .update(cx, |app, cx| {
                            app.composer_input
                                .update(cx, |inp, cx| inp.insert_str(&s, cx));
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

        // Optional `--demo-tour` choreography: live rich Markdown + @mention autocomplete + jumbo emoji
        if demo_tour {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2200))
                    .await;

                // Type rich Markdown — wraps cleanly and formats live as delimiters close!
                let part1 = "Live *Slack API* in _native Rust_ — `0 WebViews` ";
                for ch in part1.chars() {
                    let s = ch.to_string();
                    if this
                        .update(cx, |app, cx| {
                            app.composer_input
                                .update(cx, |inp, cx| inp.insert_str(&s, cx));
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(32))
                        .await;
                }
                // Trigger real @mention autocomplete popup & accept @Nash -> live blue pill!
                for ch in "@neev".chars() {
                    let s = ch.to_string();
                    if this
                        .update(cx, |app, cx| {
                            app.composer_input
                                .update(cx, |inp, cx| inp.insert_str(&s, cx));
                            cx.notify();
                        })
                        .is_err()
                    {
                        return;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(55))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(450))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.accept_composer_autocomplete(cx);
                });
                cx.background_executor()
                    .timer(Duration::from_millis(220))
                    .await;
                for ch in ":rocket:".chars() {
                    let s = ch.to_string();
                    let _ = this.update(cx, |app, cx| {
                        app.composer_input
                            .update(cx, |inp, cx| inp.insert_str(&s, cx));
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(34))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(480))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let msg = app.composer_input.read(cx).value().trim().to_string();
                    if !msg.is_empty() {
                        app.composer_input.update(cx, |inp, cx| inp.clear(cx));
                        app.send_channel_message(msg, cx);
                    }
                });

                // Follow up with jumbo emoji
                cx.background_executor()
                    .timer(Duration::from_millis(1200))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.send_channel_message("👋".into(), cx);
                });
            })
            .detach();
        }

        // Optional `--demo-profile` choreography: spacious Profile side panel + resizable splitter + rich DMs tab
        if demo_profile {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(1600))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    app.sidebar_width = 230.0;
                    app.right_pane_width = 360.0;
                    app.open_user_profile("U0CVAS64S5B".into(), cx);
                });
                cx.background_executor()
                    .timer(Duration::from_millis(2100))
                    .await;
                // Smoothly resize the Profile splitter wider & back
                for w in (320..=400).step_by(5) {
                    let wf = w as f32;
                    let _ = this.update(cx, |app, cx| {
                        app.right_pane_width = wf;
                        cx.notify();
                    });
                    cx.background_executor()
                        .timer(Duration::from_millis(30))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(700))
                    .await;
                // Switch to rich DMs tab with previews & unread badge
                let _ = this.update(cx, |app, cx| {
                    app.right_pane = RightPane::None;
                    app.sidebar_width = 280.0;
                    app.active_nav = NavTab::Dms;
                    cx.notify();
                });
            })
            .detach();
        }

        // In `--bench-scroll` mode, drive a 120Hz scroll pump and report actual GPUI frame deltas.
        if bench_scroll {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                let _ = this.update(cx, |app, _| {
                    app.frame_times_ms.clear();
                    app.last_frame_at = None;
                });
                for frame in 0..180usize {
                    let ok = this
                        .update(cx, |app, cx| {
                            let offset_y = -(((frame as f32) * 19.0) % 1200.0);
                            app.feed_scroll
                                .set_offset(gpui::point(px(0.0), px(offset_y)));
                            cx.notify();
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_micros(8333))
                        .await;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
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
            connection_status: ConnectionStatus::Reconnecting,
            is_bot_mode: token_mode == SlackTokenMode::Bot,
            window_focused: initial_focused,
            notifications_muted: false,
            status_error: None,
            status_notice: None,
            live_notification: None,
            workspaces: vec![placeholder_ws],
            workspace_accounts: Vec::new(),
            active_workspace_id: placeholder_ws_id,
            active_nav: NavTab::Home,
            center_stage: CenterStage::Channel,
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
            auth_screen_open: false,
            auth_screen: None,
            lightbox_media: None,
            context_menu: None,
            channel_details_open: false,
            channel_details_tab: ChannelDetailsTab::About,
            editing_channel_topic: false,
            schedule_popover_open: false,
            status_modal_open: false,
            status_modal: StatusModalState::default(),
            group_dm_modal_open: false,
            group_dm_modal: GroupDmModalState::default(),
            editing_message: None,
            selected_message: None,
            loading_older_channel: None,
            pending_scroll_anchor_msg_id: None,
            scroll_to_anchor_msg_id: None,
            composer_ac: AutocompleteState::default(),
            composer_ac_dismissed: false,
            thread_ac: AutocompleteState::default(),
            thread_ac_dismissed: false,
            thread_reply_broadcast: false,
            formatting_bar_open: true,
            unread_marker_ts: HashMap::new(),
            starred_open: true,
            channels_open: true,
            dms_open: true,
            dms_unreads_only: false,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            right_pane_width: DEFAULT_RIGHT_PANE_WIDTH,
            dragging_splitter: None,
            right_pane: RightPane::None,
            search_query: String::new(),
            search_hits: Vec::new(),
            search_total: 0,
            search_page: 1,
            search_loading: false,
            search_error: None,
            users: HashMap::new(),
            channels: Vec::new(),
            custom_emojis: HashMap::new(),
            channel_members: HashMap::new(),
            channel_pins: HashMap::new(),
            loading_channel_members: false,
            loading_channel_pins: false,
            drafts: HashMap::new(),
            scheduled_messages: Vec::new(),
            activity_items: Vec::new(),
            composer_input,
            thread_input,
            canvas_input,
            switcher_input,
            emoji_search_input,
            edit_input,
            new_channel_input,
            search_input,
            topic_input,
            status_input,
            group_dm_search_input,
            dm_filter_input,
            feed_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            last_frame_at: None,
            frame_times_ms: VecDeque::with_capacity(240),
            bench_scroll_active: bench_scroll,
        }
    }

    pub fn sync_window_focus(&mut self, focused: bool) {
        if self.window_focused != focused {
            self.window_focused = focused;
            self.backend
                .send(BackendCommand::SetWindowFocused { focused });
        }
    }

    pub fn set_notice(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        let text = msg.into();
        self.status_notice = Some(text.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.status_notice.as_deref() == Some(text.as_str()) {
                    app.status_notice = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_backend_update(&mut self, update: BackendUpdate, cx: &mut Context<Self>) -> bool {
        match update {
            BackendUpdate::Connected {
                user_id,
                connection_id,
                is_bot,
            } => {
                self.current_user_id = user_id;
                self.connection_id = Some(connection_id);
                self.connection_status = ConnectionStatus::Connected;
                self.is_bot_mode = is_bot;
                self.status_error = None;
                if self.auth_screen_open || self.auth_screen.is_some() {
                    if let Some(screen) = &mut self.auth_screen {
                        screen.clear_inputs(cx);
                    }
                    self.auth_screen = None;
                    self.auth_screen_open = false;
                }
            }
            BackendUpdate::ConnectionStatusChanged(status) => {
                if self.connection_status == status {
                    return false;
                }
                self.connection_status = status;
            }
            BackendUpdate::WorkspacesUpdated(workspaces) => {
                if workspaces.is_empty() || self.workspaces == workspaces {
                    return false;
                }
                if !workspaces.iter().any(|w| w.id == self.active_workspace_id) {
                    self.active_workspace_id = workspaces[0].id.clone();
                }
                self.workspaces = workspaces;
            }
            BackendUpdate::WorkspaceAccountsUpdated(accounts) => {
                if self.workspace_accounts == accounts {
                    return false;
                }
                self.workspace_accounts = accounts;
            }
            BackendUpdate::WorkspaceSwitched { workspace_id } => {
                self.active_workspace_id = workspace_id;
                self.channels.clear();
                self.active_channel_id.clear();
                self.channel_members.clear();
                self.channel_pins.clear();
                self.scheduled_messages.clear();
                self.activity_items.clear();
                self.search_hits.clear();
                self.search_total = 0;
                self.drafts.clear();
                self.right_pane = RightPane::None;
                self.center_stage = CenterStage::Channel;
                self.channel_details_open = false;
                self.context_menu = None;
                self.lightbox_media = None;
                self.composer_input.update(cx, |inp, cx| inp.clear(cx));
                if self.auth_screen_open
                    && let Some(screen) = &mut self.auth_screen
                    && screen.status.is_busy()
                {
                    screen.status = AuthStatus::Success("Workspace connected!".into());
                }
            }
            BackendUpdate::AuthRequired { reason } => {
                let has_accounts = !self.workspace_accounts.is_empty();
                let can_dismiss = has_accounts && self.connection_id.is_some();
                if !can_dismiss {
                    self.connection_id = None;
                }
                let screen = self.ensure_auth_screen(can_dismiss, cx);
                // On clean first-run (no configured workspaces yet), show a friendly welcome instead
                // of a red error banner; display actionable hints on real auth failures.
                screen.status = match reason {
                    Some(msg)
                        if !msg.is_empty()
                            && (has_accounts || !msg.to_ascii_lowercase().contains("missing")) =>
                    {
                        AuthStatus::Error(friendly_auth_error(&msg))
                    }
                    _ => AuthStatus::Idle,
                };
                self.auth_screen_open = true;
            }
            BackendUpdate::SyncedState { users, channels } => {
                for (uid, profile) in &users {
                    if let Some(key) = profile.avatar_asset_key() {
                        register_avatar_alias(uid, key);
                    }
                }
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
                self.sync_composer_rich_lookup(cx);
                self.sync_composer_placeholder(cx);
                self.restore_draft_for_active_channel(cx);
                self.seed_activity_from_channels();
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
                if self.loading_older_channel.as_deref() == Some(channel_id.as_str()) {
                    self.loading_older_channel = None;
                }
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    let existing_ids: HashSet<String> =
                        ch.messages.iter().map(|m| m.id.clone()).collect();
                    let mut older: Vec<SlackMessage> = messages
                        .into_iter()
                        .filter(|m| !existing_ids.contains(&m.id))
                        .collect();
                    let added_count = older.len();
                    older.append(&mut ch.messages);
                    ch.messages = older;
                    ch.has_more_history = has_more;
                    if added_count > 0 && channel_id == self.active_channel_id {
                        self.scroll_to_anchor_msg_id = self.pending_scroll_anchor_msg_id.take();
                    } else {
                        self.pending_scroll_anchor_msg_id = None;
                    }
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
                let should_select = new_ch.is_member;
                if let Some(existing) = self.channels.iter_mut().find(|c| c.id == cid) {
                    *existing = new_ch;
                } else {
                    self.channels.push(new_ch);
                    self.channels.sort_by_cached_key(|c| c.name.to_lowercase());
                }
                if should_select {
                    self.select_channel(cid, cx);
                }
            }
            BackendUpdate::ChannelRenamed {
                channel_id,
                new_name,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.name = new_name;
                    if channel_id == self.active_channel_id {
                        self.sync_composer_rich_lookup(cx);
                self.sync_composer_placeholder(cx);
                    }
                }
            }
            BackendUpdate::ChannelJoined { channel_id } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.is_member = true;
                }
            }
            BackendUpdate::ChannelLeft { channel_id } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.is_member = false;
                }
                if self.active_channel_id == channel_id {
                    self.channel_details_open = false;
                }
            }
            BackendUpdate::ChannelArchived { channel_id } => {
                self.channels.retain(|c| c.id != channel_id);
                if self.active_channel_id == channel_id {
                    self.channel_details_open = false;
                    if let Some(first_id) = self.channels.first().map(|c| c.id.clone()) {
                        self.select_channel(first_id, cx);
                    } else {
                        self.active_channel_id.clear();
                    }
                }
            }
            BackendUpdate::ChannelTopicUpdated { channel_id, topic } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.topic = topic;
                }
                self.editing_channel_topic = false;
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
                            if let Some(pos) = replies
                                .iter()
                                .position(|m| {
                                    m.pending
                                        && m.user_id == message.user_id
                                        && m.text == message.text
                                })
                                .or_else(|| {
                                    replies
                                        .iter()
                                        .position(|m| m.pending && m.user_id == message.user_id)
                                })
                            {
                                replies.remove(pos);
                            }
                            replies.push(message.clone());
                        }
                        if let Some(parent) = ch.messages.iter_mut().find(|m| m.id == *parent_id) {
                            parent.reply_count = parent.reply_count.max(replies.len() as u32);
                        }
                    } else {
                        if let Some(pos) = ch
                            .messages
                            .iter()
                            .position(|m| {
                                m.pending
                                    && m.user_id == message.user_id
                                    && m.text == message.text
                            })
                            .or_else(|| {
                                ch.messages
                                    .iter()
                                    .position(|m| m.pending && m.user_id == message.user_id)
                            })
                        {
                            ch.messages.remove(pos);
                        }
                        let prev_last_ts = ch.messages.last().map(|m| m.id.clone());
                        if let Some(existing) = ch.messages.iter_mut().find(|m| m.id == message.id)
                        {
                            *existing = message;
                        } else {
                            let is_active_unfocused =
                                channel_id == self.active_channel_id && !self.window_focused;
                            if from_other_user
                                && is_active_unfocused
                                && !self.unread_marker_ts.contains_key(&channel_id)
                            {
                                let marker = prev_last_ts.unwrap_or_else(|| "0".to_string());
                                self.unread_marker_ts.insert(channel_id.clone(), marker);
                            }
                            ch.messages.push(message);
                            if ch.messages.len() > MAX_IN_MEMORY_MESSAGES {
                                let excess = ch.messages.len() - MAX_IN_MEMORY_MESSAGES;
                                ch.messages.drain(..excess);
                            }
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
                                if !user_id.is_empty() && !r.user_ids.iter().any(|u| u == &user_id)
                                {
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
                let mut changed = false;
                if let Some(u) = self.users.get_mut(&user_id)
                    && u.online != online
                {
                    u.online = online;
                    changed = true;
                }
                if user_id == self.current_user_id && self.status_modal.is_away != !online {
                    self.status_modal.is_away = !online;
                    changed = true;
                }
                if !changed {
                    return false;
                }
            }
            BackendUpdate::UserProfileUpdated(profile) => {
                if let Some(key) = profile.avatar_asset_key() {
                    register_avatar_alias(&profile.id, key);
                }
                let uid = profile.id.clone();
                let new_name = profile.name.clone();
                self.users.insert(uid.clone(), profile);
                for ch in &mut self.channels {
                    if ch.kind == ChannelKind::Dm
                        && ch.dm_peer_id(&self.current_user_id) == Some(uid.as_str())
                    {
                        ch.name = if ch.is_self_dm(&self.current_user_id) {
                            format!("{new_name} (you)")
                        } else {
                            new_name.clone()
                        };
                    }
                }
                self.sync_composer_rich_lookup(cx);
            }
            BackendUpdate::SearchResultsLoaded {
                query,
                hits,
                total,
                page,
            } => {
                if page > 1 && query == self.search_query {
                    let seen: HashSet<(String, String)> = self
                        .search_hits
                        .iter()
                        .map(|h| (h.channel_id.clone(), h.message_id.clone()))
                        .collect();
                    for hit in hits {
                        if self.search_hits.len() >= MAX_SEARCH_HITS {
                            break;
                        }
                        if !seen.contains(&(hit.channel_id.clone(), hit.message_id.clone())) {
                            self.search_hits.push(hit);
                        }
                    }
                } else {
                    self.search_hits = hits;
                    self.search_hits.truncate(MAX_SEARCH_HITS);
                }
                self.search_query = query;
                self.search_total = total;
                self.search_page = page;
                self.search_loading = false;
                self.search_error = None;
            }
            BackendUpdate::PinsLoaded { channel_id, pins } => {
                if self.channel_pins.len() >= MAX_CACHED_CHANNEL_META
                    && !self.channel_pins.contains_key(&channel_id)
                    && let Some(evict) = self
                        .channel_pins
                        .keys()
                        .find(|k| k.as_str() != self.active_channel_id.as_str())
                        .cloned()
                {
                    self.channel_pins.remove(&evict);
                }
                self.channel_pins.insert(channel_id, pins);
                self.loading_channel_pins = false;
            }
            BackendUpdate::ChannelMembersLoaded {
                channel_id,
                members,
            } => {
                if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
                    ch.member_ids = members.iter().map(|m| m.user_id.clone()).collect();
                }
                if self.channel_members.len() >= MAX_CACHED_CHANNEL_META
                    && !self.channel_members.contains_key(&channel_id)
                    && let Some(evict) = self
                        .channel_members
                        .keys()
                        .find(|k| k.as_str() != self.active_channel_id.as_str())
                        .cloned()
                {
                    self.channel_members.remove(&evict);
                }
                self.channel_members.insert(channel_id, members);
                self.loading_channel_members = false;
            }
            BackendUpdate::ScheduledMessagesLoaded { messages } => {
                self.scheduled_messages = messages;
            }
            BackendUpdate::PermalinkLoaded { permalink, .. } => {
                cx.write_to_clipboard(ClipboardItem::new_string(permalink));
                self.set_notice("Message link copied to clipboard", cx);
            }
            BackendUpdate::ActivityReceived(item) => {
                if !self.activity_items.iter().any(|existing| existing.id == item.id) {
                    let banner_item = item.unread.then(|| item.clone());
                    self.activity_items.insert(0, item);
                    if self.activity_items.len() > MAX_ACTIVITY_ITEMS {
                        self.activity_items.truncate(MAX_ACTIVITY_ITEMS);
                    }
                    if let Some(notif) = banner_item
                        && !self.notifications_muted
                    {
                        let notif_id = notif.id.clone();
                        self.live_notification = Some(notif);
                        cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_secs(4))
                                .await;
                            let _ = this.update(cx, |app, cx| {
                                if app
                                    .live_notification
                                    .as_ref()
                                    .is_some_and(|n| n.id == notif_id)
                                {
                                    app.live_notification = None;
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                }
            }
            BackendUpdate::DraftsLoaded { drafts } => {
                if drafts.is_empty() && self.drafts.is_empty() {
                    return false;
                }
                self.drafts.clear();
                for entry in drafts {
                    if !entry.text.trim().is_empty() {
                        self.drafts.insert(entry.channel_id.clone(), entry);
                    }
                }
                self.restore_draft_for_active_channel(cx);
            }
            BackendUpdate::OutboxQueued { queued_count, .. } => {
                self.connection_status = ConnectionStatus::Offline {
                    queued: queued_count,
                };
                self.set_notice(
                    format!("Queued offline ({queued_count} pending — will send on reconnect)"),
                    cx,
                );
            }
            BackendUpdate::FileUploaded { filename, .. } => {
                self.set_notice(format!("Uploaded {filename}"), cx);
            }
            BackendUpdate::UserStatusUpdated {
                user_id,
                status_text,
                status_emoji,
            } => {
                if let Some(u) = self.users.get_mut(&user_id) {
                    u.status_text = status_text;
                    u.status_emoji = status_emoji;
                }
            }
            BackendUpdate::Error(err) => {
                if self.auth_screen_open
                    && let Some(screen) = &mut self.auth_screen
                    && screen.status.is_busy()
                {
                    screen.status = AuthStatus::Error(friendly_auth_error(&err));
                }
                if self.search_loading {
                    self.search_loading = false;
                    self.search_error = Some(err.clone());
                }
                self.loading_older_channel = None;
                self.loading_channel_members = false;
                self.loading_channel_pins = false;
                self.status_error = Some(err);
            }
        }
        true
    }

    fn sync_composer_rich_lookup(&self, cx: &mut Context<Self>) {
        let mention_names: HashMap<String, String> = self
            .users
            .iter()
            .map(|(id, u)| (id.clone(), u.name.clone()))
            .collect();
        let channel_names: HashMap<String, String> = self
            .channels
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        for inp in [&self.composer_input, &self.thread_input, &self.edit_input] {
            let m = mention_names.clone();
            let c = channel_names.clone();
            inp.update(cx, |i, _| i.set_rich_lookup(m, c));
        }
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
            &self.search_input,
            &self.topic_input,
            &self.status_input,
            &self.group_dm_search_input,
        ] {
            inp.update(cx, |i, cx| {
                i.set_theme(t, cx);
            });
        }
        self.dm_filter_input.update(cx, |i, cx| {
            i.set_colors(t.sidebar_text_active, t.sidebar_text_muted, t.link_blue, cx);
        });
        if let Some(screen) = &self.auth_screen {
            screen.sync_theme(t, cx);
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

    pub fn unread_activity_count(&self) -> u32 {
        self.activity_items.iter().filter(|i| i.unread).count() as u32
    }

    pub fn mark_all_activity_read(&mut self) {
        for item in &mut self.activity_items {
            item.unread = false;
        }
    }

    fn seed_activity_from_channels(&mut self) {
        if self.current_user_id.is_empty() {
            return;
        }
        let existing: HashSet<String> = self.activity_items.iter().map(|i| i.id.clone()).collect();
        let mut discovered: Vec<ActivityItem> = Vec::new();
        for ch in &self.channels {
            for msg in &ch.messages {
                if let Some(mut item) = detect_activity_item(msg, &self.current_user_id, &ch.name)
                    && !existing.contains(&item.id)
                {
                    item.unread = false;
                    discovered.push(item);
                }
            }
        }
        discovered.sort_by(|a, b| b.timestamp_iso.cmp(&a.timestamp_iso));
        for item in discovered {
            if self.activity_items.len() >= MAX_ACTIVITY_ITEMS {
                break;
            }
            self.activity_items.push(item);
        }
    }

    // ── Workspaces & Auth ──────────────────────────────────────────────────────

    pub fn select_workspace(&mut self, workspace_id: String, cx: &mut Context<Self>) {
        self.workspace_menu_open = false;
        if workspace_id == self.active_workspace_id {
            cx.notify();
            return;
        }
        self.save_active_channel_draft(cx);
        self.active_workspace_id = workspace_id.clone();
        self.backend
            .send(BackendCommand::SwitchWorkspace { workspace_id });
        cx.notify();
    }

    pub fn open_user_profile(&mut self, user_id: String, cx: &mut Context<Self>) {
        if user_id.is_empty() {
            return;
        }
        self.right_pane = RightPane::Profile(user_id.clone());
        self.backend
            .send(BackendCommand::RefreshUserProfile { user_id });
        cx.notify();
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        self.workspace_menu_open = false;
        self.connection_id = None;
        self.connection_status = ConnectionStatus::Offline { queued: 0 };
        self.channels.clear();
        self.users.clear();
        self.active_channel_id.clear();
        self.right_pane = RightPane::None;
        self.center_stage = CenterStage::Channel;
        self.status_error = None;
        self.backend.send(BackendCommand::SignOut);
        cx.notify();
    }

    pub fn remove_workspace(&mut self, workspace_id: String, cx: &mut Context<Self>) {
        self.workspace_menu_open = false;
        self.backend
            .send(BackendCommand::RemoveWorkspace { workspace_id });
        cx.notify();
    }

    fn ensure_auth_screen(
        &mut self,
        can_dismiss: bool,
        cx: &mut Context<Self>,
    ) -> &mut AuthScreenState {
        let theme = self.theme;
        if self.auth_screen.is_none() {
            let screen = AuthScreenState::new(can_dismiss, cx);
            screen.sync_theme(theme, cx);
            for input in [
                &screen.app_token_input,
                &screen.user_token_input,
                &screen.bot_token_input,
            ] {
                cx.subscribe(input, |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
                    TextInputEvent::Submitted(_) => this.submit_quick_token_auth(cx),
                    TextInputEvent::Escape => this.close_auth_screen(cx),
                    TextInputEvent::Changed => cx.notify(),
                    _ => {}
                })
                .detach();
            }
            for input in [
                &screen.oauth_client_id_input,
                &screen.oauth_client_secret_input,
                &screen.oauth_app_token_input,
            ] {
                cx.subscribe(input, |this: &mut Self, _, ev: &TextInputEvent, cx| match ev {
                    TextInputEvent::Submitted(_) => this.submit_oauth_auth(cx),
                    TextInputEvent::Escape => this.close_auth_screen(cx),
                    TextInputEvent::Changed => cx.notify(),
                    _ => {}
                })
                .detach();
            }
            self.auth_screen = Some(screen);
        }
        let screen = self.auth_screen.as_mut().expect("auth screen initialized");
        screen.can_dismiss = can_dismiss;
        screen.sync_theme(theme, cx);
        screen
    }

    pub fn open_auth_screen(&mut self, can_dismiss: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace_menu_open = false;
        self.profile_menu_open = false;
        let screen = self.ensure_auth_screen(can_dismiss, cx);
        screen.status = AuthStatus::Idle;
        let fh = screen.app_token_input.read(cx).focus_handle(cx);
        self.auth_screen_open = true;
        window.focus(&fh);
        cx.notify();
    }

    pub fn close_auth_screen(&mut self, cx: &mut Context<Self>) {
        if !self.auth_screen.as_ref().is_some_and(|s| s.can_dismiss) {
            return;
        }
        if let Some(screen) = &mut self.auth_screen {
            screen.clear_inputs(cx);
        }
        self.auth_screen = None;
        self.auth_screen_open = false;
        cx.notify();
    }

    fn submit_quick_token_auth(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = &mut self.auth_screen else {
            return;
        };
        let sub = screen.quick_token_values(cx);
        if let Err(err) = sub.validate() {
            screen.status = AuthStatus::Error(err);
            cx.notify();
            return;
        }
        let (api_token, secondary_api_token, is_bot) = match (sub.user_token, sub.bot_token) {
            (Some(user_tok), bot_opt) => (user_tok, bot_opt, false),
            (None, Some(bot_tok)) => (bot_tok, None, true),
            (None, None) => return,
        };
        let account = WorkspaceAccount {
            team_id: String::new(),
            team_name: String::new(),
            domain: String::new(),
            default_mode: if is_bot {
                SlackTokenMode::Bot
            } else {
                SlackTokenMode::User
            },
            user_id: None,
            accent_hex: 0,
        };
        screen.status = AuthStatus::Verifying;
        self.backend.send(BackendCommand::AddWorkspace {
            account,
            app_token: sub.app_token,
            api_token,
            secondary_api_token,
        });
        cx.notify();
    }

    fn submit_oauth_auth(&mut self, cx: &mut Context<Self>) {
        let Some(screen) = &mut self.auth_screen else {
            return;
        };
        let sub = screen.oauth_values(cx);
        if let Err(err) = sub.validate() {
            screen.status = AuthStatus::Error(err);
            cx.notify();
            return;
        }
        screen.status = AuthStatus::WaitingForBrowser;
        self.backend.send(BackendCommand::StartOAuth {
            client_id: sub.client_id,
            client_secret: sub.client_secret,
            app_token: sub.app_token,
        });
        cx.notify();
    }

    // ── Drafts ─────────────────────────────────────────────────────────────────

    fn on_composer_draft_changed(&mut self, cx: &mut Context<Self>) {
        let ch_id = self.active_channel_id.clone();
        if ch_id.is_empty() {
            return;
        }
        let text = self.composer_input.read(cx).value().to_string();
        if text.trim().is_empty() {
            self.drafts.remove(&ch_id);
        } else {
            self.drafts.insert(
                ch_id.clone(),
                DraftEntry {
                    workspace_id: self.active_workspace_id.clone(),
                    channel_id: ch_id,
                    text,
                    updated_at: chrono::Utc::now().timestamp(),
                },
            );
        }
    }

    fn save_active_channel_draft(&mut self, cx: &mut Context<Self>) {
        let ch_id = self.active_channel_id.clone();
        if ch_id.is_empty() {
            return;
        }
        let text = self.composer_input.read(cx).value().to_string();
        let workspace_id = self.active_workspace_id.clone();
        if text.trim().is_empty() {
            self.drafts.remove(&ch_id);
        } else {
            self.drafts.insert(
                ch_id.clone(),
                DraftEntry {
                    workspace_id: workspace_id.clone(),
                    channel_id: ch_id.clone(),
                    text: text.clone(),
                    updated_at: chrono::Utc::now().timestamp(),
                },
            );
        }
        self.backend.send(BackendCommand::SaveDraft {
            workspace_id,
            channel_id: ch_id,
            text,
        });
    }

    fn clear_active_channel_draft(&mut self) {
        let ch_id = self.active_channel_id.clone();
        if ch_id.is_empty() {
            return;
        }
        self.drafts.remove(&ch_id);
        self.backend.send(BackendCommand::SaveDraft {
            workspace_id: self.active_workspace_id.clone(),
            channel_id: ch_id,
            text: String::new(),
        });
    }

    fn restore_draft_for_active_channel(&mut self, cx: &mut Context<Self>) {
        let current_val = self.composer_input.read(cx).value().to_string();
        let saved = self
            .drafts
            .get(&self.active_channel_id)
            .map(|d| d.text.clone())
            .unwrap_or_default();
        if current_val != saved {
            self.composer_input.update(cx, |inp, cx| {
                if saved.is_empty() {
                    inp.clear(cx);
                } else {
                    inp.set_value(saved, cx);
                }
            });
        }
    }

    // ── Channel Navigation ─────────────────────────────────────────────────────

    pub fn select_channel(&mut self, channel_id: String, cx: &mut Context<Self>) {
        self.center_stage = CenterStage::Channel;
        if self.active_nav == NavTab::Activity {
            self.active_nav = NavTab::Home;
        }
        let prev_channel = self.active_channel_id.clone();
        if self.active_channel_id != channel_id {
            self.unread_marker_ts.remove(&prev_channel);
            self.save_active_channel_draft(cx);
            self.active_channel_id = channel_id.clone();
            self.nav_history.truncate(self.nav_cursor + 1);
            self.nav_history.push(channel_id.clone());
            if self.nav_history.len() > MAX_NAV_HISTORY {
                let excess = self.nav_history.len() - MAX_NAV_HISTORY;
                self.nav_history.drain(..excess);
            }
            self.nav_cursor = self.nav_history.len().saturating_sub(1);
            if matches!(self.right_pane, RightPane::Thread(_)) {
                self.right_pane = RightPane::None;
                self.thread_reply_broadcast = false;
            }
            self.selected_message = None;
            self.schedule_popover_open = false;
            self.channel_details_open = false;
            self.loading_older_channel = None;
            self.pending_scroll_anchor_msg_id = None;
            self.scroll_to_anchor_msg_id = None;
        }
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            if ch.unread_count > 0 {
                let marker = ch.last_read_ts.clone().or_else(|| {
                    let unread_n = ch.unread_count as usize;
                    let idx = ch.messages.len().saturating_sub(unread_n + 1);
                    if ch.messages.len() > unread_n {
                        ch.messages.get(idx).map(|m| m.id.clone())
                    } else {
                        Some("0".to_string())
                    }
                });
                if let Some(ts) = marker {
                    self.unread_marker_ts.insert(channel_id.clone(), ts);
                }
            }
            ch.unread_count = 0;
            self.active_workspace_id = ch.workspace_id.clone();
        }
        self.backend
            .send(BackendCommand::SelectChannel { channel_id });
        self.sync_composer_placeholder(cx);
        self.restore_draft_for_active_channel(cx);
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
            self.save_active_channel_draft(cx);
            self.center_stage = CenterStage::Channel;
            self.active_channel_id = cid.clone();
            if matches!(self.right_pane, RightPane::Thread(_)) {
                self.right_pane = RightPane::None;
                self.thread_reply_broadcast = false;
            }
            if let Some(ch) = self.channels.iter_mut().find(|c| c.id == cid) {
                ch.unread_count = 0;
                self.active_workspace_id = ch.workspace_id.clone();
            }
            self.backend
                .send(BackendCommand::SelectChannel { channel_id: cid });
            self.sync_composer_placeholder(cx);
            self.restore_draft_for_active_channel(cx);
            self.feed_scroll.scroll_to_bottom();
            cx.notify();
        }
    }

    pub fn open_activity_stage(&mut self, cx: &mut Context<Self>) {
        self.active_nav = NavTab::Activity;
        self.center_stage = CenterStage::Activity;
        self.mark_all_activity_read();
        cx.notify();
    }

    pub fn open_threads_stage(&mut self, cx: &mut Context<Self>) {
        self.center_stage = CenterStage::Threads;
        cx.notify();
    }

    pub fn open_drafts_stage(&mut self, cx: &mut Context<Self>) {
        self.save_active_channel_draft(cx);
        self.center_stage = CenterStage::Drafts;
        self.backend
            .send(BackendCommand::LoadScheduledMessages { channel_id: None });
        cx.notify();
    }

    pub fn switch_token_mode(&mut self, mode: SlackTokenMode, cx: &mut Context<Self>) {
        self.profile_menu_open = false;
        self.connection_id = None;
        self.connection_status = ConnectionStatus::Reconnecting;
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
                ChannelKind::Dm if ch.is_self_dm(&self.current_user_id) => {
                    "Jot something down".into()
                }
                ChannelKind::Dm => format!("Message {}", ch.name),
            },
            None => "Message...".into(),
        };
        self.composer_input.update(cx, |inp, cx| {
            inp.set_placeholder(placeholder, cx);
        });
    }

    // ── Server Search ──────────────────────────────────────────────────────────

    pub fn open_search_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.right_pane = RightPane::Search;
        let fh = self.search_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn submit_server_search(&mut self, query: String, page: u32, cx: &mut Context<Self>) {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.right_pane = RightPane::Search;
        if page <= 1 || trimmed != self.search_query {
            self.search_hits.clear();
            self.search_total = 0;
        }
        self.search_query = trimmed.clone();
        self.search_page = page.max(1);
        self.search_loading = true;
        self.search_error = None;
        self.backend.send(BackendCommand::SearchMessages {
            query: trimmed,
            count: 20,
            page: page.max(1),
        });
        cx.notify();
    }

    // ── Autocomplete (Unified @mention / #channel / :emoji) ────────────────────

    pub fn active_composer_autocomplete(&self, cx: &gpui::App) -> Option<AutocompletePopup> {
        if self.composer_ac_dismissed {
            return None;
        }
        let val = self.composer_input.read(cx).value();
        detect_autocomplete(
            val,
            &self.users,
            &self.channels,
            &self.custom_emojis,
            self.emoji_skin_tone,
        )
    }

    pub fn active_thread_autocomplete(&self, cx: &gpui::App) -> Option<AutocompletePopup> {
        if self.thread_ac_dismissed {
            return None;
        }
        let val = self.thread_input.read(cx).value();
        detect_autocomplete(
            val,
            &self.users,
            &self.channels,
            &self.custom_emojis,
            self.emoji_skin_tone,
        )
    }

    fn sync_composer_autocomplete(&mut self, cx: &mut Context<Self>) {
        let popup = self.active_composer_autocomplete(cx);
        if let Some(p) = &popup {
            self.composer_ac.clamp(p.items.len());
        } else {
            self.composer_ac.reset();
        }
        let is_open = popup.is_some();
        self.composer_input
            .update(cx, |inp, _| inp.set_autocomplete_open(is_open));
    }

    fn sync_thread_autocomplete(&mut self, cx: &mut Context<Self>) {
        let popup = self.active_thread_autocomplete(cx);
        if let Some(p) = &popup {
            self.thread_ac.clamp(p.items.len());
        } else {
            self.thread_ac.reset();
        }
        let is_open = popup.is_some();
        self.thread_input
            .update(cx, |inp, _| inp.set_autocomplete_open(is_open));
    }

    pub fn accept_composer_autocomplete(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.active_composer_autocomplete(cx) else {
            return;
        };
        if let Some((replace_from, replacement)) = self.composer_ac.selected_replacement(&popup) {
            self.apply_composer_autocomplete(replace_from, replacement, cx);
        }
    }

    pub fn apply_composer_autocomplete(
        &mut self,
        replace_from: usize,
        replacement: String,
        cx: &mut Context<Self>,
    ) {
        self.composer_input.update(cx, |inp, cx| {
            inp.replace_tail_from(replace_from, &replacement, cx);
        });
        self.composer_ac.reset();
        self.sync_composer_autocomplete(cx);
        cx.notify();
    }

    pub fn accept_thread_autocomplete(&mut self, cx: &mut Context<Self>) {
        let Some(popup) = self.active_thread_autocomplete(cx) else {
            return;
        };
        if let Some((replace_from, replacement)) = self.thread_ac.selected_replacement(&popup) {
            self.apply_thread_autocomplete(replace_from, replacement, cx);
        }
    }

    pub fn apply_thread_autocomplete(
        &mut self,
        replace_from: usize,
        replacement: String,
        cx: &mut Context<Self>,
    ) {
        self.thread_input.update(cx, |inp, cx| {
            inp.replace_tail_from(replace_from, &replacement, cx);
        });
        self.thread_ac.reset();
        self.sync_thread_autocomplete(cx);
        cx.notify();
    }

    // ── File Upload & Clipboard Image Paste (off GPUI thread) ──────────────────

    pub fn trigger_file_upload_picker(
        &mut self,
        thread_ts: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let channel_id = self.active_channel_id.clone();
        if channel_id.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let picked = cx
                .background_executor()
                .spawn(async move {
                    let path = pick_file_dialog()?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "upload.bin".to_string());
                    let meta = std::fs::metadata(&path).ok()?;
                    if meta.len() as usize > MAX_UPLOAD_BYTES {
                        return Some(Err(format!(
                            "{filename} exceeds the 25 MB upload limit."
                        )));
                    }
                    match std::fs::read(&path) {
                        Ok(bytes) => Some(Ok((filename, bytes))),
                        Err(e) => Some(Err(format!("Could not read {filename}: {e}"))),
                    }
                })
                .await;

            if let Some(res) = picked {
                let _ = this.update(cx, |app, cx| match res {
                    Ok((filename, bytes)) => {
                        app.set_notice(format!("Uploading {filename}…"), cx);
                        app.backend.send(BackendCommand::UploadFile {
                            channel_id,
                            filename,
                            bytes,
                            thread_ts,
                            initial_comment: None,
                        });
                    }
                    Err(err) => {
                        app.status_error = Some(err);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn paste_clipboard_image(&mut self, thread_ts: Option<String>, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if channel_id.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let png = cx
                .background_executor()
                .spawn(async move { read_clipboard_png() })
                .await;
            if let Some((filename, bytes)) = png {
                let _ = this.update(cx, |app, cx| {
                    app.set_notice(format!("Uploading clipboard image {filename}…"), cx);
                    app.backend.send(BackendCommand::UploadFile {
                        channel_id,
                        filename,
                        bytes,
                        thread_ts,
                        initial_comment: None,
                    });
                });
            }
        })
        .detach();
    }

    // ── Schedule Send ──────────────────────────────────────────────────────────

    pub fn schedule_active_composer_message(&mut self, post_at: i64, cx: &mut Context<Self>) {
        let text = self.composer_input.read(cx).value().trim().to_string();
        let channel_id = self.active_channel_id.clone();
        self.schedule_popover_open = false;
        if text.is_empty() || channel_id.is_empty() {
            cx.notify();
            return;
        }
        self.composer_input.update(cx, |inp, cx| inp.clear(cx));
        self.clear_active_channel_draft();
        self.backend.send(BackendCommand::ScheduleMessage {
            channel_id,
            text,
            post_at,
            thread_ts: None,
        });
        self.set_notice("Message scheduled", cx);
    }

    // ── Channel Details Modal ──────────────────────────────────────────────────

    pub fn open_channel_details(&mut self, tab: ChannelDetailsTab, cx: &mut Context<Self>) {
        let ch_id = self.active_channel_id.clone();
        if ch_id.is_empty() {
            return;
        }
        self.channel_details_open = true;
        self.channel_details_tab = tab;
        self.editing_channel_topic = false;
        self.loading_channel_members = true;
        self.loading_channel_pins = true;
        self.backend.send(BackendCommand::LoadChannelMembers {
            channel_id: ch_id.clone(),
        });
        self.backend
            .send(BackendCommand::LoadPins { channel_id: ch_id });
        cx.notify();
    }

    pub fn save_channel_topic(&mut self, topic: String, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        if channel_id.is_empty() {
            return;
        }
        let trimmed = topic.trim().to_string();
        self.editing_channel_topic = false;
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.topic = trimmed.clone();
        }
        self.backend.send(BackendCommand::SetChannelTopic {
            channel_id,
            topic: trimmed,
            purpose: None,
        });
        cx.notify();
    }

    // ── Status & Group DM Modals ───────────────────────────────────────────────

    pub fn open_status_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.current_user_profile().into_owned();
        self.profile_menu_open = false;
        self.status_modal = StatusModalState::from_profile(&me);
        self.status_input
            .update(cx, |inp, cx| inp.set_value(me.status_text, cx));
        self.status_modal_open = true;
        let fh = self.status_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    pub fn save_user_status(
        &mut self,
        status_text: String,
        status_emoji: String,
        status_expiration: i64,
        cx: &mut Context<Self>,
    ) {
        self.status_modal_open = false;
        if let Some(u) = self.users.get_mut(&self.current_user_id) {
            u.status_text = status_text.clone();
            u.status_emoji = status_emoji.clone();
        }
        self.backend.send(BackendCommand::SetStatus {
            status_text,
            status_emoji,
            status_expiration,
        });
        cx.notify();
    }

    pub fn toggle_notifications_muted(&mut self, cx: &mut Context<Self>) {
        self.notifications_muted = !self.notifications_muted;
        let muted = self.notifications_muted;
        self.backend
            .send(BackendCommand::SetNotificationsMuted { muted });
        self.set_notice(
            if muted {
                "Notifications muted"
            } else {
                "Notifications unmuted"
            },
            cx,
        );
    }

    pub fn open_group_dm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.group_dm_modal.clear();
        self.group_dm_search_input
            .update(cx, |inp, cx| inp.clear(cx));
        self.group_dm_modal_open = true;
        let fh = self.group_dm_search_input.read(cx).focus_handle(cx);
        window.focus(&fh);
        cx.notify();
    }

    // ── Context Menu & Message Copy ────────────────────────────────────────────

    pub fn open_message_context_menu(
        &mut self,
        channel_id: String,
        message_id: String,
        text: String,
        is_own: bool,
        cx: &mut Context<Self>,
    ) {
        let is_pinned = self
            .channel_pins
            .get(&channel_id)
            .is_some_and(|pins| pins.iter().any(|p| p.message_id == message_id));
        self.context_menu = Some(MessageContextMenuState {
            channel_id,
            message_id,
            text,
            is_own,
            is_pinned,
        });
        cx.notify();
    }

    fn handle_context_menu_action(
        &mut self,
        state: MessageContextMenuState,
        action: MessageContextAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            MessageContextAction::CopyText => {
                cx.write_to_clipboard(ClipboardItem::new_string(state.text));
                self.set_notice("Message text copied", cx);
            }
            MessageContextAction::CopyPermalink => {
                self.backend.send(BackendCommand::GetPermalink {
                    channel_id: state.channel_id,
                    message_id: state.message_id,
                });
            }
            MessageContextAction::PinToggle => {
                if state.is_pinned {
                    self.backend.send(BackendCommand::UnpinMessage {
                        channel_id: state.channel_id,
                        message_id: state.message_id,
                    });
                    self.set_notice("Unpinned from channel", cx);
                } else {
                    self.backend.send(BackendCommand::PinMessage {
                        channel_id: state.channel_id,
                        message_id: state.message_id,
                    });
                    self.set_notice("Pinned to channel", cx);
                }
            }
            MessageContextAction::ReplyInThread => {
                if state.channel_id != self.active_channel_id {
                    self.select_channel(state.channel_id, cx);
                }
                self.open_thread(state.message_id, cx);
            }
            MessageContextAction::AddReaction => {
                self.open_emoji_picker(
                    EmojiPickerTarget::Reaction {
                        channel_id: state.channel_id,
                        message_id: state.message_id,
                    },
                    window,
                    cx,
                );
            }
            MessageContextAction::Edit => {
                self.start_editing_message(state.message_id, state.text, window, cx);
            }
            MessageContextAction::Delete => {
                self.delete_message(state.message_id, cx);
            }
        }
    }

    // ── Quick Switcher, Star, Canvas, Sending ──────────────────────────────────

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
        if channel_id.is_empty() {
            return;
        }
        self.unread_marker_ts.remove(&channel_id);
        let optimistic = self.make_optimistic_message(&channel_id, &text, None);
        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.messages.push(optimistic);
        }
        self.clear_active_channel_draft();
        self.composer_ac.reset();
        self.composer_input
            .update(cx, |inp, _| inp.set_autocomplete_open(false));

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
        let reply_broadcast = self.thread_reply_broadcast;
        self.thread_reply_broadcast = false;
        let optimistic =
            self.make_optimistic_message(&channel_id, &text, Some(parent_id.clone()));

        if let Some(ch) = self.channels.iter_mut().find(|c| c.id == channel_id) {
            ch.threads
                .entry(parent_id.clone())
                .or_default()
                .push(optimistic);
        }
        self.thread_ac.reset();
        self.thread_input
            .update(cx, |inp, _| inp.set_autocomplete_open(false));

        self.backend.send(BackendCommand::SendMessage {
            channel_id,
            text,
            parent_id: Some(parent_id),
            reply_broadcast,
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
            is_system: false,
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
        if channel_id.is_empty()
            || self.loading_older_channel.as_deref() == Some(channel_id.as_str())
        {
            return;
        }
        self.loading_older_channel = Some(channel_id.clone());
        self.pending_scroll_anchor_msg_id = self
            .active_channel()
            .and_then(|c| c.messages.first().map(|m| m.id.clone()));
        self.backend
            .send(BackendCommand::LoadOlderMessages { channel_id });
        cx.notify();
    }

    pub fn maybe_auto_load_older(&mut self, cx: &mut Context<Self>) {
        if self.bench_scroll_active {
            return;
        }
        let Some(ch) = self.active_channel() else {
            return;
        };
        if !ch.has_more_history || self.loading_older_channel.is_some() {
            return;
        }
        let offset_y = self.feed_scroll.offset().y;
        let max_h = self.feed_scroll.max_offset().height;
        if max_h > px(160.0) && offset_y > px(-120.0) {
            self.load_older_messages(cx);
        }
    }

    pub fn join_active_channel(&mut self, cx: &mut Context<Self>) {
        let channel_id = self.active_channel_id.clone();
        self.backend
            .send(BackendCommand::JoinChannel { channel_id });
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
        self.thread_reply_broadcast = false;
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

    fn selected_message_text(&self) -> Option<String> {
        let (cid, mid) = self.selected_message.as_ref()?;
        let ch = self.channels.iter().find(|c| &c.id == cid)?;
        ch.messages
            .iter()
            .chain(ch.threads.values().flatten())
            .find(|m| &m.id == mid)
            .map(|m| m.text.clone())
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
                "f" => {
                    self.open_search_pane(window, cx);
                    cx.stop_propagation();
                }
                "c" => {
                    if let Some(text) = self.selected_message_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        self.set_notice("Message copied to clipboard", cx);
                        cx.stop_propagation();
                    }
                }
                "[" => {
                    self.navigate_back(cx);
                    cx.stop_propagation();
                }
                "]" => {
                    self.navigate_forward(cx);
                    cx.stop_propagation();
                }
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                    if let Ok(n) = key.parse::<usize>()
                        && let Some(ws) = self.workspaces.get(n - 1)
                    {
                        let wid = ws.id.clone();
                        self.select_workspace(wid, cx);
                        cx.stop_propagation();
                    }
                }
                _ => {}
            }
        } else if key == "escape" {
            if self.lightbox_media.is_some() {
                self.lightbox_media = None;
            } else if self.context_menu.is_some() {
                self.context_menu = None;
            } else if self.schedule_popover_open {
                self.schedule_popover_open = false;
            } else if self.channel_details_open {
                self.channel_details_open = false;
                self.editing_channel_topic = false;
            } else if self.status_modal_open {
                self.status_modal_open = false;
            } else if self.group_dm_modal_open {
                self.group_dm_modal_open = false;
                self.group_dm_modal.clear();
            } else if self.auth_screen_open
                && self.auth_screen.as_ref().is_some_and(|s| s.can_dismiss)
            {
                self.close_auth_screen(cx);
            }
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
            self.selected_message = None;
            cx.notify();
        }
    }

    // ── Overlay & Center Stage Render Helpers ──────────────────────────────────

    fn render_center_stage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match self.center_stage {
            CenterStage::Channel => self.render_message_stage(window, cx).into_any_element(),
            CenterStage::Activity => {
                let weak = cx.weak_entity();
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(render_activity_view(
                        self.theme,
                        &self.activity_items,
                        move |channel_id, _message_id, parent_id, _window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.select_channel(channel_id, cx);
                                if let Some(pid) = parent_id {
                                    this.open_thread(pid, cx);
                                }
                            });
                        },
                    ))
                    .into_any_element()
            }
            CenterStage::Threads => {
                let weak = cx.weak_entity();
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(render_threads_view(
                        self.theme,
                        &self.channels,
                        move |channel_id, parent_id, _window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.select_channel(channel_id, cx);
                                this.open_thread(parent_id, cx);
                            });
                        },
                    ))
                    .into_any_element()
            }
            CenterStage::Drafts => {
                let weak_open = cx.weak_entity();
                let weak_cancel = cx.weak_entity();
                let mut drafts: Vec<DraftEntry> = self.drafts.values().cloned().collect();
                drafts.sort_by_key(|d| std::cmp::Reverse(d.updated_at));
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(render_drafts_and_scheduled_view(
                        self.theme,
                        &drafts,
                        &self.scheduled_messages,
                        &self.channels,
                        move |channel_id, _window, cx| {
                            let _ = weak_open.update(cx, |this, cx| {
                                this.select_channel(channel_id, cx);
                            });
                        },
                        move |channel_id, scheduled_message_id, _window, cx| {
                            let _ = weak_cancel.update(cx, |this, cx| {
                                this.scheduled_messages
                                    .retain(|m| m.id != scheduled_message_id);
                                this.backend.send(BackendCommand::DeleteScheduledMessage {
                                    channel_id,
                                    scheduled_message_id,
                                });
                                this.set_notice("Scheduled message cancelled", cx);
                            });
                        },
                    ))
                    .into_any_element()
            }
        }
    }

    fn render_auth_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let screen = self.auth_screen.as_ref()?;
        let quick_values = screen.quick_token_values(cx);
        let callbacks = AuthScreenCallbacks {
            on_select_quick_tab: Box::new(cx.listener(|this, _, window, cx| {
                if let Some(screen) = &mut this.auth_screen {
                    screen.active_tab = AuthTab::QuickToken;
                    let fh = screen.app_token_input.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    cx.notify();
                }
            })),
            on_select_oauth_tab: Box::new(cx.listener(|this, _, window, cx| {
                if let Some(screen) = &mut this.auth_screen {
                    screen.active_tab = AuthTab::OAuth;
                    let fh = screen.oauth_client_id_input.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    cx.notify();
                }
            })),
            on_copy_manifest: Box::new(cx.listener(|this, _, _, cx| {
                copy_manifest_to_clipboard(cx);
                if let Some(screen) = &mut this.auth_screen {
                    screen.manifest_copied = true;
                }
                cx.notify();
            })),
            on_paste_clipboard: Box::new(cx.listener(|this, _, _, cx| {
                if let Some(screen) = &mut this.auth_screen {
                    let n = screen.autofill_from_clipboard(cx);
                    screen.status = if n > 0 {
                        AuthStatus::Success(format!(
                            "Filled {n} Slack token{} from clipboard.",
                            if n == 1 { "" } else { "s" }
                        ))
                    } else {
                        AuthStatus::Error(
                            "No `xapp-`, `xoxp-`, or `xoxb-` token found on clipboard.".into(),
                        )
                    };
                }
                cx.notify();
            })),
            on_submit_tokens: Box::new(cx.listener(|this, _, _, cx| {
                this.submit_quick_token_auth(cx);
            })),
            on_start_oauth: Box::new(cx.listener(|this, _, _, cx| {
                this.submit_oauth_auth(cx);
            })),
            on_dismiss: screen.can_dismiss.then(|| {
                Box::new(cx.listener(|this, _, _, cx| {
                    this.close_auth_screen(cx);
                })) as AuthClickCallback
            }),
        };
        Some(render_auth_screen(screen, self.theme, &quick_values, callbacks).into_any_element())
    }

    fn render_channel_details_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let ch = self.active_channel()?;
        let members = self
            .channel_members
            .get(&ch.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let pins = self
            .channel_pins
            .get(&ch.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let all_users: Vec<UserProfile> = self.users.values().cloned().collect();

        let weak_tab = cx.weak_entity();
        let weak_edit = cx.weak_entity();
        let weak_cancel = cx.weak_entity();
        let weak_save = cx.weak_entity();
        let weak_leave = cx.weak_entity();
        let weak_invite = cx.weak_entity();
        let weak_unpin = cx.weak_entity();
        let weak_close = cx.weak_entity();

        let state = ChannelDetailsState {
            channel: ch,
            purpose: &ch.topic,
            active_tab: self.channel_details_tab,
            members,
            all_users: &all_users,
            pins,
            topic_input: Some(self.topic_input.clone()),
            editing_topic: self.editing_channel_topic,
            loading_members: self.loading_channel_members,
            loading_pins: self.loading_channel_pins,
        };

        let callbacks = ChannelDetailsCallbacks {
            on_select_tab: Rc::new(move |tab, _, cx| {
                let _ = weak_tab.update(cx, |this, cx| {
                    this.channel_details_tab = tab;
                    cx.notify();
                });
            }),
            on_start_edit_topic: Rc::new(move |window, cx| {
                let _ = weak_edit.update(cx, |this, cx| {
                    let current = this
                        .active_channel()
                        .map(|c| c.topic.clone())
                        .unwrap_or_default();
                    this.topic_input
                        .update(cx, |inp, cx| inp.set_value(current, cx));
                    this.editing_channel_topic = true;
                    let fh = this.topic_input.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    cx.notify();
                });
            }),
            on_cancel_edit_topic: Rc::new(move |_, cx| {
                let _ = weak_cancel.update(cx, |this, cx| {
                    this.editing_channel_topic = false;
                    cx.notify();
                });
            }),
            on_save_topic: Rc::new(move |topic, _, cx| {
                let _ = weak_save.update(cx, |this, cx| {
                    this.save_channel_topic(topic, cx);
                });
            }),
            on_leave_channel: Rc::new(move |channel_id, _, cx| {
                let _ = weak_leave.update(cx, |this, cx| {
                    this.channel_details_open = false;
                    this.backend
                        .send(BackendCommand::LeaveChannel { channel_id });
                    cx.notify();
                });
            }),
            on_invite_user: Rc::new(move |channel_id, user_id, _, cx| {
                let _ = weak_invite.update(cx, |this, cx| {
                    this.backend.send(BackendCommand::InviteToChannel {
                        channel_id,
                        user_ids: vec![user_id],
                    });
                    this.set_notice("Member invited to channel", cx);
                });
            }),
            on_unpin_message: Rc::new(move |channel_id, message_id, _, cx| {
                let _ = weak_unpin.update(cx, |this, cx| {
                    this.backend.send(BackendCommand::UnpinMessage {
                        channel_id,
                        message_id,
                    });
                    this.set_notice("Message unpinned", cx);
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = weak_close.update(cx, |this, cx| {
                    this.channel_details_open = false;
                    this.editing_channel_topic = false;
                    cx.notify();
                });
            }),
        };

        Some(render_channel_details_modal(self.theme, state, callbacks))
    }

    fn render_context_menu_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let state = self.context_menu.as_ref()?;
        let state_for_action = state.clone();
        let weak_act = cx.weak_entity();
        let weak_close = cx.weak_entity();
        Some(
            render_message_context_menu(
                state,
                self.theme,
                move |action, window, cx| {
                    let st = state_for_action.clone();
                    let _ = weak_act.update(cx, |this, cx| {
                        this.handle_context_menu_action(st, action, window, cx);
                    });
                },
                move |_, cx| {
                    let _ = weak_close.update(cx, |this, cx| {
                        this.context_menu = None;
                        cx.notify();
                    });
                },
            )
            .into_any_element(),
        )
    }

    fn render_lightbox_overlay(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let media = self.lightbox_media.as_ref()?;
        let weak = cx.weak_entity();
        Some(
            render_media_lightbox(media, self.theme, move |_, cx| {
                let _ = weak.update(cx, |this, cx| {
                    this.lightbox_media = None;
                    cx.notify();
                });
            })
            .into_any_element(),
        )
    }

    fn render_status_modal_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        render_status_modal(
            &self.status_modal,
            self.status_input.clone(),
            self.theme,
            move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| match event {
                    StatusModalEvent::SelectPreset {
                        glyph,
                        shortcode,
                        text,
                    } => {
                        this.status_modal.emoji_glyph = glyph;
                        this.status_modal.emoji_shortcode = shortcode;
                        this.status_input
                            .update(cx, |inp, cx| inp.set_value(text, cx));
                        cx.notify();
                    }
                    StatusModalEvent::SelectExpiration(exp) => {
                        this.status_modal.expiration = exp;
                        cx.notify();
                    }
                    StatusModalEvent::SetPresence { away } => {
                        this.status_modal.is_away = away;
                        if let Some(u) = this.users.get_mut(&this.current_user_id) {
                            u.online = !away;
                        }
                        this.backend.send(BackendCommand::SetPresence { away });
                        cx.notify();
                    }
                    StatusModalEvent::Save {
                        status_text,
                        status_emoji,
                        status_expiration,
                    } => {
                        this.save_user_status(status_text, status_emoji, status_expiration, cx);
                    }
                    StatusModalEvent::Clear => {
                        this.save_user_status(String::new(), String::new(), 0, cx);
                    }
                    StatusModalEvent::Close => {
                        this.status_modal_open = false;
                        cx.notify();
                    }
                });
            },
        )
    }

    fn render_group_dm_modal_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.group_dm_search_input.read(cx).value().to_string();
        let weak = cx.weak_entity();
        render_group_dm_modal(
            &self.group_dm_modal,
            &self.users,
            &self.current_user_id,
            &query,
            self.group_dm_search_input.clone(),
            self.theme,
            move |event, _, cx| {
                let _ = weak.update(cx, |this, cx| match event {
                    GroupDmModalEvent::ToggleUser(uid) => {
                        this.group_dm_modal.toggle_user(&uid);
                        cx.notify();
                    }
                    GroupDmModalEvent::Confirm { user_ids } => {
                        this.group_dm_modal_open = false;
                        this.group_dm_modal.clear();
                        if !user_ids.is_empty() {
                            this.backend.send(BackendCommand::OpenGroupDm { user_ids });
                        }
                        cx.notify();
                    }
                    GroupDmModalEvent::Close => {
                        this.group_dm_modal_open = false;
                        this.group_dm_modal.clear();
                        cx.notify();
                    }
                });
            },
        )
    }

    fn render_schedule_popover_overlay(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak_sched = cx.weak_entity();
        let weak_close = cx.weak_entity();
        div()
            .id("schedule-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.schedule_popover_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .absolute()
                    .right(if self.right_pane != RightPane::None {
                        px(self.right_pane_width + 28.0)
                    } else {
                        px(28.0)
                    })
                    .bottom(px(74.0))
                    .child(render_schedule_send_popover(
                        self.theme,
                        move |post_at, _, cx| {
                            let _ = weak_sched.update(cx, |this, cx| {
                                this.schedule_active_composer_message(post_at, cx);
                            });
                        },
                        move |_, cx| {
                            let _ = weak_close.update(cx, |this, cx| {
                                this.schedule_popover_open = false;
                                cx.notify();
                            });
                        },
                    )),
            )
    }

    fn render_splitter(
        &self,
        id: &'static str,
        kind: SplitterKind,
        base_border: Hsla,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let is_dragging = self
            .dragging_splitter
            .is_some_and(|drag| drag.kind == kind);
        let group_name = match kind {
            SplitterKind::Sidebar => "splitter-sidebar",
            SplitterKind::RightPane => "splitter-right",
        };

        div()
            .relative()
            .w(px(1.0))
            .h_full()
            .flex_none()
            .bg(if is_dragging {
                t.link_blue
            } else {
                base_border
            })
            .child(
                div()
                    .id(id)
                    .group(group_name)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(-3.0))
                    .w(px(7.0))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .flex()
                    .justify_center()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                            if ev.click_count >= 2 {
                                match kind {
                                    SplitterKind::Sidebar => {
                                        this.sidebar_width = DEFAULT_SIDEBAR_WIDTH;
                                    }
                                    SplitterKind::RightPane => {
                                        this.right_pane_width = DEFAULT_RIGHT_PANE_WIDTH;
                                    }
                                }
                                this.dragging_splitter = None;
                            } else {
                                let start_width = match kind {
                                    SplitterKind::Sidebar => this.sidebar_width,
                                    SplitterKind::RightPane => this.right_pane_width,
                                };
                                this.dragging_splitter = Some(SplitterDrag {
                                    kind,
                                    start_x: f32::from(ev.position.x),
                                    start_width,
                                });
                            }
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .w(px(3.0))
                            .h_full()
                            .bg(if is_dragging {
                                t.link_blue
                            } else {
                                rgba(0x00000000).into()
                            })
                            .group_hover(group_name, |s| s.bg(t.link_blue)),
                    ),
            )
    }

    fn handle_splitter_drag(
        &mut self,
        ev: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.dragging_splitter else {
            return;
        };
        if !ev.dragging() {
            self.dragging_splitter = None;
            cx.notify();
            return;
        }
        let win_w = f32::from(window.viewport_size().width);
        let dx = f32::from(ev.position.x) - drag.start_x;
        let rail_w = 70.0;
        let right_w = if self.right_pane != RightPane::None {
            self.right_pane_width
        } else {
            0.0
        };
        match drag.kind {
            SplitterKind::Sidebar => {
                let max_w = (win_w - rail_w - right_w - MIN_CENTER_STAGE_WIDTH)
                    .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
                let next = (drag.start_width + dx).clamp(MIN_SIDEBAR_WIDTH, max_w);
                if (next - self.sidebar_width).abs() >= 0.5 {
                    self.sidebar_width = next;
                    cx.notify();
                }
            }
            SplitterKind::RightPane => {
                let max_w = (win_w - rail_w - self.sidebar_width - MIN_CENTER_STAGE_WIDTH)
                    .clamp(MIN_RIGHT_PANE_WIDTH, MAX_RIGHT_PANE_WIDTH);
                let next = (drag.start_width - dx).clamp(MIN_RIGHT_PANE_WIDTH, max_w);
                if (next - self.right_pane_width).abs() >= 0.5 {
                    self.right_pane_width = next;
                    cx.notify();
                }
            }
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
        self.sync_window_focus(window.is_window_active());
        let t = self.theme;
        let center = self.render_center_stage(window, cx);

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_global_key))
            .on_mouse_move(cx.listener(Self::handle_splitter_drag))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_splitter.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .when(self.dragging_splitter.is_some(), |d| {
                d.cursor(CursorStyle::ResizeLeftRight)
            })
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(t.top_bar_bg)
            .text_color(t.text_primary)
            // Top bar (integrated macOS titlebar + search + ConnectionStatus pill)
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
                    // Rounded inner container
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
                            // Conversation sidebar
                            .child(self.render_sidebar(cx))
                            // Draggable Sidebar <-> Center Stage splitter (double-click to reset)
                            .child(self.render_splitter(
                                "sidebar-splitter",
                                SplitterKind::Sidebar,
                                t.sidebar_border,
                                cx,
                            ))
                            // Center stage (Channel feed / Activity / Threads / Drafts)
                            .child(center)
                            // Optional draggable Right Pane splitter + contextual pane
                            .when(self.right_pane != RightPane::None, |d| {
                                d.child(self.render_splitter(
                                    "right-pane-splitter",
                                    SplitterKind::RightPane,
                                    t.border_subtle,
                                    cx,
                                ))
                                .child(self.render_right_pane(cx))
                            }),
                    ),
            )
            // Live macOS-style in-app notification banner for incoming mentions & DMs
            .when_some(self.live_notification.clone(), |d, notif| {
                let target_ch = notif.channel_id.clone();
                let initials = notif
                    .actor_name
                    .split_whitespace()
                    .filter_map(|w| w.chars().next())
                    .take(2)
                    .collect::<String>()
                    .to_uppercase();
                let preview = notif
                    .preview_text
                    .replace(&format!("<@{}>", self.current_user_id), "@you")
                    .replace(":fire:", "🔥")
                    .replace(":rocket:", "🚀");
                d.child(
                    div()
                        .id("live-notification-banner")
                        .absolute()
                        .top(px(50.0))
                        .right(px(18.0))
                        .w(px(336.0))
                        .p_3()
                        .rounded(px(12.0))
                        .bg(rgba(0x161920F4))
                        .border_1()
                        .border_color(t.border)
                        .shadow_lg()
                        .flex()
                        .items_start()
                        .gap_2p5()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.live_notification = None;
                            this.select_channel(target_ch.clone(), cx);
                        }))
                        .child(
                            user_avatar(
                                &notif.actor_id,
                                if initials.is_empty() { "SL".into() } else { initials },
                                0x1264A3,
                                36.0,
                                8.0,
                                13.0,
                            )
                            .flex_none(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .truncate()
                                                .child(format!(
                                                    "{} in #{}",
                                                    notif.actor_name, notif.channel_name
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(t.text_muted)
                                                .child("now"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(t.text_primary)
                                        .truncate()
                                        .child(preview),
                                ),
                        ),
                )
            })
            // Subtle floating notice toast (clipboard copy, scheduled, upload)
            .when_some(self.status_notice.as_deref(), |d, notice| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(18.0))
                        .left(px(86.0))
                        .px_3p5()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(rgba(0x111418EE))
                        .border_1()
                        .border_color(t.border)
                        .shadow_lg()
                        .text_size(px(12.5))
                        .text_color(rgb(0xFFFFFF))
                        .child(notice.to_string()),
                )
            })
            // Popovers, modals & overlays
            .when(self.workspace_menu_open, |d| {
                d.child(self.render_workspace_popover(cx))
            })
            .when(self.profile_menu_open, |d| {
                d.child(self.render_profile_popover(cx))
            })
            .when(self.schedule_popover_open, |d| {
                d.child(self.render_schedule_popover_overlay(cx))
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
            .when(self.channel_details_open, |d| {
                d.when_some(self.render_channel_details_overlay(cx), |el, modal| {
                    el.child(modal)
                })
            })
            .when(self.status_modal_open, |d| {
                d.child(self.render_status_modal_overlay(cx))
            })
            .when(self.group_dm_modal_open, |d| {
                d.child(self.render_group_dm_modal_overlay(cx))
            })
            .when(self.context_menu.is_some(), |d| {
                d.when_some(self.render_context_menu_overlay(cx), |el, menu| {
                    el.child(menu)
                })
            })
            .when(self.lightbox_media.is_some(), |d| {
                d.when_some(self.render_lightbox_overlay(cx), |el, lb| el.child(lb))
            })
            .when(self.auth_screen_open, |d| {
                d.when_some(self.render_auth_overlay(cx), |el, auth| el.child(auth))
            })
    }
}
