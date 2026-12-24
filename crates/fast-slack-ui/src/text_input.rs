use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, Hsla, KeyDownEvent, SharedString,
    Window, div, prelude::*, px, rgb,
};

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
/// cursor navigation, clipboard copy/paste, Shift+Enter newlines, and zero bloat.
pub struct SlackTextInput {
    focus_handle: FocusHandle,
    value: String,
    cursor_byte: usize,
    placeholder: SharedString,
    multiline: bool,
    autocomplete_open: bool,
    text_color: Hsla,
    placeholder_color: Hsla,
    caret_color: Hsla,
}

impl SlackTextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        multiline: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            value: String::new(),
            cursor_byte: 0,
            placeholder: placeholder.into(),
            multiline,
            autocomplete_open: false,
            text_color: rgb(0xD1D2D3).into(),
            placeholder_color: rgb(0x9A9B9E).into(),
            caret_color: rgb(0x1D9BD1).into(),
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
        let before = self.value[..self.cursor_byte.min(self.value.len())].to_string();
        let after = self.value[self.cursor_byte.min(self.value.len())..].to_string();
        let is_empty = self.value.is_empty();
        let placeholder = self.placeholder.clone();
        let text_col = self.text_color;
        let ph_col = self.placeholder_color;
        let caret_col = self.caret_color;

        div()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::handle_key_down))
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, _| {
                window.focus(&focus);
            })
            .w_full()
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
                if self.multiline && self.value.contains('\n') {
                    let cursor = self.cursor_byte.min(self.value.len());
                    let mut rows = Vec::new();
                    let mut offset = 0usize;
                    for segment in self.value.split('\n') {
                        let end = offset + segment.len();
                        let has_caret = is_focused && cursor >= offset && cursor <= end;
                        if has_caret {
                            let local = cursor - offset;
                            let b = segment[..local].to_string();
                            let a = segment[local..].to_string();
                            rows.push(
                                div()
                                    .w_full()
                                    .min_h(px(22.0))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .child(b)
                                    .child(div().w(px(1.5)).h(px(18.0)).bg(caret_col))
                                    .child(a),
                            );
                        } else {
                            rows.push(
                                div()
                                    .w_full()
                                    .min_h(px(22.0))
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .child(segment.to_string()),
                            );
                        }
                        offset = end + 1;
                    }
                    d.child(div().w_full().flex().flex_col().children(rows))
                } else {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .w_full()
                            .child(before)
                            .when(is_focused, |c| {
                                c.child(div().w(px(1.5)).h(px(18.0)).bg(caret_col))
                            })
                            .child(after),
                    )
                }
            })
    }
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
