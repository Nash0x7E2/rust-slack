use crate::assets::has_dynamic_asset;
use crate::components::mono_icon;
use crate::theme::SlackTheme;
use fast_slack_core::{BlockCard, MessageUnfurl};
use gpui::{AnyElement, FontWeight, Hsla, ObjectFit, SharedString, div, img, prelude::*, px, rgb};

/// Deterministic `remote/unfurl/...` dynamic asset key for caching external unfurl and Block Kit
/// thumbnails without adding hash crate dependencies.
#[allow(dead_code)]
pub fn unfurl_asset_key(url: &str) -> String {
    if url.starts_with("remote/") {
        return url.to_string();
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("remote/unfurl/{hash:016x}")
}

/// Resolve a Slack attachment `color` string (`"good"`, `"warning"`, `"danger"`, `"#36a64f"`,
/// `"1D9BD1"`, `"#abc"`) into a themed GPUI [`Hsla`] accent bar color.
#[allow(dead_code)]
pub fn parse_unfurl_accent_color(color: Option<&str>, theme: SlackTheme) -> Hsla {
    let Some(raw) = color.map(str::trim).filter(|s| !s.is_empty()) else {
        return theme.border;
    };
    match raw.to_ascii_lowercase().as_str() {
        "good" => return theme.presence_green,
        "warning" => return theme.presence_away,
        "danger" => return theme.mention_red,
        _ => {}
    }

    let hex = raw.trim_start_matches('#');
    if hex.len() == 6
        && let Ok(v) = u32::from_str_radix(hex, 16)
    {
        return rgb(v).into();
    }
    if hex.len() == 3
        && let Ok(v) = u32::from_str_radix(hex, 16)
    {
        let r = ((v >> 8) & 0xF) * 0x11;
        let g = ((v >> 4) & 0xF) * 0x11;
        let b = (v & 0xF) * 0x11;
        return rgb((r << 16) | (g << 8) | b).into();
    }
    theme.border
}

/// Render Slack-authentic link unfurl cards with a 3px colored left accent bar, service name,
/// clickable title (`cx.open_url`), description text, optional thumbnail/image, and footer.
#[allow(dead_code)]
pub fn render_unfurls(unfurls: &[MessageUnfurl], theme: SlackTheme) -> impl IntoElement {
    div()
        .mt_1p5()
        .flex()
        .flex_col()
        .gap_2()
        .children(
            unfurls
                .iter()
                .enumerate()
                .map(|(idx, u)| render_single_unfurl(idx, u, theme)),
        )
}

fn render_single_unfurl(idx: usize, unfurl: &MessageUnfurl, t: SlackTheme) -> impl IntoElement {
    let accent = parse_unfurl_accent_color(unfurl.color.as_deref(), t);
    let body_text = unfurl.text.as_deref().or_else(|| {
        if unfurl.title.is_none() {
            unfurl.fallback.as_deref()
        } else {
            None
        }
    });

    let cached_thumb = unfurl
        .thumb_url
        .as_deref()
        .map(unfurl_asset_key)
        .filter(|k| has_dynamic_asset(k));
    let cached_image = unfurl
        .image_url
        .as_deref()
        .map(unfurl_asset_key)
        .filter(|k| has_dynamic_asset(k));

    div()
        .max_w(px(560.0))
        .flex()
        .gap_3()
        // 3px Slack left accent bar (stretches to full card height by default flex alignment)
        .child(div().w(px(3.0)).flex_none().rounded_full().bg(accent))
        // Unfurl body + optional right thumbnail
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when_some(unfurl.service_name.as_deref(), |d, svc| {
                            d.child(
                                div()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_secondary)
                                    .child(unescape_slack_entities(svc)),
                            )
                        })
                        .when_some(unfurl.title.as_deref(), |d, title| {
                            let label = unescape_slack_entities(title);
                            if let Some(url) = unfurl.title_link.clone() {
                                d.child(
                                    div()
                                        .id(SharedString::from(format!("unfurl-title-{idx}-{url}")))
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.link_blue)
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        .on_click(move |_, _, cx| {
                                            cx.open_url(&url);
                                        })
                                        .child(label),
                                )
                            } else {
                                d.child(
                                    div()
                                        .text_size(px(14.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child(label),
                                )
                            }
                        })
                        .when_some(body_text, |d, body| {
                            d.child(render_compact_mrkdwn(body, t, format!("unfurl-{idx}")))
                        })
                        .when_some(cached_image, |d, img_key| {
                            let click_url = unfurl.image_url.clone().or_else(|| unfurl.title_link.clone());
                            d.child(
                                div()
                                    .id(SharedString::from(format!("unfurl-img-{idx}")))
                                    .mt_1()
                                    .max_w(px(360.0))
                                    .max_h(px(220.0))
                                    .rounded(px(6.0))
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .overflow_hidden()
                                    .when(click_url.is_some(), |el| el.cursor_pointer())
                                    .on_click(move |_, _, cx| {
                                        if let Some(u) = &click_url {
                                            cx.open_url(u);
                                        }
                                    })
                                    .child(
                                        img(SharedString::from(img_key))
                                            .max_w(px(360.0))
                                            .max_h(px(220.0))
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            )
                        })
                        .when_some(unfurl.footer.as_deref(), |d, footer| {
                            d.child(
                                div()
                                    .mt_0p5()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .child(unescape_slack_entities(footer)),
                            )
                        }),
                )
                .when_some(cached_thumb, |d, thumb_key| {
                    let click_url = unfurl.title_link.clone().or_else(|| unfurl.thumb_url.clone());
                    d.child(
                        div()
                            .id(SharedString::from(format!("unfurl-thumb-{idx}")))
                            .size(px(64.0))
                            .flex_none()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(t.border_subtle)
                            .overflow_hidden()
                            .when(click_url.is_some(), |el| el.cursor_pointer())
                            .on_click(move |_, _, cx| {
                                if let Some(u) = &click_url {
                                    cx.open_url(u);
                                }
                            })
                            .child(
                                img(SharedString::from(thumb_key))
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            ),
                    )
                }),
        )
}

