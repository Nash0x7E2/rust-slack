#![allow(dead_code)]

use crate::components::{mono_icon, user_avatar};
use crate::text_input::SlackTextInput;
use crate::theme::SlackTheme;
use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone, Utc};
use fast_slack_core::{UserProfile, lookup_unicode_shortcode};
use gpui::{
    App, Div, Entity, FontWeight, SharedString, Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use std::collections::HashMap;
use std::rc::Rc;

/// Quick Slack status preset chip displayed in the Custom Status modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusPreset {
    pub glyph: &'static str,
    pub shortcode: &'static str,
    pub text: &'static str,
}

pub const STATUS_PRESETS: &[StatusPreset] = &[
    StatusPreset {
        glyph: "🗓️",
        shortcode: ":calendar:",
        text: "In a meeting",
    },
    StatusPreset {
        glyph: "🚗",
        shortcode: ":car:",
        text: "Commuting",
    },
    StatusPreset {
        glyph: "🤒",
        shortcode: ":face_with_thermometer:",
        text: "Out sick",
    },
    StatusPreset {
        glyph: "🌴",
        shortcode: ":palm_tree:",
        text: "Vacationing",
    },
    StatusPreset {
        glyph: "💻",
        shortcode: ":computer:",
        text: "Working remotely",
    },
];

/// Expiration presets for `users.profile.set` (`status_expiration`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusExpiration {
    #[default]
    DontClear,
    ThirtyMin,
    OneHour,
    Today,
}

impl StatusExpiration {
    pub const ALL: &'static [Self] = &[
        Self::DontClear,
        Self::ThirtyMin,
        Self::OneHour,
        Self::Today,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::DontClear => "Don't clear",
            Self::ThirtyMin => "30 min",
            Self::OneHour => "1 hour",
            Self::Today => "Today",
        }
    }

    /// Convert the expiration preset into a Slack Unix timestamp (`0` = don't clear).
    pub fn to_unix_timestamp(self, now: DateTime<Utc>) -> i64 {
        match self {
            Self::DontClear => 0,
            Self::ThirtyMin => (now + Duration::minutes(30)).timestamp(),
            Self::OneHour => (now + Duration::hours(1)).timestamp(),
            Self::Today => {
                let local_now = now.with_timezone(&Local);
                let end_naive = local_now
                    .date_naive()
                    .and_time(NaiveTime::from_hms_opt(23, 59, 59).unwrap());
                Local
                    .from_local_datetime(&end_naive)
                    .earliest()
                    .map(|dt| dt.with_timezone(&Utc).timestamp())
                    .unwrap_or_else(|| (now + Duration::hours(8)).timestamp())
            }
        }
    }
}

/// UI state backing the Custom Status & Presence modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusModalState {
    pub emoji_glyph: String,
    pub emoji_shortcode: String,
    pub expiration: StatusExpiration,
    pub is_away: bool,
}

impl Default for StatusModalState {
    fn default() -> Self {
        Self {
            emoji_glyph: "💬".to_string(),
            emoji_shortcode: ":speech_balloon:".to_string(),
            expiration: StatusExpiration::DontClear,
            is_away: false,
        }
    }
}

impl StatusModalState {
    pub fn from_profile(profile: &UserProfile) -> Self {
        let shortcode = if profile.status_emoji.is_empty() {
            ":speech_balloon:".to_string()
        } else {
            profile.status_emoji.clone()
        };
        let glyph = lookup_unicode_shortcode(&shortcode).unwrap_or_else(|| "💬".to_string());
        Self {
            emoji_glyph: glyph,
            emoji_shortcode: shortcode,
            expiration: StatusExpiration::DontClear,
            is_away: !profile.online,
        }
    }
}

/// Events emitted by [`render_status_modal`] for Wave 2 wiring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusModalEvent {
    SelectPreset {
        glyph: String,
        shortcode: String,
        text: String,
    },
    SelectExpiration(StatusExpiration),
    SetPresence {
        away: bool,
    },
    Save {
        status_text: String,
        status_emoji: String,
        status_expiration: i64,
    },
    Clear,
    Close,
}

