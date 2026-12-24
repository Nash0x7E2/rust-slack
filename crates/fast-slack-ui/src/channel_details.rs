use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::text_input::SlackTextInput;
use crate::theme::SlackTheme;
use fast_slack_core::{ChannelKind, ChannelMember, PinnedMessage, SlackChannel, UserProfile};
use gpui::{
    AnyElement, App, Entity, FontWeight, SharedString, Window, div, prelude::*, px, rgb, rgba,
};
use std::collections::HashSet;
use std::rc::Rc;

/// Active tab inside the Channel Details modal.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelDetailsTab {
    About,
    Members,
    Pins,
}

/// Read-only state passed into [`render_channel_details_modal`].
#[allow(dead_code)]
pub struct ChannelDetailsState<'a> {
    pub channel: &'a SlackChannel,
    pub purpose: &'a str,
    pub active_tab: ChannelDetailsTab,
    pub members: &'a [ChannelMember],
    pub all_users: &'a [UserProfile],
    pub pins: &'a [PinnedMessage],
    pub topic_input: Option<Entity<SlackTextInput>>,
    pub editing_topic: bool,
    pub loading_members: bool,
    pub loading_pins: bool,
}

#[allow(dead_code)]
pub type TabCallback = Rc<dyn Fn(ChannelDetailsTab, &mut Window, &mut App)>;
#[allow(dead_code)]
pub type UnitCallback = Rc<dyn Fn(&mut Window, &mut App)>;
#[allow(dead_code)]
pub type StringCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;
#[allow(dead_code)]
pub type PairCallback = Rc<dyn Fn(String, String, &mut Window, &mut App)>;

/// Interactive callbacks wired by Wave 2 (`SlackApp`) into [`render_channel_details_modal`].
#[allow(dead_code)]
pub struct ChannelDetailsCallbacks {
    pub on_select_tab: TabCallback,
    pub on_start_edit_topic: UnitCallback,
    pub on_cancel_edit_topic: UnitCallback,
    /// Invoked with the new topic text when the user saves inline topic edits.
    pub on_save_topic: StringCallback,
    /// Invoked with `channel_id` when "Leave Channel" is clicked.
    pub on_leave_channel: StringCallback,
    /// Invoked with `(channel_id, user_id)` when an "Invite" button is clicked.
    pub on_invite_user: PairCallback,
    /// Invoked with `(channel_id, message_id)` when an "Unpin" button is clicked.
    pub on_unpin_message: PairCallback,
    pub on_close: UnitCallback,
}

/// Compute workspace users who are not yet members of the channel (sorted by display name).
#[allow(dead_code)]
pub fn invitable_users<'a>(
    members: &[ChannelMember],
    all_users: &'a [UserProfile],
) -> Vec<&'a UserProfile> {
    let member_ids: HashSet<&str> = members.iter().map(|m| m.user_id.as_str()).collect();
    let mut candidates: Vec<&UserProfile> = all_users
        .iter()
        .filter(|u| u.id != "USLACKBOT" && !member_ids.contains(u.id.as_str()))
        .collect();
    candidates.sort_by_key(|a| a.name.to_lowercase());
    candidates
}

