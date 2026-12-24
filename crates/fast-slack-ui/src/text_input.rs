use crate::theme::SlackTheme;
use fast_slack_core::expand_shortcodes_in_text;
use gpui::{
    AnyElement, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    KeyDownEvent, SharedString, Window, div, prelude::*, px, rgba,
};
use std::collections::HashMap;

/// Event emitted by `SlackTextInput` when the user edits text or presses Enter.
#[derive(Debug, Clone)]
pub enum TextInputEvent {
    Changed,
    Submitted(String),
    Escape,
    Up,
    Down,
    Tab,
    PasteImage,
}

/// Lightweight, 100% pure-native GPUI text input with theme-aware colors,
/// word wrapping, live Slack mrkdwn/@mention preview in multiline composers,
/// cursor navigation, clipboard copy/paste, Shift+Enter newlines, and zero bloat.
pub struct SlackTextInput {
    focus_handle: FocusHandle,
    value: String,
    cursor_byte: usize,
    placeholder: SharedString,
    multiline: bool,
    rich_mrkdwn: bool,
    autocomplete_open: bool,
    text_color: Hsla,
    placeholder_color: Hsla,
    caret_color: Hsla,
    link_blue: Hsla,
    mention_bg: Hsla,
    code_bg: Hsla,
    code_fg: Hsla,
    code_border: Hsla,
    mention_names: HashMap<String, String>,
    channel_names: HashMap<String, String>,
}