/// Render the Slack Custom Status + Online/Away Presence modal.
pub fn render_status_modal(
    state: &StatusModalState,
    status_input: Entity<SlackTextInput>,
    theme: SlackTheme,
    on_event: impl Fn(StatusModalEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_event = Rc::new(on_event);
    let cb_backdrop = Rc::clone(&on_event);
    let cb_close = Rc::clone(&on_event);
    let cb_clear = Rc::clone(&on_event);
    let cb_save = Rc::clone(&on_event);
    let cb_active = Rc::clone(&on_event);
    let cb_away = Rc::clone(&on_event);

    let save_input = status_input.clone();
    let save_emoji = state.emoji_shortcode.clone();
    let save_exp = state.expiration;
    let is_away = state.is_away;

    div()
        .id("status-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000099))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| {
            cb_backdrop(StatusModalEvent::Close, window, cx);
        })
        .child(
            div()
                .id("status-modal-dialog")
                .w(px(460.0))
                .p_5()
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(12.0))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_4()
                .on_click(|_, _, cx| cx.stop_propagation())
                // Header
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("Set a status"),
                        )
                        .child(
                            div()
                                .id("status-modal-close")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |_, window, cx| {
                                    cb_close(StatusModalEvent::Close, window, cx);
                                })
                                .child(mono_icon("icons/close.svg", 15.0, theme.text_muted)),
                        ),
                )
                // Custom status emoji badge + text input
                .child(
                    div()
                        .h(px(40.0))
                        .px_3()
                        .rounded(px(8.0))
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.composer_border)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().text_size(px(18.0)).child(state.emoji_glyph.clone()))
                        .child(div().flex_1().child(status_input)),
                )
                // Preset chips
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("QUICK PRESETS"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(STATUS_PRESETS.iter().enumerate().map(|(idx, preset)| {
                                    let selected = state.emoji_shortcode == preset.shortcode;
                                    let cb = Rc::clone(&on_event);
                                    div()
                                        .id(SharedString::from(format!("status-preset-{idx}")))
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(16.0))
                                        .bg(if selected {
                                            theme.reaction_active_bg
                                        } else {
                                            theme.canvas_bg
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            theme.reaction_active_border
                                        } else {
                                            theme.border_subtle
                                        })
                                        .hover(|s| s.bg(theme.surface_hover))
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            cb(
                                                StatusModalEvent::SelectPreset {
                                                    glyph: preset.glyph.to_string(),
                                                    shortcode: preset.shortcode.to_string(),
                                                    text: preset.text.to_string(),
                                                },
                                                window,
                                                cx,
                                            );
                                        })
                                        .child(div().text_size(px(13.0)).child(preset.glyph))
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(theme.text_primary)
                                                .child(preset.text),
                                        )
                                })),
                        ),
                )
                // Expiration presets
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_muted)
                                .child("CLEAR AFTER"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .children(StatusExpiration::ALL.iter().copied().map(|exp| {
                                    let active = state.expiration == exp;
                                    let cb = Rc::clone(&on_event);
                                    div()
                                        .id(SharedString::from(format!("status-exp-{exp:?}")))
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(6.0))
                                        .bg(if active {
                                            theme.sidebar_active
                                        } else {
                                            theme.canvas_bg
                                        })
                                        .border_1()
                                        .border_color(if active {
                                            theme.sidebar_active
                                        } else {
                                            theme.border_subtle
                                        })
                                        .hover(|s| {
                                            if active {
                                                s
                                            } else {
                                                s.bg(theme.surface_hover)
                                            }
                                        })
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if active {
                                            rgb(0xFFFFFF).into()
                                        } else {
                                            theme.text_secondary
                                        })
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            cb(
                                                StatusModalEvent::SelectExpiration(exp),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child(exp.label())
                                })),
                        ),
                )
                // Online / Away presence toggle
                .child(
                    div()
                        .p_2p5()
                        .rounded(px(8.0))
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.text_primary)
                                        .child("Presence"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(theme.text_muted)
                                        .child("Toggle your availability across Slack"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    div()
                                        .id("status-presence-active")
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(6.0))
                                        .bg(if !is_away {
                                            theme.presence_green
                                        } else {
                                            theme.surface_bg
                                        })
                                        .border_1()
                                        .border_color(if !is_away {
                                            theme.presence_green
                                        } else {
                                            theme.border_subtle
                                        })
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if !is_away {
                                            rgb(0xFFFFFF).into()
                                        } else {
                                            theme.text_secondary
                                        })
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            cb_active(
                                                StatusModalEvent::SetPresence { away: false },
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("Active"),
                                )
                                .child(
                                    div()
                                        .id("status-presence-away")
                                        .px_2p5()
                                        .py_1()
                                        .rounded(px(6.0))
                                        .bg(if is_away {
                                            theme.presence_away
                                        } else {
                                            theme.surface_bg
                                        })
                                        .border_1()
                                        .border_color(if is_away {
                                            theme.presence_away
                                        } else {
                                            theme.border_subtle
                                        })
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if is_away {
                                            rgb(0xFFFFFF).into()
                                        } else {
                                            theme.text_secondary
                                        })
                                        .cursor_pointer()
                                        .on_click(move |_, window, cx| {
                                            cb_away(
                                                StatusModalEvent::SetPresence { away: true },
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("Away"),
                                ),
                        ),
                )
                // Footer actions: Clear Status + Save
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .id("status-modal-clear")
                                .px_3()
                                .py_1p5()
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(theme.border)
                                .text_size(px(13.0))
                                .text_color(theme.text_secondary)
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |_, window, cx| {
                                    cb_clear(StatusModalEvent::Clear, window, cx);
                                })
                                .child("Clear status"),
                        )
                        .child(
                            div()
                                .id("status-modal-save")
                                .px_4()
                                .py_1p5()
                                .rounded(px(6.0))
                                .bg(theme.send_green)
                                .hover(|s| s.bg(theme.send_green_hover))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    let status_text =
                                        save_input.read(cx).value().trim().to_string();
                                    let status_emoji = if status_text.is_empty() {
                                        String::new()
                                    } else {
                                        save_emoji.clone()
                                    };
                                    let status_expiration = if status_text.is_empty() {
                                        0
                                    } else {
                                        save_exp.to_unix_timestamp(Utc::now())
                                    };
                                    cb_save(
                                        StatusModalEvent::Save {
                                            status_text,
                                            status_emoji,
                                            status_expiration,
                                        },
                                        window,
                                        cx,
                                    );
                                })
                                .child("Save"),
                        ),
                ),
        )
}