/// Render the Slack Channel Details modal with **About**, **Members**, and **Pins** tabs.
#[allow(dead_code)]
pub fn render_channel_details_modal(
    theme: SlackTheme,
    state: ChannelDetailsState<'_>,
    callbacks: ChannelDetailsCallbacks,
) -> AnyElement {
    let t = theme;
    let ch = state.channel;
    let icon_path = match ch.kind {
        ChannelKind::Public => "icons/hash.svg",
        ChannelKind::Private => "icons/lock.svg",
        ChannelKind::Dm => "icons/dms.svg",
    };

    let on_close_backdrop = Rc::clone(&callbacks.on_close);
    let on_close_btn = Rc::clone(&callbacks.on_close);

    let tabs = [
        (ChannelDetailsTab::About, "About".to_string()),
        (
            ChannelDetailsTab::Members,
            format!("Members ({})", state.members.len().max(ch.member_ids.len())),
        ),
        (
            ChannelDetailsTab::Pins,
            format!("Pins ({})", state.pins.len()),
        ),
    ];

    let body: AnyElement = match state.active_tab {
        ChannelDetailsTab::About => render_about_tab(t, &state, &callbacks),
        ChannelDetailsTab::Members => render_members_tab(t, &state, &callbacks),
        ChannelDetailsTab::Pins => render_pins_tab(t, &state, &callbacks),
    };

    div()
        .id("channel-details-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000099))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| on_close_backdrop(window, cx))
        .child(
            div()
                .id("channel-details-modal")
                .w(px(560.0))
                .max_h(px(620.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .rounded(px(12.0))
                .shadow_lg()
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                // Header
                .child(
                    div()
                        .h(px(54.0))
                        .flex_none()
                        .px_5()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(mono_icon(icon_path, 17.0, t.text_primary))
                                .child(
                                    div()
                                        .text_size(px(18.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(ch.name.clone()),
                                ),
                        )
                        .child(
                            icon_btn(
                                "channel-details-close",
                                "icons/close.svg",
                                28.0,
                                16.0,
                                6.0,
                                t.text_secondary,
                                t.surface_hover,
                            )
                            .on_click(move |_, window, cx| on_close_btn(window, cx)),
                        ),
                )
                // Tab bar
                .child(
                    div()
                        .px_5()
                        .border_b_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .items_center()
                        .gap_5()
                        .children(tabs.into_iter().map(|(tab, label)| {
                            let active = tab == state.active_tab;
                            let cb = Rc::clone(&callbacks.on_select_tab);
                            div()
                                .id(SharedString::from(format!("cd-tab-{tab:?}")))
                                .pb_2p5()
                                .pt_1()
                                .border_b_2()
                                .border_color(if active {
                                    t.link_blue
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .text_size(px(13.5))
                                .font_weight(if active {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if active {
                                    t.text_primary
                                } else {
                                    t.text_secondary
                                })
                                .cursor_pointer()
                                .hover(|s| s.text_color(t.text_primary))
                                .on_click(move |_, window, cx| cb(tab, window, cx))
                                .child(label)
                        })),
                )
                // Active tab content
                .child(
                    div()
                        .id("channel-details-body")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .bg(t.canvas_bg)
                        .p_5()
                        .child(body),
                ),
        )
        .into_any_element()
}

fn render_about_tab(
    t: SlackTheme,
    state: &ChannelDetailsState<'_>,
    callbacks: &ChannelDetailsCallbacks,
) -> AnyElement {
    let ch = state.channel;
    let topic_display = if ch.topic.trim().is_empty() {
        "Add a topic to let people know what this channel is about.".to_string()
    } else {
        ch.topic.clone()
    };
    let purpose_display = if !state.purpose.trim().is_empty() {
        state.purpose.to_string()
    } else {
        "No description set.".to_string()
    };
    let kind_label = match ch.kind {
        ChannelKind::Public => "Public channel",
        ChannelKind::Private => "Private channel",
        ChannelKind::Dm => "Direct message",
    };

    let on_start_edit = Rc::clone(&callbacks.on_start_edit_topic);
    let on_cancel_edit = Rc::clone(&callbacks.on_cancel_edit_topic);
    let on_save_topic = Rc::clone(&callbacks.on_save_topic);
    let on_leave = Rc::clone(&callbacks.on_leave_channel);
    let leave_ch_id = ch.id.clone();

    div()
        .flex()
        .flex_col()
        .gap_3()
        // Topic card with inline editing
        .child(
            div()
                .p_3p5()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border_subtle)
                .flex()
                .flex_col()
                .gap_2()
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
                                .child("Topic"),
                        )
                        .when(!state.editing_topic && ch.kind != ChannelKind::Dm, |d| {
                            d.child(
                                div()
                                    .id("cd-edit-topic-btn")
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.link_blue)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(move |_, window, cx| on_start_edit(window, cx))
                                    .child("Edit"),
                            )
                        }),
                )
                .when(!state.editing_topic, |d| {
                    d.child(
                        div()
                            .text_size(px(13.5))
                            .line_height(px(19.0))
                            .text_color(if ch.topic.trim().is_empty() {
                                t.text_muted
                            } else {
                                t.text_secondary
                            })
                            .child(topic_display),
                    )
                })
                .when(state.editing_topic, |d| {
                    let topic_input_clone = state.topic_input.clone();
                    let topic_input_for_save = state.topic_input.clone();
                    let fallback_topic = ch.topic.clone();
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .when_some(topic_input_clone, |col, input| {
                                col.child(
                                    div()
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded(px(6.0))
                                        .bg(t.canvas_bg)
                                        .border_1()
                                        .border_color(t.composer_border_focused)
                                        .child(input),
                                )
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("cd-cancel-topic-btn")
                                            .px_3()
                                            .py_1()
                                            .rounded(px(6.0))
                                            .border_1()
                                            .border_color(t.border)
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_secondary)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.surface_hover))
                                            .on_click(move |_, window, cx| {
                                                on_cancel_edit(window, cx);
                                            })
                                            .child("Cancel"),
                                    )
                                    .child(
                                        div()
                                            .id("cd-save-topic-btn")
                                            .px_3()
                                            .py_1()
                                            .rounded(px(6.0))
                                            .bg(t.send_green)
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xFFFFFF))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.send_green_hover))
                                            .on_click(move |_, window, cx| {
                                                let value = topic_input_for_save
                                                    .as_ref()
                                                    .map(|e| e.read(cx).value().trim().to_string())
                                                    .unwrap_or_else(|| fallback_topic.clone());
                                                on_save_topic(value, window, cx);
                                            })
                                            .child("Save"),
                                    ),
                            ),
                    )
                }),
        )
        // Purpose / description card
        .child(
            div()
                .p_3p5()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border_subtle)
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_primary)
                        .child("Description"),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .line_height(px(19.0))
                        .text_color(if state.purpose.trim().is_empty() {
                            t.text_muted
                        } else {
                            t.text_secondary
                        })
                        .child(purpose_display),
                ),
        )
        // Metadata card
        .child(
            div()
                .p_3p5()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .child(kind_label),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(t.text_muted)
                                .child(format!("Channel ID: {}", ch.id)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(format!(
                            "{} members",
                            state.members.len().max(ch.member_ids.len())
                        )),
                ),
        )
        // Leave Channel button
        .when(ch.kind != ChannelKind::Dm && ch.is_member, |d| {
            d.child(
                div()
                    .pt_2()
                    .flex()
                    .justify_start()
                    .child(
                        div()
                            .id("cd-leave-channel-btn")
                            .px_3p5()
                            .py_2()
                            .rounded(px(6.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.mention_red)
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.mention_red)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(move |_, window, cx| {
                                on_leave(leave_ch_id.clone(), window, cx);
                            })
                            .child("Leave Channel"),
                    ),
            )
        })
        .into_any_element()
}

