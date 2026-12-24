use crate::client::SlackApiClient;
use anyhow::{Result, bail};
use serde::Deserialize;

/// Lightweight channel metadata attached to each `search.messages` match.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SearchChannelRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_channel: bool,
    #[serde(default)]
    pub is_private: bool,
    #[serde(default)]
    pub is_im: bool,
    #[serde(default)]
    pub is_mpim: bool,
}

/// Single message match returned by `GET /api/search.messages`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SearchMatch {
    #[serde(default)]
    pub iid: String,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub permalink: Option<String>,
    #[serde(default)]
    pub channel: SearchChannelRef,
}

impl SearchMatch {
    /// Best-effort display author for this search hit.
    #[allow(dead_code)]
    pub fn author_label(&self) -> &str {
        self.username
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.user.as_deref().filter(|s| !s.is_empty()))
            .unwrap_or("unknown")
    }
}

/// Pagination metadata returned inside `search.messages.messages.paging`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SearchMessagesPaging {
    #[serde(default)]
    pub count: u32,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub pages: u32,
}

/// Inner `messages` envelope of a `search.messages` response.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SearchMessagesPage {
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub matches: Vec<SearchMatch>,
    #[serde(default)]
    pub paging: SearchMessagesPaging,
}

/// Top-level response from `GET /api/search.messages`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct SearchMessagesResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub messages: SearchMessagesPage,
}

impl SlackApiClient {
    /// Server-side workspace message search (`GET /api/search.messages`, newest-first).
    /// Supports full Slack modifiers such as `in:#channel`, `from:@user`, and `has:link`.
    #[allow(dead_code)]
    pub async fn search_messages(
        &self,
        query: &str,
        count: u32,
        page: u32,
    ) -> Result<SearchMessagesResponse> {
        let count = count.clamp(1, 100);
        let page = page.max(1);
        let params = vec![
            ("query", query.to_string()),
            ("count", count.to_string()),
            ("page", page.to_string()),
            ("sort", "timestamp".to_string()),
            ("sort_dir", "desc".to_string()),
        ];
        let resp: SearchMessagesResponse = self.get_json("search.messages", &params).await?;
        if !resp.ok {
            bail!(
                "search.messages({query}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_search_messages_response() {
        let raw = json!({
            "ok": true,
            "query": "rust in:#engineering from:@nash",
            "messages": {
                "total": 42,
                "paging": {
                    "count": 20,
                    "total": 42,
                    "page": 1,
                    "pages": 3
                },
                "matches": [
                    {
                        "iid": "match-001",
                        "ts": "1735060200.000300",
                        "user": "U0123",
                        "username": "nash",
                        "text": "Shipping native Rust Slack client today",
                        "permalink": "https://ws.slack.com/archives/C0123/p1735060200000300",
                        "channel": {
                            "id": "C0123",
                            "name": "engineering",
                            "is_channel": true,
                            "is_private": false,
                            "is_im": false,
                            "is_mpim": false
                        }
                    },
                    {
                        "ts": "1735050000.000100",
                        "user": "U0456",
                        "text": "DM search hit",
                        "channel": {
                            "id": "D0999",
                            "name": "U0456",
                            "is_im": true
                        }
                    }
                ]
            }
        });

        let parsed: SearchMessagesResponse =
            serde_json::from_value(raw).expect("decode search.messages");
        assert!(parsed.ok);
        assert_eq!(parsed.query, "rust in:#engineering from:@nash");
        assert_eq!(parsed.messages.total, 42);
        assert_eq!(parsed.messages.paging.pages, 3);
        assert_eq!(parsed.messages.matches.len(), 2);

        let first = &parsed.messages.matches[0];
        assert_eq!(first.ts, "1735060200.000300");
        assert_eq!(first.author_label(), "nash");
        assert_eq!(first.channel.id, "C0123");
        assert_eq!(first.channel.name, "engineering");
        assert!(first.channel.is_channel);
        assert_eq!(
            first.permalink.as_deref(),
            Some("https://ws.slack.com/archives/C0123/p1735060200000300")
        );

        let second = &parsed.messages.matches[1];
        assert_eq!(second.author_label(), "U0456");
        assert!(second.channel.is_im);
        assert_eq!(second.permalink, None);
    }

    #[test]
    fn decodes_search_messages_error_response() {
        let raw = json!({
            "ok": false,
            "error": "missing_scope"
        });
        let parsed: SearchMessagesResponse =
            serde_json::from_value(raw).expect("decode search.messages error");
        assert!(!parsed.ok);
        assert_eq!(parsed.error.as_deref(), Some("missing_scope"));
        assert!(parsed.messages.matches.is_empty());
    }
}
