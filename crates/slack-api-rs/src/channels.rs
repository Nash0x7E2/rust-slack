use crate::client::SlackApiClient;
use crate::models::{
    ChatPostMessageResponse, ConversationResponse, ResponseMetadata, SlackApiMessage,
    SlackConversation, SlackOkResponse,
};
use anyhow::{Result, anyhow, bail};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};

const MAX_CONVERSATION_MEMBERS: usize = 500;
const MAX_MEMBER_PAGES: usize = 5;
const MAX_SCHEDULED_PAGES: usize = 5;

/// Response from `GET /api/conversations.members`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ConversationMembersResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub members: Vec<String>,
    #[serde(default)]
    pub response_metadata: Option<ResponseMetadata>,
}

/// Single pinned item returned by `GET /api/pins.list`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SlackPinItem {
    #[serde(rename = "type", default)]
    pub item_type: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub created: Option<i64>,
    #[serde(default)]
    pub created_by: Option<String>,
    #[serde(default)]
    pub message: Option<SlackApiMessage>,
}

/// Response from `GET /api/pins.list`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PinsListResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub items: Vec<SlackPinItem>,
}

/// Response from `GET /api/chat.getPermalink`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PermalinkResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub permalink: String,
}

/// Normalized scheduled message returned by `chat.scheduleMessage` and
/// `chat.scheduledMessages.list`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ScheduledMessageApi {
    #[serde(alias = "scheduled_message_id", default)]
    pub id: String,
    #[serde(alias = "channel", default)]
    pub channel_id: String,
    #[serde(default)]
    pub post_at: i64,
    #[serde(default)]
    pub date_created: i64,
    #[serde(default)]
    pub text: String,
}

/// Response from `POST /api/chat.scheduleMessage`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduleMessageResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub scheduled_message_id: String,
    #[serde(default)]
    pub post_at: i64,
    #[serde(default)]
    pub message: Option<SlackApiMessage>,
}

/// Response from `POST /api/chat.scheduledMessages.list`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ScheduledMessagesListResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub scheduled_messages: Vec<ScheduledMessageApi>,
    #[serde(default)]
    pub response_metadata: Option<ResponseMetadata>,
}

/// Channel lifecycle Events API notifications parsed from Socket Mode envelopes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelLifecycleEvent {
    ChannelArchived {
        channel_id: String,
        user_id: Option<String>,
    },
    MemberJoinedChannel {
        channel_id: String,
        user_id: String,
        inviter_id: Option<String>,
    },
    MemberLeftChannel {
        channel_id: String,
        user_id: String,
    },
}

/// Parse `channel_archive`, `member_joined_channel`, and `member_left_channel`
/// from a raw Slack Events API `event` JSON object.
#[allow(dead_code)]
pub fn parse_channel_lifecycle_event(event: &Value) -> Option<ChannelLifecycleEvent> {
    let ev_type = event.get("type")?.as_str()?;
    let channel_id = event
        .get("channel")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())?
        .to_string();

    match ev_type {
        "channel_archive" => {
            let user_id = event
                .get("user")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Some(ChannelLifecycleEvent::ChannelArchived {
                channel_id,
                user_id,
            })
        }
        "member_joined_channel" => {
            let user_id = event
                .get("user")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())?
                .to_string();
            let inviter_id = event
                .get("inviter")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            Some(ChannelLifecycleEvent::MemberJoinedChannel {
                channel_id,
                user_id,
                inviter_id,
            })
        }
        "member_left_channel" => {
            let user_id = event
                .get("user")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())?
                .to_string();
            Some(ChannelLifecycleEvent::MemberLeftChannel {
                channel_id,
                user_id,
            })
        }
        _ => None,
    }
}

