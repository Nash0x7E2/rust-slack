use crate::assets::has_dynamic_asset;
use crate::theme::SlackTheme;
use fast_slack_core::{
    ResolvedEmoji, SlackChannel, UserProfile, expand_shortcodes_in_text, resolve_shortcode,
};
use gpui::{
    AnyElement, App, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb,
    rgba,
};
use std::collections::HashMap;
use std::rc::Rc;

/// Inline Slack Markdown / `mrkdwn` token produced by [`parse_inline_spans`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdSpan {
    Text(String),
    Bold(String),
    Italic(String),
    Strike(String),
    Code(String),
    Mention(String),
    UserMention { user_id: String, label: String },
    ChannelMention { channel_id: String, label: String },
    Link { url: String, label: String },
    CustomEmoji { name: String, asset_key: String },
}

pub type MentionClickCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Lookup tables and optional click handlers for resolving Slack wire tokens (`<@U...>`, `<#C...>`, `:custom:`).
pub struct MrkdwnContext<'a> {
    pub users: &'a HashMap<String, UserProfile>,
    pub channels: &'a [SlackChannel],
    pub custom_emojis: &'a HashMap<String, String>,
    pub current_user_id: &'a str,
    pub on_user_mention: Option<MentionClickCallback>,
    pub on_channel_mention: Option<MentionClickCallback>,
}

/// Render full Slack `mrkdwn` (fenced code blocks, blockquotes, `*bold*`/`**bold**`,
/// `_italic_`, `~strike~`, `` `code` ``, `<@U...>` mentions, `<#C...>` channels,
/// `<https://...|label>` clickable links, Unicode `:emoji:` + `::skin-tone-N:`, and custom emojis).
pub fn render_slack_markdown(
    text: &str,
    ctx: &MrkdwnContext<'_>,
    t: SlackTheme,
) -> impl IntoElement {
    let mut blocks: Vec<AnyElement> = Vec::new();
    let mut lines = text.lines().peekable();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            let mut code_lines = Vec::new();
            let after_open = trimmed.trim_start_matches('`').trim();
            if !after_open.is_empty() && after_open.ends_with("```") {
                code_lines.push(after_open.trim_end_matches('`').to_string());
            } else {
                if !after_open.is_empty() && !after_open.chars().all(|c| c.is_ascii_alphanumeric()) {
                    code_lines.push(after_open.to_string());
                }
                for next in lines.by_ref() {
                    if next.trim().starts_with("```") {
                        break;
                    }
                    code_lines.push(next.to_string());
                }
            }
            let code_body = unescape_slack_entities(&code_lines.join("\n"));
            blocks.push(
                div()
                    .my_1()
                    .w_full()
                    .p_2p5()
                    .rounded(px(6.0))
                    .bg(t.code_bg)
                    .border_1()
                    .border_color(t.code_border)
                    .text_size(px(13.0))
                    .line_height(px(19.0))
                    .text_color(t.code_fg)
                    .child(code_body)
                    .into_any_element(),
            );
            continue;
        }

        // Slack blockquotes (`&gt; quote` or `> quote`)
        let quote_inner = line
            .strip_prefix("&gt; ")
            .or_else(|| line.strip_prefix("&gt;"))
            .or_else(|| line.strip_prefix("> "))
            .or_else(|| line.strip_prefix('>'));
        if let Some(q) = quote_inner {
            blocks.push(
                div()
                    .my_0p5()
                    .pl_3()
                    .border_l_2()
                    .border_color(t.border)
                    .child(render_inline_line(q, Some(ctx), t))
                    .into_any_element(),
            );
            continue;
        }

        blocks.push(render_inline_line(line, Some(ctx), t));
    }

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .children(blocks)
}

