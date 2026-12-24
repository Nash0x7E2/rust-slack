use crate::assets::has_dynamic_asset;
use crate::components::{mono_icon, user_avatar};
use crate::theme::SlackTheme;
use fast_slack_core::{
    ChannelKind, EmojiCategory, EmojiSkinTone, SlackChannel, UserProfile, active_colon_query,
    query_emoji_picker,
};
use gpui::{
    App, Div, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb, rgba,
};
use std::collections::HashMap;
use std::rc::Rc;

const MAX_AUTOCOMPLETE_ITEMS: usize = 8;

/// Which trigger opened the unified inline autocomplete popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteKind {
    Emoji,
    Mention,
    Channel,
}

/// Visual icon metadata for an autocomplete suggestion row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutocompleteIcon {
    Emoji {
        glyph: String,
        custom_asset_key: Option<String>,
    },
    User {
        user_id: String,
        initials: String,
        color: u32,
        online: bool,
    },
    Broadcast,
    Channel {
        is_private: bool,
    },
}

/// A single selectable row inside [`AutocompletePopup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutocompleteItem {
    pub id: String,
    pub icon: AutocompleteIcon,
    pub label: String,
    pub detail: String,
    pub replacement: String,
}

/// Active autocomplete popup detected from composer text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutocompletePopup {
    pub kind: AutocompleteKind,
    pub query: String,
    pub replace_from: usize,
    pub items: Vec<AutocompleteItem>,
}

impl AutocompletePopup {
    pub fn header_label(&self) -> String {
        match self.kind {
            AutocompleteKind::Emoji => format!("Emoji matching :{}", self.query),
            AutocompleteKind::Mention => {
                if self.query.is_empty() {
                    "People & mentions".to_string()
                } else {
                    format!("People matching @{}", self.query)
                }
            }
            AutocompleteKind::Channel => {
                if self.query.is_empty() {
                    "Channels".to_string()
                } else {
                    format!("Channels matching #{}", self.query)
                }
            }
        }
    }

    pub fn replacement_at(&self, index: usize) -> Option<(usize, String)> {
        if self.items.is_empty() {
            return None;
        }
        let clamped = index.min(self.items.len() - 1);
        Some((self.replace_from, self.items[clamped].replacement.clone()))
    }
}

/// Keyboard navigation state for inline composer / thread autocomplete.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AutocompleteState {
    pub selected_index: usize,
}

impl AutocompleteState {
    pub fn move_up(&mut self, item_count: usize) {
        if item_count == 0 {
            self.selected_index = 0;
            return;
        }
        if self.selected_index == 0 || self.selected_index >= item_count {
            self.selected_index = item_count - 1;
        } else {
            self.selected_index -= 1;
        }
    }

    pub fn move_down(&mut self, item_count: usize) {
        if item_count == 0 {
            self.selected_index = 0;
            return;
        }
        if self.selected_index + 1 >= item_count {
            self.selected_index = 0;
        } else {
            self.selected_index += 1;
        }
    }

    pub fn clamp(&mut self, item_count: usize) {
        if item_count == 0 {
            self.selected_index = 0;
        } else if self.selected_index >= item_count {
            self.selected_index = item_count - 1;
        }
    }

    pub fn reset(&mut self) {
        self.selected_index = 0;
    }

    pub fn selected_replacement(self, popup: &AutocompletePopup) -> Option<(usize, String)> {
        popup.replacement_at(self.selected_index)
    }
}

