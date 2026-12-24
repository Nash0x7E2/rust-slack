use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::theme::SlackTheme;
use chrono::{DateTime, Datelike, Days, Duration, Local, NaiveTime, TimeZone};
use fast_slack_core::{
    ActivityItem, ActivityKind, ChannelKind, DraftEntry, ScheduledMessage, SlackChannel,
    SlackMessage, reaction_emoji,
};
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, prelude::*, px, rgb};
use std::rc::Rc;

/// Detect whether an incoming [`SlackMessage`] should appear in the current user's
/// **Activity** feed (direct `<@UID>`, `<!here>`, `<!channel>`, `<!everyone>`, or a DM from another user).
#[allow(dead_code)]
pub fn detect_activity_item(
    msg: &SlackMessage,
    current_user_id: &str,
    channel_name: &str,
) -> Option<ActivityItem> {
    if current_user_id.is_empty() || msg.user_id == current_user_id || msg.pending {
        return None;
    }

    let direct_mention = msg.text.contains(&format!("<@{current_user_id}>"))
        || msg.text.contains(&format!("<@{current_user_id}|"));
    let broadcast_mention = msg.text.contains("<!here>")
        || msg.text.contains("<!here|")
        || msg.text.contains("<!channel>")
        || msg.text.contains("<!channel|")
        || msg.text.contains("<!everyone>")
        || msg.text.contains("<!everyone|");
    let is_dm = msg.channel_id.starts_with('D')
        || channel_name.starts_with("dm:")
        || channel_name.starts_with("mpdm-");

    let kind = if direct_mention || broadcast_mention {
        ActivityKind::Mention
    } else if is_dm {
        ActivityKind::DirectMessage
    } else {
        return None;
    };

    let kind_tag = match kind {
        ActivityKind::Mention => "mention",
        ActivityKind::DirectMessage => "dm",
        ActivityKind::Reaction => "reaction",
        ActivityKind::ThreadReply => "thread",
    };

    Some(ActivityItem {
        id: format!("{}:{}:{kind_tag}", msg.channel_id, msg.id),
        kind,
        channel_id: msg.channel_id.clone(),
        channel_name: channel_name.to_string(),
        message_id: msg.id.clone(),
        parent_id: msg.parent_id.clone(),
        actor_id: msg.user_id.clone(),
        actor_name: msg.author_name.clone(),
        preview_text: truncate_preview(&msg.text, 160),
        reaction: None,
        timestamp_iso: msg.timestamp_iso.clone(),
        display_time: msg.display_time.clone(),
        unread: true,
    })
}

/// Build an [`ActivityItem`] when another user reacts to one of the current user's messages.
#[allow(dead_code)]
pub fn detect_reaction_activity_item(
    msg: &SlackMessage,
    channel_name: &str,
    reactor_id: &str,
    reactor_name: &str,
    reaction: &str,
    current_user_id: &str,
) -> Option<ActivityItem> {
    if current_user_id.is_empty()
        || msg.user_id != current_user_id
        || reactor_id == current_user_id
    {
        return None;
    }
    Some(ActivityItem {
        id: format!("{}:{}:react:{reactor_id}:{reaction}", msg.channel_id, msg.id),
        kind: ActivityKind::Reaction,
        channel_id: msg.channel_id.clone(),
        channel_name: channel_name.to_string(),
        message_id: msg.id.clone(),
        parent_id: msg.parent_id.clone(),
        actor_id: reactor_id.to_string(),
        actor_name: reactor_name.to_string(),
        preview_text: truncate_preview(&msg.text, 140),
        reaction: Some(reaction.to_string()),
        timestamp_iso: msg.timestamp_iso.clone(),
        display_time: msg.display_time.clone(),
        unread: true,
    })
}

