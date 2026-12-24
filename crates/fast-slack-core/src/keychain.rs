use crate::model::WorkspaceAccount;
use serde::{Deserialize, Serialize};
use slack_api_rs::{SlackCredentials, SlackTokenMode};
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tracing::debug;

/// macOS Keychain generic-password service identifier for Rust Slack credentials.
#[allow(dead_code)]
pub const KEYCHAIN_SERVICE: &str = "com.fast-slack.credentials";

/// Prefix for per-workspace macOS Keychain account keys (`"workspace:<team_id>"`).
#[allow(dead_code)]
pub const KEYCHAIN_ACCOUNT_PREFIX: &str = "workspace:";

/// Path to the built-in macOS Keychain CLI tool.
#[allow(dead_code)]
pub const SECURITY_BIN: &str = "/usr/bin/security";

/// Errors returned by macOS Keychain or [`WorkspaceStore`] operations.
/// Never embeds raw token values.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeychainError {
    InvalidInput(String),
    Io(String),
    Serialization(String),
    KeychainCommand(String),
}

impl fmt::Display for KeychainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid credential input: {msg}"),
            Self::Io(msg) => write!(f, "workspace store I/O error: {msg}"),
            Self::Serialization(msg) => write!(f, "workspace store JSON error: {msg}"),
            Self::KeychainCommand(msg) => write!(f, "macOS Keychain error: {msg}"),
        }
    }
}

impl std::error::Error for KeychainError {}

/// Secret token bundle stored inside macOS Keychain as JSON under
/// service `"com.fast-slack.credentials"` and account `"workspace:<team_id>"`.
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCredentials {
    pub app_token: String,
    #[serde(default)]
    pub user_token: Option<String>,
    #[serde(default)]
    pub bot_token: Option<String>,
}

impl StoredCredentials {
    /// Construct and validate a credential bundle before saving to macOS Keychain.
    #[allow(dead_code)]
    pub fn new(
        app_token: impl Into<String>,
        user_token: Option<String>,
        bot_token: Option<String>,
    ) -> Result<Self, KeychainError> {
        let app_token = app_token.into().trim().to_string();
        let user_token = user_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let bot_token = bot_token
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if !app_token.starts_with("xapp-") {
            return Err(KeychainError::InvalidInput(format!(
                "SLACK_APP_TOKEN must start with `xapp-` (got `{}`)",
                redact_token(&app_token)
            )));
        }
        if let Some(ref u) = user_token
            && !u.starts_with("xoxp-")
        {
            return Err(KeychainError::InvalidInput(format!(
                "SLACK_USER_TOKEN must start with `xoxp-` (got `{}`)",
                redact_token(u)
            )));
        }
        if let Some(ref b) = bot_token
            && !b.starts_with("xoxb-")
        {
            return Err(KeychainError::InvalidInput(format!(
                "SLACK_BOT_TOKEN must start with `xoxb-` (got `{}`)",
                redact_token(b)
            )));
        }
        if user_token.is_none() && bot_token.is_none() {
            return Err(KeychainError::InvalidInput(
                "at least one of user_token (xoxp-) or bot_token (xoxb-) is required".into(),
            ));
        }

        Ok(Self {
            app_token,
            user_token,
            bot_token,
        })
    }

    /// Serialize into the compact JSON payload stored inside Keychain.
    #[allow(dead_code)]
    pub fn to_secret_json(&self) -> Result<String, KeychainError> {
        serde_json::to_string(self).map_err(|e| KeychainError::Serialization(e.to_string()))
    }

    /// Parse from the JSON payload returned by Keychain.
    #[allow(dead_code)]
    pub fn from_secret_json(raw: &str) -> Result<Self, KeychainError> {
        serde_json::from_str(raw.trim()).map_err(|e| KeychainError::Serialization(e.to_string()))
    }

