#![allow(dead_code)]

use crate::components::mono_icon;
use crate::theme::SlackTheme;
use fast_slack_core::{MessageReaction, UserProfile};
use gpui::{
    App, Div, FontWeight, SharedString, Stateful, Window, div, prelude::*, px, rgb, rgba,
};
use std::collections::HashMap;
use std::rc::Rc;

/// Actions exposed in the Slack message context menu (right-click or `⋮` button).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageContextAction {
    CopyText,
    CopyPermalink,
    PinToggle,
    ReplyInThread,
    AddReaction,
    Edit,
    Delete,
}

/// Active state for an open message context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageContextMenuState {
    pub channel_id: String,
    pub message_id: String,
    pub text: String,
    pub is_own: bool,
    pub is_pinned: bool,
}

/// Return the ordered list of actions available for a given [`MessageContextMenuState`].
pub fn context_menu_actions_for(state: &MessageContextMenuState) -> Vec<MessageContextAction> {
    let mut actions = vec![
        MessageContextAction::AddReaction,
        MessageContextAction::ReplyInThread,
        MessageContextAction::CopyText,
        MessageContextAction::CopyPermalink,
        MessageContextAction::PinToggle,
    ];
    if state.is_own {
        actions.push(MessageContextAction::Edit);
        actions.push(MessageContextAction::Delete);
    }
    actions
}

/// Format a human-readable hover tooltip for a reaction pill.
///
/// Examples:
/// - `"You reacted with :rocket:"`
/// - `"You and Nash reacted with :rocket:"`
/// - `"You, Nash and 2 others reacted with :rocket:"`
pub fn format_reaction_tooltip(
    reaction: &MessageReaction,
    users: &HashMap<String, UserProfile>,
    current_user_id: &str,
) -> String {
    let kind = reaction.kind.trim_matches(':');
    let mut names: Vec<String> = Vec::new();
    let me_in_list = !current_user_id.is_empty()
        && reaction.user_ids.iter().any(|uid| uid == current_user_id);

    if reaction.reacted_by_me || me_in_list {
        names.push("You".to_string());
    }

    for uid in &reaction.user_ids {
        if !current_user_id.is_empty() && uid == current_user_id {
            continue;
        }
        let display = users
            .get(uid)
            .map(|u| u.name.clone())
            .unwrap_or_else(|| uid.clone());
        if !names.contains(&display) {
            names.push(display);
        }
    }

    let total = (reaction.count as usize).max(names.len());
    let extra_unknown = total.saturating_sub(names.len());

    let subject = match (names.as_slice(), extra_unknown) {
        ([], 0) => return format!("Reacted with :{kind}:"),
        ([], 1) => "1 person".to_string(),
        ([], n) => format!("{n} people"),
        ([a], 0) => a.clone(),
        ([a], 1) => format!("{a} and 1 other"),
        ([a], n) => format!("{a} and {n} others"),
        ([a, b], 0) => format!("{a} and {b}"),
        ([a, b], 1) => format!("{a}, {b} and 1 other"),
        ([a, b], n) => format!("{a}, {b} and {n} others"),
        ([a, b, c], 0) => format!("{a}, {b} and {c}"),
        ([a, b, rest @ ..], extra) => {
            let others = rest.len() + extra;
            if others == 1 {
                format!("{a}, {b} and 1 other")
            } else {
                format!("{a}, {b} and {others} others")
            }
        }
    };

    format!("{subject} reacted with :{kind}:")
}

type ContextActionCb = Rc<dyn Fn(MessageContextAction, &mut Window, &mut App)>;
type ContextCloseCb = Rc<dyn Fn(&mut Window, &mut App)>;

