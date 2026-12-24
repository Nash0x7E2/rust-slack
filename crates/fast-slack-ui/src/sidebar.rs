use crate::app::{CenterStage, NavTab, SlackApp};
use crate::components::{icon_btn, mono_icon, user_avatar};
use fast_slack_core::{ChannelKind, SlackChannel};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws = self.active_workspace();
        let ws_id = self.active_workspace_id.as_str();

        let ws_channels: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == ws_id)
            .collect();

        let starred: Vec<&SlackChannel> = ws_channels.iter().copied().filter(|c| c.starred).collect();
        // Real Slack IA4 groups Public (#) and Private (lock) channels together under "Channels"
        let channels_list: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| matches!(c.kind, ChannelKind::Public | ChannelKind::Private))
            .collect();
        let dms: Vec<&SlackChannel> = ws_channels
            .iter()
            .copied()
            .filter(|c| c.kind == ChannelKind::Dm)
            .collect();

        let show_only_dms = self.active_nav == NavTab::Dms;

        let starred_rows: Vec<_> = if !show_only_dms && self.starred_open {
            starred
                .iter()
                .map(|c| self.channel_row("star", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };
        let channel_rows: Vec<_> = if !show_only_dms && self.channels_open {
            channels_list
                .iter()
                .map(|c| self.channel_row("ch", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };
        let dm_rows: Vec<_> = if self.dms_open {
            dms.iter()
                .map(|c| self.channel_row("dm", c, cx).into_any_element())
                .collect()
        } else {
            Vec::new()
        };

        div()
            .w(px(260.0)) // Exact Slack IA4 sidebar default width
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            .justify_between()
            // Top workspace title bar (49px, 18px Bold title + Filter & Compose SVG buttons)
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_3()
                    .border_b_1()
                    .border_color(t.sidebar_border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("sidebar-ws-title")
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_1p5()
                            .py_1()
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .hover(|s| s.bg(t.sidebar_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.workspace_menu_open = !this.workspace_menu_open;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.sidebar_text_active)
                                    .child(ws.name.clone()),
                            )
                            .child(mono_icon("icons/chevron-down.svg", 14.0, t.sidebar_text_muted)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                icon_btn(
                                    "sidebar-filter-btn",
                                    "icons/filter.svg",
                                    30.0,
                                    16.0,
                                    6.0,
                                    t.sidebar_text,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                })),
                            )
                            .child(
                                icon_btn(
                                    "sidebar-compose-btn",
                                    "icons/compose.svg",
                                    30.0,
                                    16.0,
                                    6.0,
                                    t.sidebar_text,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                })),
                            ),
                    ),
            )
            // Scrollable channel / DM list with Slack's crisp 28px row density
            .child(
                div()
                    .id("sidebar-scroll-area")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sidebar_scroll)
                    .py_2()
                    .flex()
                    .flex_col()
                    // Inline "Find a conversation..." bar (matches Slack Desktop 4.53)
                    .when(!show_only_dms, |d| {
                        d.child(
                            div()
                                .id("sidebar-find-conv")
                                .mx_3()
                                .mt_1()
                                .mb_2p5()
                                .h(px(30.0))
                                .px_2p5()
                                .rounded(px(6.0))
                                .bg(rgba(0x00000028))
                                .border_1()
                                .border_color(rgba(0xFFFFFF1C))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(|s| s.border_color(rgba(0xFFFFFF33)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_quick_switcher(window, cx);
                                }))
                                .child(mono_icon("icons/search.svg", 13.0, t.sidebar_text_muted))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.sidebar_text_muted)
                                        .child("Find a conversation…"),
                                ),
                        )
                        // Quick links (matching Slack Desktop 4.53 order + divider)
                        .child(self.sidebar_quick_link(
                            "ql-unreads",
                            "icons/unread.svg",
                            "Unread messages",
                            false,
                            cx,
                            |this, cx| {
                                if let Some(ch) = this.channels.iter().find(|c| c.unread_count > 0) {
                                    let cid = ch.id.clone();
                                    this.select_channel(cid, cx);
                                }
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-threads",
                            "icons/reply.svg",
                            "Threads",
                            self.center_stage == CenterStage::Threads,
                            cx,
                            |this, cx| {
                                this.open_threads_stage(cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-drafts",
                            "icons/send-draft.svg",
                            "Drafts & sent",
                            self.center_stage == CenterStage::Drafts,
                            cx,
                            |this, cx| {
                                this.open_drafts_stage(cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-canvases",
                            "icons/bookmark.svg",
                            "Saved",
                            false,
                            cx,
                            |this, cx| {
                                this.toggle_canvas_pane(cx);
                            },
                        ))
                        .child(self.sidebar_quick_link(
                            "ql-dirs",
                            "icons/directory.svg",
                            "Directories",
                            false,
                            cx,
                            |this, cx| {
                                this.toggle_canvas_pane(cx);
                            },
                        ))
                        .child(div().my_2().h(px(1.0)).w_full().bg(t.sidebar_border))
                    })
                    // Starred section
                    .when(!show_only_dms && !starred.is_empty(), |d| {
                        d.child(self.section_header(
                            "sec-starred",
                            "Starred",
                            self.starred_open,
                            cx,
                            |this| this.starred_open = !this.starred_open,
                        ))
                        .children(starred_rows)
                        .child(div().h(px(10.0)))
                    })
                    // Channels (public # + private lock unified like modern Slack)
                    .when(!show_only_dms, |d| {
                        d.child(self.section_header(
                            "sec-channels",
                            "Channels",
                            self.channels_open,
                            cx,
                            |this| this.channels_open = !this.channels_open,
                        ))
                        .children(channel_rows)
                        .when(self.channels_open, |d| {
                            d.child(
                                div()
                                    .id("add-channels-row")
                                    .mx_2()
                                    .px_2p5()
                                    .h(px(28.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_hover))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_create_channel_modal(window, cx);
                                    }))
                                    .child(
                                        div()
                                            .size(px(18.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xFFFFFF12))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon(
                                                "icons/plus.svg",
                                                12.0,
                                                t.sidebar_text_muted,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .text_color(t.sidebar_text_muted)
                                            .child("Add channels"),
                                    ),
                            )
                        })
                        .child(div().h(px(10.0)))
                    })
                    // Direct Messages header + `+` Group DM modal trigger (aligned with Channels)
                    .child(
                        div()
                            .pr_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex_1()
                                    .child(self.section_header(
                                        "sec-dms",
                                        "Direct messages",
                                        self.dms_open,
                                        cx,
                                        |this| this.dms_open = !this.dms_open,
                                    )),
                            )
                            .child(
                                icon_btn(
                                    "sidebar-new-dm-btn",
                                    "icons/plus.svg",
                                    24.0,
                                    13.0,
                                    5.0,
                                    t.sidebar_text_muted,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_group_dm_modal(window, cx);
                                })),
                            ),
                    )
                    .children(dm_rows)
                    .when(self.dms_open, |d| {
                        d.child(
                            div()
                                .id("sidebar-invite-people-row")
                                .mx_2()
                                .px_2p5()
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .gap_2()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.sidebar_hover))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_group_dm_modal(window, cx);
                                }))
                                .child(
                                    div()
                                        .size(px(18.0))
                                        .rounded(px(4.0))
                                        .bg(rgba(0xFFFFFF12))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(mono_icon(
                                            "icons/plus.svg",
                                            12.0,
                                            t.sidebar_text_muted,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .text_color(t.sidebar_text_muted)
                                        .child("New message"),
                                ),
                        )
                    }),
            )
    }

    fn sidebar_quick_link(
        &self,
        id: &'static str,
        icon_path: &'static str,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .mx_2()
            .px_2p5()
            .h(px(28.0))
            .rounded(px(6.0))
            .bg(if active {
                t.sidebar_active
            } else {
                rgba(0x00000000).into()
            })
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(15.0))
            .text_color(if active {
                t.sidebar_text_active
            } else {
                t.sidebar_text
            })
            .cursor_pointer()
            .when(!active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(mono_icon(
                icon_path,
                16.0,
                if active {
                    t.sidebar_text_active
                } else {
                    t.sidebar_text_muted
                },
            ))
            .child(label)
    }

    fn section_header(
        &self,
        id: &'static str,
        title: &'static str,
        open: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut SlackApp) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .mx_2()
            .px_2()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_1p5()
            .text_size(px(14.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.sidebar_text_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.sidebar_hover).text_color(t.sidebar_text))
            .on_click(cx.listener(move |this, _, _, cx| {
                toggle(this);
                cx.notify();
            }))
            .child(mono_icon(
                if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                },
                13.0,
                t.sidebar_text_muted,
            ))
            .child(title)
    }

    fn channel_row(
        &self,
        ns: &'static str,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let is_active = ch.id == self.active_channel_id;
        let has_unread = ch.unread_count > 0 && !is_active;
        // Slack shows red count pill on DMs/mentions; regular channels use bold white text only
        let show_red_pill = has_unread && ch.kind == ChannelKind::Dm;
        let cid = ch.id.clone();

        let peer_id_opt = ch.dm_peer_id(&self.current_user_id);
        let peer_fallback = peer_id_opt.map(fast_slack_core::UserProfile::fallback);
        let peer_profile = peer_id_opt
            .and_then(|pid| self.users.get(pid))
            .or(peer_fallback.as_ref());
        let icon_color = if is_active || has_unread {
            t.sidebar_text_active
        } else {
            t.sidebar_text_muted
        };

        div()
            .id(SharedString::from(format!("{ns}-{cid}")))
            .mx_2()
            .px_2p5()
            .h(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .bg(if is_active {
                t.sidebar_active
            } else {
                rgba(0x00000000).into()
            })
            .when(!is_active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_channel(cid.clone(), cx);
            }))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .pr_1p5()
                    .child(match ch.kind {
                        ChannelKind::Public => {
                            mono_icon("icons/hash.svg", 15.0, icon_color).into_any_element()
                        }
                        ChannelKind::Private => {
                            mono_icon("icons/lock.svg", 14.0, icon_color).into_any_element()
                        }
                        ChannelKind::Dm => {
                            let uid = peer_profile.map(|u| u.id.as_str()).unwrap_or("");
                            let color = peer_profile.map(|u| u.avatar_color).unwrap_or(0x1264A3);
                            let initials = peer_profile
                                .map(|u| u.initials.clone())
                                .unwrap_or_else(|| "DM".into());
                            let online = peer_profile.is_some_and(|u| u.online);
                            let row_bg = if is_active {
                                t.sidebar_active
                            } else {
                                t.sidebar_bg
                            };
                            user_avatar(uid, initials, color, 20.0, 4.0, 10.0)
                                .relative()
                                .child(
                                    div()
                                        .absolute()
                                        .right(px(-2.0))
                                        .bottom(px(-2.0))
                                        .size(px(8.0))
                                        .rounded_full()
                                        .bg(if online { t.presence_green } else { row_bg })
                                        .border_1()
                                        .border_color(if online {
                                            row_bg
                                        } else {
                                            t.sidebar_text_muted
                                        }),
                                )
                                .into_any_element()
                        }
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_size(px(15.0))
                            .truncate()
                            .font_weight(if has_unread {
                                FontWeight::BOLD
                            } else if is_active {
                                FontWeight::MEDIUM
                            } else {
                                FontWeight::NORMAL
                            })
                            .text_color(if is_active || has_unread {
                                t.sidebar_text_active
                            } else {
                                t.sidebar_text
                            })
                            .child(ch.name.clone()),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when(show_red_pill, |d| {
                        d.child(
                            div()
                                .h(px(18.0))
                                .px(px(6.0))
                                .rounded_full()
                                .bg(t.mention_red)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xFFFFFF))
                                .child(ch.unread_count.to_string()),
                        )
                    }),
            )
    }
}