fn render_inline_line(
    line: &str,
    ctx: Option<&MrkdwnContext<'_>>,
    t: SlackTheme,
) -> AnyElement {
    let spans = parse_slack_inline_spans(line, ctx);
    if spans.len() == 1
        && let MdSpan::Text(plain) = &spans[0]
    {
        if is_jumbo_emoji_only(plain) {
            return div()
                .w_full()
                .min_w_0()
                .py_0p5()
                .text_size(px(32.0))
                .line_height(px(38.0))
                .child(plain.trim().to_string())
                .into_any_element();
        }
        return div()
            .w_full()
            .min_w_0()
            .text_size(px(15.0))
            .line_height(px(21.0))
            .text_color(t.text_primary)
            .child(plain.clone())
            .into_any_element();
    }

    let mut children: Vec<AnyElement> = Vec::with_capacity(spans.len());
    for (idx, span) in spans.into_iter().enumerate() {
        match span {
            MdSpan::Text(s) => {
                for chunk in s.split_inclusive(' ') {
                    children.push(div().child(chunk.to_string()).into_any_element());
                }
            }
            MdSpan::Bold(s) => children.push(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_primary)
                    .child(s)
                    .into_any_element(),
            ),
            MdSpan::Italic(s) => children.push(
                div()
                    .italic()
                    .text_color(t.text_primary)
                    .child(s)
                    .into_any_element(),
            ),
            MdSpan::Strike(s) => children.push(
                div()
                    .line_through()
                    .text_color(t.text_muted)
                    .child(s)
                    .into_any_element(),
            ),
            MdSpan::Code(s) => children.push(
                div()
                    .mx(px(2.0))
                    .px(px(5.0))
                    .py(px(0.5))
                    .rounded(px(3.0))
                    .bg(t.code_bg)
                    .border_1()
                    .border_color(t.code_border)
                    .text_size(px(13.0))
                    .text_color(t.code_fg)
                    .child(s)
                    .into_any_element(),
            ),
            MdSpan::Mention(s) => children.push(
                div()
                    .mx(px(1.0))
                    .px(px(4.0))
                    .rounded(px(4.0))
                    .bg(t.mention_pill_bg)
                    .text_color(t.link_blue)
                    .child(s)
                    .into_any_element(),
            ),
            MdSpan::UserMention { user_id, label } => {
                let on_click = ctx.and_then(|c| c.on_user_mention.clone());
                let is_self = ctx.is_some_and(|c| !c.current_user_id.is_empty() && c.current_user_id == user_id);
                let uid = user_id.clone();
                let mut el = div()
                    .id(SharedString::from(format!("md-user-{idx}-{user_id}")))
                    .mx(px(1.0))
                    .px(px(4.0))
                    .rounded(px(4.0))
                    .bg(if is_self {
                        rgba(0xF2C74438).into()
                    } else {
                        t.mention_pill_bg
                    })
                    .text_color(if is_self && t.is_dark {
                        rgb(0xF2C744).into()
                    } else {
                        t.link_blue
                    })
                    .child(label);
                if let Some(cb) = on_click {
                    el = el
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            cb(uid.clone(), window, cx);
                        });
                }
                children.push(el.into_any_element());
            }
            MdSpan::ChannelMention { channel_id, label } => {
                let on_click = ctx.and_then(|c| c.on_channel_mention.clone());
                let cid = channel_id.clone();
                let mut el = div()
                    .id(SharedString::from(format!("md-chan-{idx}-{channel_id}")))
                    .mx(px(1.0))
                    .px(px(4.0))
                    .rounded(px(4.0))
                    .bg(t.mention_pill_bg)
                    .text_color(t.link_blue)
                    .child(label);
                if let Some(cb) = on_click {
                    el = el
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            cb(cid.clone(), window, cx);
                        });
                }
                children.push(el.into_any_element());
            }
            MdSpan::Link { url, label } => {
                let open_url = url.clone();
                children.push(
                    div()
                        .id(SharedString::from(format!("md-link-{idx}-{url}")))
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
            MdSpan::CustomEmoji { name, asset_key } => {
                if has_dynamic_asset(&asset_key) {
                    children.push(
                        div()
                            .mx(px(1.0))
                            .size(px(20.0))
                            .flex_none()
                            .child(
                                img(SharedString::from(asset_key))
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                            .into_any_element(),
                    );
                } else {
                    children.push(div().child(format!(":{name}:")).into_any_element());
                }
            }
        }
    }

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_baseline()
        .text_size(px(15.0))
        .line_height(px(21.0))
        .text_color(t.text_primary)
        .children(children)
        .into_any_element()
}

