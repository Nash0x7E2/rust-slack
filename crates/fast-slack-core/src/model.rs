use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use slack_api_rs::{
    AuthTestResponse, ParsedBlockCard, ParsedUnfurl, SlackApiMessage, SlackConversation,
    SlackTokenMode, SlackUser, parse_message_unfurls_and_blocks, slack_ts_to_rfc3339,
};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceInfo {
    pub id: String,
    pub name: String,
    pub short_name: String,
    pub domain: String,
    pub accent_hex: u32,
}

impl WorkspaceInfo {
    pub fn placeholder() -> Self {
        Self {
            id: "connecting".into(),
            name: "Slack".into(),
            short_name: "SL".into(),
            domain: "slack.com".into(),
            accent_hex: 0x4A154B,
        }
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceAccount {
    pub team_id: String,
    pub team_name: String,
    pub domain: String,
    #[serde(default)]
    pub default_mode: SlackTokenMode,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub accent_hex: u32,
}

impl WorkspaceAccount {
    pub fn to_workspace_info(&self) -> WorkspaceInfo {
        let name = if self.team_name.is_empty() {
            self.team_id.clone()
        } else {
            self.team_name.clone()
        };
        let accent_hex = if self.accent_hex == 0 {
            stable_avatar_color(&self.team_id)
        } else {
            self.accent_hex
        };
        WorkspaceInfo {
            id: self.team_id.clone(),
            short_name: compute_initials(&name),
            name,
            domain: self.domain.clone(),
            accent_hex,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionStatus {
    Connected,
    #[default]
    Reconnecting,
    Offline {
        queued: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChannelKind {
    Public,
    Private,
    Dm,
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
            title: format!("#{channel_name} Notes"),
            blocks: vec![
                CanvasBlock {
                    kind: "heading".into(),
                    text: "Channel Scratchpad".into(),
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
            title: "Workspace Member".into(),
            status_emoji: String::new(),
            status_text: String::new(),
            avatar_color: stable_avatar_color(id),
            avatar_url: None,
            initials: compute_initials(id),
            online: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageReaction {
    pub kind: String,
    pub count: u32,
    pub reacted_by_me: bool,
    #[serde(default)]
    pub user_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageAttachment {
    pub id: String,
    pub name: String,
    pub mimetype: String,
    pub size: u64,
    pub url: Option<String>,
    #[serde(default)]
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub thumb_asset_key: Option<String>,
    #[serde(default)]
    pub is_image: bool,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageUnfurl {
    #[serde(default)]
    pub service_name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub title_link: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub fallback: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub thumb_url: Option<String>,
    #[serde(default)]
    pub footer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockCard {
    Header {
        text: String,
    },
    Section {
        text: Option<String>,
        #[serde(default)]
        fields: Vec<String>,
        accessory_image_url: Option<String>,
        accessory_alt_text: Option<String>,
    },
    Divider,
    Context {
        #[serde(default)]
        elements: Vec<String>,
    },
    Image {
        image_url: String,
        alt_text: String,
        title: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduledMessage {
    pub id: String,
    pub channel_id: String,
    pub text: String,
    pub post_at: i64,
    #[serde(default)]
    pub date_created: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityKind {
    Mention,
    Reaction,
    ThreadReply,
    DirectMessage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityItem {
    pub id: String,
    pub kind: ActivityKind,
    pub channel_id: String,
    pub channel_name: String,
    pub message_id: String,
    pub parent_id: Option<String>,
    pub actor_id: String,
    pub actor_name: String,
    pub preview_text: String,
    pub reaction: Option<String>,
    pub timestamp_iso: String,
    pub display_time: String,
    #[serde(default)]
    pub unread: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub channel_id: String,
    pub channel_name: String,
    pub message_id: String,
    pub user_id: String,
    pub username: String,
    pub text: String,
    pub permalink: Option<String>,
    pub timestamp_iso: String,
    pub display_time: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelMember {
    pub user_id: String,
    pub name: String,
    pub handle: String,
    pub title: String,
    pub avatar_color: u32,
    pub initials: String,
    pub online: bool,
    #[serde(default)]
    pub is_bot: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedMessage {
    pub channel_id: String,
    pub message_id: String,
    pub author_id: String,
    pub author_name: String,
    pub text: String,
    pub timestamp_iso: String,
    pub display_time: String,
    #[serde(default)]
    pub pinned_by: Option<String>,
    #[serde(default)]
    pub pinned_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftEntry {
    pub workspace_id: String,
    pub channel_id: String,
    pub text: String,
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    #[serde(default)]
    pub unfurls: Vec<MessageUnfurl>,
    #[serde(default)]
    pub blocks: Vec<BlockCard>,
    pub edited: bool,
    pub pending: bool,
}

impl SlackMessage {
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
                user_ids: r.users.clone(),
            })
            .collect();
        reactions.sort_by(|a, b| a.kind.cmp(&b.kind));

        let files: Vec<MessageAttachment> = msg
            .files
            .iter()
            .map(|f| {
                let is_image = f.mimetype.starts_with("image/");
                let thumb_url = f
                    .thumb_360
                    .clone()
                    .or_else(|| is_image.then(|| f.url_private.clone()).flatten());
                let thumb_asset_key = (is_image && thumb_url.is_some() && !f.id.is_empty())
                    .then(|| format!("remote/thumb/{}", f.id));
                MessageAttachment {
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
                    thumb_url,
                    thumb_asset_key,
                    is_image,
                    width: f.original_w,
                    height: f.original_h,
                }
            })
            .collect();

        let (parsed_unfurls, parsed_blocks) =
            parse_message_unfurls_and_blocks(&msg.attachments, &msg.blocks);
        let unfurls = parsed_unfurls
            .into_iter()
            .map(MessageUnfurl::from_parsed)
            .collect();
        let blocks = parsed_blocks
            .into_iter()
            .map(BlockCard::from_parsed)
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
            unfurls,
            blocks,
            edited: msg.edited.is_some(),
            pending: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SlackChannel {
    pub id: String,
    pub cid: String,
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
}

impl SlackChannel {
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

impl MessageUnfurl {
    pub fn from_parsed(p: ParsedUnfurl) -> Self {
        Self {
            service_name: p.service_name,
            title: p.title,
            title_link: p.title_link,
            text: p.text,
            fallback: p.fallback,
            color: p.color,
            image_url: p.image_url,
            thumb_url: p.thumb_url,
            footer: p.footer,
        }
    }
}

impl BlockCard {
    pub fn from_parsed(p: ParsedBlockCard) -> Self {
        match p {
            ParsedBlockCard::Header { text } => Self::Header { text },
            ParsedBlockCard::Section {
                text,
                fields,
                accessory_image_url,
                accessory_alt_text,
            } => Self::Section {
                text,
                fields,
                accessory_image_url,
                accessory_alt_text,
            },
            ParsedBlockCard::Divider => Self::Divider,
            ParsedBlockCard::Context { elements } => Self::Context { elements },
            ParsedBlockCard::Image {
                image_url,
                alt_text,
                title,
            } => Self::Image {
                image_url,
                alt_text,
                title,
            },
        }
    }
}

/// Deterministic `remote/unfurl/...` dynamic asset key matching `fast_slack_ui::unfurl::unfurl_asset_key`.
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

pub fn reaction_emoji(kind: &str) -> String {
    crate::emoji::lookup_unicode_shortcode(kind)
        .unwrap_or_else(|| format!(":{}:", kind.trim_matches(':')))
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

pub fn format_timestamp(iso: &str) -> (String, String) {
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
    use slack_api_rs::{
        AuthTestResponse, ConversationTextField, SlackApiMessage, SlackApiReaction,
        SlackConversation, SlackUser, SlackUserProfile,
    };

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
        assert_eq!(ch.messages[0].reactions[0].user_ids, vec!["U0123"]);
        assert!(ch.messages[0].unfurls.is_empty());
        assert!(ch.messages[0].blocks.is_empty());
    }

    #[test]
    fn wave0_contract_models_roundtrip_and_map_attachments() {
        let users = HashMap::new();
        let raw = SlackApiMessage {
            msg_type: "message".into(),
            ts: "1735060200.000500".into(),
            user: Some("U01".into()),
            text: "screenshot".into(),
            files: vec![slack_api_rs::SlackApiFile {
                id: "F01".into(),
                name: "shot.png".into(),
                title: "Screenshot".into(),
                mimetype: "image/png".into(),
                filetype: "png".into(),
                size: 4096,
                url_private: Some("https://files.slack.com/shot.png".into()),
                permalink: Some("https://ws.slack.com/files/F01".into()),
                thumb_360: Some("https://files.slack.com/shot_360.png".into()),
                original_w: Some(1280),
                original_h: Some(720),
            }],
            attachments: vec![serde_json::json!({
                "service_name": "Linear",
                "title": "ENG-123 Fix frame pacing",
                "title_link": "https://linear.app/team/issue/ENG-123",
                "text": "Keep p99 under 11ms",
                "color": "#5E6AD2",
                "thumb_url": "https://cdn.example.com/thumb.png"
            })],
            blocks: vec![
                serde_json::json!({
                    "type": "header",
                    "text": { "type": "plain_text", "text": "Build Status" }
                }),
                serde_json::json!({
                    "type": "section",
                    "text": { "type": "mrkdwn", "text": "*All checks passed*" },
                    "fields": [{ "type": "mrkdwn", "text": "Branch: main" }]
                }),
                serde_json::json!({ "type": "divider" }),
            ],
            ..Default::default()
        };
        let msg = SlackMessage::from_slack(&raw, "C01", "U01", None, &users);
        assert_eq!(msg.files.len(), 1);
        let att = &msg.files[0];
        assert!(att.is_image);
        assert_eq!(
            att.thumb_url.as_deref(),
            Some("https://files.slack.com/shot_360.png")
        );
        assert_eq!(att.thumb_asset_key.as_deref(), Some("remote/thumb/F01"));
        assert_eq!(att.width, Some(1280));
        assert_eq!(att.height, Some(720));
        assert_eq!(msg.unfurls.len(), 1);
        assert_eq!(msg.unfurls[0].service_name.as_deref(), Some("Linear"));
        assert_eq!(
            msg.unfurls[0].title.as_deref(),
            Some("ENG-123 Fix frame pacing")
        );
        assert_eq!(msg.blocks.len(), 3);
        assert!(matches!(msg.blocks[0], BlockCard::Header { .. }));
        assert!(matches!(msg.blocks[1], BlockCard::Section { .. }));
        assert!(matches!(msg.blocks[2], BlockCard::Divider));

        let acct = WorkspaceAccount {
            team_id: "T99".into(),
            team_name: "Rust Labs".into(),
            domain: "rust-labs.slack.com".into(),
            default_mode: SlackTokenMode::User,
            user_id: Some("U01".into()),
            accent_hex: 0,
        };
        let ws = acct.to_workspace_info();
        assert_eq!(ws.id, "T99");
        assert_eq!(ws.short_name, "RL");
        assert_ne!(ws.accent_hex, 0);

        let status = ConnectionStatus::Offline { queued: 3 };
        let status_json = serde_json::to_string(&status).expect("serialize status");
        let parsed: ConnectionStatus =
            serde_json::from_str(&status_json).expect("deserialize status");
        assert_eq!(parsed, status);

        let card = BlockCard::Section {
            text: Some("*Deploy* succeeded".into()),
            fields: vec!["Env: prod".into()],
            accessory_image_url: None,
            accessory_alt_text: None,
        };
        let card_json = serde_json::to_string(&card).expect("serialize block card");
        let parsed_card: BlockCard =
            serde_json::from_str(&card_json).expect("deserialize block card");
        assert_eq!(parsed_card, card);
    }
}
