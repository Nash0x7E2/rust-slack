use crate::app::{EmojiPickerTarget, SlackApp};
use crate::components::{icon_btn, mono_icon, v_divider};
use gpui::{Context, Focusable, FontWeight, Window, div, prelude::*, px, rgb, rgba};

impl SlackApp {
    /// Slack-exact Message Composer Card (formatting toolbar, input, monochrome icon bar,
    /// split green Send button, and typing hint).
    pub fn render_composer(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let composer_non_empty = !self.composer_input.read(cx).value().trim().is_empty();
        let composer_focused = self
            .composer_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let send_fg = if composer_non_empty {
            rgb(0xFFFFFF).into()
        } else {
            t.text_muted
        };

        div()
            .flex()
            .flex_col()
            .when_some(self.render_colon_emoji_autocomplete(cx), |d, popup| {
                d.child(popup)
            })
            .child(
                div()
                    .mx_5()
                    .mb_2()
                    .rounded(px(8.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(if composer_focused {
                        t.composer_border_focused
                    } else {
                        t.composer_border
                    })
                    .flex()
                    .flex_col()
                    // Grouped Formatting Toolbar (h=34px, subtle 1px vertical hairlines)
                    .child(
                        div()
                            .h(px(34.0))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_0p5()
                            .child(self.fmt_text_btn("fmt-b", "B", "*", "*", true, cx))
                            .child(self.fmt_text_btn("fmt-i", "I", "_", "_", false, cx))
                            .child(self.fmt_text_btn("fmt-s", "S", "~", "~", false, cx))
                            .child(v_divider(t.border_subtle).mx_1())
                            .child(self.fmt_svg_btn(
                                "fmt-link",
                                "icons/link.svg",
                                "[",
                                "](https://)",
                                cx,
                            ))
                            .child(self.fmt_svg_btn("fmt-list", "icons/list.svg", "\n- ", "", cx))
                            .child(v_divider(t.border_subtle).mx_1())
                            .child(self.fmt_svg_btn("fmt-code", "icons/code.svg", "`", "`", cx)),
                    )
                    // Input field (min_h 40px, 15px Slack body size)
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .min_h(px(40.0))
                            .flex()
                            .items_center()
                            .child(self.composer_input.clone()),
                    )
                    // Bottom Monochrome Icon Toolbar + Slack Split Send Button
                    .child(
                        div()
                            .h(px(38.0))
                            .px_2()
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
                                            "comp-plus",
                                            "icons/plus.svg",
                                            26.0,
                                            14.0,
                                            13.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .bg(rgba(0xFFFFFF12)),
                                    )
                                    .child(
                                        div()
                                            .id("comp-aa")
                                            .h(px(26.0))
                                            .px_1p5()
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_secondary)
                                            .border_b_1()
                                            .border_color(t.text_muted)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.surface_hover))
                                            .child("Aa"),
                                    )
                                    .child(
                                        icon_btn(
                                            "comp-smile",
                                            "icons/smile.svg",
                                            28.0,
                                            15.0,
                                            4.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_emoji_picker(
                                                EmojiPickerTarget::Composer,
                                                window,
                                                cx,
                                            );
                                        })),
                                    )
                                    .child(self.composer_icon_btn(
                                        "comp-at",
                                        "icons/at.svg",
                                        "@",
                                        cx,
                                    ))
                                    .child(v_divider(t.border_subtle).mx_0p5())
                                    .child(
                                        icon_btn(
                                            "comp-video",
                                            "icons/video.svg",
                                            28.0,
                                            15.0,
                                            4.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_huddle_for_active_channel(cx);
                                        })),
                                    )
                                    .child(
                                        icon_btn(
                                            "comp-mic",
                                            "icons/mic.svg",
                                            28.0,
                                            15.0,
                                            4.0,
                                            t.text_secondary,
                                            t.surface_hover,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_huddle_for_active_channel(cx);
                                        })),
                                    )
                                    .child(v_divider(t.border_subtle).mx_0p5())
                                    .child(self.composer_icon_btn(
                                        "comp-slash",
                                        "icons/slash.svg",
                                        "/",
                                        cx,
                                    )),
                            )
                            // Slack Split Send Button: transparent when empty, #007A5A green when active
                            .child(
                                div()
                                    .id("composer-send-btn")
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(if composer_non_empty {
                                        t.send_green
                                    } else {
                                        rgba(0x00000000).into()
                                    })
                                    .when(composer_non_empty, |d| {
                                        d.hover(|s| s.bg(t.send_green_hover))
                                    })
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let txt =
                                            this.composer_input.read(cx).value().trim().to_string();
                                        if !txt.is_empty() {
                                            this.composer_input.update(cx, |i, cx| i.clear(cx));
                                            this.send_channel_message(txt, cx);
                                        }
                                    }))
                                    .child(
                                        div()
                                            .w(px(32.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon("icons/send.svg", 15.0, send_fg)),
                                    )
                                    .child(v_divider(if composer_non_empty {
                                        rgba(0xFFFFFF33)
                                    } else {
                                        rgba(0xFFFFFF14)
                                    }))
                                    .child(
                                        div()
                                            .w(px(22.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(mono_icon(
                                                "icons/chevron-down.svg",
                                                12.0,
                                                send_fg,
                                            )),
                                    ),
                            ),
                    ),
            )
            // Subtle bottom hint only when actively typing (exact Slack behavior)
            .child(
                div()
                    .h(px(18.0))
                    .flex_none()
                    .px_5()
                    .pb_1()
                    .flex()
                    .justify_end()
                    .text_size(px(11.0))
                    .text_color(t.text_muted)
                    .when(composer_non_empty, |d| {
                        d.child("Return to send · Shift+Return for new line")
                    }),
            )
    }

    fn fmt_text_btn(
        &self,
        id: &'static str,
        label: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        bold: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        div()
            .id(id)
            .size(px(26.0))
            .rounded(px(4.0))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .font_weight(if bold {
                FontWeight::BOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(t.text_secondary)
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover).text_color(t.text_primary))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.composer_input.update(cx, |inp, cx| {
                    inp.wrap_selection(prefix, suffix, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }))
            .child(label)
    }

    fn fmt_svg_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        icon_btn(
            id,
            icon_path,
            26.0,
            14.0,
            4.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            this.composer_input.update(cx, |inp, cx| {
                inp.wrap_selection(prefix, suffix, cx);
            });
            let fh = this.composer_input.read(cx).focus_handle(cx);
            window.focus(&fh);
        }))
    }

    fn composer_icon_btn(
        &self,
        id: &'static str,
        icon_path: &'static str,
        insert_text: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        icon_btn(
            id,
            icon_path,
            28.0,
            15.0,
            4.0,
            t.text_secondary,
            t.surface_hover,
        )
        .on_click(cx.listener(move |this, _, window, cx| {
            if !insert_text.is_empty() {
                this.composer_input.update(cx, |inp, cx| {
                    inp.insert_str(insert_text, cx);
                });
                let fh = this.composer_input.read(cx).focus_handle(cx);
                window.focus(&fh);
            }
        }))
    }
}