/// Summary of a channel thread for the global **Threads** stage view.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct GlobalThreadSummary {
    pub channel_id: String,
    pub channel_name: String,
    pub channel_kind: ChannelKind,
    pub parent_id: String,
    pub author_id: String,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: u32,
    pub text: String,
    pub display_time: String,
    pub sort_timestamp_iso: String,
    pub reply_count: u32,
    pub latest_reply_author: Option<String>,
    pub latest_reply_text: Option<String>,
}

/// Gather all messages with `reply_count > 0` across every channel, sorted newest-first.
#[allow(dead_code)]
pub fn collect_global_threads(channels: &[SlackChannel]) -> Vec<GlobalThreadSummary> {
    let mut threads = Vec::new();
    for ch in channels {
        for msg in &ch.messages {
            let loaded_replies = ch.threads.get(&msg.id);
            let reply_count = msg
                .reply_count
                .max(loaded_replies.map(|r| r.len() as u32).unwrap_or(0));
            if reply_count == 0 {
                continue;
            }
            let latest = loaded_replies.and_then(|r| r.last());
            let sort_timestamp_iso = latest
                .map(|r| r.timestamp_iso.clone())
                .unwrap_or_else(|| msg.timestamp_iso.clone());
            threads.push(GlobalThreadSummary {
                channel_id: ch.id.clone(),
                channel_name: ch.name.clone(),
                channel_kind: ch.kind,
                parent_id: msg.id.clone(),
                author_id: msg.user_id.clone(),
                author_name: msg.author_name.clone(),
                author_initials: msg.author_initials.clone(),
                author_color: msg.author_color,
                text: truncate_preview(&msg.text, 220),
                display_time: msg.display_time.clone(),
                sort_timestamp_iso,
                reply_count,
                latest_reply_author: latest.map(|r| r.author_name.clone()),
                latest_reply_text: latest.map(|r| truncate_preview(&r.text, 140)),
            });
        }
    }
    threads.sort_by(|a, b| b.sort_timestamp_iso.cmp(&a.sort_timestamp_iso));
    threads
}

/// One quick-schedule option rendered inside [`render_schedule_send_popover`].
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub detail: String,
    pub post_at: i64,
}

/// Compute the 4 standard Slack Schedule Send presets relative to `now`.
#[allow(dead_code)]
pub fn compute_schedule_presets(now: DateTime<Local>) -> Vec<SchedulePreset> {
    let in_30m = now + Duration::minutes(30);
    let in_1h = now + Duration::hours(1);

    let nine_am = NaiveTime::from_hms_opt(9, 0, 0).expect("valid 09:00:00");
    let tomorrow_date = now
        .date_naive()
        .checked_add_days(Days::new(1))
        .unwrap_or_else(|| now.date_naive());
    let tomorrow_9am = resolve_local_time(tomorrow_date, nine_am, now + Duration::hours(24));

    let days_from_monday = u64::from(now.weekday().num_days_from_monday());
    let days_until_next_monday = if days_from_monday == 0 {
        7
    } else {
        7 - days_from_monday
    };
    let next_monday_date = now
        .date_naive()
        .checked_add_days(Days::new(days_until_next_monday))
        .unwrap_or_else(|| now.date_naive());
    let next_monday_9am = resolve_local_time(
        next_monday_date,
        nine_am,
        now + Duration::days(days_until_next_monday as i64),
    );

    vec![
        SchedulePreset {
            id: "sched-30m",
            label: "In 30 minutes",
            detail: in_30m.format("%-I:%M %p").to_string(),
            post_at: in_30m.timestamp(),
        },
        SchedulePreset {
            id: "sched-1h",
            label: "In 1 hour",
            detail: in_1h.format("%-I:%M %p").to_string(),
            post_at: in_1h.timestamp(),
        },
        SchedulePreset {
            id: "sched-tomorrow",
            label: "Tomorrow 9:00 AM",
            detail: tomorrow_9am.format("%a, %b %-d · %-I:%M %p").to_string(),
            post_at: tomorrow_9am.timestamp(),
        },
        SchedulePreset {
            id: "sched-next-monday",
            label: "Next Monday 9:00 AM",
            detail: next_monday_9am.format("%a, %b %-d · %-I:%M %p").to_string(),
            post_at: next_monday_9am.timestamp(),
        },
    ]
}

