use crate::app::{EmojiPickerTarget, RightPane, SlackApp};
use crate::assets::has_dynamic_asset;
use crate::channel_details::ChannelDetailsTab;
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::context_menu::format_reaction_tooltip;
use crate::markdown::{MrkdwnContext, render_slack_markdown};
use crate::media_viewer::{format_file_size, render_inline_image_card};
use crate::theme::SlackTheme;
use crate::unfurl::{render_block_cards, render_unfurls};
use fast_slack_core::{
    ChannelKind, ResolvedEmoji, SlackChannel, SlackMessage, render_reaction_glyph,
    resolve_shortcode,
};
use gpui::{
    Context, FontWeight, MouseButton, ObjectFit, SharedString, Window, div, img, prelude::*, px,
    rgb, rgba,
};
use std::rc::Rc;

struct ReactionTooltip {
    text: SharedString,
    theme: SlackTheme,
}

impl Render for ReactionTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2p5()
            .py_1()
            .rounded(px(6.0))
            .bg(rgba(0x111418F2))
            .border_1()
            .border_color(self.theme.border)
            .shadow_md()
            .text_size(px(12.0))
            .text_color(rgb(0xFFFFFF))
            .child(self.text.clone())
    }
}

impl SlackApp {
    pub fn render_message_stage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let show_join_bar = self
            .active_channel()
            .is_some_and(|c| !c.is_member && c.kind == ChannelKind::Public);
        let join_ch_name = self
            .active_channel()
            .map(|c| c.name.clone())
            .unwrap_or_default();

