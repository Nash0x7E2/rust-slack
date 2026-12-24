use crate::app::{EmojiPickerTarget, RightPane, SlackApp};
use crate::components::{icon_btn, mono_icon, user_avatar};
use fast_slack_core::{BackendCommand, ChannelKind};
use gpui::{Context, FontWeight, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    pub fn render_right_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let title = match &self.right_pane {
            RightPane::Thread(_) => "Thread",
            RightPane::Canvas => "Canvas",
            RightPane::Huddle => "Huddle",
            RightPane::None => "",
        };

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
                            .when_some(self.active_channel(), |d, c| {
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
                            }),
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
                RightPane::Huddle => self.render_huddle_stage_pane(cx).into_any_element(),
                RightPane::None => div().into_any_element(),
            })
    }

    fn render_thread_pane(&self, parent_id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let ch = self.active_channel();
        let parent_msg = ch.and_then(|c| c.messages.iter().find(|m| m.id == parent_id));
        let replies = ch
            .and_then(|c| c.threads.get(parent_id))
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let thread_non_empty = !self.thread_input.read(cx).value().trim().is_empty();

        // Compact grouping for consecutive replies by the same author
        let mut reply_rows = Vec::with_capacity(replies.len());
        let mut prev_author: &str = "";
        for r in replies {
            let compact = r.user_id.as_str() == prev_author;
            prev_author = r.user_id.as_str();
            reply_rows.push(self.render_message_row(r, compact, cx).into_any_element());
        }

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
                                        .child(format!("{} replies", replies.len())),
                                )
                                .child(div().flex_1().h(px(1.0)).bg(t.border_subtle)),
                        )
                    })
                    .children(reply_rows),
            )
            // Thread reply composer matching Slack's main composer & split Send button
            .child(
                div()
                    .m_4()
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
                                    .gap_1p5()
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
                                    .child(mono_icon("icons/at.svg", 15.0, t.text_muted)),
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
                                        let txt =
                                            this.thread_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() {
                                            this.thread_input.update(cx, |i, cx| i.clear(cx));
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
                                        .bg(t.mention_pill_bg)
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.link_blue)
                                        .child("Live Sync"),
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

    fn render_huddle_stage_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let huddle = self.active_huddle.as_ref();

        div()
            .flex_1()
            .min_h_0()
            .p_4()
            .flex()
            .flex_col()
            .justify_between()
            .child(match huddle {
                None => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(mono_icon("icons/headphones.svg", 32.0, t.presence_green))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(t.text_secondary)
                            .child("Connecting to Stream Video SFU…"),
                    )
                    .into_any_element(),
                Some(h) => div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .p_3()
                            .rounded(px(8.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(
                                div()
                                    .size(px(34.0))
                                    .rounded(px(8.0))
                                    .bg(rgba(0x2BAC7626))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(mono_icon(
                                        "icons/headphones.svg",
                                        18.0,
                                        t.presence_green,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.text_primary)
                                            .child("Live Native Rust SFU Huddle"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.presence_green)
                                            .child(format!("{} · Opus 48kHz", h.call_cid)),
                                    ),
                            ),
                    )
                    // Participant tiles with live speaking rings
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .children(h.participants.iter().map(|p| {
                                let prof = self
                                    .users
                                    .get(&p.user_id)
                                    .map(std::borrow::Cow::Borrowed)
                                    .unwrap_or_else(|| {
                                        std::borrow::Cow::Owned(
                                            fast_slack_core::UserProfile::fallback(&p.user_id),
                                        )
                                    });
                                let speaking = p.audio_level > 0.01 && !p.muted;
                                let status_color = if p.muted {
                                    t.mention_red
                                } else if speaking {
                                    t.presence_green
                                } else {
                                    t.text_muted
                                };
                                div()
                                    .w(px(174.0))
                                    .p_3()
                                    .rounded(px(10.0))
                                    .bg(t.surface_bg)
                                    .border_2()
                                    .border_color(if speaking {
                                        t.presence_green
                                    } else {
                                        t.border_subtle
                                    })
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        user_avatar(
                                            &prof.id,
                                            prof.initials.clone(),
                                            prof.avatar_color,
                                            56.0,
                                            12.0,
                                            18.0,
                                        )
                                        .border_2()
                                        .border_color(if speaking {
                                            rgb(0x4ADE80).into()
                                        } else {
                                            t.border_subtle
                                        }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .child(if p.is_local {
                                                format!("{} (You)", prof.name)
                                            } else {
                                                prof.name.clone()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(mono_icon(
                                                if p.muted {
                                                    "icons/mic-off.svg"
                                                } else {
                                                    "icons/mic.svg"
                                                },
                                                12.0,
                                                status_color,
                                            ))
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(status_color)
                                                    .child(if p.muted {
                                                        "Muted".to_string()
                                                    } else if speaking {
                                                        format!(
                                                            "{:.0}%",
                                                            (p.audio_level * 400.0).min(100.0)
                                                        )
                                                    } else {
                                                        "Listening".to_string()
                                                    }),
                                            ),
                                    )
                            })),
                    )
                    .into_any_element(),
            })
            // Bottom Huddle Stage Controls
            .when_some(huddle, |d, h| {
                d.child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("stage-mic-btn")
                                .flex_1()
                                .h(px(36.0))
                                .rounded(px(8.0))
                                .bg(if h.mic_muted {
                                    rgba(0xCD255344)
                                } else {
                                    t.surface_bg.into()
                                })
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::ToggleHuddleMic);
                                }))
                                .child(mono_icon(
                                    if h.mic_muted {
                                        "icons/mic-off.svg"
                                    } else {
                                        "icons/mic.svg"
                                    },
                                    15.0,
                                    t.text_primary,
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.text_primary)
                                        .child(if h.mic_muted { "Unmute" } else { "Mute" }),
                                ),
                        )
                        .child(
                            div()
                                .id("stage-deaf-btn")
                                .flex_1()
                                .h(px(36.0))
                                .rounded(px(8.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::ToggleHuddleDeafen);
                                }))
                                .child(mono_icon(
                                    if h.deafened {
                                        "icons/volume-off.svg"
                                    } else {
                                        "icons/volume.svg"
                                    },
                                    15.0,
                                    t.text_primary,
                                ))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.text_primary)
                                        .child(if h.deafened { "Undeafen" } else { "Audio" }),
                                ),
                        )
                        .child(
                            div()
                                .id("stage-leave-btn")
                                .flex_1()
                                .h(px(36.0))
                                .rounded(px(8.0))
                                .bg(t.mention_red)
                                .flex()
                                .items_center()
                                .justify_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, _| {
                                    this.backend.send(BackendCommand::LeaveHuddle);
                                }))
                                .child(mono_icon("icons/phone-off.svg", 15.0, rgb(0xFFFFFF)))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .child("Leave"),
                                ),
                        ),
                )
            })
    }
}
