use crate::app::{CenterStage, NavTab, SlackApp};
use crate::components::{icon_btn, mono_icon, user_avatar};
use fast_slack_core::{ChannelKind, SlackChannel, UserProfile, expand_shortcodes_in_text};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.active_nav == NavTab::Dms {
            return self.render_dms_sidebar(cx).into_any_element();
        }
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
            .into_any_element()
    }

    /// Slack-authentic **Direct messages** tab sidebar: header with "Unreads" toggle + compose,
    /// live "Find a DM…" filter bar, and rich 2-line preview cards with 36×36 avatars & timestamps.
    fn render_dms_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ws_id = self.active_workspace_id.as_str();
        let filter_q = self.dm_filter_input.read(cx).value().trim().to_lowercase();
        let unreads_only = self.dms_unreads_only;

        let mut dms: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| c.workspace_id == ws_id && c.kind == ChannelKind::Dm)
            .filter(|c| !unreads_only || c.unread_count > 0)
            .filter(|c| {
                filter_q.is_empty()
                    || c.name.to_lowercase().contains(&filter_q)
                    || c.messages
                        .last()
                        .is_some_and(|m| m.text.to_lowercase().contains(&filter_q))
            })
            .collect();

        // Sort newest message first, then unreads, then alphabetically
        dms.sort_by(|a, b| {
            let a_ts = a.messages.last().map(|m| m.id.as_str()).unwrap_or("");
            let b_ts = b.messages.last().map(|m| m.id.as_str()).unwrap_or("");
            b_ts.cmp(a_ts)
                .then_with(|| b.unread_count.cmp(&a.unread_count))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let dm_cards: Vec<_> = dms
            .into_iter()
            .map(|c| self.dm_preview_card(c, cx).into_any_element())
            .collect();

        div()
            .w(px(280.0))
            .h_full()
            .flex_none()
            .bg(t.sidebar_bg)
            .border_r_1()
            .border_color(t.sidebar_border)
            .flex()
            .flex_col()
            // Top header: "Direct messages" + Unreads switch + Compose button
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_3p5()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(17.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.sidebar_text_active)
                            .truncate()
                            .child("Direct messages"),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("dms-unreads-toggle")
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dms_unreads_only = !this.dms_unreads_only;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(if unreads_only {
                                                t.sidebar_text_active
                                            } else {
                                                t.sidebar_text_muted
                                            })
                                            .child("Unreads"),
                                    )
                                    .child(
                                        div()
                                            .w(px(30.0))
                                            .h(px(17.0))
                                            .p(px(2.0))
                                            .rounded_full()
                                            .bg(if unreads_only {
                                                t.presence_green
                                            } else {
                                                rgba(0xFFFFFF24).into()
                                            })
                                            .border_1()
                                            .border_color(if unreads_only {
                                                t.presence_green
                                            } else {
                                                rgba(0xFFFFFF40).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .when(unreads_only, |d| d.justify_end())
                                            .child(
                                                div()
                                                    .size(px(11.0))
                                                    .rounded_full()
                                                    .bg(rgb(0xFFFFFF)),
                                            ),
                                    ),
                            )
                            .child(
                                icon_btn(
                                    "dms-compose-btn",
                                    "icons/compose.svg",
                                    28.0,
                                    15.0,
                                    6.0,
                                    t.sidebar_text,
                                    t.sidebar_hover,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_group_dm_modal(window, cx);
                                })),
                            ),
                    ),
            )
            // Live "Find a DM…" search input
            .child(
                div()
                    .px_3()
                    .pb_2p5()
                    .border_b_1()
                    .border_color(t.sidebar_border)
                    .child(
                        div()
                            .h(px(32.0))
                            .px_2p5()
                            .rounded(px(6.0))
                            .bg(rgba(0x00000028))
                            .border_1()
                            .border_color(rgba(0xFFFFFF22))
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/search.svg", 13.0, t.sidebar_text_muted))
                            .child(div().flex_1().min_w_0().child(self.dm_filter_input.clone())),
                    ),
            )
            // Scrollable rich DM preview cards
            .child(
                div()
                    .id("dms-sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(dm_cards.is_empty(), |d| {
                        d.child(
                            div()
                                .px_4()
                                .py_10()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.sidebar_text_active)
                                        .child(if unreads_only {
                                            "No unread DMs"
                                        } else {
                                            "No matching direct messages"
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(t.sidebar_text_muted)
                                        .child(if unreads_only {
                                            "Toggle Unreads off to view all conversations."
                                        } else {
                                            "Try another name or start a new DM."
                                        }),
                                ),
                        )
                    })
                    .children(dm_cards),
            )
    }

    fn dm_preview_card(&self, ch: &SlackChannel, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let is_active = ch.id == self.active_channel_id;
        let has_unread = ch.unread_count > 0 && !is_active;
        let cid = ch.id.clone();

        let peer_id_opt = ch.dm_peer_id(&self.current_user_id);
        let peer_fallback = peer_id_opt.map(UserProfile::fallback);
        let peer_profile = peer_id_opt
            .and_then(|pid| self.users.get(pid))
            .or(peer_fallback.as_ref());

        let uid = peer_profile.map(|u| u.id.as_str()).unwrap_or("");
        let color = peer_profile.map(|u| u.avatar_color).unwrap_or(0x1264A3);
        let initials = peer_profile
            .map(|u| u.initials.clone())
            .unwrap_or_else(|| "DM".into());
        let online = peer_profile.is_some_and(|u| u.online);

        let last_msg = ch.messages.last();
        let time_label = last_msg
            .map(|m| {
                if m.date_label == "Today" {
                    m.display_time.clone()
                } else {
                    m.date_label.clone()
                }
            })
            .unwrap_or_default();
        let preview_line = last_msg.map(|m| {
            let prefix = if m.user_id == self.current_user_id {
                "You: ".to_string()
            } else {
                format!("{}: ", m.author_name)
            };
            let cleaned = self.clean_dm_preview_text(&m.text);
            if cleaned.is_empty() && !m.files.is_empty() {
                format!("{prefix}Shared {}", m.files[0].name)
            } else {
                format!("{prefix}{cleaned}")
            }
        });

        let card_bg = if is_active {
            t.sidebar_active
        } else {
            rgba(0x00000000).into()
        };
        let cutout_bg = if is_active {
            t.sidebar_active
        } else {
            t.sidebar_bg
        };

        div()
            .id(SharedString::from(format!("dm-card-{cid}")))
            .px_3p5()
            .py_3()
            .bg(card_bg)
            .border_b_1()
            .border_color(t.sidebar_border)
            .flex()
            .items_start()
            .gap_3()
            .cursor_pointer()
            .when(!is_active, |d| d.hover(|s| s.bg(t.sidebar_hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_channel(cid.clone(), cx);
            }))
            // 36x36 avatar with presence dot cutout
            .child(
                user_avatar(uid, initials, color, 36.0, 8.0, 13.0)
                    .flex_none()
                    .mt(px(1.0))
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .right(px(-2.0))
                            .bottom(px(-2.0))
                            .size(px(10.0))
                            .rounded_full()
                            .bg(if online { t.presence_green } else { cutout_bg })
                            .border_2()
                            .border_color(if online {
                                cutout_bg
                            } else {
                                t.sidebar_text_muted
                            }),
                    ),
            )
            // Name + timestamp row and message preview snippet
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
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.5))
                                    .font_weight(if has_unread || is_active {
                                        FontWeight::BOLD
                                    } else {
                                        FontWeight::SEMIBOLD
                                    })
                                    .text_color(t.sidebar_text_active)
                                    .child(ch.name.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .when(!time_label.is_empty(), |d| {
                                        d.child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(if is_active {
                                                    t.sidebar_text_active
                                                } else {
                                                    t.sidebar_text_muted
                                                })
                                                .child(time_label),
                                        )
                                    })
                                    .when(has_unread, |d| {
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
                            ),
                    )
                    .when_some(preview_line, |d, snippet| {
                        d.child(
                            div()
                                .text_size(px(13.0))
                                .line_height(px(18.0))
                                .text_color(if is_active || has_unread {
                                    t.sidebar_text_active
                                } else {
                                    t.sidebar_text
                                })
                                .truncate()
                                .child(snippet),
                        )
                    }),
            )
    }

    fn clean_dm_preview_text(&self, raw: &str) -> String {
        let single_line = raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut out = String::with_capacity(single_line.len());
        let mut rest = single_line.as_str();
        while let Some(start) = rest.find('<') {
            out.push_str(&rest[..start]);
            let after = &rest[start + 1..];
            if let Some(end) = after.find('>') {
                let inner = &after[..end];
                if let Some(u) = inner.strip_prefix('@') {
                    let (uid, fallback) = u.split_once('|').unwrap_or((u, ""));
                    let name = self
                        .users
                        .get(uid)
                        .map(|p| p.name.as_str())
                        .filter(|s| !s.is_empty())
                        .or_else(|| (!fallback.is_empty()).then_some(fallback))
                        .unwrap_or(uid);
                    out.push('@');
                    out.push_str(name);
                } else if let Some(c) = inner.strip_prefix('#') {
                    let (cid, fallback) = c.split_once('|').unwrap_or((c, ""));
                    let name = if !fallback.is_empty() {
                        fallback
                    } else {
                        self.channels
                            .iter()
                            .find(|ch| ch.id == cid)
                            .map(|ch| ch.name.as_str())
                            .unwrap_or(cid)
                    };
                    out.push('#');
                    out.push_str(name);
                } else if let Some((_, label)) = inner.split_once('|') {
                    out.push_str(label);
                } else {
                    out.push_str(inner);
                }
                rest = &after[end + 1..];
            } else {
                out.push_str(&rest[start..]);
                break;
            }
        }
        out.push_str(rest);
        let unescaped = out
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">");
        expand_shortcodes_in_text(&unescaped, &self.custom_emojis)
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
