use crate::client::SlackApiClient;
use crate::models::{SlackOkResponse, SlackUser};
use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize)]
struct UserInfoResponse {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    user: Option<SlackUser>,
}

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

    /// Fetch a single user's latest profile (`GET /api/users.info`).
    pub async fn get_user_info(&self, user_id: &str) -> Result<SlackUser> {
        let resp: UserInfoResponse = self
            .get_json("users.info", &[("user", user_id.to_string())])
            .await?;
        if !resp.ok {
            bail!(
                "users.info({user_id}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.user
            .ok_or_else(|| anyhow::anyhow!("users.info({user_id}) returned no user payload"))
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