/// UI state backing the multi-select Group DM picker modal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupDmModalState {
    pub selected_user_ids: Vec<String>,
}

impl GroupDmModalState {
    pub fn toggle_user(&mut self, user_id: &str) {
        if let Some(pos) = self.selected_user_ids.iter().position(|u| u == user_id) {
            self.selected_user_ids.remove(pos);
        } else {
            self.selected_user_ids.push(user_id.to_string());
        }
    }

    pub fn is_selected(&self, user_id: &str) -> bool {
        self.selected_user_ids.iter().any(|u| u == user_id)
    }

    pub fn clear(&mut self) {
        self.selected_user_ids.clear();
    }
}

/// Events emitted by [`render_group_dm_modal`] for Wave 2 wiring (`OpenGroupDm { user_ids }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupDmModalEvent {
    ToggleUser(String),
    Confirm { user_ids: Vec<String> },
    Close,
}

/// Filter and sort workspace users eligible for a Group DM.
pub fn filter_group_dm_users<'a>(
    users: &'a HashMap<String, UserProfile>,
    current_user_id: &str,
    query: &str,
) -> Vec<&'a UserProfile> {
    let q = query.trim().to_lowercase();
    let mut list: Vec<&UserProfile> = users
        .values()
        .filter(|u| {
            u.id != current_user_id
                && u.id != "USLACKBOT"
                && (q.is_empty()
                    || u.name.to_lowercase().contains(&q)
                    || u.handle.to_lowercase().contains(&q))
        })
        .collect();
    list.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

