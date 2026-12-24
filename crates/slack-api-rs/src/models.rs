use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct ResponseMetadata {
    #[serde(default)]
    pub next_cursor: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AuthTestResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub team: String,
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub team_id: String,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub bot_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackUserProfile {
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub real_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub status_emoji: String,
    #[serde(default)]
    pub status_text: String,
    #[serde(default)]
    pub image_72: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackUser {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub real_name: String,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub profile: SlackUserProfile,
}

impl SlackUser {
    pub fn display_name(&self) -> &str {
        if !self.profile.display_name.is_empty() {
            &self.profile.display_name
        } else if !self.profile.real_name.is_empty() {
            &self.profile.real_name
        } else if !self.real_name.is_empty() {
            &self.real_name
        } else if !self.name.is_empty() {
            &self.name
        } else {
            &self.id
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct UsersListResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub members: Vec<SlackUser>,
    #[serde(default)]
    pub response_metadata: Option<ResponseMetadata>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConversationTextField {
    #[serde(default)]
    pub value: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackConversation {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_channel: bool,
    #[serde(default)]
    pub is_group: bool,
    #[serde(default)]
    pub is_im: bool,
    #[serde(default)]
    pub is_mpim: bool,
    #[serde(default)]
    pub is_private: bool,
    #[serde(default)]
    pub is_archived: bool,
    #[serde(default)]
    pub is_member: bool,
    /// For 1:1 IMs (`is_im == true`), the Slack user ID of the peer.
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub topic: ConversationTextField,
    #[serde(default)]
    pub purpose: ConversationTextField,
    #[serde(default)]
    pub unread_count_display: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConversationsListResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channels: Vec<SlackConversation>,
    #[serde(default)]
    pub response_metadata: Option<ResponseMetadata>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackApiReaction {
    pub name: String,
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub users: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackApiFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub mimetype: String,
    #[serde(default)]
    pub filetype: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub url_private: Option<String>,
    #[serde(default)]
    pub permalink: Option<String>,
    #[serde(default)]
    pub thumb_360: Option<String>,
    #[serde(default)]
    pub original_w: Option<u32>,
    #[serde(default)]
    pub original_h: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackApiEdited {
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub ts: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackApiMessage {
    #[serde(rename = "type", default)]
    pub msg_type: String,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub thread_ts: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub reply_count: u32,
    #[serde(default)]
    pub reactions: Vec<SlackApiReaction>,
    #[serde(default)]
    pub files: Vec<SlackApiFile>,
    #[serde(default)]
    pub attachments: Vec<Value>,
    #[serde(default)]
    pub blocks: Vec<Value>,
    #[serde(default)]
    pub edited: Option<SlackApiEdited>,
}

impl SlackApiMessage {
    /// Returns the parent `thread_ts` only when this message is a reply inside a thread
    /// (not the thread root itself).
    pub fn parent_ts(&self) -> Option<&str> {
        self.thread_ts.as_deref().filter(|t| *t != self.ts)
    }

    pub fn author_id(&self) -> String {
        self.user
            .clone()
            .or_else(|| self.bot_id.clone())
            .or_else(|| self.username.clone())
            .unwrap_or_else(|| "unknown".into())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConversationsHistoryResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub messages: Vec<SlackApiMessage>,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub response_metadata: Option<ResponseMetadata>,
}

#[derive(Debug, Clone)]
pub struct HistoryPage {
    pub messages: Vec<SlackApiMessage>,
    pub has_more: bool,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConversationResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channel: Option<SlackConversation>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmojiListResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub emoji: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserPresenceResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub presence: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ConversationsRepliesResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub messages: Vec<SlackApiMessage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatPostMessageResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub message: Option<SlackApiMessage>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SlackOkResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppsConnectionsOpenResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub url: String,
}

/// Raw Socket Mode WebSocket frame from `wss://wss-primary.slack.com/link/...`.
#[derive(Debug, Clone, Deserialize)]
pub struct SocketEnvelope {
    #[serde(default)]
    pub envelope_id: Option<String>,
    #[serde(rename = "type", default)]
    pub envelope_type: String,
    #[serde(default)]
    pub accepts_response_payload: bool,
    #[serde(default)]
    pub payload: Option<Value>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub num_connections: Option<u32>,
    #[serde(default)]
    pub connection_info: Option<Value>,
}

/// High-level normalized Socket Mode events emitted to subscribers.
#[derive(Debug, Clone)]
pub enum SlackSocketEvent {
    Hello {
        app_id: Option<String>,
        num_connections: Option<u32>,
    },
    Message {
        channel: String,
        message: Box<SlackApiMessage>,
        is_edit: bool,
    },
    MessageDeleted {
        channel: String,
        deleted_ts: String,
    },
    ReactionAdded {
        channel: String,
        item_ts: String,
        reaction: String,
        user: String,
    },
    ReactionRemoved {
        channel: String,
        item_ts: String,
        reaction: String,
        user: String,
    },
    ChannelCreated {
        channel: SlackConversation,
    },
    ChannelRenamed {
        channel_id: String,
        new_name: String,
    },
    ChannelArchived {
        channel_id: String,
    },
    MemberJoinedChannel {
        channel_id: String,
        user_id: String,
    },
    MemberLeftChannel {
        channel_id: String,
        user_id: String,
    },
    Disconnect {
        reason: Option<String>,
    },
}

/// Parse a Slack `SocketEnvelope` into a typed `SlackSocketEvent` and optional `event_id` for deduplication.
pub fn parse_socket_envelope(env: &SocketEnvelope) -> (Option<String>, Option<SlackSocketEvent>) {
    match env.envelope_type.as_str() {
        "hello" => {
            let app_id = env
                .connection_info
                .as_ref()
                .and_then(|v| v.get("app_id"))
                .and_then(|v| v.as_str())
                .map(str::to_string);
            (
                None,
                Some(SlackSocketEvent::Hello {
                    app_id,
                    num_connections: env.num_connections,
                }),
            )
        }
        "disconnect" => (
            None,
            Some(SlackSocketEvent::Disconnect {
                reason: env.reason.clone(),
            }),
        ),
        "events_api" => {
            let Some(payload) = &env.payload else {
                return (None, None);
            };
            let event_id = payload
                .get("event_id")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let Some(event) = payload.get("event") else {
                return (event_id, None);
            };
            let ev_type = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match ev_type {
                "message" => {
                    let channel = event
                        .get("channel")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let subtype = event.get("subtype").and_then(|v| v.as_str());
                    match subtype {
                        None
                        | Some("bot_message")
                        | Some("thread_broadcast")
                        | Some("file_share")
                        | Some("me_message") => {
                            if let Ok(msg) = serde_json::from_value::<SlackApiMessage>(event.clone())
                                && !channel.is_empty()
                                && !msg.ts.is_empty()
                            {
                                return (
                                    event_id,
                                    Some(SlackSocketEvent::Message {
                                        channel,
                                        message: Box::new(msg),
                                        is_edit: false,
                                    }),
                                );
                            }
                        }
                        Some("message_changed") => {
                            if let Some(inner) = event.get("message")
                                && let Ok(msg) =
                                    serde_json::from_value::<SlackApiMessage>(inner.clone())
                                && !channel.is_empty()
                                && !msg.ts.is_empty()
                            {
                                return (
                                    event_id,
                                    Some(SlackSocketEvent::Message {
                                        channel,
                                        message: Box::new(msg),
                                        is_edit: true,
                                    }),
                                );
                            }
                        }
                        Some("message_deleted") => {
                            if let Some(deleted_ts) =
                                event.get("deleted_ts").and_then(|v| v.as_str())
                                && !channel.is_empty()
                            {
                                return (
                                    event_id,
                                    Some(SlackSocketEvent::MessageDeleted {
                                        channel,
                                        deleted_ts: deleted_ts.to_string(),
                                    }),
                                );
                            }
                        }
                        _ => {}
                    }
                    (event_id, None)
                }
                "channel_created" => {
                    if let Some(ch_val) = event.get("channel")
                        && let Ok(ch) = serde_json::from_value::<SlackConversation>(ch_val.clone())
                    {
                        return (event_id, Some(SlackSocketEvent::ChannelCreated { channel: ch }));
                    }
                    (event_id, None)
                }
                "channel_rename" => {
                    if let Some(ch_val) = event.get("channel")
                        && let Some(id) = ch_val.get("id").and_then(|v| v.as_str())
                        && let Some(name) = ch_val.get("name").and_then(|v| v.as_str())
                    {
                        return (
                            event_id,
                            Some(SlackSocketEvent::ChannelRenamed {
                                channel_id: id.to_string(),
                                new_name: name.to_string(),
                            }),
                        );
                    }
                    (event_id, None)
                }
                "reaction_added" | "reaction_removed" => {
                    let item = event.get("item");
                    let item_type = item
                        .and_then(|i| i.get("type"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if item_type != "message" {
                        return (event_id, None);
                    }
                    let channel = item
                        .and_then(|i| i.get("channel"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let item_ts = item
                        .and_then(|i| i.get("ts"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let reaction = event
                        .get("reaction")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let user = event
                        .get("user")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if channel.is_empty() || item_ts.is_empty() || reaction.is_empty() {
                        return (event_id, None);
                    }
                    let parsed = if ev_type == "reaction_added" {
                        SlackSocketEvent::ReactionAdded {
                            channel,
                            item_ts,
                            reaction,
                            user,
                        }
                    } else {
                        SlackSocketEvent::ReactionRemoved {
                            channel,
                            item_ts,
                            reaction,
                            user,
                        }
                    };
                    (event_id, Some(parsed))
                }
                "channel_archive" | "member_joined_channel" | "member_left_channel" => {
                    let parsed = crate::channels::parse_channel_lifecycle_event(event).map(|ev| {
                        match ev {
                            crate::channels::ChannelLifecycleEvent::ChannelArchived {
                                channel_id,
                                ..
                            } => SlackSocketEvent::ChannelArchived { channel_id },
                            crate::channels::ChannelLifecycleEvent::MemberJoinedChannel {
                                channel_id,
                                user_id,
                                ..
                            } => SlackSocketEvent::MemberJoinedChannel {
                                channel_id,
                                user_id,
                            },
                            crate::channels::ChannelLifecycleEvent::MemberLeftChannel {
                                channel_id,
                                user_id,
                            } => SlackSocketEvent::MemberLeftChannel {
                                channel_id,
                                user_id,
                            },
                        }
                    });
                    (event_id, parsed)
                }
                _ => (event_id, None),
            }
        }
        _ => (None, None),
    }
}

/// Convert a Slack `ts` string (e.g. `"1735060200.000300"`) into an RFC3339 UTC timestamp.
pub fn slack_ts_to_rfc3339(ts: &str) -> String {
    let (secs_str, frac_str) = ts.split_once('.').unwrap_or((ts, "0"));
    if let Ok(secs) = secs_str.parse::<i64>() {
        let mut padded = frac_str.chars().take(9).collect::<String>();
        while padded.len() < 9 {
            padded.push('0');
        }
        let nanos = padded.parse::<u32>().unwrap_or(0);
        if let Some(dt) = DateTime::<Utc>::from_timestamp(secs, nanos) {
            return dt.to_rfc3339();
        }
    }
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slack_ts_converts_to_rfc3339() {
        let iso = slack_ts_to_rfc3339("1700000000.123456");
        assert!(iso.starts_with("2023-11-14T22:13:20.123456"));
    }

    #[test]
    fn parses_socket_mode_events_api_message_and_reaction() {
        let raw_msg = json!({
            "envelope_id": "env-123",
            "type": "events_api",
            "accepts_response_payload": false,
            "payload": {
                "event_id": "Ev001",
                "type": "event_callback",
                "event": {
                    "type": "message",
                    "channel": "C0123",
                    "user": "U9999",
                    "text": "Hello from native Slack!",
                    "ts": "1735060200.000300",
                    "thread_ts": "1735060100.000100"
                }
            }
        });
        let env: SocketEnvelope = serde_json::from_value(raw_msg).expect("decode envelope");
        assert_eq!(env.envelope_id.as_deref(), Some("env-123"));
        let (ev_id, parsed) = parse_socket_envelope(&env);
        assert_eq!(ev_id.as_deref(), Some("Ev001"));
        match parsed.expect("message event") {
            SlackSocketEvent::Message {
                channel,
                message,
                is_edit,
            } => {
                assert_eq!(channel, "C0123");
                assert_eq!(message.text, "Hello from native Slack!");
                assert_eq!(message.parent_ts(), Some("1735060100.000100"));
                assert!(!is_edit);
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let raw_react = json!({
            "envelope_id": "env-456",
            "type": "events_api",
            "payload": {
                "event_id": "Ev002",
                "event": {
                    "type": "reaction_added",
                    "user": "U9999",
                    "reaction": "rocket",
                    "item": {
                        "type": "message",
                        "channel": "C0123",
                        "ts": "1735060200.000300"
                    }
                }
            }
        });
        let env: SocketEnvelope = serde_json::from_value(raw_react).expect("decode reaction");
        let (_, parsed) = parse_socket_envelope(&env);
        match parsed.expect("reaction event") {
            SlackSocketEvent::ReactionAdded {
                channel,
                item_ts,
                reaction,
                user,
            } => {
                assert_eq!(channel, "C0123");
                assert_eq!(item_ts, "1735060200.000300");
                assert_eq!(reaction, "rocket");
                assert_eq!(user, "U9999");
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn parses_message_changed_edit() {
        let raw_edit = json!({
            "envelope_id": "env-edit",
            "type": "events_api",
            "payload": {
                "event_id": "Ev003",
                "event": {
                    "type": "message",
                    "subtype": "message_changed",
                    "channel": "C0123",
                    "message": {
                        "type": "message",
                        "user": "U9999",
                        "text": "Edited text",
                        "ts": "1735060200.000300"
                    }
                }
            }
        });
        let env: SocketEnvelope = serde_json::from_value(raw_edit).expect("decode edit");
        let (_, parsed) = parse_socket_envelope(&env);
        match parsed.expect("edit event") {
            SlackSocketEvent::Message {
                channel,
                message,
                is_edit,
            } => {
                assert_eq!(channel, "C0123");
                assert_eq!(message.text, "Edited text");
                assert!(is_edit);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn parses_channel_lifecycle_and_rich_message_fields() {
        let raw_msg = json!({
            "type": "message",
            "ts": "1735060200.000700",
            "user": "U01",
            "text": "check link",
            "attachments": [{
                "service_name": "GitHub",
                "title": "PR #42",
                "title_link": "https://github.com/org/repo/pull/42",
                "color": "#2bac76"
            }],
            "blocks": [{
                "type": "header",
                "text": { "type": "plain_text", "text": "Release v1.0" }
            }]
        });
        let msg: SlackApiMessage = serde_json::from_value(raw_msg).expect("decode rich message");
        assert_eq!(msg.attachments.len(), 1);
        assert_eq!(msg.blocks.len(), 1);

        let cases = [
            (
                json!({
                    "type": "events_api",
                    "payload": {
                        "event_id": "EvArch",
                        "event": { "type": "channel_archive", "channel": "C111", "user": "U01" }
                    }
                }),
                "archive",
            ),
            (
                json!({
                    "type": "events_api",
                    "payload": {
                        "event_id": "EvJoin",
                        "event": { "type": "member_joined_channel", "channel": "C111", "user": "U02" }
                    }
                }),
                "join",
            ),
            (
                json!({
                    "type": "events_api",
                    "payload": {
                        "event_id": "EvLeave",
                        "event": { "type": "member_left_channel", "channel": "C111", "user": "U02" }
                    }
                }),
                "leave",
            ),
        ];

        for (raw, label) in cases {
            let env: SocketEnvelope = serde_json::from_value(raw).expect("decode lifecycle");
            let (_, parsed) = parse_socket_envelope(&env);
            match (label, parsed.expect("lifecycle event")) {
                ("archive", SlackSocketEvent::ChannelArchived { channel_id }) => {
                    assert_eq!(channel_id, "C111");
                }
                (
                    "join",
                    SlackSocketEvent::MemberJoinedChannel {
                        channel_id,
                        user_id,
                    },
                ) => {
                    assert_eq!(channel_id, "C111");
                    assert_eq!(user_id, "U02");
                }
                (
                    "leave",
                    SlackSocketEvent::MemberLeftChannel {
                        channel_id,
                        user_id,
                    },
                ) => {
                    assert_eq!(channel_id, "C111");
                    assert_eq!(user_id, "U02");
                }
                (lbl, other) => panic!("unexpected event for {lbl}: {other:?}"),
            }
        }
    }
}
