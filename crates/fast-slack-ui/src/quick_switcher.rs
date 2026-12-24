use crate::app::SlackApp;
use crate::components::{mono_icon, user_avatar};
use fast_slack_core::{ChannelKind, SlackChannel, UserProfile};
use gpui::{Context, FontWeight, SharedString, div, prelude::*, px, rgb, rgba};

/// Pure matcher shared by Quick Switcher display and Enter-to-select submission.
pub fn channel_matches_query(ch: &SlackChannel, query_lower: &str) -> bool {
    query_lower.is_empty()
        || ch.name.to_lowercase().contains(query_lower)
        || ch.id.to_lowercase().contains(query_lower)
        || ch.workspace_id.to_lowercase().contains(query_lower)
}

impl SlackApp {
    pub fn first_matching_channel(&self, query: &str) -> Option<String> {
        let q = query.trim().to_lowercase();
        self.channels
            .iter()
            .find(|c| channel_matches_query(c, &q))
            .map(|c| c.id.clone())
    }

    pub fn render_quick_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.switcher_input.read(cx).value().trim().to_lowercase();
        let matches: Vec<&SlackChannel> = self
            .channels
            .iter()
            .filter(|c| channel_matches_query(c, &query))
            .take(8)
            .collect();
        let matching_users: Vec<(&String, &fast_slack_core::UserProfile)> = if !query.is_empty() {
            self.users
                .iter()
                .filter(|(id, u)| {
                    *id != "USLACKBOT"
                        && (u.name.to_lowercase().contains(&query)
                            || u.handle.to_lowercase().contains(&query))
                })
                .take(4)
                .collect()
        } else {
            Vec::new()
        };
        let matching_messages: Vec<(String, String, String, String)> = if query.len() >= 2 {
            let mut hits = Vec::new();
            for ch in &self.channels {
                for m in ch.messages.iter().rev() {
                    if m.text.to_lowercase().contains(&query) {
                        hits.push((
                            ch.id.clone(),
                            ch.name.clone(),
                            m.author_name.clone(),
                            m.text.clone(),
                        ));
                        if hits.len() >= 5 {
                            break;
                        }
                    }
                }
                if hits.len() >= 5 {
                    break;
                }
            }
            hits
        } else {
            Vec::new()
        };
        let t = self.theme;