/// True when a message consists solely of 1–3 Unicode emoji glyphs (matching Slack's 32px jumbo emoji rule).
fn is_jumbo_emoji_only(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut visible_count = 0usize;
    let mut has_emoji = false;
    for ch in trimmed.chars() {
        if ch.is_whitespace() || ch == '\u{FE0F}' || ch == '\u{200D}' {
            continue;
        }
        let cp = ch as u32;
        // Skin-tone modifiers attach to the preceding emoji
        if (0x1F3FB..=0x1F3FF).contains(&cp) {
            continue;
        }
        let is_emoji_char = matches!(
            cp,
            0x2600..=0x27BF
                | 0x1F000..=0x1FAFF
                | 0x2300..=0x23FF
                | 0x2B00..=0x2BFF
        );
        if !is_emoji_char {
            return false;
        }
        has_emoji = true;
        visible_count += 1;
        if visible_count > 3 {
            return false;
        }
    }
    has_emoji
}

/// Parse a single line of Slack message text into inline Markdown spans (no Slack context).
#[cfg(test)]
pub fn parse_inline_spans(line: &str) -> Vec<MdSpan> {
    parse_slack_inline_spans(line, None)
}

/// Parse a single line of Slack `mrkdwn` into rich inline spans, expanding Slack tokens
/// (`<@U...>`, `<#C...>`, `<https://...|label>`, `:shortcode:`) when present.
pub fn parse_slack_inline_spans(line: &str, ctx: Option<&MrkdwnContext<'_>>) -> Vec<MdSpan> {
    let mut out = Vec::new();
    let mut rest = line;
    let empty_custom = HashMap::new();
    let custom_emojis = ctx.map(|c| c.custom_emojis).unwrap_or(&empty_custom);

    while !rest.is_empty() {
        // Find the earliest inline delimiter: Slack `<...>`, `` ` ``, `**`, `*`, `_`, `~`
        let next_angle = find_slack_angle_token(rest);
        let next_code = rest.find('`');
        let next_dbl_bold = rest.find("**");
        let next_star_bold = find_mrkdwn_delim(rest, '*');
        let next_italic = find_mrkdwn_delim(rest, '_');
        let next_strike = find_mrkdwn_delim(rest, '~');

        #[derive(Copy, Clone)]
        enum Kind {
            Angle,
            Code,
            DblBold,
            StarBold,
            Italic,
            Strike,
        }

        let mut best: Option<(usize, Kind)> = None;
        let mut consider = |pos: Option<usize>, kind: Kind| {
            if let Some(p) = pos
                && best.is_none_or(|(bp, _)| p < bp)
            {
                best = Some((p, kind));
            }
        };
        consider(next_angle, Kind::Angle);
        consider(next_code, Kind::Code);
        consider(next_dbl_bold, Kind::DblBold);
        consider(next_star_bold, Kind::StarBold);
        consider(next_italic, Kind::Italic);
        consider(next_strike, Kind::Strike);

        let Some((idx, kind)) = best else {
            push_rich_text(rest, custom_emojis, &mut out);
            break;
        };

        if idx > 0 {
            push_rich_text(&rest[..idx], custom_emojis, &mut out);
        }

        match kind {
            Kind::Angle => {
                let after = &rest[idx + 1..];
                if let Some(end) = after.find('>') {
                    let inner = &after[..end];
                    emit_slack_angle_token(inner, ctx, &mut out);
                    rest = &after[end + 1..];
                } else {
                    push_rich_text(&rest[idx..], custom_emojis, &mut out);
                    break;
                }
            }
            Kind::Code => {
                let after = &rest[idx + 1..];
                if let Some(end) = after.find('`') {
                    out.push(MdSpan::Code(unescape_slack_entities(&after[..end])));
                    rest = &after[end + 1..];
                } else {
                    push_rich_text(&rest[idx..], custom_emojis, &mut out);
                    break;
                }
            }
            Kind::DblBold => {
                let after = &rest[idx + 2..];
                if let Some(end) = after.find("**") {
                    let inner = expand_shortcodes_in_text(
                        &unescape_slack_entities(&after[..end]),
                        custom_emojis,
                    );
                    out.push(MdSpan::Bold(inner));
                    rest = &after[end + 2..];
                } else {
                    push_rich_text(&rest[idx..], custom_emojis, &mut out);
                    break;
                }
            }
            Kind::StarBold => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_closing_delim(after, '*') {
                    let inner = expand_shortcodes_in_text(
                        &unescape_slack_entities(&after[..end]),
                        custom_emojis,
                    );
                    out.push(MdSpan::Bold(inner));
                    rest = &after[end + 1..];
                } else {
                    push_rich_text(&rest[idx..idx + 1], custom_emojis, &mut out);
                    rest = after;
                }
            }
            Kind::Italic => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_closing_delim(after, '_') {
                    let inner = expand_shortcodes_in_text(
                        &unescape_slack_entities(&after[..end]),
                        custom_emojis,
                    );
                    out.push(MdSpan::Italic(inner));
                    rest = &after[end + 1..];
                } else {
                    push_rich_text(&rest[idx..idx + 1], custom_emojis, &mut out);
                    rest = after;
                }
            }
            Kind::Strike => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_closing_delim(after, '~') {
                    let inner = expand_shortcodes_in_text(
                        &unescape_slack_entities(&after[..end]),
                        custom_emojis,
                    );
                    out.push(MdSpan::Strike(inner));
                    rest = &after[end + 1..];
                } else {
                    push_rich_text(&rest[idx..idx + 1], custom_emojis, &mut out);
                    rest = after;
                }
            }
        }
    }

    if out.is_empty() {
        out.push(MdSpan::Text(String::new()));
    }
    out
}

