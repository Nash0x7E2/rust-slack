use crate::app::{EmojiPickerTarget, SlackApp};
use crate::assets::has_dynamic_asset;
use crate::components::mono_icon;
use fast_slack_core::{
    EmojiCategory, EmojiEntry, EmojiSkinTone, active_colon_query, query_emoji_picker,
};
use gpui::{
    AnyElement, Context, Focusable, FontWeight, ObjectFit, SharedString, div, img, prelude::*, px,
    rgb, rgba,
};

impl SlackApp {
    /// Floating Slack-style full Emoji Picker (1,850+ Unicode emojis, skin-tone selector,
    /// categories, live search, and custom workspace emojis).
    pub fn render_emoji_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let query = self.emoji_search_input.read(cx).value().to_string();
        let has_custom = !self.custom_emojis.is_empty();
        let entries = query_emoji_picker(
            &query,
            self.emoji_category,
            self.emoji_skin_tone,
            &self.custom_emojis,
            180,
        );
        let title_label = if query.trim().is_empty() {
            self.emoji_category.label().to_string()
        } else {
            format!("Search results ({})", entries.len())
        };
        let mode_badge = match &self.emoji_picker_target {
            Some(EmojiPickerTarget::Reaction { .. }) => "Add reaction",
            Some(EmojiPickerTarget::ThreadComposer) => "Insert in thread",
            _ => "Insert emoji",
        };
        let tiles: Vec<AnyElement> = entries
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| self.render_emoji_tile(idx, entry, cx).into_any_element())
            .collect();

        div()
            .id("emoji-picker-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000055))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_emoji_picker(cx);
            }))
            .child(
                div()
                    .id("emoji-picker-dialog")
                    .w(px(372.0))
                    .h(px(436.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Header search bar
                    .child(
                        div()
                            .h(px(46.0))
                            .px_3()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/search.svg", 15.0, t.text_muted))
                            .child(div().flex_1().child(self.emoji_search_input.clone()))
                            .child(
                                div()
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(t.canvas_bg)
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_muted)
                                    .child(mode_badge),
                            ),
                    )
                    // Category icon strip
                    .child(
                        div()
                            .h(px(34.0))
                            .px_2()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .justify_between()
                            .children(
                                EmojiCategory::ALL
                                    .iter()
                                    .copied()
                                    .filter(|c| *c != EmojiCategory::Custom || has_custom)
                                    .map(|cat| {
                                        let active = query.trim().is_empty()
                                            && self.emoji_category == cat;
                                        div()
                                            .id(SharedString::from(format!(
                                                "emoji-cat-{}",
                                                cat.label()
                                            )))
                                            .size(px(28.0))
                                            .rounded(px(6.0))
                                            .bg(if active {
                                                t.surface_hover
                                            } else {
                                                rgba(0x00000000).into()
                                            })
                                            .hover(|s| s.bg(t.surface_hover))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(15.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.emoji_category = cat;
                                                this.emoji_search_input
                                                    .update(cx, |i, cx| i.clear(cx));
                                                cx.notify();
                                            }))
                                            .child(cat.icon())
                                    }),
                            ),
                    )
                    // Section title
                    .child(
                        div()
                            .px_3()
                            .pt_2()
                            .pb_1()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child(title_label),
                    )
                    // Scrollable 9-column emoji grid
                    .child(
                        div()
                            .id("emoji-picker-grid-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_2p5()
                            .pb_2()
                            .child(if tiles.is_empty() {
                                div()
                                    .py_8()
                                    .w_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(13.0))
                                    .text_color(t.text_muted)
                                    .child("No matching emojis")
                                    .into_any_element()
                            } else {
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_wrap()
                                    .gap_0p5()
                                    .children(tiles)
                                    .into_any_element()
                            }),
                    )
                    // Bottom footer: Skin tone selector + hint
                    .child(
                        div()
                            .h(px(38.0))
                            .px_3()
                            .border_t_1()
                            .border_color(t.border_subtle)
                            .bg(t.canvas_bg)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child("Skin tone · Esc to close"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_0p5()
                                    .children(EmojiSkinTone::ALL.iter().copied().map(|tone| {
                                        let selected = self.emoji_skin_tone == tone;
                                        div()
                                            .id(SharedString::from(format!(
                                                "skin-tone-{tone:?}"
                                            )))
                                            .size(px(24.0))
                                            .rounded(px(5.0))
                                            .bg(if selected {
                                                t.surface_hover
                                            } else {
                                                rgba(0x00000000).into()
                                            })
                                            .border_1()
                                            .border_color(if selected {
                                                t.link_blue
                                            } else {
                                                rgba(0x00000000).into()
                                            })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(13.0))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.emoji_skin_tone = tone;
                                                cx.notify();
                                            }))
                                            .child(tone.preview())
                                    })),
                            ),
                    ),
            )
    }

    fn render_emoji_tile(
        &self,
        idx: usize,
        entry: EmojiEntry,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme;
        let sc = entry.shortcode.clone();
        let glyph = entry.glyph.clone();
        let custom_key = entry
            .custom_url
            .as_ref()
            .map(|_| format!("remote/emoji/{sc}"));
        let has_img = custom_key
            .as_deref()
            .is_some_and(has_dynamic_asset);

        div()
            .id(SharedString::from(format!("emoji-tile-{idx}-{sc}")))
            .size(px(36.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(t.surface_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.pick_emoji(sc.clone(), glyph.clone(), window, cx);
            }))
            .child(if has_img {
                img(SharedString::from(custom_key.unwrap()))
                    .size(px(22.0))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            } else {
                div()
                    .text_size(px(20.0))
                    .child(entry.glyph)
                    .into_any_element()
            })
    }

    /// Slack-style inline `:shortcode` autocomplete popover rendered directly above the composer
    /// when typing `:cra`, `:roc`, `:thu`, etc.
    pub fn render_colon_emoji_autocomplete(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let val = self.composer_input.read(cx).value().to_string();
        let (colon_pos, query) = active_colon_query(&val)?;
        let matches = query_emoji_picker(
            query,
            EmojiCategory::Frequent,
            self.emoji_skin_tone,
            &self.custom_emojis,
            8,
        );
        if matches.is_empty() {
            return None;
        }
        let t = self.theme;

        Some(
            div()
                .mx_5()
                .mb_1()
                .rounded(px(8.0))
                .bg(t.surface_bg)
                .border_1()
                .border_color(t.border)
                .shadow_md()
                .py_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px_3()
                        .py_0p5()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_muted)
                        .child(format!("Emoji matching :{query}")),
                )
                .children(matches.into_iter().enumerate().map(|(idx, entry)| {
                    let sc = entry.shortcode.clone();
                    let insert_val = if entry.custom_url.is_some() {
                        format!(":{sc}: ")
                    } else {
                        format!("{} ", entry.glyph)
                    };
                    div()
                        .id(SharedString::from(format!("colon-ac-{idx}-{sc}")))
                        .px_3()
                        .h(px(30.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.sidebar_active).text_color(rgb(0xFFFFFF)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.composer_input.update(cx, |inp, cx| {
                                inp.replace_tail_from(colon_pos, &insert_val, cx);
                            });
                            let fh = this.composer_input.read(cx).focus_handle(cx);
                            window.focus(&fh);
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_size(px(16.0)).child(entry.glyph.clone()))
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_primary)
                                        .child(format!(":{sc}:")),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.0))
                                .text_color(t.text_muted)
                                .child(entry.name),
                        )
                })),
        )
    }

    /// Modal dialog to create a new Slack channel (public or private).
    pub fn render_create_channel_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let is_priv = self.new_channel_private;

        div()
            .id("create-channel-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_create_channel_modal(cx);
            }))
            .child(
                div()
                    .id("create-channel-dialog")
                    .w(px(440.0))
                    .p_5()
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("Create a channel"),
                            )
                            .child(
                                div()
                                    .id("create-ch-close")
                                    .size(px(26.0))
                                    .rounded(px(6.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_create_channel_modal(cx);
                                    }))
                                    .child(mono_icon("icons/close.svg", 15.0, t.text_muted)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_secondary)
                                    .child("Channel name"),
                            )
                            .child(
                                div()
                                    .h(px(38.0))
                                    .px_3()
                                    .rounded(px(8.0))
                                    .bg(t.canvas_bg)
                                    .border_1()
                                    .border_color(t.composer_border)
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(mono_icon(
                                        if is_priv {
                                            "icons/lock.svg"
                                        } else {
                                            "icons/hash.svg"
                                        },
                                        14.0,
                                        t.text_muted,
                                    ))
                                    .child(div().flex_1().child(self.new_channel_input.clone())),
                            ),
                    )
                    .child(
                        div()
                            .id("create-ch-toggle-priv")
                            .flex()
                            .items_center()
                            .justify_between()
                            .p_2p5()
                            .rounded(px(8.0))
                            .bg(t.canvas_bg)
                            .border_1()
                            .border_color(t.border_subtle)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.new_channel_private = !this.new_channel_private;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_primary)
                                            .child("Make private"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .child("Only invited members can view or join"),
                                    ),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(if is_priv {
                                        t.send_green
                                    } else {
                                        t.surface_hover
                                    })
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(if is_priv { "Private" } else { "Public" }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("create-ch-cancel")
                                    .px_3()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(t.border)
                                    .text_size(px(13.0))
                                    .text_color(t.text_secondary)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.surface_hover))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.close_create_channel_modal(cx);
                                    }))
                                    .child("Cancel"),
                            )
                            .child(
                                div()
                                    .id("create-ch-submit")
                                    .px_3p5()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .bg(t.send_green)
                                    .hover(|s| s.bg(t.send_green_hover))
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let name =
                                            this.new_channel_input.read(cx).value().trim().to_string();
                                        this.submit_create_channel(name, cx);
                                    }))
                                    .child("Create"),
                            ),
                    ),
            )
    }
}