        div()
            .id("quick-switcher-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .justify_center()
            .pt(px(84.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_quick_switcher(cx);
            }))
            .child(
                div()
                    .id("quick-switcher-dialog")
                    .w(px(600.0))
                    .max_h(px(460.0))
                    .bg(t.surface_bg)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .h(px(48.0))
                            .px_4()
                            .border_b_1()
                            .border_color(t.border_subtle)
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(mono_icon("icons/search.svg", 17.0, t.text_muted))
                            .child(div().flex_1().child(self.switcher_input.clone()))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted)
                                    .px_1p5()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(t.canvas_bg)
                                    .child("ESC"),
                            ),
                    )
                    .child(
                        div()
                            .px_4()
                            .pt_2p5()
                            .pb_1()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_muted)
                            .child("RECENT"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pb_2()
                            .children(matches.into_iter().map(|ch| {
                                let cid = ch.id.clone();
                                let ws_label = self
                                    .workspaces
                                    .iter()
                                    .find(|w| w.id == ch.workspace_id)
                                    .map(|w| w.name.clone())
                                    .unwrap_or_else(|| self.active_workspace().name.clone());
                                let dm_peer = ch
                                    .dm_peer_id(&self.current_user_id)
                                    .map(|pid| {
                                        self.users
                                            .get(pid)
                                            .cloned()
                                            .unwrap_or_else(|| UserProfile::fallback(pid))
                                    });
                                div()
                                    .id(SharedString::from(format!("qs-{cid}")))
                                    .px_4()
                                    .h(px(34.0))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_active).text_color(rgb(0xFFFFFF)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_channel(cid.clone(), cx);
                                        this.close_quick_switcher(cx);
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(match ch.kind {
                                                ChannelKind::Public => {
                                                    mono_icon("icons/hash.svg", 15.0, t.text_muted)
                                                        .into_any_element()
                                                }
                                                ChannelKind::Private => {
                                                    mono_icon("icons/lock.svg", 14.0, t.text_muted)
                                                        .into_any_element()
                                                }
                                                ChannelKind::Dm => {
                                                    if let Some(peer) = dm_peer.as_ref() {
                                                        user_avatar(
                                                            &peer.id,
                                                            peer.initials.clone(),
                                                            peer.avatar_color,
                                                            20.0,
                                                            4.0,
                                                            9.0,
                                                        )
                                                        .into_any_element()
                                                    } else {
                                                        mono_icon("icons/dms.svg", 15.0, t.text_muted)
                                                            .into_any_element()
                                                    }
                                                }
                                            })
                                            .child(
                                                div()
                                                    .text_size(px(14.0))
                                                    .text_color(t.text_primary)
                                                    .child(ch.name.clone()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .child(ws_label),
                                    )
                            })),
                    )
                    .when(!matching_users.is_empty(), |d| {
                        d.child(
                            div()
                                .px_4()
                                .pt_1()
                                .pb_1()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_muted)
                                .child("PEOPLE (OPEN DM)"),
                        )
                        .children(matching_users.into_iter().map(|(uid, u)| {
                            let uid_owned = uid.clone();
                            div()
                                .id(SharedString::from(format!("qs-user-{uid}")))
                                .px_4()
                                .h(px(32.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.sidebar_active).text_color(rgb(0xFFFFFF)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_dm_with_user(uid_owned.clone(), cx);
                                    this.close_quick_switcher(cx);
                                }))
                                .child(
                                    div()
                                        .text_size(px(14.0))
                                        .text_color(t.text_primary)
                                        .child(u.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(t.text_muted)
                                        .child(format!("@{}", u.handle)),
                                )
                        }))
                    })
                    .when(!matching_messages.is_empty(), |d| {
                        d.child(
                            div()
                                .px_4()
                                .pt_1p5()
                                .pb_1()
                                .text_size(px(11.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_muted)
                                .child("MESSAGES"),
                        )
                        .children(matching_messages.into_iter().enumerate().map(
                            |(idx, (cid, ch_name, author, body))| {
                                div()
                                    .id(SharedString::from(format!("qs-msg-{idx}-{cid}")))
                                    .px_4()
                                    .py_1()
                                    .flex()
                                    .flex_col()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(t.sidebar_active))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.select_channel(cid.clone(), cx);
                                        this.close_quick_switcher(cx);
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text_muted)
                                            .child(format!("{author} in #{ch_name}")),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(t.text_primary)
                                            .truncate()
                                            .child(body),
                                    )
                            },
                        ))
                    })
                    .when(query.len() >= 2, |d| {
                        let search_q = self.switcher_input.read(cx).value().trim().to_string();
                        d.child(
                            div()
                                .id("qs-server-search-row")
                                .mx_3()
                                .my_1()
                                .px_3()
                                .py_2()
                                .rounded(px(6.0))
                                .bg(t.canvas_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .flex()
                                .items_center()
                                .justify_between()
                                .cursor_pointer()
                                .hover(|s| s.bg(t.sidebar_active).text_color(rgb(0xFFFFFF)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.close_quick_switcher(cx);
                                    this.submit_server_search(search_q.clone(), 1, cx);
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(mono_icon("icons/search.svg", 14.0, t.link_blue))
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(t.text_primary)
                                                .child(format!("Search all Slack messages for \"{query}\"")),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(t.text_muted)
                                        .child("Server search →"),
                                ),
                        )
                    })
                    .child(
                        div()
                            .h(px(32.0))
                            .px_4()
                            .border_t_1()
                            .border_color(t.border_subtle)
                            .bg(t.canvas_bg)
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(11.0))
                            .text_color(t.text_muted)
                            .child("Jump to any channel, private group, or direct message")
                            .child("↵ select · esc close"),
                    ),
            )
    }
}