fn find_slack_angle_token(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let pos = offset + rel;
        let rest = &s[pos + 1..];
        if let Some(end) = rest.find('>') {
            let inner = &rest[..end];
            if inner.starts_with('@')
                || inner.starts_with('#')
                || inner.starts_with('!')
                || inner.starts_with("http://")
                || inner.starts_with("https://")
                || inner.starts_with("mailto:")
            {
                return Some(pos);
            }
        }
        offset = pos + 1;
    }
    None
}

fn emit_slack_angle_token(
    inner: &str,
    ctx: Option<&MrkdwnContext<'_>>,
    out: &mut Vec<MdSpan>,
) {
    if let Some(rest) = inner.strip_prefix('@') {
        let (uid, fallback) = rest.split_once('|').unwrap_or((rest, ""));
        let display = ctx
            .and_then(|c| c.users.get(uid))
            .map(|u| u.name.clone())
            .or_else(|| (!fallback.is_empty()).then(|| fallback.to_string()))
            .unwrap_or_else(|| uid.to_string());
        out.push(MdSpan::UserMention {
            user_id: uid.to_string(),
            label: format!("@{display}"),
        });
    } else if let Some(rest) = inner.strip_prefix('#') {
        let (cid, fallback) = rest.split_once('|').unwrap_or((rest, ""));
        let name = if !fallback.is_empty() {
            fallback.to_string()
        } else {
            ctx.and_then(|c| c.channels.iter().find(|ch| ch.id == cid))
                .map(|ch| ch.name.clone())
                .unwrap_or_else(|| cid.to_string())
        };
        out.push(MdSpan::ChannelMention {
            channel_id: cid.to_string(),
            label: format!("#{name}"),
        });
    } else if let Some(rest) = inner.strip_prefix('!') {
        let (cmd, label) = rest.split_once('|').unwrap_or((rest, ""));
        let display = if !label.is_empty() {
            label.to_string()
        } else {
            format!("@{cmd}")
        };
        out.push(MdSpan::Mention(display));
    } else if inner.starts_with("http://") || inner.starts_with("https://") {
        let (url, label) = inner.split_once('|').unwrap_or((inner, inner));
        out.push(MdSpan::Link {
            url: unescape_slack_entities(url),
            label: unescape_slack_entities(label),
        });
    } else if let Some(rest) = inner.strip_prefix("mailto:") {
        let (addr, label) = rest.split_once('|').unwrap_or((rest, rest));
        out.push(MdSpan::Link {
            url: format!("mailto:{addr}"),
            label: unescape_slack_entities(label),
        });
    } else {
        push_text(out, &format!("<{inner}>"));
    }
}