/// Render Slack Block Kit cards (`Header`, `Section` with optional 2-column fields grid and
/// accessory image, `Divider`, `Context`, and `Image`) matching `SlackTheme`.
#[allow(dead_code)]
pub fn render_block_cards(blocks: &[BlockCard], theme: SlackTheme) -> impl IntoElement {
    div()
        .mt_1p5()
        .max_w(px(600.0))
        .flex()
        .flex_col()
        .gap_1p5()
        .children(
            blocks
                .iter()
                .enumerate()
                .map(|(idx, block)| render_single_block(idx, block, theme)),
        )
}

fn render_single_block(idx: usize, block: &BlockCard, t: SlackTheme) -> AnyElement {
    match block {
        BlockCard::Header { text } => div()
            .pt_1()
            .text_size(px(15.0))
            .font_weight(FontWeight::BOLD)
            .text_color(t.text_primary)
            .child(unescape_slack_entities(text))
            .into_any_element(),

        BlockCard::Section {
            text,
            fields,
            accessory_image_url,
            accessory_alt_text,
        } => {
            let cached_acc = accessory_image_url
                .as_deref()
                .map(unfurl_asset_key)
                .filter(|k| has_dynamic_asset(k));

            div()
                .w_full()
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .when_some(text.as_deref(), |d, txt| {
                            d.child(render_compact_mrkdwn(txt, t, format!("blk-sec-{idx}")))
                        })
                        .when(!fields.is_empty(), |d| {
                            let rows: Vec<AnyElement> = fields
                                .chunks(2)
                                .enumerate()
                                .map(|(r_idx, pair)| {
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_start()
                                        .gap_4()
                                        .children(pair.iter().enumerate().map(|(c_idx, field)| {
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .child(render_compact_mrkdwn(
                                                    field,
                                                    t,
                                                    format!("blk-fld-{idx}-{r_idx}-{c_idx}"),
                                                ))
                                        }))
                                        .into_any_element()
                                })
                                .collect();
                            d.child(div().w_full().flex().flex_col().gap_1p5().children(rows))
                        }),
                )
                .when_some(cached_acc, |d, acc_key| {
                    let click_url = accessory_image_url.clone();
                    d.child(
                        div()
                            .id(SharedString::from(format!("blk-acc-{idx}")))
                            .size(px(64.0))
                            .flex_none()
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(t.border_subtle)
                            .overflow_hidden()
                            .when(click_url.is_some(), |el| el.cursor_pointer())
                            .on_click(move |_, _, cx| {
                                if let Some(u) = &click_url {
                                    cx.open_url(u);
                                }
                            })
                            .child(
                                img(SharedString::from(acc_key))
                                    .size_full()
                                    .object_fit(ObjectFit::Cover),
                            ),
                    )
                })
                .when(
                    accessory_image_url.is_some()
                        && accessory_image_url
                            .as_deref()
                            .map(unfurl_asset_key)
                            .is_none_or(|k| !has_dynamic_asset(&k)),
                    |d| {
                        let url = accessory_image_url.clone().unwrap_or_default();
                        let alt = accessory_alt_text
                            .clone()
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| "Image".into());
                        d.child(
                            div()
                                .id(SharedString::from(format!("blk-acc-link-{idx}")))
                                .flex_none()
                                .px_2()
                                .py_1()
                                .rounded(px(6.0))
                                .bg(t.surface_bg)
                                .border_1()
                                .border_color(t.border)
                                .hover(|s| s.bg(t.surface_hover))
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_size(px(11.0))
                                .text_color(t.link_blue)
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&url);
                                })
                                .child(mono_icon("icons/link.svg", 11.0, t.link_blue))
                                .child(alt),
                        )
                    },
                )
                .into_any_element()
        }

        BlockCard::Divider => div()
            .my_1()
            .w_full()
            .h(px(1.0))
            .bg(t.border_subtle)
            .into_any_element(),

        BlockCard::Context { elements } => {
            let mut row_items: Vec<AnyElement> = Vec::with_capacity(elements.len() * 2);
            for (el_idx, item) in elements.iter().enumerate() {
                if el_idx > 0 {
                    row_items.push(
                        div()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child("·")
                            .into_any_element(),
                    );
                }
                row_items.push(
                    div()
                        .text_size(px(12.0))
                        .text_color(t.text_muted)
                        .child(strip_simple_mrkdwn(item))
                        .into_any_element(),
                );
            }
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .children(row_items)
                .into_any_element()
        }

        BlockCard::Image {
            image_url,
            alt_text,
            title,
        } => {
            let key = unfurl_asset_key(image_url);
            let click_url = image_url.clone();
            let caption = title.clone().filter(|s| !s.is_empty());
            let fallback_label = if alt_text.is_empty() {
                "Open image".to_string()
            } else {
                alt_text.clone()
            };

            div()
                .flex()
                .flex_col()
                .gap_1()
                .when_some(caption, |d, cap| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_secondary)
                            .child(unescape_slack_entities(&cap)),
                    )
                })
                .child(if has_dynamic_asset(&key) {
                    div()
                        .id(SharedString::from(format!("blk-img-{idx}")))
                        .max_w(px(380.0))
                        .max_h(px(240.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.open_url(&click_url);
                        })
                        .child(
                            img(SharedString::from(key))
                                .max_w(px(380.0))
                                .max_h(px(240.0))
                                .object_fit(ObjectFit::Contain),
                        )
                        .into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("blk-img-link-{idx}")))
                        .max_w(px(380.0))
                        .px_3()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(t.surface_bg)
                        .border_1()
                        .border_color(t.border)
                        .hover(|s| s.bg(t.surface_hover))
                        .flex()
                        .items_center()
                        .gap_2()
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            cx.open_url(&click_url);
                        })
                        .child(mono_icon("icons/files.svg", 14.0, t.link_blue))
                        .child(
                            div()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.link_blue)
                                .truncate()
                                .child(fallback_label),
                        )
                        .into_any_element()
                })
                .into_any_element()
        }
    }
}