fn render_members_tab(
    t: SlackTheme,
    state: &ChannelDetailsState<'_>,
    callbacks: &ChannelDetailsCallbacks,
) -> AnyElement {
    let ch = state.channel;
    let candidates = if ch.kind != ChannelKind::Dm {
        invitable_users(state.members, state.all_users)
    } else {
        Vec::new()
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        .when(state.loading_members && state.members.is_empty(), |d| {
            d.child(
                div()
                    .py_6()
                    .flex()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .child("Loading channel members…"),
            )
        })
        .when(!state.loading_members && state.members.is_empty(), |d| {
            d.child(
                div()
                    .py_4()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .child("No members loaded yet."),
            )
        })
        .children(state.members.iter().enumerate().map(|(ix, member)| {
            div()
                .id(SharedString::from(format!(
                    "cd-member-{ix}-{}",
                    member.user_id
                )))
                .px_2p5()
                .py_2()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .min_w_0()
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .child(user_avatar(
                                    &member.user_id,
                                    member.initials.clone(),
                                    member.avatar_color,
                                    32.0,
                                    6.0,
                                    12.0,
                                ))
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(10.0))
                                        .rounded(px(5.0))
                                        .bg(if member.online {
                                            t.presence_green
                                        } else {
                                            t.text_muted
                                        })
                                        .border_2()
                                        .border_color(t.surface_bg),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .text_size(px(13.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .truncate()
                                                .child(member.name.clone()),
                                        )
                                        .when(member.is_bot, |row| {
                                            row.child(
                                                div()
                                                    .px_1()
                                                    .rounded(px(3.0))
                                                    .bg(t.mention_pill_bg)
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.link_blue)
                                                    .child("APP"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .truncate()
                                        .child(if member.title.is_empty() {
                                            format!("@{}", member.handle)
                                        } else {
                                            format!("@{} · {}", member.handle, member.title)
                                        }),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.5))
                        .text_color(if member.online {
                            t.presence_green
                        } else {
                            t.text_muted
                        })
                        .child(if member.online { "Active" } else { "Away" }),
                )
        }))
        // Invite non-members section
        .when(!candidates.is_empty(), |d| {
            d.child(
                div()
                    .pt_2()
                    .border_t_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child(format!("INVITE TO #{}", ch.name)),
                    )
                    .children(candidates.into_iter().take(20).enumerate().map(|(ix, user)| {
                        let cb = Rc::clone(&callbacks.on_invite_user);
                        let cid = ch.id.clone();
                        let uid = user.id.clone();
                        div()
                            .id(SharedString::from(format!("cd-invite-{ix}-{}", user.id)))
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(user_avatar(
                                        &user.id,
                                        user.initials.clone(),
                                        user.avatar_color,
                                        26.0,
                                        5.0,
                                        10.5,
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_primary)
                                            .truncate()
                                            .child(user.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .child(format!("@{}", user.handle)),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "cd-invite-btn-{ix}-{}",
                                        user.id
                                    )))
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(5.0))
                                    .bg(t.send_green)
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.send_green_hover))
                                    .on_click(move |_, window, cx| {
                                        cb(cid.clone(), uid.clone(), window, cx);
                                    })
                                    .child("Invite"),
                            )
                    })),
            )
        })
        .into_any_element()
}

