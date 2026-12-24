use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use slack_api_rs::{
    AuthTestResponse, SlackApiMessage, SlackConversation, SlackUser, slack_ts_to_rfc3339,
};
use std::collections::HashMap;
use stream_chat_rs::{ChannelResponse, Message, User};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub domain: String,
    pub accent_hex: u32,
}

impl WorkspaceInfo {
    pub fn defaults() -> Vec<Self> {
        vec![
            Self {
                id: "stream-hq".into(),
                name: "Stream HQ".into(),
                short_name: "SH".into(),
                domain: "stream-hq.slack.com".into(),
                accent_hex: 0x4A154B,
            },
            Self {
                id: "rust-oss".into(),
                name: "Rust OSS".into(),
                short_name: "RO".into(),
                domain: "rust-oss.slack.com".into(),
                accent_hex: 0xB84A24,
            },
        ]
    }

    pub fn from_slack(auth: &AuthTestResponse) -> Self {
        let name = if auth.team.is_empty() {
            "Slack Workspace".to_string()
        } else {
            auth.team.clone()
        };
        let domain = auth
            .url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string();
        let id = if auth.team_id.is_empty() {
            "slack-workspace".to_string()
        } else {
            auth.team_id.clone()
        };
        Self {
            short_name: compute_initials(&name),
            accent_hex: stable_avatar_color(&id),
            id,
            name,
            domain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelKind {
    Public,
    Private,
    Dm,
}

impl ChannelKind {
    pub fn from_custom(s: Option<&str>, channel_id: &str) -> Self {
        match s {
            Some("private") => Self::Private,
            Some("dm") => Self::Dm,
            Some("public") => Self::Public,
            _ if channel_id.starts_with("dm-") => Self::Dm,
            _ => Self::Public,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasBlock {
    pub kind: String, // "heading" | "paragraph" | "checkbox" | "code"
    pub text: String,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasDoc {
    pub title: String,
    #[serde(default)]
    pub blocks: Vec<CanvasBlock>,
}

impl CanvasDoc {
    pub fn default_for(channel_name: &str) -> Self {
        Self {
            title: format!("#{channel_name} Canvas"),
            blocks: vec![
                CanvasBlock {
                    kind: "heading".into(),
                    text: "Channel Notes".into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "paragraph".into(),
                    text: "Live collaborative Canvas synced via Stream Chat channel custom data."
                        .into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "checkbox".into(),
                    text: "Add action items for this channel".into(),
                    checked: false,
                },
            ],
        }
    }

    pub fn from_json(val: &Value) -> Option<Self> {
        Self::deserialize(val).ok()
    }
}

#[derive(Debug, Clone)]
pub struct UserProfile {
    pub id: String,
    pub name: String,
    pub handle: String,
    pub title: String,
    pub status_emoji: String,
    pub status_text: String,
    pub avatar_color: u32,
    pub avatar_url: Option<String>,
    pub initials: String,
    pub online: bool,
}

impl UserProfile {
    pub fn from_stream(user: &User) -> Self {
        let name = user.display_name().to_string();
        let initials = user
            .custom_str("initials")
            .map(|s| s.to_string())
            .unwrap_or_else(|| compute_initials(&name));
        let avatar_color = user
            .custom_str("avatar_color")
            .and_then(parse_hex_color)
            .unwrap_or_else(|| stable_avatar_color(&user.id));
        let online = user.online || user.custom_str("presence") == Some("online");

        Self {
            id: user.id.clone(),
            name,
            handle: user
                .custom_str("handle")
                .unwrap_or(&user.id)
                .to_string(),
            title: user
                .custom_str("title")
                .unwrap_or("Team Member")
                .to_string(),
            status_emoji: user.custom_str("status_emoji").unwrap_or("").to_string(),
            status_text: user.custom_str("status_text").unwrap_or("").to_string(),
            avatar_color,
            avatar_url: None,
            initials,
            online,
        }
    }

    pub fn from_slack(user: &SlackUser) -> Self {
        let name = user.display_name().to_string();
        let avatar_color = user
            .color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or_else(|| stable_avatar_color(&user.id));
        let title = if !user.profile.title.is_empty() {
            user.profile.title.clone()
        } else if user.is_bot {
            "Slack App".into()
        } else {
            "Workspace Member".into()
        };
        Self {
            id: user.id.clone(),
            initials: compute_initials(&name),
            name,
            handle: if user.name.is_empty() {
                user.id.clone()
            } else {
                user.name.clone()
            },
            title,
            status_emoji: user.profile.status_emoji.clone(),
            status_text: user.profile.status_text.clone(),
            avatar_color,
            avatar_url: user
                .profile
                .image_72
                .clone()
                .filter(|s| s.starts_with("http")),
            online: true,
        }
    }

    pub fn fallback(id: &str) -> Self {
        Self {
            id: id.to_string(),
            name: id.to_string(),
            handle: id.to_string(),
            title: "Team Member".into(),
            status_emoji: String::new(),
            status_text: String::new(),
            avatar_color: stable_avatar_color(id),
            avatar_url: None,
            initials: compute_initials(id),
            online: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MessageReaction {
    pub kind: String,
    pub count: u32,
    pub reacted_by_me: bool,
}

#[derive(Debug, Clone)]
pub struct MessageAttachment {
    pub id: String,
    pub name: String,
    pub mimetype: String,
    pub size: u64,
    pub url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SlackMessage {
    pub id: String,
    pub channel_id: String,
    pub user_id: String,
    pub author_name: String,
    pub author_initials: String,
    pub author_color: u32,
    pub text: String,
    pub timestamp_iso: String,
    pub display_time: String,
    pub date_label: String,
    pub parent_id: Option<String>,
    pub reply_count: u32,
    pub reactions: Vec<MessageReaction>,
    pub files: Vec<MessageAttachment>,
    pub edited: bool,
    pub pending: bool,
}

impl SlackMessage {
    pub fn from_stream(
        msg: &Message,
        channel_id: &str,
        current_user_id: &str,
        users: &HashMap<String, UserProfile>,
    ) -> Self {
        let user_id = msg
            .user
            .as_ref()
            .map(|u| u.id.clone())
            .unwrap_or_else(|| "unknown".into());

        let (author_name, author_initials, author_color) = if let Some(p) = users.get(&user_id) {
            (p.name.clone(), p.initials.clone(), p.avatar_color)
        } else {
            let p = msg
                .user
                .as_ref()
                .map(UserProfile::from_stream)
                .unwrap_or_else(|| UserProfile::fallback(&user_id));
            (p.name, p.initials, p.avatar_color)
        };

        let ts_iso = msg
            .created_at
            .clone()
            .unwrap_or_else(|| Utc::now().to_rfc3339());
        let (display_time, date_label) = format_timestamp(&ts_iso);

        let own_set: std::collections::HashSet<&str> = msg
            .own_reactions
            .iter()
            .map(|r| r.reaction_type.as_str())
            .collect();

        let mut reactions: Vec<MessageReaction> = msg
            .reaction_counts
            .iter()
            .filter(|&(_, count)| *count > 0)
            .map(|(k, &count)| {
                let reacted = own_set.contains(k.as_str())
                    || msg.latest_reactions.iter().any(|r| {
                        r.reaction_type == *k
                            && (r.user_id.as_deref() == Some(current_user_id)
                                || r.user.as_ref().is_some_and(|u| u.id == current_user_id))
                    });
                MessageReaction {
                    kind: k.clone(),
                    count,
                    reacted_by_me: reacted,
                }
            })
            .collect();
        reactions.sort_by(|a, b| a.kind.cmp(&b.kind));

        Self {
            id: msg.id.clone(),
            channel_id: channel_id.to_string(),
            user_id,
            author_name,
            author_initials,
            author_color,
            text: msg.text.clone(),
            timestamp_iso: ts_iso,
            display_time,
            date_label,
            parent_id: msg.parent_id.clone(),
            reply_count: msg.reply_count,
            reactions,
            files: Vec::new(),
            edited: false,
            pending: false,
        }
    }

    pub fn from_slack(
        msg: &SlackApiMessage,
        channel_id: &str,
        current_user_id: &str,
        self_bot_id: Option<&str>,
        users: &HashMap<String, UserProfile>,
    ) -> Self {
        let user_id = if let Some(u) = &msg.user {
            u.clone()
        } else if self_bot_id.is_some() && msg.bot_id.as_deref() == self_bot_id {
            current_user_id.to_string()
        } else {
            msg.author_id()
        };

        let (author_name, author_initials, author_color) = if let Some(p) = users.get(&user_id) {
            (p.name.clone(), p.initials.clone(), p.avatar_color)
        } else if let Some(uname) = msg.username.as_deref().filter(|s| !s.is_empty()) {
            (
                uname.to_string(),
                compute_initials(uname),
                stable_avatar_color(&user_id),
            )
        } else {
            let p = UserProfile::fallback(&user_id);
            (p.name, p.initials, p.avatar_color)
        };

        let ts_iso = slack_ts_to_rfc3339(&msg.ts);
        let (display_time, date_label) = format_timestamp(&ts_iso);

        let mut reactions: Vec<MessageReaction> = msg
            .reactions
            .iter()
            .filter(|r| r.count > 0)
            .map(|r| MessageReaction {
                kind: r.name.clone(),
                count: r.count,
                reacted_by_me: r.users.iter().any(|u| u == current_user_id),
            })
            .collect();
        reactions.sort_by(|a, b| a.kind.cmp(&b.kind));

        let files: Vec<MessageAttachment> = msg
            .files
            .iter()
            .map(|f| MessageAttachment {
                id: f.id.clone(),
                name: if !f.title.is_empty() {
                    f.title.clone()
                } else if !f.name.is_empty() {
                    f.name.clone()
                } else {
                    "attachment".into()
                },
                mimetype: f.mimetype.clone(),
                size: f.size,
                url: f.permalink.clone().or_else(|| f.url_private.clone()),
            })
            .collect();

        Self {
            id: msg.ts.clone(),
            channel_id: channel_id.to_string(),
            user_id,
            author_name,
            author_initials,
            author_color,
            text: msg.text.clone(),
            timestamp_iso: ts_iso,
            display_time,
            date_label,
            parent_id: msg.parent_ts().map(str::to_string),
            reply_count: msg.reply_count,
            reactions,
            files,
            edited: msg.edited.is_some(),
            pending: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SlackChannel {
    pub id: String,
    pub cid: String,
    pub channel_type: String,
    pub name: String,
    pub kind: ChannelKind,
    pub workspace_id: String,
    pub topic: String,
    pub starred: bool,
    pub is_member: bool,
    pub has_more_history: bool,
    pub unread_count: u32,
    pub member_ids: Vec<String>,
    pub messages: Vec<SlackMessage>,
    pub threads: HashMap<String, Vec<SlackMessage>>,
    pub canvas: CanvasDoc,
    pub active_huddle_users: Vec<String>,
}

impl SlackChannel {
    pub fn from_stream(
        resp: &ChannelResponse,
        current_user_id: &str,
        users: &HashMap<String, UserProfile>,
    ) -> Self {
        let ch = &resp.channel;
        let kind = ChannelKind::from_custom(ch.custom_str("channel_kind"), &ch.id);
        let workspace_id = ch
            .custom_str("workspace")
            .unwrap_or("stream-hq")
            .to_string();

        let member_ids: Vec<String> = resp
            .members
            .iter()
            .filter_map(|m| {
                m.user_id
                    .clone()
                    .or_else(|| m.user.as_ref().map(|u| u.id.clone()))
            })
            .collect();

        // For 1:1 / group DMs, compute the display name from the *other* participants
        // so Client A sees "Bob Martinez" and Client B sees "Alice Chen"!
        let name = if kind == ChannelKind::Dm {
            let others: Vec<&str> = member_ids
                .iter()
                .filter(|id| id.as_str() != current_user_id)
                .map(|id| {
                    users
                        .get(id)
                        .map(|u| u.name.as_str())
                        .unwrap_or(id.as_str())
                })
                .collect();
            if others.is_empty() {
                ch.display_name().to_string()
            } else {
                others.join(", ")
            }
        } else {
            ch.display_name().to_string()
        };

        let topic = ch.custom_str("topic").unwrap_or("").to_string();
        let starred = ch.custom_bool("starred");

        let unread_count = resp
            .read
            .iter()
            .find(|r| r.user.as_ref().is_some_and(|u| u.id == current_user_id))
            .map(|r| r.unread_messages)
            .unwrap_or(0);

        let canvas = ch
            .custom_value("canvas")
            .and_then(CanvasDoc::from_json)
            .unwrap_or_else(|| CanvasDoc::default_for(&name));

        let active_huddle_users =
            parse_string_array(ch.custom_value("active_huddle_users")).unwrap_or_default();

        let messages: Vec<SlackMessage> = resp
            .messages
            .iter()
            .filter(|m| m.parent_id.is_none() && m.deleted_at.is_none())
            .map(|m| SlackMessage::from_stream(m, &ch.id, current_user_id, users))
            .collect();

        Self {
            id: ch.id.clone(),
            cid: if ch.cid.is_empty() {
                format!("{}:{}", ch.channel_type, ch.id)
            } else {
                ch.cid.clone()
            },
            channel_type: if ch.channel_type.is_empty() {
                "messaging".into()
            } else {
                ch.channel_type.clone()
            },
            name,
            kind,
            workspace_id,
            topic,
            starred,
            is_member: true,
            has_more_history: false,
            unread_count,
            member_ids,
            messages,
            threads: HashMap::new(),
            canvas,
            active_huddle_users,
        }
    }

    pub fn from_slack(
        conv: &SlackConversation,
        workspace_id: &str,
        current_user_id: &str,
        self_bot_id: Option<&str>,
        users: &HashMap<String, UserProfile>,
        history: &[SlackApiMessage],
    ) -> Self {
        let kind = if conv.is_im || conv.is_mpim {
            ChannelKind::Dm
        } else if conv.is_private || conv.is_group {
            ChannelKind::Private
        } else {
            ChannelKind::Public
        };

        let mut member_ids = Vec::new();
        let name = if conv.is_im {
            if let Some(peer_id) = &conv.user {
                member_ids.push(current_user_id.to_string());
                if peer_id != current_user_id {
                    member_ids.push(peer_id.clone());
                }
                let peer_name = users
                    .get(peer_id)
                    .map(|u| u.name.clone())
                    .unwrap_or_else(|| peer_id.clone());
                if peer_id == current_user_id {
                    format!("{peer_name} (you)")
                } else {
                    peer_name
                }
            } else if !conv.name.is_empty() {
                conv.name.clone()
            } else {
                conv.id.clone()
            }
        } else if !conv.name.is_empty() {
            conv.name.clone()
        } else {
            conv.id.clone()
        };

        let topic = if !conv.topic.value.is_empty() {
            conv.topic.value.clone()
        } else {
            conv.purpose.value.clone()
        };

        let messages: Vec<SlackMessage> = history
            .iter()
            .filter(|m| m.parent_ts().is_none() && !m.ts.is_empty())
            .map(|m| SlackMessage::from_slack(m, &conv.id, current_user_id, self_bot_id, users))
            .collect();

        Self {
            id: conv.id.clone(),
            cid: format!("slack:{}", conv.id),
            channel_type: "slack".into(),
            name: name.clone(),
            kind,
            workspace_id: workspace_id.to_string(),
            topic,
            starred: false,
            is_member: conv.is_im || conv.is_mpim || conv.is_member,
            has_more_history: false,
            unread_count: conv.unread_count_display,
            member_ids,
            messages,
            threads: HashMap::new(),
            canvas: CanvasDoc::default_for(&name),
            active_huddle_users: Vec::new(),
        }
    }

    pub fn dm_peer_id(&self, current_user_id: &str) -> Option<&str> {
        if self.kind != ChannelKind::Dm {
            return None;
        }
        self.member_ids
            .iter()
            .find(|id| id.as_str() != current_user_id)
            .map(|s| s.as_str())
    }
}

pub fn reaction_emoji(kind: &str) -> String {
    crate::emoji::lookup_unicode_shortcode(kind).unwrap_or_else(|| format!(":{}:", kind.trim_matches(':')))
}

fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#');
    u32::from_str_radix(hex, 16).ok()
}

fn compute_initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    match parts.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => format!(
            "{}{}",
            first.chars().next().unwrap_or('?'),
            last.chars().next().unwrap_or('?')
        )
        .to_uppercase(),
    }
}

fn stable_avatar_color(seed: &str) -> u32 {
    const PALETTE: &[u32] = &[
        0x4A154B, 0x1264A3, 0x2BAC76, 0xE01E5A, 0xD99018, 0x2F85A3, 0x6F42C1,
    ];
    let hash = seed
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
    PALETTE[hash % PALETTE.len()]
}

pub(crate) fn parse_string_array(val: Option<&Value>) -> Option<Vec<String>> {
    val.and_then(|v| v.as_array()).map(|arr| {
        arr.iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()
    })
}

fn format_timestamp(iso: &str) -> (String, String) {
    if let Ok(dt) = DateTime::parse_from_rfc3339(iso) {
        let local = dt.with_timezone(&Local);
        let today = Local::now().date_naive();
        let date_label = if local.date_naive() == today {
            "Today".to_string()
        } else {
            local.format("%A, %b %-d").to_string()
        };
        (local.format("%-I:%M %p").to_string(), date_label)
    } else {
        ("Now".into(), "Today".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use stream_chat_rs::{ChannelData, ChannelMember, ChannelResponse};

    #[test]
    fn channel_kind_classification() {
        assert_eq!(ChannelKind::from_custom(Some("public"), "general"), ChannelKind::Public);
        assert_eq!(ChannelKind::from_custom(Some("private"), "exec-only"), ChannelKind::Private);
        assert_eq!(ChannelKind::from_custom(Some("dm"), "room-42"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(None, "dm-alice-bob"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(Some("unknown"), "dm-1-2"), ChannelKind::Dm);
        assert_eq!(ChannelKind::from_custom(None, "engineering"), ChannelKind::Public);
    }

    #[test]
    fn dm_peer_display_name_derivation() {
        let mut users = HashMap::new();
        let mut alice = UserProfile::fallback("alice");
        alice.name = "Alice Chen".into();
        let mut bob = UserProfile::fallback("bob");
        bob.name = "Bob Martinez".into();
        users.insert("alice".into(), alice);
        users.insert("bob".into(), bob);

        let resp = ChannelResponse {
            channel: ChannelData {
                id: "dm-alice-bob".into(),
                channel_type: "messaging".into(),
                cid: "messaging:dm-alice-bob".into(),
                ..Default::default()
            },
            members: vec![
                ChannelMember {
                    user_id: Some("alice".into()),
                    ..Default::default()
                },
                ChannelMember {
                    user_id: Some("bob".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let alice_view = SlackChannel::from_stream(&resp, "alice", &users);
        assert_eq!(alice_view.kind, ChannelKind::Dm);
        assert_eq!(alice_view.name, "Bob Martinez");
        assert_eq!(alice_view.dm_peer_id("alice"), Some("bob"));

        let bob_view = SlackChannel::from_stream(&resp, "bob", &users);
        assert_eq!(bob_view.kind, ChannelKind::Dm);
        assert_eq!(bob_view.name, "Alice Chen");
        assert_eq!(bob_view.dm_peer_id("bob"), Some("alice"));
    }

    #[test]
    fn canvas_doc_json_roundtrip() {
        let doc = CanvasDoc {
            title: "Launch Plan".into(),
            blocks: vec![
                CanvasBlock {
                    kind: "heading".into(),
                    text: "Milestones".into(),
                    checked: false,
                },
                CanvasBlock {
                    kind: "checkbox".into(),
                    text: "Ship native SFU huddles".into(),
                    checked: true,
                },
                CanvasBlock {
                    kind: "code".into(),
                    text: "cargo test --workspace".into(),
                    checked: false,
                },
            ],
        };

        let val = serde_json::to_value(&doc).expect("serialize CanvasDoc");
        let decoded = CanvasDoc::from_json(&val).expect("deserialize CanvasDoc");
        assert_eq!(decoded, doc);

        // Missing optional fields (`checked`, `blocks`) fall back cleanly via #[serde(default)]
        let minimal = json!({ "title": "Empty" });
        assert_eq!(
            CanvasDoc::from_json(&minimal),
            Some(CanvasDoc {
                title: "Empty".into(),
                blocks: vec![],
            })
        );
    }

    #[test]
    fn reaction_emoji_mapping() {
        assert_eq!(reaction_emoji("rocket"), "🚀");
        assert_eq!(reaction_emoji("fire"), "🔥");
        assert_eq!(reaction_emoji("thumbsup"), "👍");
        assert_eq!(reaction_emoji("+1"), "👍");
        assert_eq!(reaction_emoji("check"), "✅");
        assert_eq!(reaction_emoji("white_check_mark"), "✅");
        assert_eq!(reaction_emoji("crab"), "🦀");
        assert_eq!(reaction_emoji("unknown_custom"), ":unknown_custom:");
    }

    #[test]
    fn slack_api_models_map_cleanly() {
        use slack_api_rs::{
            AuthTestResponse, ConversationTextField, SlackApiMessage, SlackApiReaction,
            SlackConversation, SlackUser, SlackUserProfile,
        };

        let auth = AuthTestResponse {
            ok: true,
            error: None,
            url: "https://my-test-ws.slack.com/".into(),
            team: "Test Lab".into(),
            user: "nash".into(),
            team_id: "T0123".into(),
            user_id: "U0123".into(),
            bot_id: None,
        };
        let ws = WorkspaceInfo::from_slack(&auth);
        assert_eq!(ws.id, "T0123");
        assert_eq!(ws.name, "Test Lab");
        assert_eq!(ws.short_name, "TL");
        assert_eq!(ws.domain, "my-test-ws.slack.com");

        let mut users = HashMap::new();
        let u = SlackUser {
            id: "U0123".into(),
            name: "nash".into(),
            real_name: "Nash Dev".into(),
            is_bot: false,
            deleted: false,
            color: Some("1264a3".into()),
            profile: SlackUserProfile {
                display_name: "Nash".into(),
                ..Default::default()
            },
        };
        users.insert(u.id.clone(), UserProfile::from_slack(&u));

        let conv = SlackConversation {
            id: "D0999".into(),
            is_im: true,
            user: Some("U0123".into()),
            topic: ConversationTextField {
                value: "Self scratchpad".into(),
            },
            ..Default::default()
        };
        let hist = vec![SlackApiMessage {
            msg_type: "message".into(),
            ts: "1735060200.000300".into(),
            user: Some("U0123".into()),
            text: "Hello from Slack".into(),
            reactions: vec![SlackApiReaction {
                name: "rocket".into(),
                count: 1,
                users: vec!["U0123".into()],
            }],
            ..Default::default()
        }];
        let ch = SlackChannel::from_slack(&conv, "T0123", "U0123", None, &users, &hist);
        assert_eq!(ch.kind, ChannelKind::Dm);
        assert_eq!(ch.name, "Nash (you)");
        assert_eq!(ch.messages.len(), 1);
        assert_eq!(ch.messages[0].id, "1735060200.000300");
        assert_eq!(ch.messages[0].reactions[0].kind, "rocket");
        assert!(ch.messages[0].reactions[0].reacted_by_me);
    }
}