/// Compact inline Slack `mrkdwn` token for unfurls and Block Kit text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CompactSpan {
    Text(String),
    Bold(String),
    Code(String),
    Link { url: String, label: String },
}

fn render_compact_mrkdwn(text: &str, t: SlackTheme, id_prefix: String) -> impl IntoElement {
    let lines: Vec<AnyElement> = text
        .lines()
        .enumerate()
        .map(|(line_idx, line)| {
            let spans = parse_compact_mrkdwn_line(line);
            if spans.len() == 1
                && let CompactSpan::Text(plain) = &spans[0]
            {
                return div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(13.5))
                    .line_height(px(19.0))
                    .text_color(t.text_primary)
                    .child(plain.clone())
                    .into_any_element();
            }

            let mut children: Vec<AnyElement> = Vec::with_capacity(spans.len());
            for (span_idx, span) in spans.into_iter().enumerate() {
                match span {
                    CompactSpan::Text(s) => {
                        for chunk in s.split_inclusive(' ') {
                            children.push(div().child(chunk.to_string()).into_any_element());
                        }
                    }
                    CompactSpan::Bold(s) => children.push(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_primary)
                            .child(s)
                            .into_any_element(),
                    ),
                    CompactSpan::Code(s) => children.push(
                        div()
                            .mx(px(1.5))
                            .px(px(4.0))
                            .rounded(px(3.0))
                            .bg(t.code_bg)
                            .border_1()
                            .border_color(t.code_border)
                            .text_size(px(12.0))
                            .text_color(t.code_fg)
                            .child(s)
                            .into_any_element(),
                    ),
                    CompactSpan::Link { url, label } => {
                        let open_url = url.clone();
                        children.push(
                            div()
                                .id(SharedString::from(format!(
                                    "{id_prefix}-l{line_idx}-s{span_idx}"
                                )))
                                .text_color(t.link_blue)
                                .cursor_pointer()
                                .hover(|s| s.underline())
                                .on_click(move |_, _, cx| {
                                    cx.open_url(&open_url);
                                })
                                .child(label)
                                .into_any_element(),
                        );
                    }
                }
            }

            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_baseline()
                .text_size(px(13.5))
                .line_height(px(19.0))
                .text_color(t.text_primary)
                .children(children)
                .into_any_element()
        })
        .collect();

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(lines)
}

