use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlackTokenMode {
    /// Prefer `SLACK_USER_TOKEN` (`xoxp-`), falling back to `SLACK_BOT_TOKEN` (`xoxb-`).
    #[default]
    Auto,
    /// Force `SLACK_BOT_TOKEN` (`xoxb-`) — ideal for 2-sided Bot <-> Human testing in a 1-user workspace.
    Bot,
    /// Force `SLACK_USER_TOKEN` (`xoxp-`) — posts directly as your Slack user account.
    User,
}

/// Official Slack Platform API credentials loaded from environment variables or `.slack/creds.env`.
#[derive(Clone)]
pub struct SlackCredentials {
    /// Web API Bearer token (`xoxp-...` user token or `xoxb-...` bot token).
    pub api_token: String,
    /// App-Level Socket Mode token (`xapp-...` with `connections:write` scope).
    pub app_token: String,
    /// Whether `api_token` is a Bot token (`xoxb-`).
    pub is_bot_token: bool,
    /// When true, logs every HTTP request/response JSON and WSS frame (with tokens redacted).
    pub trace_wire: bool,
    /// Base URL for Slack Web API (defaults to `https://slack.com/api`).
    pub base_url: String,
}

impl fmt::Debug for SlackCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlackCredentials")
            .field("api_token", &redact_token(&self.api_token))
            .field("app_token", &redact_token(&self.app_token))
            .field("is_bot_token", &self.is_bot_token)
            .field("trace_wire", &self.trace_wire)
            .field("base_url", &self.base_url)
            .finish()
    }
}

pub fn redact_token(tok: &str) -> String {
    let prefix: String = tok.chars().take(5).collect();
    if prefix.is_empty() {
        "[REDACTED]".into()
    } else {
        format!("{prefix}...[REDACTED]")
    }
}

impl SlackCredentials {
    /// Load credentials from environment variables, falling back to `.slack/creds.env`
    /// in the current directory or any parent directory.
    pub fn load(mode: SlackTokenMode, force_trace_wire: bool) -> Result<Self> {
        let mut map = HashMap::<String, String>::new();

        if let Some(path) = find_slack_creds_file() {
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("read Slack credentials from {}", path.display()))?;
            parse_env_into(&content, &mut map);
        }

        // Environment variables override `.slack/creds.env`
        for key in [
            "SLACK_APP_TOKEN",
            "SLACK_API_TOKEN",
            "SLACK_USER_TOKEN",
            "SLACK_BOT_TOKEN",
            "SLACK_TRACE_WIRE",
            "SLACK_API_BASE_URL",
        ] {
            if let Ok(val) = std::env::var(key)
                && !val.trim().is_empty()
            {
                map.insert(key.to_string(), val.trim().to_string());
            }
        }

        Self::from_map(&map, mode, force_trace_wire)
    }

    pub fn from_env_str(
        content: &str,
        mode: SlackTokenMode,
        force_trace_wire: bool,
    ) -> Result<Self> {
        let mut map = HashMap::new();
        parse_env_into(content, &mut map);
        Self::from_map(&map, mode, force_trace_wire)
    }

    fn from_map(
        map: &HashMap<String, String>,
        mode: SlackTokenMode,
        force_trace_wire: bool,
    ) -> Result<Self> {
        let app_token = map
            .get("SLACK_APP_TOKEN")
            .cloned()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                anyhow!(
                    "Missing SLACK_APP_TOKEN (xapp-...). Set env vars or create `.slack/creds.env`. See docs/slack-app-manifest.yaml."
                )
            })?;

        let api_token = match mode {
            SlackTokenMode::Bot => map
                .get("SLACK_BOT_TOKEN")
                .or_else(|| map.get("SLACK_API_TOKEN"))
                .cloned(),
            SlackTokenMode::User => map
                .get("SLACK_USER_TOKEN")
                .or_else(|| map.get("SLACK_API_TOKEN"))
                .cloned(),
            SlackTokenMode::Auto => map
                .get("SLACK_API_TOKEN")
                .or_else(|| map.get("SLACK_USER_TOKEN"))
                .or_else(|| map.get("SLACK_BOT_TOKEN"))
                .cloned(),
        }
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            anyhow!(
                "Missing Slack Web API token (SLACK_USER_TOKEN=xoxp-... or SLACK_BOT_TOKEN=xoxb-...). Set env vars or create `.slack/creds.env`."
            )
        })?;

        if !app_token.starts_with("xapp-") {
            bail!(
                "SLACK_APP_TOKEN must be an App-Level Token starting with `xapp-` (got `{}`)",
                redact_token(&app_token)
            );
        }
        if !api_token.starts_with("xoxb-") && !api_token.starts_with("xoxp-") {
            bail!(
                "Slack API token must start with `xoxb-` (bot) or `xoxp-` (user) (got `{}`)",
                redact_token(&api_token)
            );
        }

        let trace_env = map
            .get("SLACK_TRACE_WIRE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false);

        let base_url = map
            .get("SLACK_API_BASE_URL")
            .cloned()
            .unwrap_or_else(|| "https://slack.com/api".to_string());

        let is_bot_token = api_token.starts_with("xoxb-");
        Ok(Self {
            api_token,
            app_token,
            is_bot_token,
            trace_wire: force_trace_wire || trace_env,
            base_url,
        })
    }

    pub fn from_file(path: &Path, mode: SlackTokenMode, force_trace_wire: bool) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("read Slack credentials from {}", path.display()))?;
        Self::from_env_str(&content, mode, force_trace_wire)
    }
}

fn parse_env_into(content: &str, map: &mut HashMap<String, String>) {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() && !val.is_empty() {
                map.insert(key.to_string(), val.to_string());
            }
        }
    }
}

fn find_slack_creds_file() -> Option<PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    loop {
        let candidate = dir.join(".slack").join("creds.env");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_file_and_redacts_debug() {
        let env_txt = r#"
# Local Slack POC credentials
export SLACK_APP_TOKEN="xapp-1-A0123-4567-secretapp"
SLACK_BOT_TOKEN='xoxb-111-222-secretbot'
SLACK_USER_TOKEN="xoxp-333-444-secretuser"
SLACK_TRACE_WIRE=1
"#;

        let auto = SlackCredentials::from_env_str(env_txt, SlackTokenMode::Auto, false)
            .expect("parse auto");
        assert_eq!(auto.api_token, "xoxp-333-444-secretuser");
        assert!(!auto.is_bot_token);
        assert!(auto.trace_wire);

        let bot = SlackCredentials::from_env_str(env_txt, SlackTokenMode::Bot, false)
            .expect("parse bot");
        assert_eq!(bot.api_token, "xoxb-111-222-secretbot");
        assert!(bot.is_bot_token);

        let dbg = format!("{bot:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("secretbot"));
        assert!(!dbg.contains("secretapp"));
    }

    #[test]
    fn rejects_invalid_token_prefixes() {
        let bad = "SLACK_APP_TOKEN=not-xapp\nSLACK_BOT_TOKEN=xoxb-123\n";
        assert!(SlackCredentials::from_env_str(bad, SlackTokenMode::Auto, false).is_err());

        let bad_api = "SLACK_APP_TOKEN=xapp-1-123\nSLACK_BOT_TOKEN=xoxc-unsupported\n";
        assert!(SlackCredentials::from_env_str(bad_api, SlackTokenMode::Auto, false).is_err());
    }
}
