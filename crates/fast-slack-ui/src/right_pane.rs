use crate::app::{EmojiPickerTarget, RightPane, SlackApp};
use crate::autocomplete::render_autocomplete_popup;
use crate::components::{icon_btn, mono_icon, user_avatar};
use crate::search_pane::{SearchPaneCallbacks, SearchPaneState, render_search_pane};
use fast_slack_core::{ChannelKind, UserProfile};
use gpui::{ClipboardItem, Context, Focusable, FontWeight, div, prelude::*, px, rgb, rgba};
use std::rc::Rc;

impl SlackApp {
    pub fn render_right_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;

        if self.right_pane == RightPane::Search {
            return div()
                .w(px(420.0))
                .h_full()
                .flex_none()
                .bg(t.canvas_bg)
                .border_l_1()
                .border_color(t.border_subtle)
                .child(self.render_server_search_pane(cx))
                .into_any_element();
        }

        let title = match &self.right_pane {
            RightPane::Thread(_) => "Thread",
            RightPane::Canvas => "Notes",
            RightPane::Profile(_) => "Profile",
            RightPane::Search | RightPane::None => "",
        };
        let show_channel_subtitle =
            matches!(self.right_pane, RightPane::Thread(_) | RightPane::Canvas);

        div()
            .w(px(400.0)) // Slack Desktop right pane default width
            .h_full()
            .flex_none()
            .bg(t.canvas_bg)
            .border_l_1()
            .border_color(t.border_subtle)
            .flex()
            .flex_col()
            // Right pane header (49px matching main channel header)
            .child(
                div()
                    .h(px(49.0))
                    .flex_none()
                    .px_4()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(17.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(title),
                            )
                            .when_some(
                                show_channel_subtitle
                                    .then(|| self.active_channel())
                                    .flatten(),
                                |d, c| {
                                    let subtitle = match c.kind {
                                        ChannelKind::Public => format!("#{}", c.name),
                                        ChannelKind::Private => format!("🔒 {}", c.name),
                                        ChannelKind::Dm => c.name.clone(),
                                    };
                                    d.child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(t.text_muted)
                                            .child(subtitle),
                                    )
                                },
                            ),
                    )
                    .child(
                        icon_btn(
                            "right-pane-close",
                            "icons/close.svg",
                            28.0,
                            16.0,
                            6.0,
                            t.text_secondary,
                            t.surface_hover,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_pane = RightPane::None;
                            this.thread_reply_broadcast = false;
                            cx.notify();
                        })),
                    ),
            )
            // Contextual body
            .child(match &self.right_pane {
                RightPane::Thread(parent_id) => {
                    self.render_thread_pane(parent_id, cx).into_any_element()
                }
                RightPane::Canvas => self.render_canvas_pane(cx).into_any_element(),
                RightPane::Profile(user_id) => {
                    self.render_profile_pane(user_id, cx).into_any_element()
                }
                RightPane::Search | RightPane::None => div().into_any_element(),
            })
            .into_any_element()
    }

    fn render_server_search_pane(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let weak_select = cx.weak_entity();
        let weak_close = cx.weak_entity();
        let weak_filter = cx.weak_entity();
        let weak_more = cx.weak_entity();

        let state = SearchPaneState {
            query: &self.search_query,
            hits: &self.search_hits,
            total: self.search_total,
            page: self.search_page,
            loading: self.search_loading,
            error: self.search_error.as_deref(),
            search_input: Some(self.search_input.clone()),
        };

        let callbacks = SearchPaneCallbacks {
            on_select_hit: Rc::new(move |channel_id, message_id, _, cx| {
                let _ = weak_select.update(cx, |this, cx| {
                    this.select_channel(channel_id.clone(), cx);
                    this.selected_message = Some((channel_id, message_id));
                    cx.notify();
                });
            }),
            on_close: Rc::new(move |_, cx| {
                let _ = weak_close.update(cx, |this, cx| {
                    this.right_pane = RightPane::None;
                    cx.notify();
                });
            }),
            on_apply_filter: Some(Rc::new(move |token, window, cx| {
                let _ = weak_filter.update(cx, |this, cx| {
                    let prefix = match token.as_str() {
                        "in:#channel" => "in:#",
                        "from:@user" => "from:@",
                        other => other,
                    };
                    let insert = format!("{prefix} ");
                    this.search_input
                        .update(cx, |inp, cx| inp.insert_str(&insert, cx));
                    let fh = this.search_input.read(cx).focus_handle(cx);
                    window.focus(&fh);
                    cx.notify();
                });
            })),
            on_load_more: Some(Rc::new(move |next_page, _, cx| {
                let _ = weak_more.update(cx, |this, cx| {
                    let q = this.search_query.clone();
                    this.submit_server_search(q, next_page, cx);
                });
            })),
        };

        render_search_pane(self.theme, state, callbacks)
    }

    fn render_thread_pane(&self, parent_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ch = self.active_channel();
        let ch_label = ch
            .map(|c| match c.kind {
                ChannelKind::Public => format!("#{}", c.name),
                ChannelKind::Private => format!("🔒 {}", c.name),
                ChannelKind::Dm => c.name.clone(),
            })
            .unwrap_or_else(|| "channel".to_string());
        let parent_msg = ch.and_then(|c| c.messages.iter().find(|m| m.id == parent_id));
        let replies = ch
            .and_then(|c| c.threads.get(parent_id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let thread_non_empty = !self.thread_input.read(cx).value().trim().is_empty();
        let broadcast_checked = self.thread_reply_broadcast;
        let parent_id_upload = parent_id.to_string();

        // Compact grouping for consecutive replies by the same author
        let mut reply_rows = Vec::with_capacity(replies.len());
        let mut prev_author: &str = "";
        for r in replies {
            let compact = r.user_id.as_str() == prev_author;
            prev_author = r.user_id.as_str();
            reply_rows.push(self.render_message_row(r, compact, cx).into_any_element());
        }

        let ac_popup = self.active_thread_autocomplete(cx);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .id("thread-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .py_3()
                    .flex()
                    .flex_col()
                    .when_some(parent_msg, |d, p| {
                        d.child(self.render_message_row(p, false, cx)).child(
                            div()
                                .px_5()
                                .py_2()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.text_muted)
                                        .child(if replies.len() == 1 {
                                            "1 reply".to_string()
                                        } else {
                                            format!("{} replies", replies.len())
                                        }),
                                )
                                .child(div().flex_1().h(px(1.0)).bg(t.border_subtle)),
                        )
                    })
                    .children(reply_rows),
            )
            // Thread autocomplete popup + reply composer + "Also send to #channel" checkbox
            .child(
                div()
                    .flex()
                    .flex_col()
                    .when_some(ac_popup, |d, popup| {
                        let weak = cx.weak_entity();
                        d.child(render_autocomplete_popup(
                            &popup,
                            self.thread_ac.selected_index,
                            t,
                            move |replace_from, replacement, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.apply_thread_autocomplete(replace_from, replacement, cx);
                                    let fh = this.thread_input.read(cx).focus_handle(cx);
                                    window.focus(&fh);
                                });
                            },
                        ))
                    })
                    .child(
                        div()
                            .mx_4()
                            .mt_2()
                            .mb_2()
                            .rounded(px(8.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.composer_border)
                            .flex()
                            .flex_col()
                            .child(div().px_3().py_2p5().child(self.thread_input.clone()))
                            .child(
                                div()
                                    .h(px(36.0))
                                    .px_2p5()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(
                                                icon_btn(
                                                    "thread-attach-btn",
                                                    "icons/plus.svg",
                                                    26.0,
                                                    13.0,
                                                    13.0,
                                                    t.text_muted,
                                                    t.surface_hover,
                                                )
                                                .bg(rgba(0xFFFFFF10))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.trigger_file_upload_picker(
                                                        Some(parent_id_upload.clone()),
                                                        cx,
                                                    );
                                                })),
                                            )
                                            .child(
                                                icon_btn(
                                                    "thread-smile-btn",
                                                    "icons/smile.svg",
                                                    26.0,
                                                    15.0,
                                                    4.0,
                                                    t.text_muted,
                                                    t.surface_hover,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.open_emoji_picker(
                                                        EmojiPickerTarget::ThreadComposer,
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                            )
                                            .child(
                                                icon_btn(
                                                    "thread-at-btn",
                                                    "icons/at.svg",
                                                    26.0,
                                                    15.0,
                                                    4.0,
                                                    t.text_muted,
                                                    t.surface_hover,
                                                )
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.thread_input
                                                        .update(cx, |i, cx| i.insert_str("@", cx));
                                                    let fh = this
                                                        .thread_input
                                                        .read(cx)
                                                        .focus_handle(cx);
                                                    window.focus(&fh);
                                                })),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("thread-send-btn")
                                            .h(px(28.0))
                                            .rounded(px(4.0))
                                            .bg(if thread_non_empty {
                                                t.send_green
                                            } else {
                                                rgba(0x00000000).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let txt = this
                                                    .thread_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if !txt.is_empty() {
                                                    this.thread_input
                                                        .update(cx, |i, cx| i.clear(cx));
                                                    this.send_thread_reply(txt, cx);
                                                }
                                            }))
                                            .child(
                                                div()
                                                    .w(px(32.0))
                                                    .h_full()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(mono_icon(
                                                        "icons/send.svg",
                                                        14.0,
                                                        if thread_non_empty {
                                                            rgb(0xFFFFFF).into()
                                                        } else {
                                                            t.text_muted
                                                        },
                                                    )),
                                            ),
                                    ),
                            ),
                    )
                    // "Also send to #channel" checkbox (`reply_broadcast`)
                    .child(
                        div()
                            .id("thread-broadcast-toggle")
                            .mx_4()
                            .mb_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.thread_reply_broadcast = !this.thread_reply_broadcast;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .size(px(15.0))
                                    .rounded(px(3.5))
                                    .bg(if broadcast_checked {
                                        t.link_blue
                                    } else {
                                        t.surface_bg
                                    })
                                    .border_1()
                                    .border_color(if broadcast_checked {
                                        t.link_blue
                                    } else {
                                        t.border
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(if broadcast_checked { "✓" } else { "" }),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(t.text_secondary)
                                    .child(format!("Also send to {ch_label}")),
                            ),
                    ),
            )
    }

    fn render_canvas_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let canvas = self.active_channel().map(|c| &c.canvas);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .id("canvas-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when_some(canvas, |d, doc| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(20.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(doc.title.clone()),
                                )
                                .child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded(px(4.0))
                                        .bg(t.surface_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_muted)
                                        .child("Channel notes"),
                                ),
                        )
                        .children(doc.blocks.iter().enumerate().map(|(ix, blk)| {
                            match blk.kind.as_str() {
                                "heading" => div()
                                    .pt_2()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(blk.text.clone())
                                    .into_any_element(),
                                "code" => div()
                                    .p_2p5()
                                    .rounded(px(6.0))
                                    .bg(t.code_bg)
                                    .border_1()
                                    .border_color(t.code_border)
                                    .text_size(px(13.0))
                                    .text_color(t.code_fg)
                                    .child(blk.text.clone())
                                    .into_any_element(),
                                "checkbox" => {
                                    let checked = blk.checked;
                                    div()
                                        .id(("canvas-chk", ix))
                                        .p_2()
                                        .rounded(px(6.0))
                                        .bg(t.surface_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .flex()
                                        .items_start()
                                        .gap_2p5()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(t.surface_hover))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.toggle_canvas_checkbox(ix, cx);
                                        }))
                                        .child(
                                            div()
                                                .size(px(16.0))
                                                .flex_none()
                                                .mt(px(2.0))
                                                .rounded(px(4.0))
                                                .bg(if checked {
                                                    t.presence_green
                                                } else {
                                                    t.canvas_bg
                                                })
                                                .border_1()
                                                .border_color(if checked {
                                                    t.presence_green
                                                } else {
                                                    t.border
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xFFFFFF))
                                                .child(if checked { "✓" } else { "" }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.0))
                                                .text_color(if checked {
                                                    t.text_muted
                                                } else {
                                                    t.text_primary
                                                })
                                                .child(blk.text.clone()),
                                        )
                                        .into_any_element()
                                }
                                _ => div()
                                    .text_size(px(14.0))
                                    .line_height(px(20.0))
                                    .text_color(t.text_secondary)
                                    .child(blk.text.clone())
                                    .into_any_element(),
                            }
                        }))
                    }),
            )
            // Add checklist item input
            .child(
                div()
                    .m_4()
                    .p_2p5()
                    .rounded(px(8.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.composer_border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(self.canvas_input.clone()))
                    .child(
                        div()
                            .id("canvas-add-btn")
                            .px_3()
                            .py_1()
                            .rounded(px(6.0))
                            .bg(t.send_green)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xFFFFFF))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                let txt = this.canvas_input.read(cx).value().trim().to_string();
                                if !txt.is_empty() {
                                    this.canvas_input.update(cx, |i, cx| i.clear(cx));
                                    this.append_canvas_checkbox(txt, cx);
                                }
                            }))
                            .child("Add"),
                    ),
            )
    }

    /// Slack-authentic User Profile side panel opened by clicking any `@mention` or message author.
    fn render_profile_pane(&self, user_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let profile = self
            .users
            .get(user_id)
            .cloned()
            .unwrap_or_else(|| UserProfile::fallback(user_id));
        let is_me = profile.id == self.current_user_id;
        let dm_uid = profile.id.clone();
        let copy_uid = profile.id.clone();
        let local_time = chrono::Local::now().format("%-I:%M %p local time").to_string();

        div()
            .id("profile-pane-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            // Large centered Slack profile photo
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .pt_1()
                    .child(user_avatar(
                        &profile.id,
                        profile.initials.clone(),
                        profile.avatar_color,
                        180.0,
                        12.0,
                        54.0,
                    )),
            )
            // Name, title, presence & custom status
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child(if is_me {
                                        format!("{} (you)", profile.name)
                                    } else {
                                        profile.name.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .size(px(10.0))
                                    .rounded_full()
                                    .bg(if profile.online {
                                        t.presence_green
                                    } else {
                                        rgba(0x00000000).into()
                                    })
                                    .border_2()
                                    .border_color(if profile.online {
                                        t.presence_green
                                    } else {
                                        t.text_muted
                                    }),
                            ),
                    )
                    .when(
                        !profile.title.is_empty() && profile.title != "Workspace Member",
                        |d| {
                            d.child(
                                div()
                                    .text_size(px(14.0))
                                    .text_color(t.text_secondary)
                                    .child(profile.title.clone()),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_size(px(13.0))
                            .text_color(t.text_muted)
                            .child(if profile.online { "Active" } else { "Away" })
                            .child("·")
                            .child(local_time),
                    )
                    .when(!profile.status_text.is_empty(), |d| {
                        d.child(
                            div()
                                .mt_1()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(6.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .text_size(px(13.0))
                                .text_color(t.text_primary)
                                .child(format!("{} {}", profile.status_emoji, profile.status_text)),
                        )
                    }),
            )
            // Action buttons (Message / Set status + Copy member ID)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("profile-pane-message-btn")
                            .flex_1()
                            .h(px(34.0))
                            .rounded(px(6.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border)
                            .hover(|s| s.bg(t.surface_hover))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1p5()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_primary)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_dm_with_user(dm_uid.clone(), cx);
                            }))
                            .child(mono_icon("icons/dms.svg", 14.0, t.text_primary))
                            .child("Message"),
                    )
                    .when(is_me, |d| {
                        d.child(
                            div()
                                .id("profile-pane-status-btn")
                                .h(px(34.0))
                                .px_3()
                                .rounded(px(6.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .hover(|s| s.bg(t.surface_hover))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_primary)
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_status_modal(window, cx);
                                }))
                                .child("Set status"),
                        )
                    })
                    .child(
                        div()
                            .id("profile-pane-copy-id")
                            .h(px(34.0))
                            .px_3()
                            .rounded(px(6.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border)
                            .hover(|s| s.bg(t.surface_hover))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .text_color(t.text_secondary)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy_uid.clone()));
                                this.set_notice("Member ID copied", cx);
                            }))
                            .child("Copy ID"),
                    ),
            )
            // Divider + Contact & details section
            .child(div().h(px(1.0)).w_full().bg(t.border_subtle))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2p5()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child("Contact & details"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.text_muted)
                                    .child("Display name"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(t.text_primary)
                                    .child(profile.name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.text_muted)
                                    .child("Handle"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.5))
                                    .text_color(t.link_blue)
                                    .child(format!("@{}", profile.handle)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(t.text_muted)
                                    .child("Member ID"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(t.text_secondary)
                                    .child(profile.id.clone()),
                            ),
                    ),
            )
    }
}