fn resolve_local_time(
    date: chrono::NaiveDate,
    time: NaiveTime,
    fallback: DateTime<Local>,
) -> DateTime<Local> {
    let naive = date.and_time(time);
    Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())
        .unwrap_or(fallback)
}

fn format_scheduled_time(post_at: i64) -> String {
    DateTime::from_timestamp(post_at, 0)
        .map(|dt| {
            dt.with_timezone(&Local)
                .format("%a, %b %-d at %-I:%M %p")
                .to_string()
        })
        .unwrap_or_else(|| format!("Unix {post_at}"))
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    let compact = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = compact.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Render the **Activity** stage view (mentions, reactions, and DMs feed).
/// Clicking an item invokes `on_select_item(channel_id, message_id, parent_id, window, cx)`.
#[allow(dead_code)]
pub fn render_activity_view(
    theme: SlackTheme,
    items: &[ActivityItem],
    on_select_item: impl Fn(String, String, Option<String>, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let t = theme;
    let unread_count = items.iter().filter(|i| i.unread).count();
    let on_select = Rc::new(on_select_item);

    div()
        .size_full()
        .bg(t.canvas_bg)
        .flex()
        .flex_col()
        // Header (49px matching main channel header)
        .child(
            div()
                .h(px(49.0))
                .flex_none()
                .px_5()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(mono_icon("icons/bell.svg", 17.0, t.text_primary))
                        .child(
                            div()
                                .text_size(px(17.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child("Activity"),
                        )
                        .when(unread_count > 0, |d| {
                            d.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(999.0))
                                    .bg(t.mention_red)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(format!("{unread_count} new")),
                            )
                        }),
                ),
        )
        // Feed
        .child(
            div()
                .id("activity-view-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .flex()
                .flex_col()
                .gap_2p5()
                .when(items.is_empty(), |d| {
                    d.child(
                        div()
                            .py_12()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/bell.svg", 26.0, t.text_muted))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("You're all caught up"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .child("@mentions, reactions on your messages, and DMs will appear here."),
                            ),
                    )
                })
                .children(items.iter().enumerate().map(|(ix, item)| {
                    let cb = Rc::clone(&on_select);
                    let ch_id = item.channel_id.clone();
                    let msg_id = item.message_id.clone();
                    let parent_id = item.parent_id.clone();

                    let (badge_label, action_line) = match item.kind {
                        ActivityKind::Mention => (
                            "@".to_string(),
                            format!("{} mentioned you in #{}", item.actor_name, item.channel_name),
                        ),
                        ActivityKind::Reaction => {
                            let emoji = item
                                .reaction
                                .as_deref()
                                .map(reaction_emoji)
                                .unwrap_or_else(|| "✨".into());
                            (
                                emoji.clone(),
                                format!(
                                    "{} reacted {emoji} in #{}",
                                    item.actor_name, item.channel_name
                                ),
                            )
                        }
                        ActivityKind::ThreadReply => (
                            "↩".to_string(),
                            format!(
                                "{} replied to a thread in #{}",
                                item.actor_name, item.channel_name
                            ),
                        ),
                        ActivityKind::DirectMessage => (
                            "DM".to_string(),
                            format!("{} sent you a direct message", item.actor_name),
                        ),
                    };

                    div()
                        .id(SharedString::from(format!("activity-item-{ix}-{}", item.id)))
                        .p_3()
                        .rounded(px(8.0))
                        .bg(t.surface_bg)
                        .border_1()
                        .border_color(if item.unread {
                            t.link_blue
                        } else {
                            t.border_subtle
                        })
                        .flex()
                        .items_start()
                        .gap_3()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .on_click(move |_, window, cx| {
                            cb(ch_id.clone(), msg_id.clone(), parent_id.clone(), window, cx);
                        })
                        .child(
                            div()
                                .size(px(32.0))
                                .flex_none()
                                .rounded(px(8.0))
                                .bg(t.mention_pill_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.link_blue)
                                .child(badge_label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text_primary)
                                                .truncate()
                                                .child(action_line),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(11.5))
                                                .text_color(t.text_muted)
                                                .child(item.display_time.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .line_height(px(18.0))
                                        .text_color(t.text_secondary)
                                        .child(item.preview_text.clone()),
                                ),
                        )
                })),
        )
        .into_any_element()
}