    /// Resolve a runnable [`SlackCredentials`] according to `mode`.
    #[allow(dead_code)]
    pub fn to_slack_credentials(
        &self,
        mode: SlackTokenMode,
        trace_wire: bool,
    ) -> Result<SlackCredentials, KeychainError> {
        let selected = match mode {
            SlackTokenMode::User => self.user_token.as_deref(),
            SlackTokenMode::Bot => self.bot_token.as_deref(),
            SlackTokenMode::Auto => self
                .user_token
                .as_deref()
                .or(self.bot_token.as_deref()),
        };

        let api_token = selected
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                KeychainError::InvalidInput(format!(
                    "no matching Slack API token stored for mode {mode:?}"
                ))
            })?
            .to_string();

        if !self.app_token.starts_with("xapp-") {
            return Err(KeychainError::InvalidInput(format!(
                "stored app_token is invalid (`{}`)",
                redact_token(&self.app_token)
            )));
        }
        if !api_token.starts_with("xoxp-") && !api_token.starts_with("xoxb-") {
            return Err(KeychainError::InvalidInput(format!(
                "stored api_token is invalid (`{}`)",
                redact_token(&api_token)
            )));
        }

        let is_bot_token = api_token.starts_with("xoxb-");
        Ok(SlackCredentials {
            api_token,
            app_token: self.app_token.clone(),
            is_bot_token,
            trace_wire,
            base_url: "https://slack.com/api".to_string(),
        })
    }
}

impl fmt::Debug for StoredCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredCredentials")
            .field("app_token", &redact_token(&self.app_token))
            .field(
                "user_token",
                &self.user_token.as_deref().map(redact_token),
            )
            .field("bot_token", &self.bot_token.as_deref().map(redact_token))
            .finish()
    }
}

/// Format the Keychain account identifier for a Slack workspace (`"workspace:<team_id>"`).
#[allow(dead_code)]
pub fn keychain_account_name(team_id: &str) -> Result<String, KeychainError> {
    let trimmed = team_id.trim();
    if trimmed.is_empty() {
        return Err(KeychainError::InvalidInput(
            "workspace team_id cannot be empty".into(),
        ));
    }
    Ok(format!("{KEYCHAIN_ACCOUNT_PREFIX}{trimmed}"))
}

/// Pure specification of a `/usr/bin/security` CLI invocation for testability without mutating
/// the host macOS Keychain during unit tests.
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq)]
pub struct SecurityCommandSpec {
    pub program: String,
    pub args: Vec<String>,
}

impl fmt::Debug for SecurityCommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut redacted = Vec::with_capacity(self.args.len());
        let mut redact_next = false;
        for arg in &self.args {
            if redact_next {
                redacted.push("[REDACTED]".to_string());
                redact_next = false;
            } else {
                if arg == "-w" && self.args.first().map(String::as_str) == Some("add-generic-password")
                {
                    redact_next = true;
                }
                redacted.push(arg.clone());
            }
        }
        f.debug_struct("SecurityCommandSpec")
            .field("program", &self.program)
            .field("args", &redacted)
            .finish()
    }
}

/// Build the `/usr/bin/security add-generic-password -U` command specification.
#[allow(dead_code)]
pub fn build_add_keychain_command(
    service: &str,
    account: &str,
    secret_json: &str,
) -> SecurityCommandSpec {
    SecurityCommandSpec {
        program: SECURITY_BIN.to_string(),
        args: vec![
            "add-generic-password".into(),
            "-U".into(),
            "-s".into(),
            service.into(),
            "-a".into(),
            account.into(),
            "-w".into(),
            secret_json.into(),
        ],
    }
}

/// Build the `/usr/bin/security find-generic-password -w` command specification.
#[allow(dead_code)]
pub fn build_find_keychain_command(service: &str, account: &str) -> SecurityCommandSpec {
    SecurityCommandSpec {
        program: SECURITY_BIN.to_string(),
        args: vec![
            "find-generic-password".into(),
            "-s".into(),
            service.into(),
            "-a".into(),
            account.into(),
            "-w".into(),
        ],
    }
}

