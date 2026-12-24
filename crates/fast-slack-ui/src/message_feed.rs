use crate::app::{EmojiPickerTarget, RightPane, SlackApp};
use crate::assets::has_dynamic_asset;
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::markdown::{MrkdwnContext, render_slack_markdown};
use fast_slack_core::{
    ChannelKind, ResolvedEmoji, SlackChannel, SlackMessage, render_reaction_glyph,
    resolve_shortcode,
};
use gpui::{Context, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_message_stage(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let ch = self.active_channel();
        let in_this_huddle = self
            .active_huddle
            .as_ref()
            .is_some_and(|h| h.channel_id == self.active_channel_id);

        let typing_label = self
            .typing_users
            .get(&self.active_channel_id)
            .filter(|set| !set.is_empty())
            .map(|set| {
                let names: Vec<&str> = set
                    .iter()
                    .map(|uid| {
                        self.users
                            .get(uid)
                            .map(|u| u.name.as_str())
                            .unwrap_or(uid.as_str())
                    })
                    .collect();
                if names.len() == 1 {
                    format!("{} is typing…", names[0])
                } else {
                    format!("{} are typing…", names.join(", "))
                }
            });

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas_bg)
            .flex()
            .flex_col()
            // 1. Channel / DM Header (49px, Slack IA4 layout)
            .child(self.render_channel_header(ch, in_this_huddle, cx))
            // 2. Signature Slack IA4 36px Channel Tabs / Bookmarks Bar
            .child(self.render_channel_tabs(cx))
            // Optional active-huddle banner when peer started a huddle in this channel
            .when_some(
                ch.filter(|c| !c.active_huddle_users.is_empty() && !in_this_huddle),
                |d, c| d.child(self.render_huddle_banner(c, cx)),
            )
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
            .child(self.render_feed_scroll(ch, cx))
            // 4. Typing indicator strip
            .child(
                div()
                    .h(px(20.0))
                    .flex_none()
                    .px_5()
                    .flex()
                    .items_center()
                    .text_size(px(12.0))
                    .text_color(t.text_muted)
                    .child(typing_label.unwrap_or_default()),
            )
            // 5. Join Channel Bar (when previewing an unjoined public channel) OR Composer Card
            .child(if ch.is_some_and(|c| !c.is_member && c.kind == ChannelKind::Public) {
                let ch_name = ch.map(|c| c.name.clone()).unwrap_or_default();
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
                                    .child(format!("You are viewing #{ch_name}")),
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
            })
    }

    fn render_channel_header(
        &self,
        ch: Option<&SlackChannel>,
        in_this_huddle: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let member_avatars: Vec<(String, String, u32)> = ch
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

        div()
            .h(px(49.0))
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
                    .min_w_0()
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_active_channel_star(cx);
                            })),
                        )
                    })
                    .child(match ch {
                        Some(c) => match c.kind {
                            ChannelKind::Public => {
                                mono_icon("icons/hash.svg", 16.0, t.text_primary).into_any_element()
                            }
                            ChannelKind::Private => {
                                mono_icon("icons/lock.svg", 15.0, t.text_primary).into_any_element()
                            }
                            ChannelKind::Dm => div().into_any_element(),
                        },
                        None => div().into_any_element(),
                    })
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(match ch {
                                Some(c) => c.name.clone(),
                                None => "Loading…".into(),
                            }),
                    )
                    .when_some(
                        ch.filter(|c| !c.topic.is_empty() && c.kind != ChannelKind::Dm),
                        |d, c| {
                        d.child(
                            div()
                                .ml_1()
                                .text_size(px(13.0))
                                .text_color(t.text_muted)
                                .truncate()
                                .child(c.topic.clone()),
                        )
                    }),
            )
            // Right: Clean borderless Slack 4.53 actions (overlapping avatars+count, 🎧 ▾, 🔔 ▾, 🔍, ⋮)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(ch, |d, c| {
                        d.child(
                            div()
                                .h(px(28.0))
                                .px_1p5()
                                .rounded(px(6.0))
                                .hover(|s| s.bg(t.surface_hover))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .child(div().flex().items_center().children(
                                    member_avatars.into_iter().enumerate().map(
                                        |(idx, (uid, init, col))| {
                                            user_avatar(&uid, init, col, 22.0, 5.0, 9.0)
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
                                        .child(c.member_ids.len().to_string()),
                                ),
                        )
                    })
                    // Clean borderless Huddle [🎧 ▾] button (green tint when live)
                    .child(
                        div()
                            .id("header-huddle-btn")
                            .h(px(28.0))
                            .px_2()
                            .rounded(px(6.0))
                            .bg(if in_this_huddle {
                                rgba(0x2BAC7624)
                            } else {
                                rgba(0x00000000)
                            })
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_huddle_for_active_channel(cx);
                            }))
                            .child(mono_icon(
                                "icons/headphones.svg",
                                16.0,
                                if in_this_huddle {
                                    t.presence_green
                                } else {
                                    t.text_secondary
                                },
                            ))
                            .child(mono_icon(
                                "icons/chevron-down.svg",
                                11.0,
                                if in_this_huddle {
                                    t.presence_green
                                } else {
                                    t.text_muted
                                },
                            )),
                    )
                    .child(
                        icon_btn(
                            "header-bell-btn",
                            "icons/bell.svg",
                            28.0,
                            16.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        ),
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
                            this.open_quick_switcher(window, cx);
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
                            this.toggle_canvas_pane(cx);
                        })),
                    ),
            )
    }

    fn render_channel_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let canvas_tab_active = self.right_pane == RightPane::Canvas;

        div()
            .h(px(36.0))
            .flex_none()
            .px_5()
            .border_b_1()
            .border_color(t.border_subtle)
            .flex()
            .items_center()
            .gap_4()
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
                "Canvas",
                canvas_tab_active,
                cx,
                |this, cx| {
                    this.toggle_canvas_pane(cx);
                },
            ))
            .child(self.channel_tab_item(
                "tab-files",
                "icons/files.svg",
                "Files and links",
                false,
                cx,
                |this, cx| {
                    this.toggle_canvas_pane(cx);
                },
            ))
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

    fn render_huddle_banner(
        &self,
        ch: &SlackChannel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let names = ch.active_huddle_users.join(", ");
        div()
            .px_5()
            .py_2()
            .bg(rgba(0x2BAC761E))
            .border_b_1()
            .border_color(rgba(0x2BAC7655))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(mono_icon("icons/headphones.svg", 15.0, t.presence_green))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_primary)
                            .child(format!("Live Huddle active with {names}")),
                    ),
            )
            .child(
                div()
                    .id("banner-join-huddle")
                    .px_3()
                    .py_1()
                    .rounded(px(6.0))
                    .bg(t.presence_green)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xFFFFFF))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.toggle_huddle_for_active_channel(cx);
                    }))
                    .child("Join Huddle"),
            )
    }

    fn render_feed_scroll(
        &self,
        ch: Option<&SlackChannel>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id("message-feed-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.feed_scroll)
            .py_3()
            .flex()
            .flex_col()
            .when_some(ch, |d, c| {
                let mut prev_date: &str = "";
                let mut prev_author: &str = "";
                let mut elements = Vec::with_capacity(c.messages.len() + 2);

                // Channel intro hero at top of feed
                elements.push(
                    div()
                        .px_5()
                        .pt_3()
                        .pb_4()
                        .child(
                            div()
                                .text_size(px(22.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child(match c.kind {
                                    ChannelKind::Public => format!("# {}", c.name),
                                    ChannelKind::Private => format!("Private group: {}", c.name),
                                    ChannelKind::Dm => c.name.clone(),
                                }),
                        )
                        .child(
                            div()
                                .mt_1()
                                .text_size(px(14.0))
                                .text_color(t.text_secondary)
                                .child(if c.topic.is_empty() {
                                    "This is the very beginning of your direct message history."
                                        .to_string()
                                } else {
                                    c.topic.clone()
                                }),
                        )
                        .into_any_element(),
                );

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
                                    .child("Load older messages…"),
                            )
                            .into_any_element(),
                    );
                }

                for msg in &c.messages {
                    if msg.date_label.as_str() != prev_date {
                        prev_date = msg.date_label.as_str();
                        prev_author = "";
                        elements.push(self.render_date_divider(prev_date).into_any_element());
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

                d.children(elements)
            })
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

    /// Flush Slack date divider with chevron (`Today ▾`), exact match to Slack 4.53.
    fn render_date_divider(&self, label: &str) -> impl IntoElement {
        let t = self.theme;
        div()
            .my_2p5()
            .w_full()
            .flex()
            .items_center()
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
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
            .child(div().flex_1().h(px(1.0)).bg(t.border_subtle))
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
        let md_ctx = MrkdwnContext {
            users: &self.users,
            channels: &self.channels,
            custom_emojis: &self.custom_emojis,
        };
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

        div()
            .id(SharedString::from(format!("msg-{mid}")))
            .group("msg-row")
            .relative()
            .px_5()
            .py(if compact { px(3.0) } else { px(7.0) })
            .hover(|s| s.bg(t.row_hover))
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
                .flex_none()
                .mt(px(2.0))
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
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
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
                        } else if let Some(meta) = msg.text.strip_prefix("[huddle]") {
                            let details = meta.trim().to_string();
                            div()
                                .mt_1()
                                .max_w(px(380.0))
                                .px_3()
                                .py_2p5()
                                .rounded(px(10.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .gap_2p5()
                                .child(
                                    div()
                                        .size(px(34.0))
                                        .flex_none()
                                        .rounded(px(8.0))
                                        .bg(rgba(0x2BAC7624))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(mono_icon(
                                            "icons/headphones.svg",
                                            17.0,
                                            t.presence_green,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .child("A huddle happened"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(t.text_muted)
                                                .child(details),
                                        ),
                                )
                                .into_any_element()
                        } else if msg.text.contains("[image:bench_trace.png]") {
                            let clean_text = msg
                                .text
                                .replace("[image:bench_trace.png]", "")
                                .trim()
                                .to_string();
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .when(!clean_text.is_empty(), |d| {
                                    d.child(render_slack_markdown(&clean_text, &md_ctx, t))
                                })
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child("m4_pro_memory_trace.png  (44 KB) ▾"),
                                )
                                .child(
                                    div()
                                        .w(px(360.0))
                                        .h(px(199.0))
                                        .rounded(px(8.0))
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(t.border)
                                        .bg(rgb(0x161922))
                                        .child(
                                            img("attachments/bench_trace.png")
                                                .size_full()
                                                .rounded(px(8.0))
                                                .object_fit(ObjectFit::Contain),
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
                                .gap_1()
                                .children(msg.files.iter().map(|f| {
                                    let url_opt = f.url.clone();
                                    let kb = (f.size as f64 / 1024.0).max(0.1);
                                    let size_label = if kb >= 1024.0 {
                                        format!("{:.1} MB", kb / 1024.0)
                                    } else {
                                        format!("{kb:.0} KB")
                                    };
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
                                })),
                        )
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
                                        .on_click(cx.listener(move |this, _, _, cx| {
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
                        let picker_ch = ch_id.clone();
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
                                this.delete_message(del_mid.clone(), cx);
                            })),
                        )
                    }),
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