/// Render the global **Threads** stage view showing every message with `reply_count > 0`
/// across all loaded channels. Clicking a thread invokes `on_open_thread(channel_id, parent_id)`.
#[allow(dead_code)]
pub fn render_threads_view(
    theme: SlackTheme,
    channels: &[SlackChannel],
    on_open_thread: impl Fn(String, String, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let t = theme;
    let threads = collect_global_threads(channels);
    let on_open = Rc::new(on_open_thread);

    div()
        .size_full()
        .bg(t.canvas_bg)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(49.0))
                .flex_none()
                .px_5()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .gap_2()
                .child(mono_icon("icons/reply.svg", 17.0, t.text_primary))
                .child(
                    div()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_primary)
                        .child("Threads"),
                )
                .when(!threads.is_empty(), |d| {
                    d.child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded(px(999.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border_subtle)
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child(format!("{}", threads.len())),
                    )
                }),
        )
        .child(
            div()
                .id("threads-view-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .flex()
                .flex_col()
                .gap_3()
                .when(threads.is_empty(), |d| {
                    d.child(
                        div()
                            .py_12()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/reply.svg", 26.0, t.text_muted))
                            .child(
                                div()
                                    .text_size(px(16.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("No active threads yet"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .child("Messages with thread replies across your channels will show up here."),
                            ),
                    )
                })
                .children(threads.into_iter().enumerate().map(|(ix, thread)| {
                    let cb = Rc::clone(&on_open);
                    let cid = thread.channel_id.clone();
                    let pid = thread.parent_id.clone();
                    let channel_label = match thread.channel_kind {
                        ChannelKind::Public => format!("#{}", thread.channel_name),
                        ChannelKind::Private => format!("🔒 {}", thread.channel_name),
                        ChannelKind::Dm => thread.channel_name.clone(),
                    };
                    let reply_label = if thread.reply_count == 1 {
                        "1 reply".to_string()
                    } else {
                        format!("{} replies", thread.reply_count)
                    };

                    div()
                        .id(SharedString::from(format!(
                            "global-thread-{ix}-{}",
                            thread.parent_id
                        )))
                        .p_3p5()
                        .rounded(px(8.0))
                        .bg(t.surface_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .flex_col()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover).border_color(t.border))
                        .on_click(move |_, window, cx| {
                            cb(cid.clone(), pid.clone(), window, cx);
                        })
                        // Channel + reply badge header
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_secondary)
                                        .child(channel_label),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(t.mention_pill_bg)
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.link_blue)
                                        .child(reply_label),
                                ),
                        )
                        // Parent message row
                        .child(
                            div()
                                .flex()
                                .items_start()
                                .gap_2p5()
                                .child(user_avatar(
                                    &thread.author_id,
                                    thread.author_initials,
                                    thread.author_color,
                                    32.0,
                                    6.0,
                                    12.0,
                                ))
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
                                                .items_baseline()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(13.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.text_primary)
                                                        .child(thread.author_name),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.5))
                                                        .text_color(t.text_muted)
                                                        .child(thread.display_time),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .line_height(px(19.0))
                                                .text_color(t.text_secondary)
                                                .child(thread.text),
                                        ),
                                ),
                        )
                        // Latest reply preview when thread replies are already cached
                        .when_some(
                            thread
                                .latest_reply_author
                                .zip(thread.latest_reply_text),
                            |d, (author, body)| {
                                d.child(
                                    div()
                                        .pl_3()
                                        .border_l_2()
                                        .border_color(t.link_blue)
                                        .text_size(px(12.5))
                                        .text_color(t.text_muted)
                                        .child(format!("Latest · {author}: {body}")),
                                )
                            },
                        )
                })),
        )
        .into_any_element()
}