fn render_pins_tab(
    t: SlackTheme,
    state: &ChannelDetailsState<'_>,
    callbacks: &ChannelDetailsCallbacks,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .when(state.loading_pins && state.pins.is_empty(), |d| {
            d.child(
                div()
                    .py_6()
                    .flex()
                    .justify_center()
                    .text_size(px(13.0))
                    .text_color(t.text_muted)
                    .child("Loading pinned messages…"),
            )
        })
        .when(!state.loading_pins && state.pins.is_empty(), |d| {
            d.child(
                div()
                    .py_8()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1p5()
                    .child(mono_icon("icons/bookmark.svg", 22.0, t.text_muted))
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child("No pinned items yet"),
                    )
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(t.text_muted)
                            .child("Pin important messages so everyone in the channel can find them fast."),
                    ),
            )
        })
        .children(state.pins.iter().enumerate().map(|(ix, pin)| {
            let cb = Rc::clone(&callbacks.on_unpin_message);
            let cid = pin.channel_id.clone();
            let mid = pin.message_id.clone();
            div()
                .id(SharedString::from(format!("cd-pin-{ix}-{}", pin.message_id)))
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
                                .items_baseline()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(pin.author_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child(pin.display_time.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!(
                                    "cd-unpin-btn-{ix}-{}",
                                    pin.message_id
                                )))
                                .px_2()
                                .py_0p5()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(t.border)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_secondary)
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover).text_color(t.mention_red))
                                .on_click(move |_, window, cx| {
                                    cb(cid.clone(), mid.clone(), window, cx);
                                })
                                .child("Unpin"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.5))
                        .line_height(px(19.0))
                        .text_color(t.text_secondary)
                        .child(pin.text.clone()),
                )
                .when_some(pin.pinned_by.as_deref(), |d, by| {
                    d.child(
                        div()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child(format!("Pinned by {by}")),
                    )
                })
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_user(id: &str, name: &str) -> UserProfile {
        UserProfile {
            id: id.into(),
            name: name.into(),
            handle: name.to_lowercase(),
            title: String::new(),
            status_emoji: String::new(),
            status_text: String::new(),
            avatar_color: 0x1264A3,
            avatar_url: None,
            initials: "US".into(),
            online: true,
        }
    }

    #[test]
    fn filters_invitable_users_excluding_members_and_slackbot() {
        let members = vec![ChannelMember {
            user_id: "U1".into(),
            name: "Alice".into(),
            handle: "alice".into(),
            title: String::new(),
            avatar_color: 0x1264A3,
            initials: "AL".into(),
            online: true,
            is_bot: false,
        }];
        let all_users = vec![
            sample_user("U1", "Alice"),
            sample_user("U3", "Zoe"),
            sample_user("USLACKBOT", "Slackbot"),
            sample_user("U2", "Bob"),
        ];
        let inv = invitable_users(&members, &all_users);
        let ids: Vec<&str> = inv.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(ids, vec!["U2", "U3"]);
    }
}