/// Inspect the trailing token of `text` and return an [`AutocompletePopup`] when
/// a `:emoji`, `@mention`, or `#channel` trigger is active with at least one match.
pub fn detect_autocomplete(
    text: &str,
    users: &HashMap<String, UserProfile>,
    channels: &[SlackChannel],
    custom_emojis: &HashMap<String, String>,
    tone: EmojiSkinTone,
) -> Option<AutocompletePopup> {
    // 1. Check `:emoji` trigger (requires >= 2 chars, ignores URLs like `https://`)
    if let Some((pos, query)) = active_colon_query(text) {
        let matches = query_emoji_picker(
            query,
            EmojiCategory::Frequent,
            tone,
            custom_emojis,
            MAX_AUTOCOMPLETE_ITEMS,
        );
        if !matches.is_empty() {
            let items = matches
                .into_iter()
                .map(|entry| {
                    let custom_asset_key = entry
                        .custom_url
                        .as_ref()
                        .map(|_| format!("remote/emoji/{}", entry.shortcode));
                    let replacement = if entry.custom_url.is_some() {
                        format!(":{}: ", entry.shortcode)
                    } else {
                        format!("{} ", entry.glyph)
                    };
                    AutocompleteItem {
                        id: format!("emoji-{}", entry.shortcode),
                        icon: AutocompleteIcon::Emoji {
                            glyph: entry.glyph,
                            custom_asset_key,
                        },
                        label: format!(":{}:", entry.shortcode),
                        detail: entry.name,
                        replacement,
                    }
                })
                .collect();
            return Some(AutocompletePopup {
                kind: AutocompleteKind::Emoji,
                query: query.to_string(),
                replace_from: pos,
                items,
            });
        }
    }

    // 2. Check `@mention` or `#channel` at the active trailing word
    let (trigger_pos, trigger_ch, query) = active_prefix_trigger(text)?;
    let q_lower = query.to_lowercase();

    match trigger_ch {
        '@' => {
            let items = query_mention_items(&q_lower, users);
            if items.is_empty() {
                None
            } else {
                Some(AutocompletePopup {
                    kind: AutocompleteKind::Mention,
                    query: query.to_string(),
                    replace_from: trigger_pos,
                    items,
                })
            }
        }
        '#' => {
            let items = query_channel_items(&q_lower, channels);
            if items.is_empty() {
                None
            } else {
                Some(AutocompletePopup {
                    kind: AutocompleteKind::Channel,
                    query: query.to_string(),
                    replace_from: trigger_pos,
                    items,
                })
            }
        }
        _ => None,
    }
}

fn active_prefix_trigger(text: &str) -> Option<(usize, char, &str)> {
    // Find the start of the current trailing token (after last whitespace).
    let token_start = text
        .rfind(char::is_whitespace)
        .map(|ws_idx| {
            let ws_char = text[ws_idx..].chars().next().unwrap();
            ws_idx + ws_char.len_utf8()
        })
        .unwrap_or(0);

    let token = &text[token_start..];
    let mut chars = token.chars();
    let trigger = chars.next()?;
    if trigger != '@' && trigger != '#' {
        return None;
    }
    let query = chars.as_str();
    if query.len() > 32 {
        return None;
    }
    let valid = match trigger {
        '@' => query
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.')),
        '#' => query
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-')),
        _ => false,
    };
    valid.then_some((token_start, trigger, query))
}

fn query_mention_items(
    q_lower: &str,
    users: &HashMap<String, UserProfile>,
) -> Vec<AutocompleteItem> {
    let mut prefix_users: Vec<&UserProfile> = Vec::new();
    let mut contains_users: Vec<&UserProfile> = Vec::new();

    for user in users.values() {
        if user.id == "USLACKBOT" {
            continue;
        }
        let name_l = user.name.to_lowercase();
        let handle_l = user.handle.to_lowercase();
        if q_lower.is_empty() || name_l.starts_with(q_lower) || handle_l.starts_with(q_lower) {
            prefix_users.push(user);
        } else if name_l.contains(q_lower) || handle_l.contains(q_lower) {
            contains_users.push(user);
        }
    }

    let sort_users = |a: &&UserProfile, b: &&UserProfile| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    };
    prefix_users.sort_by(sort_users);
    contains_users.sort_by(sort_users);

    let mut items: Vec<AutocompleteItem> = Vec::new();
    for u in prefix_users.into_iter().chain(contains_users) {
        if items.len() >= MAX_AUTOCOMPLETE_ITEMS {
            break;
        }
        items.push(AutocompleteItem {
            id: format!("mention-{}", u.id),
            icon: AutocompleteIcon::User {
                user_id: u.id.clone(),
                initials: u.initials.clone(),
                color: u.avatar_color,
                online: u.online,
            },
            label: u.name.clone(),
            detail: format!("@{}", u.handle),
            replacement: format!("<@{}> ", u.id),
        });
    }

    // Add broadcast mentions (@here / @channel) when matching
    for (kw, desc, repl) in [
        ("here", "Notify active members in this channel", "@here "),
        ("channel", "Notify everyone in this channel", "@channel "),
    ] {
        if items.len() >= MAX_AUTOCOMPLETE_ITEMS {
            break;
        }
        if q_lower.is_empty() || kw.starts_with(q_lower) || kw.contains(q_lower) {
            items.push(AutocompleteItem {
                id: format!("mention-broadcast-{kw}"),
                icon: AutocompleteIcon::Broadcast,
                label: format!("@{kw}"),
                detail: desc.to_string(),
                replacement: repl.to_string(),
            });
        }
    }

    items
}