impl SlackApiClient {
    /// Fetch full metadata for a conversation (`GET /api/conversations.info`).
    #[allow(dead_code)]
    pub async fn conversation_info(&self, channel: &str) -> Result<SlackConversation> {
        let query = vec![
            ("channel", channel.to_string()),
            ("include_num_members", "true".to_string()),
        ];
        let resp: ConversationResponse = self.get_json("conversations.info", &query).await?;
        if !resp.ok {
            bail!(
                "conversations.info({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.channel
            .ok_or_else(|| anyhow!("conversations.info({channel}) returned no channel"))
    }

    /// Fetch member user IDs in a conversation (`GET /api/conversations.members`),
    /// paginated up to `limit.clamp(1, 500)`.
    #[allow(dead_code)]
    pub async fn conversation_members(&self, channel: &str, limit: u32) -> Result<Vec<String>> {
        let max_total = (limit as usize).clamp(1, MAX_CONVERSATION_MEMBERS);
        let mut all = Vec::with_capacity(max_total.min(200));
        let mut cursor = String::new();

        for _ in 0..MAX_MEMBER_PAGES {
            if all.len() >= max_total {
                break;
            }
            let page_limit = (max_total - all.len()).clamp(1, 200);
            let mut query = vec![
                ("channel", channel.to_string()),
                ("limit", page_limit.to_string()),
            ];
            if !cursor.is_empty() {
                query.push(("cursor", cursor.clone()));
            }
            let resp: ConversationMembersResponse =
                self.get_json("conversations.members", &query).await?;
            if !resp.ok {
                bail!(
                    "conversations.members({channel}) failed: {}",
                    resp.error.as_deref().unwrap_or("unknown_error")
                );
            }
            all.extend(resp.members);
            if all.len() >= max_total {
                all.truncate(max_total);
                break;
            }
            let next = resp
                .response_metadata
                .map(|m| m.next_cursor)
                .unwrap_or_default();
            if next.is_empty() {
                break;
            }
            cursor = next;
        }
        Ok(all)
    }

    /// Invite one or more users to a channel (`POST /api/conversations.invite`).
    #[allow(dead_code)]
    pub async fn invite_to_conversation(
        &self,
        channel: &str,
        user_ids: &[String],
    ) -> Result<()> {
        if user_ids.is_empty() {
            return Ok(());
        }
        let body = json!({
            "channel": channel,
            "users": user_ids.join(","),
        });
        let resp: SlackOkResponse = self
            .post_json("conversations.invite", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("already_in_channel") {
            bail!(
                "conversations.invite({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Leave a channel (`POST /api/conversations.leave`).
    #[allow(dead_code)]
    pub async fn leave_conversation(&self, channel: &str) -> Result<()> {
        let body = json!({ "channel": channel });
        let resp: SlackOkResponse = self
            .post_json("conversations.leave", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("not_in_channel") {
            bail!(
                "conversations.leave({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Update a channel's topic (`POST /api/conversations.setTopic`).
    #[allow(dead_code)]
    pub async fn set_conversation_topic(&self, channel: &str, topic: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "topic": topic,
        });
        let resp: SlackOkResponse = self
            .post_json("conversations.setTopic", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.setTopic({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Update a channel's purpose/description (`POST /api/conversations.setPurpose`).
    #[allow(dead_code)]
    pub async fn set_conversation_purpose(&self, channel: &str, purpose: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "purpose": purpose,
        });
        let resp: SlackOkResponse = self
            .post_json(
                "conversations.setPurpose",
                &self.creds.api_token,
                Some(&body),
            )
            .await?;
        if !resp.ok {
            bail!(
                "conversations.setPurpose({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Open or resume a 1:1 or multi-user Group DM (`POST /api/conversations.open`).
    #[allow(dead_code)]
    pub async fn open_group_dm(&self, user_ids: &[String]) -> Result<SlackConversation> {
        if user_ids.is_empty() {
            bail!("conversations.open requires at least one user_id");
        }
        let body = json!({
            "users": user_ids.join(","),
            "return_im": true,
        });
        let resp: ConversationResponse = self
            .post_json("conversations.open", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.open failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.channel
            .ok_or_else(|| anyhow!("conversations.open returned no channel"))
    }

    /// Post a message or thread reply with optional `"Also send to #channel"` broadcast
    /// (`POST /api/chat.postMessage`).
    #[allow(dead_code)]
    pub async fn post_message_with_broadcast(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> Result<ChatPostMessageResponse> {
        let mut body = json!({
            "channel": channel,
            "text": text,
        });
        if let Some(ts) = thread_ts {
            body["thread_ts"] = json!(ts);
            if reply_broadcast {
                body["reply_broadcast"] = json!(true);
            }
        }
        let resp: ChatPostMessageResponse = self
            .post_json("chat.postMessage", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "chat.postMessage({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }

    /// Pin a message to a channel (`POST /api/pins.add`).
    #[allow(dead_code)]
    pub async fn add_pin(&self, channel: &str, timestamp: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "timestamp": timestamp,
        });
        let resp: SlackOkResponse = self
            .post_json("pins.add", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("already_pinned") {
            bail!(
                "pins.add({channel}, {timestamp}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Remove a pin from a message (`POST /api/pins.remove`).
    #[allow(dead_code)]
    pub async fn remove_pin(&self, channel: &str, timestamp: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "timestamp": timestamp,
        });
        let resp: SlackOkResponse = self
            .post_json("pins.remove", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("no_pin") {
            bail!(
                "pins.remove({channel}, {timestamp}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// List pinned items in a channel (`GET /api/pins.list`).
    #[allow(dead_code)]
    pub async fn list_pins(&self, channel: &str) -> Result<Vec<SlackPinItem>> {
        let query = vec![("channel", channel.to_string())];
        let resp: PinsListResponse = self.get_json("pins.list", &query).await?;
        if !resp.ok {
            bail!(
                "pins.list({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp.items)
    }

    /// Fetch a permanent link for a specific message (`GET /api/chat.getPermalink`).
    #[allow(dead_code)]
    pub async fn get_permalink(&self, channel: &str, message_ts: &str) -> Result<String> {
        let query = vec![
            ("channel", channel.to_string()),
            ("message_ts", message_ts.to_string()),
        ];
        let resp: PermalinkResponse = self.get_json("chat.getPermalink", &query).await?;
        if !resp.ok || resp.permalink.is_empty() {
            bail!(
                "chat.getPermalink({channel}, {message_ts}) failed: {}",
                resp.error.as_deref().unwrap_or("missing_permalink")
            );
        }
        Ok(resp.permalink)
    }

    /// Schedule a message for future delivery (`POST /api/chat.scheduleMessage`).
    #[allow(dead_code)]
    pub async fn schedule_message(
        &self,
        channel: &str,
        text: &str,
        post_at: i64,
        thread_ts: Option<&str>,
    ) -> Result<ScheduledMessageApi> {
        let mut body = json!({
            "channel": channel,
            "text": text,
            "post_at": post_at,
        });
        if let Some(ts) = thread_ts {
            body["thread_ts"] = json!(ts);
        }
        let resp: ScheduleMessageResponse = self
            .post_json("chat.scheduleMessage", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "chat.scheduleMessage({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(ScheduledMessageApi {
            id: resp.scheduled_message_id,
            channel_id: if resp.channel.is_empty() {
                channel.to_string()
            } else {
                resp.channel
            },
            post_at: if resp.post_at != 0 {
                resp.post_at
            } else {
                post_at
            },
            date_created: Utc::now().timestamp(),
            text: resp
                .message
                .map(|m| m.text)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| text.to_string()),
        })
    }

    /// List pending scheduled messages across the workspace or for one channel
    /// (`POST /api/chat.scheduledMessages.list`).
    #[allow(dead_code)]
    pub async fn list_scheduled_messages(
        &self,
        channel: Option<&str>,
    ) -> Result<Vec<ScheduledMessageApi>> {
        let mut all = Vec::new();
        let mut cursor = String::new();

        for _ in 0..MAX_SCHEDULED_PAGES {
            let mut body = json!({ "limit": 100 });
            if let Some(ch) = channel.filter(|s| !s.is_empty()) {
                body["channel"] = json!(ch);
            }
            if !cursor.is_empty() {
                body["cursor"] = json!(cursor);
            }
            let resp: ScheduledMessagesListResponse = self
                .post_json(
                    "chat.scheduledMessages.list",
                    &self.creds.api_token,
                    Some(&body),
                )
                .await?;
            if !resp.ok {
                bail!(
                    "chat.scheduledMessages.list failed: {}",
                    resp.error.as_deref().unwrap_or("unknown_error")
                );
            }
            all.extend(resp.scheduled_messages);
            let next = resp
                .response_metadata
                .map(|m| m.next_cursor)
                .unwrap_or_default();
            if next.is_empty() {
                break;
            }
            cursor = next;
        }
        Ok(all)
    }

    /// Cancel a pending scheduled message (`POST /api/chat.deleteScheduledMessage`).
    #[allow(dead_code)]
    pub async fn delete_scheduled_message(
        &self,
        channel: &str,
        scheduled_message_id: &str,
    ) -> Result<()> {
        let body = json!({
            "channel": channel,
            "scheduled_message_id": scheduled_message_id,
        });
        let resp: SlackOkResponse = self
            .post_json(
                "chat.deleteScheduledMessage",
                &self.creds.api_token,
                Some(&body),
            )
            .await?;
        if !resp.ok {
            bail!(
                "chat.deleteScheduledMessage({channel}, {scheduled_message_id}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_pins_list_response() {
        let raw = json!({
            "ok": true,
            "items": [
                {
                    "type": "message",
                    "channel": "C0123",
                    "created": 1735060300,
                    "created_by": "U0999",
                    "message": {
                        "type": "message",
                        "user": "U0123",
                        "text": "Release checklist pinned here",
                        "ts": "1735060200.000300"
                    }
                }
            ]
        });
        let parsed: PinsListResponse = serde_json::from_value(raw).expect("decode pins.list");
        assert!(parsed.ok);
        assert_eq!(parsed.items.len(), 1);
        let pin = &parsed.items[0];
        assert_eq!(pin.item_type, "message");
        assert_eq!(pin.channel, "C0123");
        assert_eq!(pin.created, Some(1735060300));
        assert_eq!(pin.created_by.as_deref(), Some("U0999"));
        let msg = pin.message.as_ref().expect("pinned message");
        assert_eq!(msg.ts, "1735060200.000300");
        assert_eq!(msg.text, "Release checklist pinned here");
    }

    #[test]
    fn decodes_schedule_message_and_list_responses() {
        let raw_create = json!({
            "ok": true,
            "channel": "C0123",
            "scheduled_message_id": "Q1298393284",
            "post_at": 1735100000,
            "message": {
                "type": "message",
                "user": "U0123",
                "text": "Morning standup reminder"
            }
        });
        let created: ScheduleMessageResponse =
            serde_json::from_value(raw_create).expect("decode chat.scheduleMessage");
        assert!(created.ok);
        assert_eq!(created.scheduled_message_id, "Q1298393284");
        assert_eq!(created.channel, "C0123");
        assert_eq!(created.post_at, 1735100000);
        assert_eq!(
            created.message.as_ref().map(|m| m.text.as_str()),
            Some("Morning standup reminder")
        );

        let raw_list = json!({
            "ok": true,
            "scheduled_messages": [
                {
                    "id": "Q1298393284",
                    "channel_id": "C0123",
                    "post_at": 1735100000,
                    "date_created": 1735060000,
                    "text": "Morning standup reminder"
                }
            ],
            "response_metadata": { "next_cursor": "" }
        });
        let listed: ScheduledMessagesListResponse =
            serde_json::from_value(raw_list).expect("decode chat.scheduledMessages.list");
        assert!(listed.ok);
        assert_eq!(listed.scheduled_messages.len(), 1);
        assert_eq!(
            listed.scheduled_messages[0],
            ScheduledMessageApi {
                id: "Q1298393284".into(),
                channel_id: "C0123".into(),
                post_at: 1735100000,
                date_created: 1735060000,
                text: "Morning standup reminder".into(),
            }
        );
    }

    #[test]
    fn parses_channel_lifecycle_events() {
        let archived = json!({
            "type": "channel_archive",
            "channel": "C024BE91L",
            "user": "U024BE7LH"
        });
        assert_eq!(
            parse_channel_lifecycle_event(&archived),
            Some(ChannelLifecycleEvent::ChannelArchived {
                channel_id: "C024BE91L".into(),
                user_id: Some("U024BE7LH".into()),
            })
        );

        let joined = json!({
            "type": "member_joined_channel",
            "channel": "C0698JE0H",
            "user": "U06GH7XHN",
            "inviter": "U01234567"
        });
        assert_eq!(
            parse_channel_lifecycle_event(&joined),
            Some(ChannelLifecycleEvent::MemberJoinedChannel {
                channel_id: "C0698JE0H".into(),
                user_id: "U06GH7XHN".into(),
                inviter_id: Some("U01234567".into()),
            })
        );

        let left = json!({
            "type": "member_left_channel",
            "channel": "C0698JE0H",
            "user": "U06GH7XHN"
        });
        assert_eq!(
            parse_channel_lifecycle_event(&left),
            Some(ChannelLifecycleEvent::MemberLeftChannel {
                channel_id: "C0698JE0H".into(),
                user_id: "U06GH7XHN".into(),
            })
        );

        let unrelated = json!({
            "type": "message",
            "channel": "C0698JE0H",
            "text": "hello"
        });
        assert_eq!(parse_channel_lifecycle_event(&unrelated), None);

        let missing_user = json!({
            "type": "member_joined_channel",
            "channel": "C0698JE0H"
        });
        assert_eq!(parse_channel_lifecycle_event(&missing_user), None);
    }
}