/// Render the **Drafts & Scheduled** stage view showing persisted channel drafts
/// and upcoming Slack scheduled messages with a **Cancel** button.
#[allow(dead_code)]
pub fn render_drafts_and_scheduled_view(
    theme: SlackTheme,
    drafts: &[DraftEntry],
    scheduled: &[ScheduledMessage],
    channels: &[SlackChannel],
    on_open_draft: impl Fn(String, &mut Window, &mut App) + 'static,
    on_cancel_scheduled: impl Fn(String, String, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let t = theme;
    let non_empty_drafts: Vec<&DraftEntry> = drafts
        .iter()
        .filter(|d| !d.text.trim().is_empty())
        .collect();
    let on_open = Rc::new(on_open_draft);
    let on_cancel = Rc::new(on_cancel_scheduled);

    let channel_label = |channel_id: &str| -> String {
        channels
            .iter()
            .find(|c| c.id == channel_id)
            .map(|c| match c.kind {
                ChannelKind::Public => format!("#{}", c.name),
                ChannelKind::Private => format!("🔒 {}", c.name),
                ChannelKind::Dm => c.name.clone(),
            })
            .unwrap_or_else(|| format!("#{channel_id}"))
    };

    div()
        .size_full()
        .bg(t.canvas_bg)
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(49.0))
                .flex_none()
                .px_5()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .gap_2()
                .child(mono_icon("icons/send-draft.svg", 17.0, t.text_primary))
                .child(
                    div()
                        .text_size(px(17.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_primary)
                        .child("Drafts & Scheduled"),
                ),
        )
        .child(
            div()
                .id("drafts-scheduled-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_5()
                .flex()
                .flex_col()
                .gap_5()
                // Drafts section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_muted)
                                .child(format!("DRAFTS ({})", non_empty_drafts.len())),
                        )
                        .when(non_empty_drafts.is_empty(), |d| {
                            d.child(
                                div()
                                    .p_3()
                                    .rounded(px(8.0))
                                    .bg(t.surface_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .child("No unsent drafts saved."),
                            )
                        })
                        .children(non_empty_drafts.into_iter().enumerate().map(|(ix, draft)| {
                            let cb = Rc::clone(&on_open);
                            let cid = draft.channel_id.clone();
                            let label = channel_label(&draft.channel_id);
                            div()
                                .id(SharedString::from(format!(
                                    "draft-entry-{ix}-{}",
                                    draft.channel_id
                                )))
                                .p_3()
                                .rounded(px(8.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .flex()
                                .flex_col()
                                .gap_1()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover).border_color(t.border))
                                .on_click(move |_, window, cx| cb(cid.clone(), window, cx))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child(label),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.link_blue)
                                                .child("Resume draft →"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(t.text_secondary)
                                        .child(truncate_preview(&draft.text, 220)),
                                )
                        })),
                )
                // Scheduled messages section
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_muted)
                                .child(format!("SCHEDULED ({})", scheduled.len())),
                        )
                        .when(scheduled.is_empty(), |d| {
                            d.child(
                                div()
                                    .p_3()
                                    .rounded(px(8.0))
                                    .bg(t.surface_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .child("No scheduled messages queued."),
                            )
                        })
                        .children(scheduled.iter().enumerate().map(|(ix, msg)| {
                            let cb = Rc::clone(&on_cancel);
                            let cid = msg.channel_id.clone();
                            let sid = msg.id.clone();
                            let label = channel_label(&msg.channel_id);
                            let send_at = format_scheduled_time(msg.post_at);

                            div()
                                .id(SharedString::from(format!("sched-msg-{ix}-{}", msg.id)))
                                .p_3()
                                .rounded(px(8.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.text_primary)
                                                        .child(label),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_1()
                                                        .text_size(px(11.5))
                                                        .text_color(t.text_muted)
                                                        .child(mono_icon(
                                                            "icons/clock.svg",
                                                            12.0,
                                                            t.text_muted,
                                                        ))
                                                        .child(send_at),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "sched-cancel-{ix}-{}",
                                                    msg.id
                                                )))
                                                .px_2()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .border_1()
                                                .border_color(t.border)
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(t.mention_red)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(t.surface_hover))
                                                .on_click(move |_, window, cx| {
                                                    cb(cid.clone(), sid.clone(), window, cx);
                                                })
                                                .child("Cancel"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(t.text_secondary)
                                        .child(msg.text.clone()),
                                )
                        })),
                ),
        )
        .into_any_element()
}