fn parse_compact_mrkdwn_line(line: &str) -> Vec<CompactSpan> {
    let mut out = Vec::new();
    let mut rest = line;

    while !rest.is_empty() {
        let next_link = find_slack_link(rest);
        let next_code = find_delim_pair(rest, '`');
        let next_bold = find_delim_pair(rest, '*');

        let earliest = [
            next_link.map(|(s, e)| (s, e, 0u8)),
            next_code.map(|(s, e)| (s, e, 1u8)),
            next_bold.map(|(s, e)| (s, e, 2u8)),
        ]
        .into_iter()
        .flatten()
        .min_by_key(|(s, _, _)| *s);

        let Some((start, end, kind)) = earliest else {
            out.push(CompactSpan::Text(unescape_slack_entities(rest)));
            break;
        };

        if start > 0 {
            out.push(CompactSpan::Text(unescape_slack_entities(&rest[..start])));
        }

        let inner = &rest[start + 1..end];
        match kind {
            0 => {
                if let Some((url, label)) = inner.split_once('|') {
                    out.push(CompactSpan::Link {
                        url: unescape_slack_entities(url),
                        label: unescape_slack_entities(label),
                    });
                } else {
                    let clean = unescape_slack_entities(inner);
                    out.push(CompactSpan::Link {
                        url: clean.clone(),
                        label: clean,
                    });
                }
            }
            1 => out.push(CompactSpan::Code(unescape_slack_entities(inner))),
            _ => out.push(CompactSpan::Bold(unescape_slack_entities(inner))),
        }

        rest = &rest[end + 1..];
    }

    if out.is_empty() {
        out.push(CompactSpan::Text(String::new()));
    }
    out
}

