use crate::app::{CenterStage, NavTab, RightPane, SlackApp};
use crate::components::{avatar_badge, mono_icon, user_avatar};
use fast_slack_core::BackendCommand;
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_rail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let me = self.current_user_profile();
        let total_channel_unreads: u32 = self
            .channels
            .iter()
            .filter(|c| c.kind != fast_slack_core::ChannelKind::Dm)
            .map(|c| c.unread_count)
            .sum();
        let total_dm_unreads: u32 = self
            .channels
            .iter()
            .filter(|c| c.kind == fast_slack_core::ChannelKind::Dm)
            .map(|c| c.unread_count)
            .sum();
        let activity_unreads = self.unread_activity_count();

        div()
            .w(px(70.0)) // Exact Slack IA4 p-tab_rail width
            .h_full()
            .flex_none()
            .bg(t.rail_bg)
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .pt_1()
            .pb_3()
            // Top: Workspace Switcher badge + Primary App Switcher monochrome SVGs
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3p5()
                    .child(
                        avatar_badge(ws.short_name.clone(), ws.accent_hex, 36.0, 8.0, 14.0)
                            .id("workspace-switcher-btn")
                            .when(self.workspace_menu_open, |d| {
                                d.border_2().border_color(rgb(0xFFFFFF))
                            })
                            .when(!self.workspace_menu_open, |d| {
                                d.border_1().border_color(rgba(0xFFFFFF28))
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                this.profile_menu_open = false;
                                cx.notify();
                            })),
                    )
                    .child(self.rail_nav_item(
                        "rail-home",
                        "icons/home.svg",
                        "icons/home-filled.svg",
                        "Home",
                        NavTab::Home,
                        total_channel_unreads,
                        cx,
                    ))
                    .child(self.rail_nav_item(
                        "rail-dms",
                        "icons/dms.svg",
                        "icons/dms-filled.svg",
                        "DMs",
                        NavTab::Dms,
                        total_dm_unreads,
                        cx,
                    ))
                    .child(self.rail_nav_item(
                        "rail-activity",
                        "icons/bell.svg",
                        "icons/bell.svg",
                        "Activity",
                        NavTab::Activity,
                        activity_unreads,
                        cx,
                    ))
                    .child(self.rail_nav_item(
                        "rail-canvases",
                        "icons/canvas.svg",
                        "icons/canvas.svg",
                        "Notes",
                        NavTab::Canvases,
                        0,
                        cx,
                    ))
                    .child(
                        div()
                            .id("rail-more")
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_0p5()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_quick_switcher(window, cx);
                            }))
                            .child(
                                div()
                                    .size(px(36.0))
                                    .rounded(px(8.0))
                                    .hover(|s| s.bg(t.rail_hover_bg))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(mono_icon("icons/more.svg", 20.0, t.rail_text_muted)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.rail_text_muted)
                                    .child("More"),
                            ),
                    ),
            )
            // Bottom: Circular + button, Circular Theme (Moon/Sun) button, and 36x36 User Avatar
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2p5()
                    .child(
                        div()
                            .id("rail-add-btn")
                            .size(px(34.0))
                            .rounded_full()
                            .bg(rgba(0xFFFFFF1F))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFFFF30)))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_quick_switcher(window, cx);
                            }))
                            .child(mono_icon("icons/plus.svg", 17.0, t.rail_text)),
                    )
                    .child(
                        div()
                            .id("rail-theme-btn")
                            .size(px(34.0))
                            .rounded_full()
                            .bg(rgba(0xFFFFFF18))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xFFFFFF2C)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_theme(cx);
                            }))
                            .child(mono_icon(
                                if t.is_dark {
                                    "icons/moon.svg"
                                } else {
                                    "icons/sun.svg"
                                },
                                16.0,
                                t.rail_text_muted,
                            )),
                    )
                    .child(
                        user_avatar(&me.id, me.initials.clone(), me.avatar_color, 36.0, 8.0, 13.0)
                            .id("rail-user-avatar")
                            .relative()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_menu_open = !this.profile_menu_open;
                                this.workspace_menu_open = false;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .right(px(-2.0))
                                    .bottom(px(-2.0))
                                    .size(px(11.0))
                                    .rounded_full()
                                    .bg(if me.online {
                                        t.presence_green
                                    } else {
                                        t.presence_away
                                    })
                                    .border_2()
                                    .border_color(t.rail_bg),
                            ),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn rail_nav_item(
        &self,
        id: &'static str,
        icon_outline: &'static str,
        icon_filled: &'static str,
        label: &'static str,
        tab: NavTab,
        badge: u32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.active_nav == tab;
        let t = self.theme;

        div()
            .id(id)
            .flex()
            .flex_col()
            .items_center()
            .gap_0p5()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if tab == NavTab::Activity {
                    this.open_activity_stage(cx);
                } else {
                    this.active_nav = tab;
                    this.center_stage = CenterStage::Channel;
                    if tab == NavTab::Canvases {
                        this.right_pane = RightPane::Canvas;
                    }
                    cx.notify();
                }
            }))
            .child(
                div()
                    .relative()
                    .size(px(36.0))
                    .rounded(px(8.0))
                    .bg(if active {
                        t.rail_active_bg
                    } else {
                        rgba(0x00000000).into()
                    })
                    .hover(|s| s.bg(t.rail_hover_bg))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mono_icon(
                        if active { icon_filled } else { icon_outline },
                        20.0,
                        if active { t.rail_text } else { t.rail_text_muted },
                    ))
                    .when(badge > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(-4.0))
                                .right(px(-6.0))
                                .h(px(18.0))
                                .px(px(5.0))
                                .rounded_full()
                                .bg(t.mention_red)
                                .border_2()
                                .border_color(t.rail_bg)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(badge.to_string()),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active {
                        t.rail_text
                    } else {
                        t.rail_text_muted
                    })
                    .child(label),
            )
    }

    pub fn render_workspace_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let active_id = self.active_workspace_id.as_str();

        div()
            .id("workspace-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.workspace_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("workspace-popover")
                    .absolute()
                    .left(px(74.0))
                    .top(px(46.0))
                    .w(px(300.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(10.0))
                    .shadow_lg()
                    .py_2()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child("WORKSPACES"),
                    )
                    .children(self.workspaces.iter().enumerate().map(|(ix, ws)| {
                        let wid = ws.id.clone();
                        let remove_wid = ws.id.clone();
                        let selected = wid == active_id;
                        let is_saved_account = self
                            .workspace_accounts
                            .iter()
                            .any(|a| a.team_id == wid);
                        let count = self
                            .channels
                            .iter()
                            .filter(|c| c.workspace_id == wid)
                            .count();
                        div()
                            .id(SharedString::from(format!("ws-opt-{wid}")))
                            .px_3()
                            .py_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_workspace(wid.clone(), cx);
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(avatar_badge(
                                        ws.short_name.clone(),
                                        ws.accent_hex,
                                        32.0,
                                        7.0,
                                        12.0,
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.text_primary)
                                                    .truncate()
                                                    .child(ws.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(t.text_muted)
                                                    .truncate()
                                                    .child(if count > 0 {
                                                        format!("{} · {} channels", ws.domain, count)
                                                    } else {
                                                        ws.domain.clone()
                                                    }),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(if selected {
                                                t.presence_green
                                            } else {
                                                t.text_muted
                                            })
                                            .child(if selected {
                                                "✓".to_string()
                                            } else {
                                                format!("⌘{}", ix + 1)
                                            }),
                                    )
                                    .when(is_saved_account, |d| {
                                        d.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "ws-remove-{remove_wid}"
                                                )))
                                                .size(px(22.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(13.0))
                                                .text_color(t.text_muted)
                                                .hover(|s| {
                                                    s.bg(rgba(0xCD255333))
                                                        .text_color(rgb(0xF87171))
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.remove_workspace(remove_wid.clone(), cx);
                                                }))
                                                .child("×"),
                                        )
                                    }),
                            )
                    }))
                    // Divider + Add Workspace button
                    .child(div().my_1p5().h(px(1.0)).w_full().bg(t.border_subtle))
                    .child(
                        div()
                            .id("ws-add-workspace-btn")
                            .mx_2()
                            .px_2p5()
                            .py_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_auth_screen(true, window, cx);
                            }))
                            .child(
                                div()
                                    .size(px(24.0))
                                    .rounded(px(6.0))
                                    .bg(rgba(0xFFFFFF14))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(mono_icon("icons/plus.svg", 13.0, t.text_primary)),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_primary)
                                    .child("Add workspace"),
                            ),
                    ),
            )
    }

    pub fn render_profile_popover(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let me = self.current_user_profile();
        let is_bot = self.is_bot_mode;
        let is_away = !me.online;
        let muted = self.notifications_muted;

        div()
            .id("profile-popover-backdrop")
            .absolute()
            .inset_0()
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_menu_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("profile-popover")
                    .absolute()
                    .left(px(74.0))
                    .bottom(px(14.0))
                    .w(px(286.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(10.0))
                    .shadow_lg()
                    .py_2()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .px_3()
                            .pb_2p5()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(user_avatar(
                                &me.id,
                                me.initials.clone(),
                                me.avatar_color,
                                36.0,
                                7.0,
                                13.0,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.text_primary)
                                            .truncate()
                                            .child(me.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .truncate()
                                            .child(if me.status_text.is_empty() {
                                                format!("@{}", me.handle)
                                            } else {
                                                format!("{} {}", me.status_emoji, me.status_text)
                                            }),
                                    ),
                            ),
                    )
                    // Status, Presence & Notification controls
                    .child(
                        div()
                            .py_1p5()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .id("prof-set-status-btn")
                                    .mx_2()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .bg(t.canvas_bg)
                                    .hover(|s| s.bg(t.surface_hover))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_status_modal(window, cx);
                                    }))
                                    .child(mono_icon("icons/smile.svg", 14.0, t.text_secondary))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(t.text_primary)
                                            .child(if me.status_text.is_empty() {
                                                "Set status…".to_string()
                                            } else {
                                                "Update your status…".to_string()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("prof-toggle-presence")
                                    .mt_1()
                                    .px_3()
                                    .py_1p5()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let next_away = !is_away;
                                        this.status_modal.is_away = next_away;
                                        if let Some(u) = this.users.get_mut(&this.current_user_id) {
                                            u.online = !next_away;
                                        }
                                        this.backend
                                            .send(BackendCommand::SetPresence { away: next_away });
                                        this.profile_menu_open = false;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .size(px(8.0))
                                                    .rounded_full()
                                                    .bg(if is_away {
                                                        t.presence_away
                                                    } else {
                                                        t.presence_green
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .text_color(t.text_primary)
                                                    .child(if is_away {
                                                        "Set yourself as active"
                                                    } else {
                                                        "Set yourself as away"
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(t.text_muted)
                                            .child(if is_away { "Away" } else { "Active" }),
                                    ),
                            )
                            .child(
                                div()
                                    .id("prof-toggle-mute")
                                    .px_3()
                                    .py_1p5()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_notifications_muted(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(mono_icon(
                                                "icons/bell.svg",
                                                14.0,
                                                if muted {
                                                    t.presence_away
                                                } else {
                                                    t.text_secondary
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .text_size(px(13.5))
                                                    .text_color(t.text_primary)
                                                    .child(if muted {
                                                        "Resume notifications"
                                                    } else {
                                                        "Mute notifications"
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(if muted {
                                                t.presence_away
                                            } else {
                                                t.text_muted
                                            })
                                            .child(if muted { "Muted" } else { "On" }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child("SLACK TOKEN IDENTITY"),
                    )
                    .children(
                        [
                            (
                                fast_slack_core::SlackTokenMode::User,
                                "User Token (xoxp)",
                                "Post & read as your Slack account",
                                !is_bot,
                            ),
                            (
                                fast_slack_core::SlackTokenMode::Bot,
                                "Bot Token (xoxb)",
                                "Post as the Slack App bot",
                                is_bot,
                            ),
                        ]
                        .into_iter()
                        .map(|(mode, name, desc, selected)| {
                            div()
                                .id(SharedString::from(format!("prof-mode-{mode:?}")))
                                .px_3()
                                .py_1p5()
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.switch_token_mode(mode, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .text_color(t.text_primary)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .child(desc),
                                        ),
                                )
                                .when(selected, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.presence_green)
                                            .child("Active"),
                                    )
                                })
                        }),
                    )
                    // Account switching & Sign Out
                    .child(div().my_1p5().h(px(1.0)).w_full().bg(t.border_subtle))
                    .child(
                        div()
                            .id("prof-switch-account")
                            .px_3()
                            .py_1p5()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_auth_screen(true, window, cx);
                            }))
                            .child(mono_icon("icons/plus.svg", 14.0, t.text_secondary))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(t.text_primary)
                                    .child("Switch account / Add workspace…"),
                            ),
                    )
                    .child(
                        div()
                            .id("prof-sign-out")
                            .px_3()
                            .py_1p5()
                            .flex()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(|s| s.bg(rgba(0xCD255326)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sign_out(cx);
                            }))
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xF87171))
                                    .child(format!("Sign out of {}", self.active_workspace().name)),
                            ),
                    ),
            )
    }
}