fn query_channel_items(q_lower: &str, channels: &[SlackChannel]) -> Vec<AutocompleteItem> {
    let mut prefix: Vec<&SlackChannel> = Vec::new();
    let mut contains: Vec<&SlackChannel> = Vec::new();

    for ch in channels {
        if ch.kind == ChannelKind::Dm {
            continue;
        }
        let name_l = ch.name.to_lowercase();
        if q_lower.is_empty() || name_l.starts_with(q_lower) {
            prefix.push(ch);
        } else if name_l.contains(q_lower) {
            contains.push(ch);
        }
    }

    let sort_ch = |a: &&SlackChannel, b: &&SlackChannel| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    };
    prefix.sort_by(sort_ch);
    contains.sort_by(sort_ch);

    prefix
        .into_iter()
        .chain(contains)
        .take(MAX_AUTOCOMPLETE_ITEMS)
        .map(|ch| AutocompleteItem {
            id: format!("channel-{}", ch.id),
            icon: AutocompleteIcon::Channel {
                is_private: ch.kind == ChannelKind::Private,
            },
            label: format!("#{}", ch.name),
            detail: ch.topic.clone(),
            replacement: format!("<#{}|{}> ", ch.id, ch.name),
        })
        .collect()
}

/// Render a sleek Slack floating autocomplete popup above the main or thread composer.
///
/// Clicking any row invokes `on_select(replace_from_byte, replacement_string, window, cx)`.
pub fn render_autocomplete_popup(
    popup: &AutocompletePopup,
    selected_index: usize,
    theme: SlackTheme,
    on_select: impl Fn(usize, String, &mut Window, &mut App) + 'static,
) -> Div {
    let clamped_selected = if popup.items.is_empty() {
        0
    } else {
        selected_index.min(popup.items.len() - 1)
    };
    let on_select = Rc::new(on_select);
    let replace_from = popup.replace_from;

    div()
        .mx_5()
        .mb_1()
        .rounded(px(8.0))
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border)
        .shadow_md()
        .py_1()
        .flex()
        .flex_col()
        .child(
            div()
                .px_3()
                .py_1()
                .border_b_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_muted)
                        .child(popup.header_label()),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child("Up/Down · Tab/Enter · Esc"),
                ),
        )
        .children(popup.items.iter().enumerate().map(|(idx, item)| {
            let active = idx == clamped_selected;
            let repl = item.replacement.clone();
            let cb = Rc::clone(&on_select);
            let label_color = if active {
                rgb(0xFFFFFF).into()
            } else {
                theme.text_primary
            };
            let detail_color = if active {
                rgba(0xFFFFFFCC).into()
            } else {
                theme.text_muted
            };

            div()
                .id(SharedString::from(format!("ac-row-{idx}-{}", item.id)))
                .px_3()
                .h(px(32.0))
                .bg(if active {
                    theme.sidebar_active
                } else {
                    rgba(0x00000000).into()
                })
                .when(!active, |d| d.hover(|s| s.bg(theme.surface_hover)))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    cb(replace_from, repl.clone(), window, cx);
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .min_w_0()
                        .child(render_autocomplete_icon(&item.icon, active, theme))
                        .child(
                            div()
                                .text_size(px(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(label_color)
                                .truncate()
                                .child(item.label.clone()),
                        ),
                )
                .when(!item.detail.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(detail_color)
                            .truncate()
                            .child(item.detail.clone()),
                    )
                })
        }))
}