/// Render a clean Slack floating message context menu overlay.
pub fn render_message_context_menu(
    state: &MessageContextMenuState,
    theme: SlackTheme,
    on_action: impl Fn(MessageContextAction, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_action: ContextActionCb = Rc::new(on_action);
    let on_close: ContextCloseCb = Rc::new(on_close);
    let close_backdrop = Rc::clone(&on_close);

    let pin_label = if state.is_pinned {
        "Unpin from channel"
    } else {
        "Pin to channel"
    };

    let mut menu = div()
        .id("message-context-menu")
        .w(px(236.0))
        .py_1p5()
        .bg(theme.surface_bg)
        .border_1()
        .border_color(theme.border)
        .rounded(px(10.0))
        .shadow_lg()
        .flex()
        .flex_col()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(menu_row(
            "ctx-add-reaction",
            "icons/smile.svg",
            "Add reaction",
            None,
            false,
            theme,
            MessageContextAction::AddReaction,
            Rc::clone(&on_action),
            Rc::clone(&on_close),
        ))
        .child(menu_row(
            "ctx-reply-thread",
            "icons/reply.svg",
            "Reply in thread",
            None,
            false,
            theme,
            MessageContextAction::ReplyInThread,
            Rc::clone(&on_action),
            Rc::clone(&on_close),
        ))
        .child(menu_divider(theme))
        .child(menu_row(
            "ctx-copy-text",
            "icons/canvas.svg",
            "Copy text",
            Some("⌘C"),
            false,
            theme,
            MessageContextAction::CopyText,
            Rc::clone(&on_action),
            Rc::clone(&on_close),
        ))
        .child(menu_row(
            "ctx-copy-link",
            "icons/link.svg",
            "Copy link",
            None,
            false,
            theme,
            MessageContextAction::CopyPermalink,
            Rc::clone(&on_action),
            Rc::clone(&on_close),
        ))
        .child(menu_row(
            "ctx-pin-toggle",
            "icons/bookmark.svg",
            pin_label,
            None,
            false,
            theme,
            MessageContextAction::PinToggle,
            Rc::clone(&on_action),
            Rc::clone(&on_close),
        ));

    if state.is_own {
        menu = menu
            .child(menu_divider(theme))
            .child(menu_row(
                "ctx-edit-message",
                "icons/edit.svg",
                "Edit message",
                None,
                false,
                theme,
                MessageContextAction::Edit,
                Rc::clone(&on_action),
                Rc::clone(&on_close),
            ))
            .child(menu_row(
                "ctx-delete-message",
                "icons/trash.svg",
                "Delete message",
                None,
                true,
                theme,
                MessageContextAction::Delete,
                Rc::clone(&on_action),
                Rc::clone(&on_close),
            ));
    }

    div()
        .id("message-context-menu-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x00000033))
        .flex()
        .items_center()
        .justify_center()
        .on_click(move |_, window, cx| {
            close_backdrop(window, cx);
        })
        .child(menu)
}

fn menu_divider(theme: SlackTheme) -> Div {
    div().my_1().h(px(1.0)).w_full().bg(theme.border_subtle)
}

#[allow(clippy::too_many_arguments)]
fn menu_row(
    id: &'static str,
    icon_path: &'static str,
    label: &'static str,
    shortcut: Option<&'static str>,
    danger: bool,
    theme: SlackTheme,
    action: MessageContextAction,
    on_action: ContextActionCb,
    on_close: ContextCloseCb,
) -> Stateful<Div> {
    let fg = if danger {
        rgb(0xF87171).into()
    } else {
        theme.text_primary
    };
    let icon_fg = if danger {
        rgb(0xF87171).into()
    } else {
        theme.text_secondary
    };
    let hover_bg = if danger {
        rgba(0xCD255333).into()
    } else {
        theme.sidebar_active
    };

    div()
        .id(SharedString::from(id))
        .mx_1p5()
        .px_2p5()
        .h(px(30.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .hover(move |s| {
            if danger {
                s.bg(hover_bg)
            } else {
                s.bg(hover_bg).text_color(rgb(0xFFFFFF))
            }
        })
        .on_click(move |_, window, cx| {
            on_action(action, window, cx);
            on_close(window, cx);
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(mono_icon(icon_path, 14.0, icon_fg))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(fg)
                        .child(label),
                ),
        )
        .when_some(shortcut, |d, sc| {
            d.child(
                div()
                    .text_size(px(11.0))
                    .text_color(theme.text_muted)
                    .child(sc),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(id: &str, name: &str) -> UserProfile {
        UserProfile {
            id: id.into(),
            name: name.into(),
            handle: name.to_lowercase(),
            title: String::new(),
            status_emoji: String::new(),
            status_text: String::new(),
            avatar_color: 0x1264A3,
            avatar_url: None,
            initials: "XX".into(),
            online: true,
        }
    }

    #[test]
    fn formats_reaction_tooltips_across_counts() {
        let mut users = HashMap::new();
        users.insert("U_ME".into(), profile("U_ME", "Me"));
        users.insert("U_NASH".into(), profile("U_NASH", "Nash"));
        users.insert("U_ALEX".into(), profile("U_ALEX", "Alex"));
        users.insert("U_SAM".into(), profile("U_SAM", "Sam"));

        let r1 = MessageReaction {
            kind: "rocket".into(),
            count: 1,
            reacted_by_me: true,
            user_ids: vec!["U_ME".into()],
        };
        assert_eq!(
            format_reaction_tooltip(&r1, &users, "U_ME"),
            "You reacted with :rocket:"
        );

        let r2 = MessageReaction {
            kind: "rocket".into(),
            count: 2,
            reacted_by_me: true,
            user_ids: vec!["U_NASH".into(), "U_ME".into()],
        };
        assert_eq!(
            format_reaction_tooltip(&r2, &users, "U_ME"),
            "You and Nash reacted with :rocket:"
        );

        let r4 = MessageReaction {
            kind: "rocket".into(),
            count: 4,
            reacted_by_me: true,
            user_ids: vec![
                "U_NASH".into(),
                "U_ME".into(),
                "U_ALEX".into(),
                "U_SAM".into(),
            ],
        };
        assert_eq!(
            format_reaction_tooltip(&r4, &users, "U_ME"),
            "You, Nash and 2 others reacted with :rocket:"
        );

        // When count exceeds known user_ids
        let r_truncated = MessageReaction {
            kind: "fire".into(),
            count: 5,
            reacted_by_me: false,
            user_ids: vec!["U_NASH".into(), "U_ALEX".into()],
        };
        assert_eq!(
            format_reaction_tooltip(&r_truncated, &users, "U_ME"),
            "Nash, Alex and 3 others reacted with :fire:"
        );
    }

    #[test]
    fn context_menu_actions_gate_edit_and_delete_by_ownership() {
        let other = MessageContextMenuState {
            channel_id: "C01".into(),
            message_id: "1700.1".into(),
            text: "hi".into(),
            is_own: false,
            is_pinned: false,
        };
        let other_actions = context_menu_actions_for(&other);
        assert!(!other_actions.contains(&MessageContextAction::Edit));
        assert!(!other_actions.contains(&MessageContextAction::Delete));
        assert!(other_actions.contains(&MessageContextAction::CopyPermalink));
        assert!(other_actions.contains(&MessageContextAction::PinToggle));

        let own = MessageContextMenuState {
            is_own: true,
            ..other
        };
        let own_actions = context_menu_actions_for(&own);
        assert!(own_actions.contains(&MessageContextAction::Edit));
        assert!(own_actions.contains(&MessageContextAction::Delete));
    }
}