/// Build the `/usr/bin/security delete-generic-password` command specification.
#[allow(dead_code)]
pub fn build_delete_keychain_command(service: &str, account: &str) -> SecurityCommandSpec {
    SecurityCommandSpec {
        program: SECURITY_BIN.to_string(),
        args: vec![
            "delete-generic-password".into(),
            "-s".into(),
            service.into(),
            "-a".into(),
            account.into(),
        ],
    }
}

/// Abstract secret storage backend so [`WorkspaceStore`] can use macOS Keychain in production
/// and an in-memory backend in unit tests without touching the user's Keychain.
#[allow(dead_code)]
pub trait CredentialBackend: Send + Sync {
    fn save(&self, team_id: &str, creds: &StoredCredentials) -> Result<(), KeychainError>;
    fn load(&self, team_id: &str) -> Result<Option<StoredCredentials>, KeychainError>;
    fn delete(&self, team_id: &str) -> Result<(), KeychainError>;
}

/// Production macOS Keychain backend powered by `/usr/bin/security`.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MacOsKeychainBackend {
    pub service: String,
}

impl Default for MacOsKeychainBackend {
    fn default() -> Self {
        Self {
            service: KEYCHAIN_SERVICE.to_string(),
        }
    }
}

impl CredentialBackend for MacOsKeychainBackend {
    fn save(&self, team_id: &str, creds: &StoredCredentials) -> Result<(), KeychainError> {
        let account = keychain_account_name(team_id)?;
        let payload = creds.to_secret_json()?;
        let spec = build_add_keychain_command(&self.service, &account, &payload);
        debug!(service = %self.service, account = %account, "saving workspace credentials to macOS Keychain");

        let output = Command::new(&spec.program)
            .args(&spec.args)
            .output()
            .map_err(|e| KeychainError::KeychainCommand(format!("spawn security CLI: {e}")))?;

        if !output.status.success() {
            let code = output.status.code().unwrap_or(-1);
            return Err(KeychainError::KeychainCommand(format!(
                "add-generic-password failed with exit code {code}"
            )));
        }
        Ok(())
    }

    fn load(&self, team_id: &str) -> Result<Option<StoredCredentials>, KeychainError> {
        let account = keychain_account_name(team_id)?;
        let spec = build_find_keychain_command(&self.service, &account);
        debug!(service = %self.service, account = %account, "reading workspace credentials from macOS Keychain");

        let output = Command::new(&spec.program)
            .args(&spec.args)
            .output()
            .map_err(|e| KeychainError::KeychainCommand(format!("spawn security CLI: {e}")))?;

        if !output.status.success() {
            // macOS `security` exits with code 44 (`errSecItemNotFound`) when entry does not exist.
            let code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if code == 44 || stderr.contains("could not be found") {
                return Ok(None);
            }
            return Err(KeychainError::KeychainCommand(format!(
                "find-generic-password failed with exit code {code}"
            )));
        }

        let raw = String::from_utf8(output.stdout).map_err(|_| {
            KeychainError::Serialization("Keychain payload was not valid UTF-8".into())
        })?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        StoredCredentials::from_secret_json(trimmed).map(Some)
    }

    fn delete(&self, team_id: &str) -> Result<(), KeychainError> {
        let account = keychain_account_name(team_id)?;
        let spec = build_delete_keychain_command(&self.service, &account);
        debug!(service = %self.service, account = %account, "deleting workspace credentials from macOS Keychain");

        let output = Command::new(&spec.program)
            .args(&spec.args)
            .output()
            .map_err(|e| KeychainError::KeychainCommand(format!("spawn security CLI: {e}")))?;

        if !output.status.success() {
            let code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr);
            if code == 44 || stderr.contains("could not be found") {
                return Ok(());
            }
            return Err(KeychainError::KeychainCommand(format!(
                "delete-generic-password failed with exit code {code}"
            )));
        }
        Ok(())
    }
}