/// Find a Slack mrkdwn delimiter (`*`, `_`, `~`) at a valid word boundary with a matching close.
fn find_mrkdwn_delim(s: &str, delim: char) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find(delim) {
        let pos = offset + rel;
        let before_ok = pos == 0
            || s[..pos].ends_with(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''));
        let after = &s[pos + delim.len_utf8()..];
        // Avoid matching `**` as single `*`, and avoid matching leading whitespace
        let not_double = !after.starts_with(delim);
        let after_ok = after
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != delim);
        if before_ok && not_double && after_ok && find_closing_delim(after, delim).is_some() {
            return Some(pos);
        }
        offset = pos + delim.len_utf8();
    }
    None
}

fn find_closing_delim(after: &str, delim: char) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = after[offset..].find(delim) {
        let pos = offset + rel;
        if pos > 0 {
            let prev_char = after[..pos].chars().next_back();
            let next_char = after[pos + delim.len_utf8()..].chars().next();
            let prev_ok = prev_char.is_some_and(|c| !c.is_whitespace());
            let next_ok = next_char.is_none_or(|c| !c.is_alphanumeric() && c != delim);
            if prev_ok && next_ok {
                return Some(pos);
            }
        }
        offset = pos + delim.len_utf8();
    }
    None
}

fn unescape_slack_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

fn push_text(out: &mut Vec<MdSpan>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(MdSpan::Text(last)) = out.last_mut() {
        last.push_str(s);
    } else {
        out.push(MdSpan::Text(s.to_string()));
    }
}

/// Unescape HTML entities, resolve `:emoji:` shortcodes (Unicode + custom images),
/// and highlight `@mention` / `#channel` tokens.
fn push_rich_text(chunk: &str, custom_emojis: &HashMap<String, String>, out: &mut Vec<MdSpan>) {
    let unescaped = unescape_slack_entities(chunk);
    // Split out any custom image emojis while expanding Unicode shortcodes inline
    if custom_emojis.is_empty() {
        let expanded = expand_shortcodes_in_text(&unescaped, custom_emojis);
        push_text_with_mentions(&expanded, out);
        return;
    }

    let bytes = unescaped.as_bytes();
    let mut seg_start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':'
            && let Some((end, name)) = match_custom_emoji_token(&unescaped[i..], custom_emojis)
        {
            if i > seg_start {
                let expanded = expand_shortcodes_in_text(&unescaped[seg_start..i], custom_emojis);
                push_text_with_mentions(&expanded, out);
            }
            out.push(MdSpan::CustomEmoji {
                asset_key: format!("remote/emoji/{name}"),
                name,
            });
            i += end;
            seg_start = i;
            continue;
        }
        let ch = unescaped[i..].chars().next().unwrap();
        i += ch.len_utf8();
    }
    if seg_start < unescaped.len() {
        let expanded = expand_shortcodes_in_text(&unescaped[seg_start..], custom_emojis);
        push_text_with_mentions(&expanded, out);
    }
}

