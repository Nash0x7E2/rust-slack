use crate::client::SlackApiClient;
use crate::models::SlackOkResponse;
use anyhow::{Result, bail};
use serde_json::{Value, json};

/// Build the JSON request body for `POST /api/users.profile.set`.
pub fn build_set_status_payload(
    status_text: &str,
    status_emoji: &str,
    status_expiration: i64,
) -> Value {
    json!({
        "profile": {
            "status_text": status_text,
            "status_emoji": status_emoji,
            "status_expiration": status_expiration.max(0),
        }
    })
}

/// Build and validate the JSON request body for `POST /api/users.setPresence`.
pub fn build_set_presence_payload(presence: &str) -> Result<Value> {
    match presence {
        "auto" | "away" => Ok(json!({ "presence": presence })),
        other => bail!("users.setPresence invalid presence '{other}': expected 'auto' or 'away'"),
    }
}

impl SlackApiClient {
    /// Set or clear the authenticated user's custom Slack status (`POST /api/users.profile.set`).
    ///
    /// Pass empty strings and `0` expiration to clear the current status.
    pub async fn set_user_status(
        &self,
        status_text: &str,
        status_emoji: &str,
        status_expiration: i64,
    ) -> Result<()> {
        let body = build_set_status_payload(status_text, status_emoji, status_expiration);
        let resp: SlackOkResponse = self
            .post_json("users.profile.set", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "users.profile.set failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Set the authenticated user's presence (`POST /api/users.setPresence`).
    ///
    /// `presence` must be `"auto"` or `"away"`.
    pub async fn set_user_presence(&self, presence: &str) -> Result<()> {
        let body = build_set_presence_payload(presence)?;
        let resp: SlackOkResponse = self
            .post_json("users.setPresence", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "users.setPresence({presence}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_users_profile_set_payload() {
        let body = build_set_status_payload("In a meeting", ":calendar:", 1_735_060_200);
        assert_eq!(
            body,
            json!({
                "profile": {
                    "status_text": "In a meeting",
                    "status_emoji": ":calendar:",
                    "status_expiration": 1_735_060_200
                }
            })
        );
    }

    #[test]
    fn builds_clear_status_payload_and_clamps_negative_expiration() {
        let body = build_set_status_payload("", "", -42);
        assert_eq!(
            body,
            json!({
                "profile": {
                    "status_text": "",
                    "status_emoji": "",
                    "status_expiration": 0
                }
            })
        );
    }

    #[test]
    fn validates_presence_payload() {
        assert_eq!(
            build_set_presence_payload("auto").expect("auto valid"),
            json!({ "presence": "auto" })
        );
        assert_eq!(
            build_set_presence_payload("away").expect("away valid"),
            json!({ "presence": "away" })
        );
        assert!(build_set_presence_payload("online").is_err());
        assert!(build_set_presence_payload("").is_err());
    }
}