/// In-memory credential backend for deterministic testing without touching macOS Keychain.
#[allow(dead_code)]
#[derive(Default)]
pub struct MemoryKeychainBackend {
    entries: Mutex<HashMap<String, StoredCredentials>>,
}

impl MemoryKeychainBackend {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialBackend for MemoryKeychainBackend {
    fn save(&self, team_id: &str, creds: &StoredCredentials) -> Result<(), KeychainError> {
        let account = keychain_account_name(team_id)?;
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| KeychainError::KeychainCommand("memory backend lock poisoned".into()))?;
        guard.insert(account, creds.clone());
        Ok(())
    }

    fn load(&self, team_id: &str) -> Result<Option<StoredCredentials>, KeychainError> {
        let account = keychain_account_name(team_id)?;
        let guard = self
            .entries
            .lock()
            .map_err(|_| KeychainError::KeychainCommand("memory backend lock poisoned".into()))?;
        Ok(guard.get(&account).cloned())
    }

    fn delete(&self, team_id: &str) -> Result<(), KeychainError> {
        let account = keychain_account_name(team_id)?;
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| KeychainError::KeychainCommand("memory backend lock poisoned".into()))?;
        guard.remove(&account);
        Ok(())
    }
}

/// Return the default macOS Application Support path for non-secret workspace metadata:
/// `~/Library/Application Support/fast_slack/workspaces.json`.
#[allow(dead_code)]
pub fn default_workspaces_path() -> Result<PathBuf, KeychainError> {
    let home = std::env::var_os("HOME").ok_or_else(|| {
        KeychainError::Io("HOME environment variable is not set".into())
    })?;
    Ok(PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("fast_slack")
        .join("workspaces.json"))
}

/// Convenience helper: save a workspace's tokens to the macOS Keychain.
#[allow(dead_code)]
pub fn save_credentials_to_keychain(
    team_id: &str,
    creds: &StoredCredentials,
) -> Result<(), KeychainError> {
    MacOsKeychainBackend::default().save(team_id, creds)
}

/// Convenience helper: read a workspace's tokens from the macOS Keychain.
#[allow(dead_code)]
pub fn load_credentials_from_keychain(
    team_id: &str,
) -> Result<Option<StoredCredentials>, KeychainError> {
    MacOsKeychainBackend::default().load(team_id)
}

/// Convenience helper: delete a workspace's tokens from the macOS Keychain.
#[allow(dead_code)]
pub fn delete_credentials_from_keychain(team_id: &str) -> Result<(), KeychainError> {
    MacOsKeychainBackend::default().delete(team_id)
}

/// Multi-workspace metadata & credential store.
///
/// Persists strictly non-secret `Vec<WorkspaceAccount>` records in `workspaces.json` and stores
/// secret tokens (`xapp-`, `xoxp-`, `xoxb-`) exclusively in macOS Keychain.
#[allow(dead_code)]
pub struct WorkspaceStore {
    metadata_path: PathBuf,
    backend: Box<dyn CredentialBackend>,
    allow_dev_env_fallback: bool,
}

impl WorkspaceStore {
    /// Open the default production store backed by `~/Library/Application Support/fast_slack/workspaces.json`
    /// and macOS Keychain (`com.fast-slack.credentials`), with `.slack/creds.env` dev fallback enabled.
    #[allow(dead_code)]
    pub fn new() -> Result<Self, KeychainError> {
        Ok(Self {
            metadata_path: default_workspaces_path()?,
            backend: Box::new(MacOsKeychainBackend::default()),
            allow_dev_env_fallback: true,
        })
    }

    /// Construct a store with a custom metadata path and credential backend (for tests or custom config).
    #[allow(dead_code)]
    pub fn with_path_and_backend(
        metadata_path: PathBuf,
        backend: Box<dyn CredentialBackend>,
        allow_dev_env_fallback: bool,
    ) -> Self {
        Self {
            metadata_path,
            backend,
            allow_dev_env_fallback,
        }
    }

