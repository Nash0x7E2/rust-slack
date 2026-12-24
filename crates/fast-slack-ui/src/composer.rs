use crate::app::{EmojiPickerTarget, SlackApp};
use crate::autocomplete::render_autocomplete_popup;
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

        let ac_popup = self.active_composer_autocomplete(cx);

        div()
            .flex()
            .flex_col()
            .when_some(ac_popup, |d, popup| {
                let weak = cx.weak_entity();
                d.child(render_autocomplete_popup(
                    &popup,
                    self.composer_ac.selected_index,
                    t,
                    move |replace_from, replacement, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.apply_composer_autocomplete(replace_from, replacement, cx);
                            let fh = this.composer_input.read(cx).focus_handle(cx);
                            window.focus(&fh);
                        });
                    },
                ))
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
                    // Collapsible Slack Desktop Formatting Toolbar (toggled via `Aa`)
                    .when(self.formatting_bar_open, |d| {
                        d.child(
                            div()
                                .h(px(34.0))
                                .px_2()
                                .rounded_t(px(7.0))
                                .bg(if t.is_dark {
                                    rgba(0xFFFFFF05)
                                } else {
                                    rgba(0x00000004)
                                })
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .child(self.fmt_text_btn(
                                    "fmt-b", "B", "*", "*", true, false, false, false, cx,
                                ))
                                .child(self.fmt_text_btn(
                                    "fmt-i", "I", "_", "_", false, true, false, false, cx,
                                ))
                                .child(self.fmt_text_btn(
                                    "fmt-u", "U", "_", "_", false, false, false, true, cx,
                                ))
                                .child(self.fmt_text_btn(
                                    "fmt-s", "S", "~", "~", false, false, true, false, cx,
                                ))
                                .child(v_divider(t.border_subtle).mx_1())
                                .child(self.fmt_svg_btn(
                                    "fmt-link",
                                    "icons/link.svg",
                                    "<https://|",
                                    ">",
                                    cx,
                                ))
                                .child(self.fmt_svg_btn(
                                    "fmt-olist",
                                    "icons/list-ordered.svg",
                                    "\n1. ",
                                    "",
                                    cx,
                                ))
                                .child(self.fmt_svg_btn(
                                    "fmt-list",
                                    "icons/list.svg",
                                    "\n• ",
                                    "",
                                    cx,
                                ))
                                .child(v_divider(t.border_subtle).mx_1())
                                .child(self.fmt_svg_btn(
                                    "fmt-quote",
                                    "icons/quote.svg",
                                    "\n> ",
                                    "",
                                    cx,
                                ))
                                .child(self.fmt_svg_btn("fmt-code", "icons/code.svg", "`", "`", cx))
                                .child(self.fmt_svg_btn(
                                    "fmt-codeblock",
                                    "icons/code-block.svg",
                                    "\n```\n",
                                    "\n```",
                                    cx,
                                )),
                        )
                    })
                    // Input field (min_h 40px, 15px Slack body size, strict overflow containment)
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_hidden()
                            .px_3()
                            .py_1p5()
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
                                        .bg(rgba(0xFFFFFF12))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trigger_file_upload_picker(None, cx);
                                        })),
                                    )
                                    .child(
                                        div()
                                            .id("comp-aa")
                                            .size(px(28.0))
                                            .rounded(px(4.0))
                                            .bg(if self.formatting_bar_open {
                                                t.surface_hover
                                            } else {
                                                rgba(0x00000000).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .underline()
                                            .text_color(if self.formatting_bar_open {
                                                t.text_primary
                                            } else {
                                                t.text_secondary
                                            })
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.surface_hover))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.formatting_bar_open =
                                                    !this.formatting_bar_open;
                                                cx.notify();
                                            }))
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
                                    .h(px(28.0))
                                    .rounded(px(4.0))
                                    .bg(if composer_non_empty {
                                        t.send_green
                                    } else {
                                        rgba(0x00000000).into()
                                    })
                                    .flex()
                                    .items_center()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .id("composer-send-btn")
                                            .w(px(32.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .when(composer_non_empty, |d| {
                                                d.hover(|s| s.bg(t.send_green_hover))
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let txt = this
                                                    .composer_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .to_string();
                                                if !txt.is_empty() {
                                                    this.composer_input
                                                        .update(cx, |i, cx| i.clear(cx));
                                                    this.send_channel_message(txt, cx);
                                                }
                                            }))
                                            .child(mono_icon("icons/send.svg", 15.0, send_fg)),
                                    )
                                    .child(v_divider(if composer_non_empty {
                                        rgba(0xFFFFFF33)
                                    } else {
                                        rgba(0xFFFFFF14)
                                    }))
                                    .child(
                                        div()
                                            .id("composer-schedule-chevron")
                                            .w(px(22.0))
                                            .h_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| {
                                                if composer_non_empty {
                                                    s.bg(t.send_green_hover)
                                                } else {
                                                    s.bg(t.surface_hover)
                                                }
                                            })
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this
                                                    .composer_input
                                                    .read(cx)
                                                    .value()
                                                    .trim()
                                                    .is_empty()
                                                {
                                                    this.set_notice(
                                                        "Type a message before scheduling",
                                                        cx,
                                                    );
                                                } else {
                                                    this.schedule_popover_open =
                                                        !this.schedule_popover_open;
                                                    cx.notify();
                                                }
                                            }))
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

    #[allow(clippy::too_many_arguments)]
    fn fmt_text_btn(
        &self,
        id: &'static str,
        label: &'static str,
        prefix: &'static str,
        suffix: &'static str,
        bold: bool,
        italic: bool,
        strike: bool,
        underline: bool,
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
            .when(italic, |d| d.italic())
            .when(strike, |d| d.line_through())
            .when(underline, |d| d.underline())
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