        let header = self
            .render_channel_header(self.active_channel(), cx)
            .into_any_element();
        let tabs = self.render_channel_tabs(cx).into_any_element();
        let feed = self.render_feed_scroll(cx).into_any_element();
        let footer = if show_join_bar {
            div()
                .mx_5()
                .mb_4()
                .p_4()
                .rounded(px(10.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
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
                                .text_size(px(15.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child(format!("You are viewing #{join_ch_name}")),
                        )
                        .child(
                            div()
                                .text_size(px(13.0))
                                .text_color(t.text_muted)
                                .child("Join the channel to read history and send messages."),
                        ),
                )
                .child(
                    div()
                        .id("join-channel-btn")
                        .px_4()
                        .py_2()
                        .rounded(px(6.0))
                        .bg(t.send_green)
                        .hover(|s| s.bg(t.send_green_hover))
                        .text_size(px(13.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xFFFFFF))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.join_active_channel(cx);
                        }))
                        .child("Join Channel"),
                )
                .into_any_element()
        } else {
            self.render_composer(window, cx).into_any_element()
        };

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // 1. Channel / DM Header (49px, Slack IA4 layout)
            .child(header)
            // 2. Signature Slack IA4 36px Channel Tabs / Bookmarks Bar
            .child(tabs)
            // Optional error banner with dismiss button
            .when_some(self.status_error.as_deref(), |d, err| {
                d.child(
                    div()
                        .px_5()
                        .py_1p5()
                        .bg(rgba(0xCD255333))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(rgb(0xFCA5A5))
                                .child(err.to_string()),
                        )
                        .child(
                            div()
                                .id("dismiss-error-btn")
                                .px_1p5()
                                .rounded(px(4.0))
                                .text_size(px(12.0))
                                .text_color(rgb(0xFCA5A5))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgba(0xFFFFFF18)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.status_error = None;
                                    cx.notify();
                                }))
                                .child("×"),
                        ),
                )
            })
            // 3. Scrollable Message Feed
            .child(feed)
            // 4. Join Channel Bar OR Composer Card
            .child(footer)
    }

    fn render_channel_header(
        &self,
        ch: Option<&SlackChannel>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let is_dm = ch.is_some_and(|c| c.kind == ChannelKind::Dm);
        let dm_peer = ch
            .and_then(|c| c.dm_peer_id(&self.current_user_id))
            .map(|pid| {
                self.users
                    .get(pid)
                    .cloned()
                    .unwrap_or_else(|| fast_slack_core::UserProfile::fallback(pid))
            });
        let mut member_avatars: Vec<(String, String, u32)> = ch
            .filter(|c| c.kind != ChannelKind::Dm)
            .map(|c| {
                c.member_ids
                    .iter()
                    .take(3)
                    .map(|id| {
                        self.users
                            .get(id)
                            .map(|u| (id.clone(), u.initials.clone(), u.avatar_color))
                            .unwrap_or_else(|| {
                                (
                                    id.clone(),
                                    id.chars().take(2).collect::<String>().to_uppercase(),
                                    0x1264A3,
                                )
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if member_avatars.is_empty() && ch.is_some_and(|c| c.kind != ChannelKind::Dm && c.is_member)
        {
            let me = self.current_user_profile();
            member_avatars.push((me.id.clone(), me.initials.clone(), me.avatar_color));
        }

        div()
            .h(px(49.0))
            .flex_none()
            .px_5()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    // Star toggle on the FAR LEFT before title (exact match to Slack 4.53!)
                    .when_some(ch, |d, c| {
                        d.child(
                            icon_btn(
                                "header-star-btn",
                                if c.starred {
                                    "icons/star-filled.svg"
                                } else {
                                    "icons/star.svg"
                                },
                                24.0,
                                15.0,
                                4.0,
                                if c.starred {
                                    rgb(0xECB22E).into()
                                } else {
                                    t.text_muted
                                },
                                t.surface_hover,
                            )
                            .flex_none()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_active_channel_star(cx);
                            })),
                        )
                    })
                    .child(
                        div()
                            .id("header-channel-title-btn")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_channel_details(ChannelDetailsTab::About, cx);
                            }))
                            .child(match ch {
                                Some(c) => match c.kind {
                                    ChannelKind::Public => {
                                        mono_icon("icons/hash.svg", 16.0, t.text_primary)
                                            .flex_none()
                                            .into_any_element()
                                    }
                                    ChannelKind::Private => {
                                        mono_icon("icons/lock.svg", 15.0, t.text_primary)
                                            .flex_none()
                                            .into_any_element()
                                    }
                                    ChannelKind::Dm => {
                                        if let Some(peer) = dm_peer.as_ref() {
                                            user_avatar(
                                                &peer.id,
                                                peer.initials.clone(),
                                                peer.avatar_color,
                                                24.0,
                                                5.0,
                                                10.0,
                                            )
                                            .flex_none()
                                            .relative()
                                            .child(
                                                div()
                                                    .absolute()
                                                    .right(px(-2.0))
                                                    .bottom(px(-2.0))
                                                    .size(px(9.0))
                                                    .rounded_full()
                                                    .bg(if peer.online {
                                                        t.presence_green
                                                    } else {
                                                        t.canvas_bg
                                                    })
                                                    .border_2()
                                                    .border_color(if peer.online {
                                                        t.canvas_bg
                                                    } else {
                                                        t.text_muted
                                                    }),
                                            )
                                            .into_any_element()
                                        } else {
                                            div().into_any_element()
                                        }
                                    }
                                },
                                None => div().into_any_element(),
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(match ch {
                                        Some(c) => c.name.clone(),
                                        None => "Loading…".into(),
                                    }),
                            )
                            .when(!is_dm, |d| {
                                d.child(
                                    mono_icon("icons/chevron-down.svg", 12.0, t.text_muted)
                                        .flex_none(),
                                )
                            }),
                    ),
            )
            // Right: Clean borderless Slack 4.53 actions (overlapping avatars+count on channels only, 🔔, 🔍, ⋮)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when_some(ch.filter(|c| c.kind != ChannelKind::Dm), |d, c| {
                        let member_count = self
                            .channel_members
                            .get(&c.id)
                            .map(|m| m.len())
                            .unwrap_or_else(|| c.member_ids.len().max(c.member_count as usize));
                        d.child(
                            div()
                                .id("header-members-btn")
                                .h(px(28.0))
                                .px_1p5()
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(t.border_subtle)
                                .hover(|s| s.bg(t.surface_hover))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.open_channel_details(ChannelDetailsTab::Members, cx);
                                }))
                                .child(div().flex().items_center().children(
                                    member_avatars.into_iter().enumerate().map(
                                        |(idx, (uid, init, col))| {
                                            user_avatar(&uid, init, col, 20.0, 4.0, 9.0)
                                                .when(idx > 0, |x| x.ml(px(-4.0)))
                                                .border_1()
                                                .border_color(t.canvas_bg)
                                        },
                                    ),
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_secondary)
                                        .child(member_count.to_string()),
                                ),
                        )
                    })
                    .child(
                        icon_btn(
                            "header-bell-btn",
                            "icons/bell.svg",
                            28.0,
                            16.0,
                            6.0,
                            if self.notifications_muted {
                                t.presence_away
                            } else {
                                t.text_secondary
                            },
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_notifications_muted(cx);
                        })),
                    )
                    .child(
                        icon_btn(
                            "header-search-btn",
                            "icons/search.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_search_pane(window, cx);
                        })),
                    )
                    .child(
                        icon_btn(
                            "header-more-btn",
                            "icons/more-vert.svg",
                            28.0,
                            16.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_channel_details(ChannelDetailsTab::Pins, cx);
                        })),
                    ),
            )
    }

    fn render_channel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let canvas_tab_active = self.right_pane == RightPane::Canvas;
        let is_dm = self
            .active_channel()
            .is_some_and(|c| c.kind == ChannelKind::Dm);

        div()
            .h(px(36.0))
            .flex_none()
            .overflow_hidden()
            .px_5()
            .border_b_1()
            .border_color(t.border_subtle)
            .flex()
            .items_center()
            .gap_3()
            .child(self.channel_tab_item(
                "tab-messages",
                "icons/dms-filled.svg",
                "Messages",
                !canvas_tab_active,
                cx,
                |this, cx| {
                    if this.right_pane == RightPane::Canvas {
                        this.right_pane = RightPane::None;
                        cx.notify();
                    }
                },
            ))
            .child(self.channel_tab_item(
                "tab-canvas",
                "icons/canvas.svg",
                if is_dm { "Add canvas" } else { "Canvas" },
                canvas_tab_active,
                cx,
                |this, cx| {
                    this.toggle_canvas_pane(cx);
                },
            ))
            .when(!is_dm, |d| {
                d.child(self.channel_tab_item(
                    "tab-files",
                    "icons/files.svg",
                    "Files and links",
                    false,
                    cx,
                    |this, cx| {
                        this.toggle_canvas_pane(cx);
                    },
                ))
            })
            .child(
                icon_btn(
                    "tab-add",
                    "icons/plus.svg",
                    24.0,
                    14.0,
                    4.0,
                    t.text_muted,
                    t.surface_hover,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_quick_switcher(window, cx);
                })),
            )
    }

    fn render_feed_scroll(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let anchor_id = self.scroll_to_anchor_msg_id.take();
        let is_loading_older = self.loading_older_channel.as_deref()
            == Some(self.active_channel_id.as_str());

        let mut elements: Vec<gpui::AnyElement> = Vec::new();
        let mut scroll_anchor_idx: Option<usize> = None;

        if let Some(c) = self.active_channel() {
            let mut prev_date: &str = "";
            let mut prev_author: &str = "";
            elements.reserve(c.messages.len() + 4);

            // Top flex spacer anchors sparse channels & DMs to the bottom above the composer,
            // matching Slack Desktop's signature bottom-aligned timeline.
            elements.push(div().flex_1().min_h(px(12.0)).into_any_element());

            // Slack-authentic channel / DM intro hero
            elements.push(self.render_channel_intro_hero(c, cx).into_any_element());

            if c.has_more_history {
                elements.push(
                    div()
                        .px_5()
                        .pb_3()
                        .flex()
                        .child(
                            div()
                                .id("load-older-msgs-btn")
                                .px_3()
                                .py_1()
                                .rounded(px(6.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .hover(|s| s.bg(t.surface_hover))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.link_blue)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.load_older_messages(cx);
                                }))
                                .child(if is_loading_older {
                                    "Loading older messages…"
                                } else {
                                    "Load older messages…"
                                }),
                        )
                        .into_any_element(),
                );
            }

            let unread_marker = self
                .unread_marker_ts
                .get(&c.id)
                .map(|s| s.as_str())
                .or_else(|| {
                    (c.unread_count > 0)
                        .then_some(c.last_read_ts.as_deref())
                        .flatten()
                });
            let mut new_divider_shown = false;

            for msg in &c.messages {
                if msg.date_label.as_str() != prev_date {
                    prev_date = msg.date_label.as_str();
                    prev_author = "";
                    elements.push(self.render_date_divider(prev_date).into_any_element());
                }
                if !new_divider_shown
                    && let Some(marker_ts) = unread_marker
                    && !msg.pending
                    && msg.id.as_str() > marker_ts
                {
                    new_divider_shown = true;
                    prev_author = "";
                    elements.push(self.render_new_messages_divider().into_any_element());
                }
                if anchor_id.as_deref() == Some(msg.id.as_str()) {
                    scroll_anchor_idx = Some(elements.len());
                }
                if msg.is_system {
                    prev_author = "";
                    elements.push(self.render_system_message_row(msg, cx).into_any_element());
                    continue;
                }
                let compact = msg.user_id.as_str() == prev_author;
                prev_author = msg.user_id.as_str();
                elements.push(self.render_message_row(msg, compact, cx).into_any_element());
            }

            if self.bench_scroll_active {
                for i in 0..80 {
                    elements.push(
                        div()
                            .px_5()
                            .py_1p5()
                            .text_size(px(15.0))
                            .text_color(t.text_secondary)
                            .child(format!(
                                "Benchmark timeline row #{i} — 120Hz Metal scroll verification"
                            ))
                            .into_any_element(),
                    );
                }
            }
        }

        if let Some(idx) = scroll_anchor_idx {
            self.feed_scroll.scroll_to_top_of_item(idx);
        }

        div()
            .id("message-feed-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.feed_scroll)
            .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                this.maybe_auto_load_older(cx);
            }))
            .py_3()
            .flex()
            .flex_col()
            .children(elements)
    }

    fn render_channel_intro_hero(
        &self,
        c: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        if c.kind == ChannelKind::Dm {
            let is_self = c.is_self_dm(&self.current_user_id);
            let peer = c
                .dm_peer_id(&self.current_user_id)
                .map(|pid| {
                    self.users
                        .get(pid)
                        .cloned()
                        .unwrap_or_else(|| fast_slack_core::UserProfile::fallback(pid))
                })
                .unwrap_or_else(|| self.current_user_profile().into_owned());

            let subtitle = if is_self {
                "This is your space. Draft messages, list your to-dos, or keep links and files handy. You can also talk to yourself here, but please bear in mind you'll have to supply both sides of the conversation.".to_string()
            } else if !c.topic.is_empty() {
                c.topic.clone()
            } else {
                format!(
                    "This conversation is just between @{} and you. Check out their profile to learn more about them.",
                    peer.handle
                )
            };

            return div()
                .flex_none()
                .px_5()
                .pt_6()
                .pb_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(user_avatar(
                            &peer.id,
                            peer.initials.clone(),
                            peer.avatar_color,
                            56.0,
                            10.0,
                            20.0,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .text_size(px(18.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child(c.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .size(px(9.0))
                                                .rounded_full()
                                                .bg(if peer.online {
                                                    t.presence_green
                                                } else {
                                                    rgba(0x00000000).into()
                                                })
                                                .border_1()
                                                .border_color(if peer.online {
                                                    t.presence_green
                                                } else {
                                                    t.text_muted
                                                }),
                                        ),
                                )
                                .when(!peer.title.is_empty() && peer.title != "Workspace Member", |d| {
                                    d.child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(t.text_muted)
                                            .child(peer.title.clone()),
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .max_w(px(560.0))
                        .text_size(px(15.0))
                        .line_height(px(22.0))
                        .text_color(t.text_secondary)
                        .child(subtitle),
                )
                .when(is_self, |d| {
                    d.child(
                        div().flex().child(
                            div()
                                .id("hero-edit-status-btn")
                                .px_3()
                                .py_1p5()
                                .rounded(px(6.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .hover(|s| s.bg(t.surface_hover))
                                .text_size(px(13.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_status_modal(window, cx);
                                }))
                                .child("Set status"),
                        ),
                    )
                })
                .into_any_element();
        }

        let heading = match c.kind {
            ChannelKind::Public => format!("# {}", c.name),
            ChannelKind::Private => format!("🔒 {}", c.name),
            ChannelKind::Dm => c.name.clone(),
        };
        let subtitle = if !c.topic.is_empty() {
            c.topic.clone()
        } else {
            format!("This is the very beginning of the #{} channel.", c.name)
        };

        div()
            .flex_none()
            .px_5()
            .pt_6()
            .pb_4()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_size(px(22.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(heading),
            )
            .child(
                div()
                    .max_w(px(560.0))
                    .text_size(px(14.5))
                    .line_height(px(21.0))
                    .text_color(t.text_secondary)
                    .child(subtitle),
            )
            .into_any_element()
    }

    fn channel_tab_item(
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
            .h_full()
            .mb(px(-1.0))
            .px_1()
            .flex()
            .items_center()
            .gap_1p5()
            .border_b_2()
            .border_color(if active {
                t.text_primary
            } else {
                rgba(0x00000000).into()
            })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| on_click(this, cx)))
            .child(mono_icon(
                icon_path,
                14.0,
                if active { t.text_primary } else { t.text_muted },
            ))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(if active {
                        t.text_primary
                    } else {
                        t.text_secondary
                    })
                    .child(label),
            )
    }

    /// Slack's signature red unread hairline (`———————————— New`) rendered above the first new message.
    fn render_new_messages_divider(&self) -> impl IntoElement {
        let t = self.theme;
        div()
            .my_1p5()
            .w_full()
            .flex()
            .items_center()
            .child(div().flex_1().h(px(1.0)).bg(t.mention_red))
            .child(
                div()
                    .pl_2()
                    .pr_4()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.mention_red)
                    .child("New"),
            )
    }

    /// Compact Slack system event row (`Nash - Rust joined #all-rust-testing. 5:39 PM`).
    fn render_system_message_row(
        &self,
        msg: &SlackMessage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let weak_user = cx.weak_entity();
        let weak_chan = cx.weak_entity();
        let md_ctx = MrkdwnContext {
            users: &self.users,
            channels: &self.channels,
            custom_emojis: &self.custom_emojis,
            current_user_id: &self.current_user_id,
            on_user_mention: Some(Rc::new(move |uid, _window, cx| {
                let _ = weak_user.update(cx, |this, cx| {
                    this.open_user_profile(uid, cx);
                });
            })),
            on_channel_mention: Some(Rc::new(move |cid, _window, cx| {
                let _ = weak_chan.update(cx, |this, cx| {
                    this.select_channel(cid, cx);
                });
            })),
        };
        div()
            .px_5()
            .py_1p5()
            .flex()
            .items_center()
            .gap_2p5()
            .child(
                div()
                    .w(px(36.0))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(mono_icon("icons/directory.svg", 16.0, t.text_muted)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t.text_secondary)
                            .child(render_slack_markdown(&msg.text, &md_ctx, t)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(msg.display_time.clone()),
                    ),
            )
    }

    /// Flush Slack date divider with chevron (`Today ▾`), exact match to Slack 4.53.
    fn render_date_divider(&self, label: &str) -> impl IntoElement {
        let t = self.theme;
        div()
            .my_3()
            .w_full()
            .flex()
            .items_center()
            .child(div().flex_1().h(px(1.0)).bg(t.border))
            .child(
                div()
                    .h(px(28.0))
                    .px_3p5()
                    .rounded_full()
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.text_primary)
                    .child(label.to_string())
                    .child(mono_icon("icons/chevron-down.svg", 11.0, t.text_muted)),
            )
            .child(div().flex_1().h(px(1.0)).bg(t.border))
    }

    pub fn render_message_row(
        &self,
        msg: &SlackMessage,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg.id.clone();
        let ch_id = msg.channel_id.clone();
        let is_own_message = msg.user_id == self.current_user_id && !msg.pending;
        let is_editing = self
            .editing_message
            .as_ref()
            .is_some_and(|(cid, id)| cid == &ch_id && id == &mid);
        let weak_user = cx.weak_entity();
        let weak_chan = cx.weak_entity();
        let md_ctx = MrkdwnContext {
            users: &self.users,
            channels: &self.channels,
            custom_emojis: &self.custom_emojis,
            current_user_id: &self.current_user_id,
            on_user_mention: Some(Rc::new(move |uid, _window, cx| {
                let _ = weak_user.update(cx, |this, cx| {
                    this.open_user_profile(uid, cx);
                });
            })),
            on_channel_mention: Some(Rc::new(move |cid, _window, cx| {
                let _ = weak_chan.update(cx, |this, cx| {
                    this.select_channel(cid, cx);
                });
            })),
        };
        let author_uid_avatar = msg.user_id.clone();
        let author_uid_name = msg.user_id.clone();
        let mid_avatar = mid.clone();
        let mid_name = mid.clone();
        let short_time = msg
            .display_time
            .split_whitespace()
            .next()
            .unwrap_or(&msg.display_time)
            .to_string();
        let reacted = |kind: &str| {
            msg.reactions
                .iter()
                .any(|r| r.kind == kind && r.reacted_by_me)
        };

        let is_selected = self
            .selected_message
            .as_ref()
            .is_some_and(|(cid, id)| cid == &ch_id && id == &mid);
        let sel_ch_id = ch_id.clone();
        let sel_mid = mid.clone();
        let ctx_ch_id = ch_id.clone();
        let ctx_mid = mid.clone();
        let ctx_text = msg.text.clone();
        let more_ch_id = ch_id.clone();
        let more_mid = mid.clone();
        let more_text = msg.text.clone();

        div()
            .id(SharedString::from(format!("msg-{mid}")))
            .group("msg-row")
            .relative()
            .px_5()
            .pt(if compact { px(1.5) } else { px(8.0) })
            .pb(px(2.0))
            .when(is_selected, |d| {
                d.bg(t.reaction_active_bg)
                    .border_l_2()
                    .border_color(t.link_blue)
            })
            .when(!is_selected, |d| d.hover(|s| s.bg(t.row_hover)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected_message = Some((sel_ch_id.clone(), sel_mid.clone()));
                let fh = this.focus_handle.clone();
                window.focus(&fh);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, _, cx| {
                    this.open_message_context_menu(
                        ctx_ch_id.clone(),
                        ctx_mid.clone(),
                        ctx_text.clone(),
                        is_own_message,
                        cx,
                    );
                }),
            )
            .flex()
            .items_start()
            .gap_2p5()
            .when(msg.pending, |d| d.opacity(0.65))
            // Left gutter: 36x36 rounded(8px) avatar OR hover-only compact timestamp
            .child(if compact {
                div()
                    .w(px(36.0))
                    .flex_none()
                    .pt(px(4.0))
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .text_right()
                    .opacity(0.0)
                    .group_hover("msg-row", |s| s.opacity(1.0))
                    .child(short_time)
                    .into_any_element()
            } else {
                user_avatar(
                    &msg.user_id,
                    msg.author_initials.clone(),
                    msg.author_color,
                    36.0,
                    8.0,
                    13.0,
                )
                .id(SharedString::from(format!("msg-avatar-{mid_avatar}")))
                .flex_none()
                .mt(px(2.0))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_user_profile(author_uid_avatar.clone(), cx);
                }))
                .into_any_element()
            })
            // Right column: author header, formatted markdown body, reactions, thread reply bar
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .when(!compact, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap_2()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("msg-author-{mid_name}")))
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.open_user_profile(author_uid_name.clone(), cx);
                                        }))
                                        .child(msg.author_name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child(msg.display_time.clone()),
                                )
                                .when(msg.edited, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.text_muted)
                                            .child("(edited)"),
                                    )
                                }),
                        )
                    })
                    .child({
                        if is_editing {
                            div()
                                .mt_1()
                                .p_2p5()
                                .rounded(px(8.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.composer_border_focused)
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(self.edit_input.clone())
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("edit-msg-cancel")
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(5.0))
                                                .border_1()
                                                .border_color(t.border)
                                                .text_size(px(12.0))
                                                .text_color(t.text_secondary)
                                                .cursor_pointer()
                                                .hover(|s| s.bg(t.surface_hover))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.cancel_editing_message(cx);
                                                }))
                                                .child("Cancel"),
                                        )
                                        .child(
                                            div()
                                                .id("edit-msg-save")
                                                .px_3()
                                                .py_1()
                                                .rounded(px(5.0))
                                                .bg(t.send_green)
                                                .hover(|s| s.bg(t.send_green_hover))
                                                .text_size(px(12.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .cursor_pointer()
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    let txt = this
                                                        .edit_input
                                                        .read(cx)
                                                        .value()
                                                        .to_string();
                                                    this.submit_edit_message(txt, cx);
                                                }))
                                                .child("Save Changes"),
                                        ),
                                )
                                .into_any_element()
                        } else {
                            render_slack_markdown(&msg.text, &md_ctx, t).into_any_element()
                        }
                    })
                    .when(!msg.files.is_empty(), |d| {
                        d.child(
                            div()
                                .mt_1()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .children(msg.files.iter().map(|f| {
                                    if f.is_image {
                                        let has_asset = f
                                            .thumb_asset_key
                                            .as_deref()
                                            .is_some_and(has_dynamic_asset);
                                        let weak = cx.weak_entity();
                                        return render_inline_image_card(
                                            f,
                                            has_asset,
                                            t,
                                            move |media, _, cx| {
                                                let _ = weak.update(cx, |this, cx| {
                                                    this.lightbox_media = Some(media);
                                                    cx.notify();
                                                });
                                            },
                                            |url, _, cx| {
                                                cx.open_url(&url);
                                            },
                                        )
                                        .into_any_element();
                                    }
                                    let url_opt = f.url.clone();
                                    let size_label = format_file_size(f.size);
                                    div()
                                        .id(SharedString::from(format!("file-card-{}", f.id)))
                                        .max_w(px(360.0))
                                        .px_3()
                                        .py_2()
                                        .rounded(px(8.0))
                                        .bg(t.surface_bg)
                                        .border_1()
                                        .border_color(t.border)
                                        .hover(|s| s.bg(t.surface_hover))
                                        .flex()
                                        .items_center()
                                        .gap_2p5()
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            if let Some(url) = &url_opt {
                                                cx.open_url(url);
                                            }
                                        })
                                        .child(mono_icon("icons/files.svg", 16.0, t.link_blue))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .flex()
                                                .flex_col()
                                                .child(
                                                    div()
                                                        .text_size(px(13.0))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(t.text_primary)
                                                        .truncate()
                                                        .child(f.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(t.text_muted)
                                                        .child(format!(
                                                            "{} · {size_label}",
                                                            if f.mimetype.is_empty() {
                                                                "File"
                                                            } else {
                                                                &f.mimetype
                                                            }
                                                        )),
                                                ),
                                        )
                                        .into_any_element()
                                })),
                        )
                    })
                    .when(!msg.unfurls.is_empty(), |d| {
                        d.child(render_unfurls(&msg.unfurls, t))
                    })
                    .when(!msg.blocks.is_empty(), |d| {
                        d.child(render_block_cards(&msg.blocks, t))
                    })
                    .when(!msg.reactions.is_empty(), |d| {
                        let add_ch = ch_id.clone();
                        let add_mid = mid.clone();
                        d.child(
                            div()
                                .mt_1()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap_1()
                                .children(msg.reactions.iter().map(|r| {
                                    let r_mid = mid.clone();
                                    let r_kind = r.kind.clone();
                                    let r_me = r.reacted_by_me;
                                    let custom_img_key = match resolve_shortcode(&r.kind, &self.custom_emojis) {
                                        Some(ResolvedEmoji::CustomImage { name, .. }) => {
                                            let key = format!("remote/emoji/{name}");
                                            has_dynamic_asset(&key).then_some(key)
                                        }
                                        _ => None,
                                    };
                                    let glyph = render_reaction_glyph(&r.kind, &self.custom_emojis);
                                    let tooltip_text = SharedString::from(format_reaction_tooltip(
                                        r,
                                        &self.users,
                                        &self.current_user_id,
                                    ));
                                    div()
                                        .id(SharedString::from(format!("react-{r_mid}-{r_kind}")))
                                        .h(px(24.0))
                                        .px_2()
                                        .rounded_full()
                                        .bg(if r_me {
                                            t.reaction_active_bg
                                        } else {
                                            t.reaction_bg
                                        })
                                        .border_1()
                                        .border_color(if r_me {
                                            t.reaction_active_border
                                        } else {
                                            t.border_subtle
                                        })
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_size(px(12.0))
                                        .text_color(t.text_primary)
                                        .cursor_pointer()
                                        .tooltip(move |_, cx| {
                                            let txt = tooltip_text.clone();
                                            cx.new(|_| ReactionTooltip {
                                                text: txt,
                                                theme: t,
                                            })
                                            .into()
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_reaction(
                                                r_mid.clone(),
                                                r_kind.clone(),
                                                r_me,
                                                cx,
                                            );
                                        }))
                                        .child(if let Some(key) = custom_img_key {
                                            img(SharedString::from(key))
                                                .size(px(15.0))
                                                .object_fit(ObjectFit::Contain)
                                                .into_any_element()
                                        } else {
                                            div().child(glyph).into_any_element()
                                        })
                                        .child(r.count.to_string())
                                }))
                                // Inline `+` reaction chip opens the full searchable Emoji Picker
                                .child(
                                    div()
                                        .id(SharedString::from(format!("react-add-{mid}")))
                                        .h(px(24.0))
                                        .px_2()
                                        .rounded_full()
                                        .bg(t.reaction_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .hover(|s| s.bg(t.surface_hover))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_emoji_picker(
                                                EmojiPickerTarget::Reaction {
                                                    channel_id: add_ch.clone(),
                                                    message_id: add_mid.clone(),
                                                },
                                                window,
                                                cx,
                                            );
                                        }))
                                        .child(mono_icon("icons/smile.svg", 13.0, t.text_muted)),
                                ),
                        )
                    })
                    .when(msg.reply_count > 0, |d| {
                        let tid = mid.clone();
                        let count = msg.reply_count;
                        d.child(
                            div()
                                .id(SharedString::from(format!("thread-bar-{tid}")))
                                .mt_1()
                                .px_2()
                                .py_1()
                                .max_w(px(520.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(rgba(0x00000000))
                                .hover(|s| s.bg(t.canvas_bg).border_color(t.border_subtle))
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_thread(tid.clone(), cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(user_avatar(
                                            &msg.user_id,
                                            msg.author_initials.clone(),
                                            msg.author_color,
                                            24.0,
                                            4.0,
                                            10.0,
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.link_blue)
                                                .child(if count == 1 {
                                                    "1 reply".to_string()
                                                } else {
                                                    format!("{count} replies")
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .child("View thread"),
                                        ),
                                )
                                .child(mono_icon("icons/chevron-right.svg", 14.0, t.text_muted)),
                        )
                    }),
            )
            // Floating Hover-Only Slack Message Action Bar (works on BOTH full and compact rows!)
            .child(
                div()
                    .absolute()
                    .top(px(-14.0))
                    .right(px(16.0))
                    .h(px(34.0))
                    .px_1()
                    .rounded(px(8.0))
                    .bg(t.canvas_bg)
                    .border_1()
                    .border_color(t.border)
                    .shadow_md()
                    .flex()
                    .items_center()
                    .gap_0p5()
                    .opacity(0.0)
                    .group_hover("msg-row", |s| s.opacity(1.0))
                    .child(self.hover_react_btn(
                        &mid,
                        "white_check_mark",
                        "✅",
                        reacted("white_check_mark"),
                        cx,
                    ))
                    .child(self.hover_react_btn(&mid, "eyes", "👀", reacted("eyes"), cx))
                    .child(self.hover_react_btn(&mid, "rocket", "🚀", reacted("rocket"), cx))
                    .child({
                        let picker_ch = ch_id;
                        let picker_mid = mid.clone();
                        icon_btn(
                            SharedString::from(format!("hact-{mid}-smile")),
                            "icons/smile.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_emoji_picker(
                                EmojiPickerTarget::Reaction {
                                    channel_id: picker_ch.clone(),
                                    message_id: picker_mid.clone(),
                                },
                                window,
                                cx,
                            );
                        }))
                    })
                    .child(self.hover_icon_btn(
                        &mid,
                        "reply",
                        "icons/reply.svg",
                        cx,
                        |this, mid, cx| {
                            this.open_thread(mid, cx);
                        },
                    ))
                    .when(is_own_message, |d| {
                        let edit_mid = mid.clone();
                        let edit_txt = msg.text.clone();
                        let del_mid = mid.clone();
                        d.child(
                            icon_btn(
                                SharedString::from(format!("hact-{mid}-edit")),
                                "icons/edit.svg",
                                28.0,
                                14.0,
                                6.0,
                                t.text_secondary,
                                t.surface_hover,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.start_editing_message(
                                    edit_mid.clone(),
                                    edit_txt.clone(),
                                    window,
                                    cx,
                                );
                            })),
                        )
                        .child(
                            icon_btn(
                                SharedString::from(format!("hact-{mid}-delete")),
                                "icons/trash.svg",
                                28.0,
                                14.0,
                                6.0,
                                rgb(0xF87171),
                                rgba(0xCD255333),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.delete_message(del_mid.clone(), cx);
                            })),
                        )
                    })
                    .child(
                        icon_btn(
                            SharedString::from(format!("hact-{mid}-more")),
                            "icons/more-vert.svg",
                            28.0,
                            15.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.open_message_context_menu(
                                more_ch_id.clone(),
                                more_mid.clone(),
                                more_text.clone(),
                                is_own_message,
                                cx,
                            );
                        })),
                    ),
            )
    }

    fn hover_react_btn(
        &self,
        msg_id: &str,
        kind: &'static str,
        emoji: &'static str,
        currently_reacted: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg_id.to_string();
        div()
            .id(SharedString::from(format!("hreact-{mid}-{kind}")))
            .size(px(28.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(14.0))
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_reaction(mid.clone(), kind.to_string(), currently_reacted, cx);
            }))
            .child(emoji)
    }

    fn hover_icon_btn(
        &self,
        msg_id: &str,
        tag: &'static str,
        icon_path: &'static str,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut SlackApp, String, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let t = self.theme;
        let mid = msg_id.to_string();
        icon_btn(
            SharedString::from(format!("hact-{mid}-{tag}")),
            icon_path,
            28.0,
            15.0,
            6.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            on_click(this, mid.clone(), cx);
        }))
    }
}