    #[allow(dead_code)]
    pub fn metadata_path(&self) -> &Path {
        &self.metadata_path
    }

    /// Load all saved non-secret workspace accounts from `workspaces.json`.
    /// Returns an empty list if the file does not yet exist.
    #[allow(dead_code)]
    pub fn load_accounts(&self) -> Result<Vec<WorkspaceAccount>, KeychainError> {
        if !self.metadata_path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(&self.metadata_path).map_err(|e| {
            KeychainError::Io(format!("read {}: {e}", self.metadata_path.display()))
        })?;
        if raw.trim().is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str::<Vec<WorkspaceAccount>>(&raw)
            .map_err(|e| KeychainError::Serialization(e.to_string()))
    }

    /// Atomically persist non-secret workspace metadata to `workspaces.json`.
    #[allow(dead_code)]
    pub fn save_accounts(&self, accounts: &[WorkspaceAccount]) -> Result<(), KeychainError> {
        if let Some(parent) = self.metadata_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                KeychainError::Io(format!("create directory {}: {e}", parent.display()))
            })?;
        }
        let json = serde_json::to_string_pretty(accounts)
            .map_err(|e| KeychainError::Serialization(e.to_string()))?;

        let tmp_path = self.metadata_path.with_extension("json.tmp");
        std::fs::write(&tmp_path, json.as_bytes()).map_err(|e| {
            KeychainError::Io(format!("write temp file {}: {e}", tmp_path.display()))
        })?;
        std::fs::rename(&tmp_path, &self.metadata_path).map_err(|e| {
            KeychainError::Io(format!(
                "rename {} -> {}: {e}",
                tmp_path.display(),
                self.metadata_path.display()
            ))
        })?;
        Ok(())
    }

    /// Insert or update a workspace account's non-secret metadata by `team_id`.
    #[allow(dead_code)]
    pub fn upsert_account(
        &self,
        account: WorkspaceAccount,
    ) -> Result<Vec<WorkspaceAccount>, KeychainError> {
        if account.team_id.trim().is_empty() {
            return Err(KeychainError::InvalidInput(
                "WorkspaceAccount.team_id cannot be empty".into(),
            ));
        }
        let mut accounts = self.load_accounts()?;
        if let Some(existing) = accounts.iter_mut().find(|a| a.team_id == account.team_id) {
            *existing = account;
        } else {
            accounts.push(account);
        }
        self.save_accounts(&accounts)?;
        Ok(accounts)
    }

    /// Save credentials into Keychain first, then upsert non-secret workspace metadata.
    #[allow(dead_code)]
    pub fn save_workspace(
        &self,
        account: WorkspaceAccount,
        creds: &StoredCredentials,
    ) -> Result<Vec<WorkspaceAccount>, KeychainError> {
        self.backend.save(&account.team_id, creds)?;
        self.upsert_account(account)
    }

    /// Remove a workspace account from `workspaces.json` and delete its secret from Keychain.
    #[allow(dead_code)]
    pub fn remove_account(&self, team_id: &str) -> Result<Vec<WorkspaceAccount>, KeychainError> {
        let mut accounts = self.load_accounts()?;
        accounts.retain(|a| a.team_id != team_id);
        self.save_accounts(&accounts)?;
        self.backend.delete(team_id)?;
        Ok(accounts)
    }

    /// Load raw [`StoredCredentials`] for `team_id` directly from the credential backend.
    #[allow(dead_code)]
    pub fn load_stored_credentials(
        &self,
        team_id: &str,
    ) -> Result<Option<StoredCredentials>, KeychainError> {
        self.backend.load(team_id)
    }

    /// Load runnable [`SlackCredentials`] for `team_id`, checking macOS Keychain first and
    /// optionally falling back to `.slack/creds.env` / environment variables in dev mode.
    #[allow(dead_code)]
    pub fn load_credentials_for(
        &self,
        team_id: &str,
        mode_override: Option<SlackTokenMode>,
        trace_wire: bool,
    ) -> Result<Option<SlackCredentials>, KeychainError> {
        let account_mode = self
            .load_accounts()?
            .into_iter()
            .find(|a| a.team_id == team_id)
            .map(|a| a.default_mode)
            .unwrap_or(SlackTokenMode::Auto);
        let effective_mode = mode_override.unwrap_or(account_mode);

        if let Some(stored) = self.backend.load(team_id)? {
            return stored
                .to_slack_credentials(effective_mode, trace_wire)
                .map(Some);
        }

        if self.allow_dev_env_fallback
            && let Ok(dev_creds) = SlackCredentials::load(effective_mode, trace_wire)
        {
            return Ok(Some(dev_creds));
        }

        Ok(None)
    }
}