fn match_custom_emoji_token(
    slice: &str,
    custom_emojis: &HashMap<String, String>,
) -> Option<(usize, String)> {
    let rest = slice.strip_prefix(':')?;
    for (pos, ch) in rest.char_indices() {
        if ch == ':' {
            if pos == 0 {
                return None;
            }
            let base = &rest[..pos];
            if let Some(ResolvedEmoji::CustomImage { name, .. }) =
                resolve_shortcode(base, custom_emojis)
            {
                return Some((1 + pos + 1, name));
            }
            return None;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '+') {
            return None;
        }
        if pos > 64 {
            return None;
        }
    }
    None
}

fn push_text_with_mentions(chunk: &str, out: &mut Vec<MdSpan>) {
    let mut text_start = 0;
    let mut chars = chunk.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if (ch == '@' || ch == '#')
            && (i == 0 || chunk[..i].ends_with(|c: char| c.is_whitespace()))
        {
            let mut end = i + ch.len_utf8();
            while let Some(&(j, c2)) = chars.peek() {
                if c2.is_alphanumeric() || c2 == '-' || c2 == '_' {
                    end = j + c2.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            if end > i + 1 {
                if i > text_start {
                    push_text(out, &chunk[text_start..i]);
                }
                out.push(MdSpan::Mention(chunk[i..end].to_string()));
                text_start = end;
            }
        }
    }
    if text_start < chunk.len() {
        push_text(out, &chunk[text_start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_mrkdwn_mentions_and_unclosed_delimiters() {
        assert_eq!(parse_inline_spans(""), vec![MdSpan::Text(String::new())]);
        assert_eq!(
            parse_inline_spans("Hey @bob, *bold*, _italic_, ~strike~, `cargo test` in #releases!"),
            vec![
                MdSpan::Text("Hey ".into()),
                MdSpan::Mention("@bob".into()),
                MdSpan::Text(", ".into()),
                MdSpan::Bold("bold".into()),
                MdSpan::Text(", ".into()),
                MdSpan::Italic("italic".into()),
                MdSpan::Text(", ".into()),
                MdSpan::Strike("strike".into()),
                MdSpan::Text(", ".into()),
                MdSpan::Code("cargo test".into()),
                MdSpan::Text(" in ".into()),
                MdSpan::Mention("#releases".into()),
                MdSpan::Text("!".into()),
            ]
        );
        assert_eq!(
            parse_inline_spans("email user@example.com issue#42 **unclosed @alice"),
            vec![
                MdSpan::Text("email user@example.com issue#42 **unclosed ".into()),
                MdSpan::Mention("@alice".into()),
            ]
        );
    }

    #[test]
    fn slack_wire_tokens_and_shortcodes() {
        let mut users = HashMap::new();
        let mut nash = UserProfile::fallback("U0123");
        nash.name = "Nash".into();
        users.insert("U0123".into(), nash);
        let channels = Vec::new();
        let custom = HashMap::new();
        let ctx = MrkdwnContext {
            users: &users,
            channels: &channels,
            custom_emojis: &custom,
            current_user_id: "U0123",
            on_user_mention: None,
            on_channel_mention: None,
        };

        let spans = parse_slack_inline_spans(
            "Hi <@U0123> in <#C999|rust-lab> &amp; <https://slack.com|Slack> :crab: :thumbsup::skin-tone-3:",
            Some(&ctx),
        );
        assert_eq!(
            spans,
            vec![
                MdSpan::Text("Hi ".into()),
                MdSpan::UserMention {
                    user_id: "U0123".into(),
                    label: "@Nash".into(),
                },
                MdSpan::Text(" in ".into()),
                MdSpan::ChannelMention {
                    channel_id: "C999".into(),
                    label: "#rust-lab".into(),
                },
                MdSpan::Text(" & ".into()),
                MdSpan::Link {
                    url: "https://slack.com".into(),
                    label: "Slack".into(),
                },
                MdSpan::Text(" 🦀 👍🏼".into()),
            ]
        );
    }
}