impl SlackTextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let t = SlackTheme::midnight_dark();
        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            cursor_byte: 0,
            placeholder: placeholder.into(),
            multiline,
            rich_mrkdwn: multiline,
            autocomplete_open: false,
            text_color: t.text_primary,
            placeholder_color: t.text_muted,
            caret_color: t.link_blue,
            link_blue: t.link_blue,
            mention_bg: t.mention_pill_bg,
            code_bg: t.code_bg,
            code_fg: t.code_fg,
            code_border: t.code_border,
            mention_names: HashMap::new(),
            channel_names: HashMap::new(),
        }
    }

    pub fn set_autocomplete_open(&mut self, open: bool) {
        self.autocomplete_open = open;
    }

    pub fn set_colors(&mut self, text: Hsla, placeholder: Hsla, caret: Hsla, cx: &mut Context<Self>) {
        self.text_color = text;
        self.placeholder_color = placeholder;
        self.caret_color = caret;
        cx.notify();
    }

    pub fn set_theme(&mut self, theme: SlackTheme, cx: &mut Context<Self>) {
        self.text_color = theme.text_primary;
        self.placeholder_color = theme.text_muted;
        self.caret_color = theme.link_blue;
        self.link_blue = theme.link_blue;
        self.mention_bg = theme.mention_pill_bg;
        self.code_bg = theme.code_bg;
        self.code_fg = theme.code_fg;
        self.code_border = theme.code_border;
        cx.notify();
    }

    pub fn set_rich_lookup(
        &mut self,
        mention_names: HashMap<String, String>,
        channel_names: HashMap<String, String>,
    ) {
        self.mention_names = mention_names;
        self.channel_names = channel_names;
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.placeholder = placeholder.into();
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.value.clear();
        self.cursor_byte = 0;
        cx.notify();
    }

    pub fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        self.cursor_byte = value.len();
        self.value = value;
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    pub fn replace_tail_from(&mut self, start_byte: usize, replacement: &str, cx: &mut Context<Self>) {
        if start_byte <= self.value.len() && self.value.is_char_boundary(start_byte) {
            self.value.truncate(start_byte);
            self.value.push_str(replacement);
            self.cursor_byte = self.value.len();
            cx.emit(TextInputEvent::Changed);
            cx.notify();
        }
    }

    pub fn insert_str(&mut self, s: &str, cx: &mut Context<Self>) {
        let idx = self.cursor_byte.min(self.value.len());
        self.value.insert_str(idx, s);
        self.cursor_byte = idx + s.len();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    pub fn wrap_selection(&mut self, prefix: &str, suffix: &str, cx: &mut Context<Self>) {
        if suffix.is_empty() {
            self.insert_str(prefix, cx);
            return;
        }
        let idx = self.cursor_byte.min(self.value.len());
        self.value.insert_str(idx, &format!("{prefix}{suffix}"));
        self.cursor_byte = idx + prefix.len();
        cx.emit(TextInputEvent::Changed);
        cx.notify();
    }

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;

        if mods.platform {
            match key {
                "v" => {
                    let pasted_text = cx
                        .read_from_clipboard()
                        .and_then(|item| item.text())
                        .filter(|t| !t.is_empty());
                    if let Some(text) = pasted_text {
                        self.insert_str(&text, cx);
                    } else {
                        cx.emit(TextInputEvent::PasteImage);
                    }
                    cx.stop_propagation();
                    return;
                }
                "c" => {
                    if !self.value.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
                    }
                    cx.stop_propagation();
                    return;
                }
                "x" => {
                    if !self.value.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(self.value.clone()));
                        self.value.clear();
                        self.cursor_byte = 0;
                        cx.emit(TextInputEvent::Changed);
                        cx.notify();
                    }
                    cx.stop_propagation();
                    return;
                }
                "b" if self.multiline => {
                    self.wrap_selection("*", "*", cx);
                    cx.stop_propagation();
                    return;
                }
                "i" if self.multiline => {
                    self.wrap_selection("_", "_", cx);
                    cx.stop_propagation();
                    return;
                }
                "left" => {
                    self.cursor_byte = line_start(&self.value, self.cursor_byte);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "right" => {
                    self.cursor_byte = line_end(&self.value, self.cursor_byte);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "a" => {
                    self.cursor_byte = self.value.len();
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                "backspace" => {
                    self.value.clear();
                    self.cursor_byte = 0;
                    cx.emit(TextInputEvent::Changed);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                _ => return,
            }
        }

        match key {
            "escape" => {
                cx.emit(TextInputEvent::Escape);
                cx.stop_propagation();
            }
            "up" if self.autocomplete_open => {
                cx.emit(TextInputEvent::Up);
                cx.stop_propagation();
            }
            "down" if self.autocomplete_open => {
                cx.emit(TextInputEvent::Down);
                cx.stop_propagation();
            }
            "tab" if self.autocomplete_open => {
                cx.emit(TextInputEvent::Tab);
                cx.stop_propagation();
            }
            "enter" => {
                if self.autocomplete_open && !mods.shift {
                    cx.emit(TextInputEvent::Tab);
                } else if self.multiline && mods.shift {
                    self.insert_str("\n", cx);
                } else {
                    let submitted = self.value.trim().to_string();
                    if !submitted.is_empty() {
                        self.value.clear();
                        self.cursor_byte = 0;
                        cx.emit(TextInputEvent::Submitted(submitted));
                        cx.notify();
                    }
                }
                cx.stop_propagation();
            }
            "backspace" => {
                if self.cursor_byte > 0 {
                    let prev = if mods.alt {
                        prev_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        prev_char_boundary(&self.value, self.cursor_byte)
                    };
                    self.value.drain(prev..self.cursor_byte);
                    self.cursor_byte = prev;
                    cx.emit(TextInputEvent::Changed);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "delete" => {
                if self.cursor_byte < self.value.len() {
                    let next = next_char_boundary(&self.value, self.cursor_byte);
                    self.value.drain(self.cursor_byte..next);
                    cx.emit(TextInputEvent::Changed);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "left" => {
                if self.cursor_byte > 0 {
                    self.cursor_byte = if mods.alt {
                        prev_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        prev_char_boundary(&self.value, self.cursor_byte)
                    };
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "right" => {
                if self.cursor_byte < self.value.len() {
                    self.cursor_byte = if mods.alt {
                        next_word_boundary(&self.value, self.cursor_byte)
                    } else {
                        next_char_boundary(&self.value, self.cursor_byte)
                    };
                    cx.notify();
                }
                cx.stop_propagation();
            }
            "home" => {
                self.cursor_byte = 0;
                cx.notify();
                cx.stop_propagation();
            }
            "end" => {
                self.cursor_byte = self.value.len();
                cx.notify();
                cx.stop_propagation();
            }
            "space" => {
                self.insert_str(" ", cx);
                cx.stop_propagation();
            }
            _ => {
                if let Some(ch) = &event.keystroke.key_char
                    && !ch.is_empty()
                    && !mods.control
                    && !mods.alt
                {
                    self.insert_str(ch, cx);
                    cx.stop_propagation();
                }
            }
        }
    }
}

impl EventEmitter<TextInputEvent> for SlackTextInput {}

impl Focusable for SlackTextInput {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SlackTextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_focused = self.focus_handle.is_focused(window);
        let focus = self.focus_handle.clone();
        let is_empty = self.value.is_empty();
        let placeholder = self.placeholder.clone();
        let text_col = self.text_color;
        let ph_col = self.placeholder_color;
        let caret_col = self.caret_color;
        let rich = self.rich_mrkdwn;
        let style = RichStyle {
            text_color: self.text_color,
            link_blue: self.link_blue,
            mention_bg: self.mention_bg,
            code_bg: self.code_bg,
            code_fg: self.code_fg,
            code_border: self.code_border,
        };

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, _| {
                window.focus(&focus);
            })
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .min_h(px(22.0))
            .flex()
            .items_center()
            .cursor_text()
            .text_size(px(15.0))
            .line_height(px(22.0))
            .text_color(text_col)
            .when(is_empty && !is_focused, |d| {
                d.text_color(ph_col).child(placeholder.clone())
            })
            .when(is_empty && is_focused, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .child(div().w(px(1.5)).h(px(18.0)).bg(caret_col))
                        .child(div().ml(px(2.0)).text_color(ph_col).child(placeholder)),
                )
            })
            .when(!is_empty, |d| {
                let cursor = self.cursor_byte.min(self.value.len());
                if self.multiline {
                    let mut rows = Vec::new();
                    let mut offset = 0usize;
                    for segment in self.value.split('\n') {
                        let end = offset + segment.len();
                        let has_caret = is_focused && cursor >= offset && cursor <= end;
                        let mut children: Vec<AnyElement> = Vec::new();
                        if has_caret {
                            let local = cursor - offset;
                            push_rendered_slice(
                                &segment[..local],
                                rich,
                                &self.mention_names,
                                &self.channel_names,
                                style,
                                &mut children,
                            );
                            children.push(
                                div()
                                    .w(px(1.5))
                                    .h(px(18.0))
                                    .bg(caret_col)
                                    .flex_none()
                                    .into_any_element(),
                            );
                            push_rendered_slice(
                                &segment[local..],
                                rich,
                                &self.mention_names,
                                &self.channel_names,
                                style,
                                &mut children,
                            );
                        } else {
                            push_rendered_slice(
                                segment,
                                rich,
                                &self.mention_names,
                                &self.channel_names,
                                style,
                                &mut children,
                            );
                        }
                        rows.push(
                            div()
                                .w_full()
                                .min_w_0()
                                .min_h(px(22.0))
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .children(children),
                        );
                        offset = end + 1;
                    }
                    d.child(div().w_full().min_w_0().flex().flex_col().children(rows))
                } else {
                    let before = self.value[..cursor].to_string();
                    let after = self.value[cursor..].to_string();
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .child(before)
                            .when(is_focused, |c| {
                                c.child(div().w(px(1.5)).h(px(18.0)).bg(caret_col).flex_none())
                            })
                            .child(after),
                    )
                }
            })
    }
}

#[derive(Clone, Copy)]
struct RichStyle {
    text_color: Hsla,
    link_blue: Hsla,
    mention_bg: Hsla,
    code_bg: Hsla,
    code_fg: Hsla,
    code_border: Hsla,
}

fn push_rendered_slice(
    text: &str,
    rich: bool,
    mention_names: &HashMap<String, String>,
    channel_names: &HashMap<String, String>,
    style: RichStyle,
    out: &mut Vec<AnyElement>,
) {
    if text.is_empty() {
        return;
    }
    if !rich {
        for word in text.split_inclusive(' ') {
            out.push(div().child(word.to_string()).into_any_element());
        }
        return;
    }

    let empty_custom = HashMap::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next_angle = find_composer_angle(rest);
        let next_code = rest.find('`').filter(|&p| rest[p + 1..].contains('`'));
        let next_bold = find_composer_delim(rest, '*');
        let next_italic = find_composer_delim(rest, '_');
        let next_strike = find_composer_delim(rest, '~');

        #[derive(Clone, Copy)]
        enum Tok {
            Angle,
            Code,
            Bold,
            Italic,
            Strike,
        }

        let mut best: Option<(usize, Tok)> = None;
        let mut consider = |pos: Option<usize>, tok: Tok| {
            if let Some(p) = pos
                && best.is_none_or(|(bp, _)| p < bp)
            {
                best = Some((p, tok));
            }
        };
        consider(next_angle, Tok::Angle);
        consider(next_code, Tok::Code);
        consider(next_bold, Tok::Bold);
        consider(next_italic, Tok::Italic);
        consider(next_strike, Tok::Strike);

        let Some((idx, tok)) = best else {
            push_wrapped_plain(
                &expand_shortcodes_in_text(rest, &empty_custom),
                out,
            );
            break;
        };

        if idx > 0 {
            push_wrapped_plain(
                &expand_shortcodes_in_text(&rest[..idx], &empty_custom),
                out,
            );
        }

        match tok {
            Tok::Angle => {
                let after = &rest[idx + 1..];
                if let Some(end) = after.find('>') {
                    let inner = &after[..end];
                    let pill_label = if let Some(u) = inner.strip_prefix('@') {
                        let (uid, fallback) = u.split_once('|').unwrap_or((u, ""));
                        let name = mention_names
                            .get(uid)
                            .map(String::as_str)
                            .or_else(|| (!fallback.is_empty()).then_some(fallback))
                            .unwrap_or(uid);
                        format!("@{name}")
                    } else if let Some(c) = inner.strip_prefix('#') {
                        let (cid, fallback) = c.split_once('|').unwrap_or((c, ""));
                        let name = if !fallback.is_empty() {
                            fallback
                        } else {
                            channel_names
                                .get(cid)
                                .map(String::as_str)
                                .unwrap_or(cid)
                        };
                        format!("#{name}")
                    } else if let Some(b) = inner.strip_prefix('!') {
                        let (cmd, label) = b.split_once('|').unwrap_or((b, ""));
                        if !label.is_empty() {
                            label.to_string()
                        } else {
                            format!("@{cmd}")
                        }
                    } else {
                        format!("<{inner}>")
                    };
                    out.push(
                        div()
                            .mx(px(1.0))
                            .px(px(5.0))
                            .rounded(px(4.0))
                            .bg(style.mention_bg)
                            .text_color(style.link_blue)
                            .font_weight(FontWeight::MEDIUM)
                            .child(pill_label)
                            .into_any_element(),
                    );
                    rest = &after[end + 1..];
                } else {
                    push_wrapped_plain(&rest[idx..], out);
                    break;
                }
            }
            Tok::Code => {
                let after = &rest[idx + 1..];
                if let Some(end) = after.find('`') {
                    out.push(
                        div()
                            .mx(px(2.0))
                            .px(px(5.0))
                            .py(px(0.5))
                            .rounded(px(3.0))
                            .bg(style.code_bg)
                            .border_1()
                            .border_color(style.code_border)
                            .text_size(px(13.0))
                            .text_color(style.code_fg)
                            .child(after[..end].to_string())
                            .into_any_element(),
                    );
                    rest = &after[end + 1..];
                } else {
                    push_wrapped_plain(&rest[idx..], out);
                    break;
                }
            }
            Tok::Bold => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_composer_close(after, '*') {
                    let expanded = expand_shortcodes_in_text(&after[..end], &empty_custom);
                    for word in expanded.split_inclusive(' ') {
                        out.push(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(style.text_color)
                                .child(word.to_string())
                                .into_any_element(),
                        );
                    }
                    rest = &after[end + 1..];
                } else {
                    push_wrapped_plain(&rest[idx..], out);
                    break;
                }
            }
            Tok::Italic => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_composer_close(after, '_') {
                    let expanded = expand_shortcodes_in_text(&after[..end], &empty_custom);
                    for word in expanded.split_inclusive(' ') {
                        out.push(
                            div()
                                .italic()
                                .text_color(style.text_color)
                                .child(word.to_string())
                                .into_any_element(),
                        );
                    }
                    rest = &after[end + 1..];
                } else {
                    push_wrapped_plain(&rest[idx..], out);
                    break;
                }
            }
            Tok::Strike => {
                let after = &rest[idx + 1..];
                if let Some(end) = find_composer_close(after, '~') {
                    let expanded = expand_shortcodes_in_text(&after[..end], &empty_custom);
                    for word in expanded.split_inclusive(' ') {
                        out.push(
                            div()
                                .line_through()
                                .text_color(rgba(0x9A9B9EFF))
                                .child(word.to_string())
                                .into_any_element(),
                        );
                    }
                    rest = &after[end + 1..];
                } else {
                    push_wrapped_plain(&rest[idx..], out);
                    break;
                }
            }
        }
    }
}