/// Render the multi-select Group DM picker modal (`BackendCommand::OpenGroupDm { user_ids }`).
pub fn render_group_dm_modal(
    state: &GroupDmModalState,
    users: &HashMap<String, UserProfile>,
    current_user_id: &str,
    search_query: &str,
    search_input: Entity<SlackTextInput>,
    theme: SlackTheme,
    on_event: impl Fn(GroupDmModalEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_event = Rc::new(on_event);
    let cb_backdrop = Rc::clone(&on_event);
    let cb_close = Rc::clone(&on_event);
    let cb_cancel = Rc::clone(&on_event);
    let cb_confirm = Rc::clone(&on_event);

    let filtered_users = filter_group_dm_users(users, current_user_id, search_query);
    let selected_count = state.selected_user_ids.len();
    let can_submit = selected_count > 0;
    let confirm_ids = state.selected_user_ids.clone();

    div()
        .id("group-dm-modal-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000099))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| {
            cb_backdrop(GroupDmModalEvent::Close, window, cx);
        })
        .child(
            div()
                .id("group-dm-modal-dialog")
                .w(px(460.0))
                .max_h(px(520.0))
                .p_5()
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(12.0))
                .shadow_lg()
                .flex()
                .flex_col()
                .gap_3()
                .on_click(|_, _, cx| cx.stop_propagation())
                // Header
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(18.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child("New Direct Message"),
                        )
                        .child(
                            div()
                                .id("group-dm-close")
                                .size(px(26.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |_, window, cx| {
                                    cb_close(GroupDmModalEvent::Close, window, cx);
                                })
                                .child(mono_icon("icons/close.svg", 15.0, theme.text_muted)),
                        ),
                )
                // Search box
                .child(
                    div()
                        .h(px(38.0))
                        .px_3()
                        .rounded(px(8.0))
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.composer_border)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(mono_icon("icons/search.svg", 15.0, theme.text_muted))
                        .child(div().flex_1().child(search_input)),
                )
                // Selected member chips
                .when(!state.selected_user_ids.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1p5()
                            .children(state.selected_user_ids.iter().map(|uid| {
                                let name = users
                                    .get(uid)
                                    .map(|u| u.name.clone())
                                    .unwrap_or_else(|| uid.clone());
                                let uid_owned = uid.clone();
                                let cb = Rc::clone(&on_event);
                                div()
                                    .id(SharedString::from(format!("gdm-chip-{uid}")))
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(12.0))
                                    .bg(theme.mention_pill_bg)
                                    .border_1()
                                    .border_color(theme.link_blue)
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        cb(
                                            GroupDmModalEvent::ToggleUser(uid_owned.clone()),
                                            window,
                                            cx,
                                        );
                                    })
                                    .child(name)
                                    .child(
                                        div()
                                            .text_color(theme.text_muted)
                                            .child("×"),
                                    )
                            })),
                    )
                })
                // Scrollable member list
                .child(
                    div()
                        .id("group-dm-user-list")
                        .flex_1()
                        .min_h(px(180.0))
                        .max_h(px(260.0))
                        .overflow_y_scroll()
                        .rounded(px(8.0))
                        .bg(theme.canvas_bg)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .py_1()
                        .flex()
                        .flex_col()
                        .when(filtered_users.is_empty(), |d| {
                            d.child(
                                div()
                                    .py_8()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .text_color(theme.text_muted)
                                    .child("No matching workspace members"),
                            )
                        })
                        .children(filtered_users.into_iter().map(|u| {
                            let selected = state.is_selected(&u.id);
                            let uid = u.id.clone();
                            let cb = Rc::clone(&on_event);
                            div()
                                .id(SharedString::from(format!("gdm-user-{}", u.id)))
                                .px_3()
                                .py_1p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .bg(if selected {
                                    theme.reaction_active_bg
                                } else {
                                    rgba(0x00000000).into()
                                })
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |_, window, cx| {
                                    cb(GroupDmModalEvent::ToggleUser(uid.clone()), window, cx);
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2p5()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .relative()
                                                .child(user_avatar(
                                                    &u.id,
                                                    u.initials.clone(),
                                                    u.avatar_color,
                                                    26.0,
                                                    6.0,
                                                    10.0,
                                                ))
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .right(px(-2.0))
                                                        .bottom(px(-2.0))
                                                        .size(px(8.0))
                                                        .rounded_full()
                                                        .bg(if u.online {
                                                            theme.presence_green
                                                        } else {
                                                            theme.text_muted
                                                        })
                                                        .border_1()
                                                        .border_color(theme.canvas_bg),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(theme.text_primary)
                                                        .truncate()
                                                        .child(u.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(theme.text_muted)
                                                        .truncate()
                                                        .child(format!("@{}", u.handle)),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .size(px(18.0))
                                        .rounded(px(4.0))
                                        .bg(if selected {
                                            theme.send_green
                                        } else {
                                            rgba(0x00000000).into()
                                        })
                                        .border_1()
                                        .border_color(if selected {
                                            theme.send_green
                                        } else {
                                            theme.border
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .child(if selected { "✓" } else { "" }),
                                )
                        })),
                )
                // Footer
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(theme.text_muted)
                                .child(match selected_count {
                                    0 => "Select 1 or more people".to_string(),
                                    1 => "1 person selected".to_string(),
                                    n => format!("{n} people selected"),
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("group-dm-cancel")
                                        .px_3()
                                        .py_1p5()
                                        .rounded(px(6.0))
                                        .border_1()
                                        .border_color(theme.border)
                                        .text_size(px(13.0))
                                        .text_color(theme.text_secondary)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.surface_hover))
                                        .on_click(move |_, window, cx| {
                                            cb_cancel(GroupDmModalEvent::Close, window, cx);
                                        })
                                        .child("Cancel"),
                                )
                                .child(
                                    div()
                                        .id("group-dm-submit")
                                        .px_3p5()
                                        .py_1p5()
                                        .rounded(px(6.0))
                                        .bg(if can_submit {
                                            theme.send_green
                                        } else {
                                            theme.surface_hover
                                        })
                                        .when(can_submit, |d| {
                                            d.hover(|s| s.bg(theme.send_green_hover))
                                                .cursor_pointer()
                                                .on_click(move |_, window, cx| {
                                                    cb_confirm(
                                                        GroupDmModalEvent::Confirm {
                                                            user_ids: confirm_ids.clone(),
                                                        },
                                                        window,
                                                        cx,
                                                    );
                                                })
                                        })
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if can_submit {
                                            rgb(0xFFFFFF).into()
                                        } else {
                                            theme.text_muted
                                        })
                                        .child(if selected_count > 1 {
                                            "Open Group DM"
                                        } else {
                                            "Open DM"
                                        }),
                                ),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_expiration_calculates_expected_timestamps() {
        let now = DateTime::<Utc>::from_timestamp(1_735_000_000, 0).unwrap();
        assert_eq!(StatusExpiration::DontClear.to_unix_timestamp(now), 0);
        assert_eq!(
            StatusExpiration::ThirtyMin.to_unix_timestamp(now),
            1_735_000_000 + 1800
        );
        assert_eq!(
            StatusExpiration::OneHour.to_unix_timestamp(now),
            1_735_000_000 + 3600
        );
        assert!(StatusExpiration::Today.to_unix_timestamp(now) >= now.timestamp());
    }

    #[test]
    fn group_dm_selection_and_filtering_work() {
        let mut users = HashMap::new();
        for (id, name, handle) in [
            ("U_ME", "Me", "me"),
            ("USLACKBOT", "Slackbot", "slackbot"),
            ("U_B", "Bob", "bob"),
            ("U_A", "Alice", "alice"),
        ] {
            users.insert(
                id.into(),
                UserProfile {
                    id: id.into(),
                    name: name.into(),
                    handle: handle.into(),
                    title: String::new(),
                    status_emoji: String::new(),
                    status_text: String::new(),
                    avatar_color: 0x1264A3,
                    avatar_url: None,
                    initials: "XX".into(),
                    online: true,
                },
            );
        }

        let all = filter_group_dm_users(&users, "U_ME", "");
        assert_eq!(
            all.iter().map(|u| u.id.as_str()).collect::<Vec<_>>(),
            vec!["U_A", "U_B"]
        );
        let filtered = filter_group_dm_users(&users, "U_ME", "ali");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "U_A");

        let mut state = GroupDmModalState::default();
        state.toggle_user("U_A");
        state.toggle_user("U_B");
        assert!(state.is_selected("U_A"));
        assert_eq!(state.selected_user_ids, vec!["U_A", "U_B"]);
        state.toggle_user("U_A");
        assert!(!state.is_selected("U_A"));
        assert_eq!(state.selected_user_ids, vec!["U_B"]);
    }
}