/// Render the Schedule Send presets popover triggered from the composer split-send chevron (`▾`).
/// Clicking any preset invokes `on_schedule(post_at_unix_seconds, window, cx)`.
#[allow(dead_code)]
pub fn render_schedule_send_popover(
    theme: SlackTheme,
    on_schedule: impl Fn(i64, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let t = theme;
    let presets = compute_schedule_presets(Local::now());
    let on_schedule = Rc::new(on_schedule);
    let on_close = Rc::new(on_close);

    div()
        .id("schedule-send-popover")
        .w(px(284.0))
        .rounded(px(10.0))
        .bg(t.surface_bg)
        .border_1()
        .border_color(t.border)
        .shadow_lg()
        .flex()
        .flex_col()
        .overflow_hidden()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .h(px(38.0))
                .px_3()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .child(mono_icon("icons/clock.svg", 14.0, t.text_primary))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child("Schedule message"),
                        ),
                )
                .child(
                    icon_btn(
                        "schedule-popover-close",
                        "icons/close.svg",
                        24.0,
                        13.0,
                        4.0,
                        t.text_muted,
                        t.surface_hover,
                    )
                    .on_click(move |_, window, cx| on_close(window, cx)),
                ),
        )
        .child(
            div()
                .py_1p5()
                .flex()
                .flex_col()
                .children(presets.into_iter().map(|preset| {
                    let cb = Rc::clone(&on_schedule);
                    let post_at = preset.post_at;
                    div()
                        .id(preset.id)
                        .px_3()
                        .py_2()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover))
                        .on_click(move |_, window, cx| cb(post_at, window, cx))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .child(preset.label),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(preset.detail),
                        )
                })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;
    use fast_slack_core::CanvasDoc;
    use std::collections::HashMap;

    fn sample_msg(id: &str, channel_id: &str, user_id: &str, text: &str) -> SlackMessage {
        SlackMessage {
            id: id.into(),
            channel_id: channel_id.into(),
            user_id: user_id.into(),
            author_name: "Alice".into(),
            author_initials: "AL".into(),
            author_color: 0x1264A3,
            text: text.into(),
            timestamp_iso: "2026-12-24T20:00:00Z".into(),
            display_time: "3:00 PM".into(),
            date_label: "Today".into(),
            parent_id: None,
            reply_count: 0,
            reactions: Vec::new(),
            files: Vec::new(),
            unfurls: Vec::new(),
            blocks: Vec::new(),
            edited: false,
            pending: false,
        }
    }

    #[test]
    fn detects_mentions_broadcasts_and_dms_while_ignoring_self_and_noise() {
        let direct = sample_msg("1.0", "C100", "U_OTHER", "Hey <@U_ME> check this PR");
        let item = detect_activity_item(&direct, "U_ME", "engineering").expect("direct mention");
        assert_eq!(item.kind, ActivityKind::Mention);
        assert_eq!(item.channel_name, "engineering");
        assert!(item.unread);

        let labeled_mention = sample_msg("1.1", "C100", "U_OTHER", "cc <@U_ME|nash>");
        assert_eq!(
            detect_activity_item(&labeled_mention, "U_ME", "engineering").map(|i| i.kind),
            Some(ActivityKind::Mention)
        );

        let here = sample_msg("2.0", "C100", "U_OTHER", "<!here> deploy starting");
        assert_eq!(
            detect_activity_item(&here, "U_ME", "engineering").map(|i| i.kind),
            Some(ActivityKind::Mention)
        );

        let channel_ping = sample_msg("3.0", "C100", "U_OTHER", "<!channel> all hands");
        assert_eq!(
            detect_activity_item(&channel_ping, "U_ME", "general").map(|i| i.kind),
            Some(ActivityKind::Mention)
        );

        let dm = sample_msg("4.0", "D999", "U_OTHER", "Got a minute?");
        let dm_item = detect_activity_item(&dm, "U_ME", "Alice").expect("DM activity");
        assert_eq!(dm_item.kind, ActivityKind::DirectMessage);

        let own = sample_msg("5.0", "D999", "U_ME", "<!channel> <@U_ME>");
        assert!(detect_activity_item(&own, "U_ME", "Alice").is_none());

        let noise = sample_msg("6.0", "C100", "U_OTHER", "Regular channel chatter");
        assert!(detect_activity_item(&noise, "U_ME", "general").is_none());
    }

    #[test]
    fn collects_global_threads_sorted_newest_first() {
        let mut parent_old = sample_msg("1.0", "C1", "U1", "Old thread");
        parent_old.reply_count = 2;
        parent_old.timestamp_iso = "2026-12-24T10:00:00Z".into();

        let mut parent_new = sample_msg("2.0", "C2", "U2", "New thread");
        parent_new.reply_count = 5;
        parent_new.timestamp_iso = "2026-12-24T18:00:00Z".into();

        let no_replies = sample_msg("3.0", "C1", "U3", "No replies");

        let ch1 = SlackChannel {
            id: "C1".into(),
            cid: "slack:C1".into(),
            name: "general".into(),
            kind: ChannelKind::Public,
            workspace_id: "T1".into(),
            topic: String::new(),
            starred: false,
            is_member: true,
            has_more_history: false,
            unread_count: 0,
            member_ids: Vec::new(),
            messages: vec![parent_old, no_replies],
            threads: HashMap::new(),
            canvas: CanvasDoc::default_for("general"),
        };
        let ch2 = SlackChannel {
            id: "C2".into(),
            cid: "slack:C2".into(),
            name: "rust".into(),
            kind: ChannelKind::Private,
            workspace_id: "T1".into(),
            topic: String::new(),
            starred: false,
            is_member: true,
            has_more_history: false,
            unread_count: 0,
            member_ids: Vec::new(),
            messages: vec![parent_new],
            threads: HashMap::new(),
            canvas: CanvasDoc::default_for("rust"),
        };

        let threads = collect_global_threads(&[ch1, ch2]);
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].parent_id, "2.0");
        assert_eq!(threads[0].reply_count, 5);
        assert_eq!(threads[1].parent_id, "1.0");
    }

    #[test]
    fn computes_schedule_presets_in_strictly_future_order() {
        let now = Local::now();
        let presets = compute_schedule_presets(now);
        assert_eq!(presets.len(), 4);
        assert_eq!(presets[0].label, "In 30 minutes");
        assert_eq!(presets[1].label, "In 1 hour");
        assert_eq!(presets[2].label, "Tomorrow 9:00 AM");
        assert_eq!(presets[3].label, "Next Monday 9:00 AM");

        assert_eq!(presets[0].post_at, (now + Duration::minutes(30)).timestamp());
        assert_eq!(presets[1].post_at, (now + Duration::hours(1)).timestamp());
        assert!(presets[2].post_at > now.timestamp());
        assert!(presets[3].post_at > now.timestamp());

        let next_mon = DateTime::from_timestamp(presets[3].post_at, 0)
            .expect("valid timestamp")
            .with_timezone(&Local);
        assert_eq!(next_mon.weekday(), Weekday::Mon);
    }
}