fn redact_token(tok: &str) -> String {
    let prefix: String = tok.chars().take(5).collect();
    if prefix.is_empty() {
        "[REDACTED]".into()
    } else {
        format!("{prefix}...[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_temp_path(label: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        std::env::temp_dir()
            .join(format!("fast_slack_keychain_test_{pid}_{n}_{label}"))
            .join("workspaces.json")
    }

    fn sample_account(team_id: &str, name: &str, mode: SlackTokenMode) -> WorkspaceAccount {
        WorkspaceAccount {
            team_id: team_id.into(),
            team_name: name.into(),
            domain: format!("{}.slack.com", name.to_lowercase().replace(' ', "-")),
            default_mode: mode,
            user_id: Some("U0123".into()),
            accent_hex: 0x4A154B,
        }
    }

    #[test]
    fn stored_credentials_validates_serializes_and_redacts_debug() {
        let creds = StoredCredentials::new(
            "xapp-1-A0123-super-secret-app",
            Some("xoxp-111-super-secret-user".into()),
            Some("xoxb-222-super-secret-bot".into()),
        )
        .expect("valid credentials");

        let json = creds.to_secret_json().expect("serialize");
        let parsed = StoredCredentials::from_secret_json(&json).expect("deserialize");
        assert_eq!(parsed, creds);

        // Debug must never reveal raw tokens
        let dbg = format!("{creds:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("super-secret-app"));
        assert!(!dbg.contains("super-secret-user"));
        assert!(!dbg.contains("super-secret-bot"));

        // Mode selection
        let auto = creds
            .to_slack_credentials(SlackTokenMode::Auto, false)
            .expect("auto mode");
        assert_eq!(auto.api_token, "xoxp-111-super-secret-user");
        assert!(!auto.is_bot_token);

        let bot = creds
            .to_slack_credentials(SlackTokenMode::Bot, true)
            .expect("bot mode");
        assert_eq!(bot.api_token, "xoxb-222-super-secret-bot");
        assert!(bot.is_bot_token);
        assert!(bot.trace_wire);

        // Reject invalid token prefixes
        assert!(StoredCredentials::new("not-xapp", Some("xoxp-1".into()), None).is_err());
        assert!(StoredCredentials::new("xapp-1", Some("xoxc-1".into()), None).is_err());
        assert!(StoredCredentials::new("xapp-1", None, None).is_err());
    }

    #[test]
    fn keychain_command_builders_use_expected_service_account_and_redacted_debug() {
        let account = keychain_account_name("T012345").expect("account name");
        assert_eq!(account, "workspace:T012345");
        assert!(keychain_account_name("   ").is_err());

        let add = build_add_keychain_command(
            KEYCHAIN_SERVICE,
            &account,
            r#"{"app_token":"xapp-secret-123"}"#,
        );
        assert_eq!(add.program, "/usr/bin/security");
        assert_eq!(
            add.args,
            vec![
                "add-generic-password",
                "-U",
                "-s",
                "com.fast-slack.credentials",
                "-a",
                "workspace:T012345",
                "-w",
                r#"{"app_token":"xapp-secret-123"}"#,
            ]
        );
        let add_dbg = format!("{add:?}");
        assert!(!add_dbg.contains("xapp-secret-123"));
        assert!(add_dbg.contains("[REDACTED]"));

        let find = build_find_keychain_command(KEYCHAIN_SERVICE, &account);
        assert_eq!(
            find.args,
            vec![
                "find-generic-password",
                "-s",
                "com.fast-slack.credentials",
                "-a",
                "workspace:T012345",
                "-w",
            ]
        );

        let del = build_delete_keychain_command(KEYCHAIN_SERVICE, &account);
        assert_eq!(
            del.args,
            vec![
                "delete-generic-password",
                "-s",
                "com.fast-slack.credentials",
                "-a",
                "workspace:T012345",
            ]
        );
    }

    #[test]
    fn workspace_store_crud_persists_only_non_secret_metadata() {
        let path = unique_temp_path("crud");
        let dir = path.parent().expect("parent").to_path_buf();
        let store = WorkspaceStore::with_path_and_backend(
            path.clone(),
            Box::new(MemoryKeychainBackend::new()),
            false,
        );

        // Starts empty when file does not exist
        assert!(store.load_accounts().expect("initial load").is_empty());

        let acct1 = sample_account("T01", "Rust Testing", SlackTokenMode::User);
        let creds1 = StoredCredentials::new(
            "xapp-1-secret-ws1",
            Some("xoxp-secret-user-ws1".into()),
            Some("xoxb-secret-bot-ws1".into()),
        )
        .expect("creds1");

        let list = store
            .save_workspace(acct1.clone(), &creds1)
            .expect("save ws1");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].team_id, "T01");

        // Verify raw workspaces.json contains NO tokens
        let disk_json = std::fs::read_to_string(&path).expect("read workspaces.json");
        assert!(disk_json.contains("Rust Testing"));
        assert!(!disk_json.contains("xapp-1-secret-ws1"));
        assert!(!disk_json.contains("xoxp-secret-user-ws1"));
        assert!(!disk_json.contains("xoxb-secret-bot-ws1"));

        // Upsert second workspace and update first
        let acct2 = sample_account("T02", "Second Team", SlackTokenMode::Bot);
        let creds2 = StoredCredentials::new(
            "xapp-1-secret-ws2",
            None,
            Some("xoxb-secret-bot-ws2".into()),
        )
        .expect("creds2");
        store
            .save_workspace(acct2, &creds2)
            .expect("save ws2");

        let mut acct1_renamed = acct1;
        acct1_renamed.team_name = "Rust Labs Renamed".into();
        let updated = store.upsert_account(acct1_renamed).expect("upsert rename");
        assert_eq!(updated.len(), 2);
        assert_eq!(updated[0].team_name, "Rust Labs Renamed");

        // Load credentials respects account default_mode & override
        let loaded_ws1 = store
            .load_credentials_for("T01", None, false)
            .expect("load ws1")
            .expect("some ws1");
        assert_eq!(loaded_ws1.api_token, "xoxp-secret-user-ws1");
        assert!(!loaded_ws1.is_bot_token);

        let loaded_ws1_bot = store
            .load_credentials_for("T01", Some(SlackTokenMode::Bot), true)
            .expect("load ws1 bot")
            .expect("some ws1 bot");
        assert_eq!(loaded_ws1_bot.api_token, "xoxb-secret-bot-ws1");
        assert!(loaded_ws1_bot.is_bot_token);
        assert!(loaded_ws1_bot.trace_wire);

        let loaded_ws2 = store
            .load_credentials_for("T02", None, false)
            .expect("load ws2")
            .expect("some ws2");
        assert_eq!(loaded_ws2.api_token, "xoxb-secret-bot-ws2");
        assert!(loaded_ws2.is_bot_token);

        // Remove workspace removes both metadata and Keychain entry
        let remaining = store.remove_account("T01").expect("remove T01");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].team_id, "T02");
        assert!(
            store
                .load_credentials_for("T01", None, false)
                .expect("load removed")
                .is_none()
        );

        let _ = std::fs::remove_dir_all(dir);
    }
}