fn render_autocomplete_icon(
    icon: &AutocompleteIcon,
    active: bool,
    theme: SlackTheme,
) -> gpui::AnyElement {
    let icon_color = if active {
        rgb(0xFFFFFF).into()
    } else {
        theme.text_secondary
    };
    match icon {
        AutocompleteIcon::Emoji {
            glyph,
            custom_asset_key,
        } => {
            if let Some(key) = custom_asset_key
                && has_dynamic_asset(key)
            {
                return img(SharedString::from(key.clone()))
                    .size(px(18.0))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element();
            }
            div().text_size(px(16.0)).child(glyph.clone()).into_any_element()
        }
        AutocompleteIcon::User {
            user_id,
            initials,
            color,
            online,
        } => div()
            .relative()
            .child(user_avatar(user_id, initials.clone(), *color, 20.0, 4.0, 9.0))
            .child(
                div()
                    .absolute()
                    .right(px(-2.0))
                    .bottom(px(-2.0))
                    .size(px(7.0))
                    .rounded_full()
                    .bg(if *online {
                        theme.presence_green
                    } else {
                        theme.text_muted
                    })
                    .border_1()
                    .border_color(if active {
                        theme.sidebar_active
                    } else {
                        theme.surface_bg
                    }),
            )
            .into_any_element(),
        AutocompleteIcon::Broadcast => {
            mono_icon("icons/at.svg", 15.0, icon_color).into_any_element()
        }
        AutocompleteIcon::Channel { is_private } => mono_icon(
            if *is_private {
                "icons/lock.svg"
            } else {
                "icons/hash.svg"
            },
            14.0,
            icon_color,
        )
        .into_any_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fast_slack_core::CanvasDoc;

    fn sample_users() -> HashMap<String, UserProfile> {
        let mut map = HashMap::new();
        map.insert(
            "U01".into(),
            UserProfile {
                id: "U01".into(),
                name: "Nash Dev".into(),
                handle: "nash".into(),
                title: "Founder".into(),
                status_emoji: String::new(),
                status_text: String::new(),
                avatar_color: 0x1264A3,
                avatar_url: None,
                initials: "ND".into(),
                online: true,
            },
        );
        map.insert(
            "U02".into(),
            UserProfile {
                id: "U02".into(),
                name: "Alex Rivera".into(),
                handle: "alex".into(),
                title: "Engineer".into(),
                status_emoji: String::new(),
                status_text: String::new(),
                avatar_color: 0x2BAC76,
                avatar_url: None,
                initials: "AR".into(),
                online: false,
            },
        );
        map
    }

    fn sample_channels() -> Vec<SlackChannel> {
        vec![
            SlackChannel {
                id: "C01".into(),
                cid: "slack:C01".into(),
                name: "general".into(),
                kind: ChannelKind::Public,
                workspace_id: "T01".into(),
                topic: "General chat".into(),
                starred: false,
                is_member: true,
                has_more_history: false,
                unread_count: 0,
                last_read_ts: None,
                member_count: 0,
                member_ids: vec![],
                messages: vec![],
                threads: HashMap::new(),
                canvas: CanvasDoc::default_for("general"),
            },
            SlackChannel {
                id: "C02".into(),
                cid: "slack:C02".into(),
                name: "rust-core".into(),
                kind: ChannelKind::Private,
                workspace_id: "T01".into(),
                topic: "Rust engine".into(),
                starred: false,
                is_member: true,
                has_more_history: false,
                unread_count: 0,
                last_read_ts: None,
                member_count: 0,
                member_ids: vec![],
                messages: vec![],
                threads: HashMap::new(),
                canvas: CanvasDoc::default_for("rust-core"),
            },
            SlackChannel {
                id: "D01".into(),
                cid: "slack:D01".into(),
                name: "Alex Rivera".into(),
                kind: ChannelKind::Dm,
                workspace_id: "T01".into(),
                topic: String::new(),
                starred: false,
                is_member: true,
                has_more_history: false,
                unread_count: 0,
                last_read_ts: None,
                member_count: 0,
                member_ids: vec![],
                messages: vec![],
                threads: HashMap::new(),
                canvas: CanvasDoc::default_for("Alex Rivera"),
            },
        ]
    }

    #[test]
    fn detects_emoji_mention_and_channel_triggers() {
        let users = sample_users();
        let channels = sample_channels();
        let custom = HashMap::new();

        // :emoji trigger
        let emoji_popup = detect_autocomplete(
            "Ship it :roc",
            &users,
            &channels,
            &custom,
            EmojiSkinTone::Default,
        )
        .expect("emoji popup");
        assert_eq!(emoji_popup.kind, AutocompleteKind::Emoji);
        assert_eq!(emoji_popup.replace_from, 8);
        assert!(emoji_popup.items.iter().any(|i| i.label == ":rocket:" && i.replacement == "🚀 "));

        // @mention trigger (user + @here)
        let mention_popup = detect_autocomplete(
            "Hey @na",
            &users,
            &channels,
            &custom,
            EmojiSkinTone::Default,
        )
        .expect("mention popup");
        assert_eq!(mention_popup.kind, AutocompleteKind::Mention);
        assert_eq!(mention_popup.replace_from, 4);
        assert_eq!(mention_popup.items[0].replacement, "<@U01> ");

        let here_popup = detect_autocomplete(
            "@he",
            &users,
            &channels,
            &custom,
            EmojiSkinTone::Default,
        )
        .expect("@here popup");
        assert_eq!(here_popup.items[0].label, "@here");
        assert_eq!(here_popup.items[0].replacement, "@here ");

        // #channel trigger (excludes DMs)
        let ch_popup = detect_autocomplete(
            "See #ru",
            &users,
            &channels,
            &custom,
            EmojiSkinTone::Default,
        )
        .expect("channel popup");
        assert_eq!(ch_popup.kind, AutocompleteKind::Channel);
        assert_eq!(ch_popup.replace_from, 4);
        assert_eq!(ch_popup.items.len(), 1);
        assert_eq!(ch_popup.items[0].replacement, "<#C02|rust-core> ");

        // Email address & URL should not trigger
        assert!(
            detect_autocomplete(
                "mail@nash.dev",
                &users,
                &channels,
                &custom,
                EmojiSkinTone::Default,
            )
            .is_none()
        );
        assert!(
            detect_autocomplete(
                "https://slack.com#gen",
                &users,
                &channels,
                &custom,
                EmojiSkinTone::Default,
            )
            .is_none()
        );
    }

    #[test]
    fn keyboard_navigation_wraps_and_returns_replacement() {
        let users = sample_users();
        let channels = sample_channels();
        let custom = HashMap::new();

        let popup = detect_autocomplete("@", &users, &channels, &custom, EmojiSkinTone::Default)
            .expect("bare @ popup");
        let len = popup.items.len();
        assert!(len >= 4); // Alex, Nash, @here, @channel

        let mut state = AutocompleteState { selected_index: 0 };
        state.move_up(len);
        assert_eq!(state.selected_index, len - 1);
        state.move_down(len);
        assert_eq!(state.selected_index, 0);
        state.move_down(len);
        assert_eq!(state.selected_index, 1);

        let (from, repl) = state
            .selected_replacement(&popup)
            .expect("selected replacement");
        assert_eq!(from, 0);
        assert_eq!(repl, popup.items[1].replacement);
    }
}