fn push_wrapped_plain(text: &str, out: &mut Vec<AnyElement>) {
    for word in text.split_inclusive(' ') {
        out.push(div().child(word.to_string()).into_any_element());
    }
}

fn find_composer_angle(s: &str) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find('<') {
        let pos = offset + rel;
        let after = &s[pos + 1..];
        if let Some(end) = after.find('>') {
            let inner = &after[..end];
            if inner.starts_with('@') || inner.starts_with('#') || inner.starts_with('!') {
                return Some(pos);
            }
        }
        offset = pos + 1;
    }
    None
}

fn find_composer_delim(s: &str, delim: char) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = s[offset..].find(delim) {
        let pos = offset + rel;
        let before_ok = pos == 0
            || s[..pos].ends_with(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\''));
        let after = &s[pos + delim.len_utf8()..];
        let after_ok = after
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != delim);
        if before_ok && after_ok && find_composer_close(after, delim).is_some() {
            return Some(pos);
        }
        offset = pos + delim.len_utf8();
    }
    None
}

fn find_composer_close(after: &str, delim: char) -> Option<usize> {
    let mut offset = 0;
    while let Some(rel) = after[offset..].find(delim) {
        let pos = offset + rel;
        if pos > 0 {
            let prev_ok = after[..pos]
                .chars()
                .next_back()
                .is_some_and(|c| !c.is_whitespace());
            let next_ok = after[pos + delim.len_utf8()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric() && c != delim);
            if prev_ok && next_ok {
                return Some(pos);
            }
        }
        offset = pos + delim.len_utf8();
    }
    None
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.saturating_sub(1);
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = (idx + 1).min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = prev_char_boundary(s, idx);
    while i > 0
        && s[..i]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_whitespace())
    {
        i = prev_char_boundary(s, i);
    }
    while i > 0
        && s[..i]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace())
    {
        i = prev_char_boundary(s, i);
    }
    i
}

fn next_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i < s.len() && s[i..].chars().next().is_some_and(|c| !c.is_whitespace()) {
        i = next_char_boundary(s, i);
    }
    while i < s.len() && s[i..].chars().next().is_some_and(|c| c.is_whitespace()) {
        i = next_char_boundary(s, i);
    }
    i
}

fn line_start(s: &str, idx: usize) -> usize {
    s[..idx.min(s.len())].rfind('\n').map_or(0, |p| p + 1)
}

fn line_end(s: &str, idx: usize) -> usize {
    let cur = idx.min(s.len());
    s[cur..].find('\n').map_or(s.len(), |p| cur + p)
}