fn find_slack_link(s: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let start = offset + rel;
        let after = &s[start + 1..];
        if let Some(close_rel) = after.find('>') {
            let inner = &after[..close_rel];
            if inner.starts_with("http://") || inner.starts_with("https://") {
                return Some((start, start + 1 + close_rel));
            }
        }
        offset = start + 1;
    }
    None
}

fn find_delim_pair(s: &str, delim: char) -> Option<(usize, usize)> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find(delim) {
        let start = offset + rel;
        let after = &s[start + 1..];
        if let Some(close_rel) = after.find(delim)
            && close_rel > 0
        {
            return Some((start, start + 1 + close_rel));
        }
        offset = start + 1;
    }
    None
}

fn strip_simple_mrkdwn(s: &str) -> String {
    let spans = parse_compact_mrkdwn_line(s);
    let mut out = String::new();
    for sp in spans {
        match sp {
            CompactSpan::Text(t) | CompactSpan::Bold(t) | CompactSpan::Code(t) => out.push_str(&t),
            CompactSpan::Link { label, .. } => out.push_str(&label),
        }
    }
    out
}

fn unescape_slack_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_slack_unfurl_accent_colors() {
        let t = SlackTheme::midnight_dark();

        assert_eq!(parse_unfurl_accent_color(Some("good"), t), t.presence_green);
        assert_eq!(
            parse_unfurl_accent_color(Some("WARNING"), t),
            t.presence_away
        );
        assert_eq!(parse_unfurl_accent_color(Some("danger"), t), t.mention_red);
        assert_eq!(
            parse_unfurl_accent_color(Some("#36a64f"), t),
            Hsla::from(rgb(0x36A64F))
        );
        assert_eq!(
            parse_unfurl_accent_color(Some("1D9BD1"), t),
            Hsla::from(rgb(0x1D9BD1))
        );
        assert_eq!(
            parse_unfurl_accent_color(Some("#0f8"), t),
            Hsla::from(rgb(0x00FF88))
        );
        assert_eq!(parse_unfurl_accent_color(None, t), t.border);
        assert_eq!(parse_unfurl_accent_color(Some("invalid"), t), t.border);
    }

    #[test]
    fn unfurl_asset_key_is_deterministic_and_preserves_remote_keys() {
        let k1 = unfurl_asset_key("https://cdn.example.com/thumb.png");
        let k2 = unfurl_asset_key("https://cdn.example.com/thumb.png");
        let k3 = unfurl_asset_key("https://cdn.example.com/other.png");
        assert!(k1.starts_with("remote/unfurl/"));
        assert_eq!(k1, k2);
        assert_ne!(k1, k3);
        assert_eq!(unfurl_asset_key("remote/custom/1"), "remote/custom/1");
    }

    #[test]
    fn parses_compact_mrkdwn_links_bold_and_code() {
        let spans = parse_compact_mrkdwn_line(
            "See *PR #42* at <https://github.com/org/repo|GitHub &amp; CI> (`ok`)",
        );
        assert_eq!(
            spans,
            vec![
                CompactSpan::Text("See ".into()),
                CompactSpan::Bold("PR #42".into()),
                CompactSpan::Text(" at ".into()),
                CompactSpan::Link {
                    url: "https://github.com/org/repo".into(),
                    label: "GitHub & CI".into(),
                },
                CompactSpan::Text(" (".into()),
                CompactSpan::Code("ok".into()),
                CompactSpan::Text(")".into()),
            ]
        );
    }
}
