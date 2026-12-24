use crate::auth::SlackCredentials;
use crate::client::SlackApiClient;
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fmt;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tracing::{debug, info, warn};
use url::Url;

pub const SLACK_AUTHORIZE_URL: &str = "https://slack.com/oauth/v2/authorize";
pub const SLACK_OAUTH_ACCESS_URL: &str = "https://slack.com/api/oauth.v2.access";
const OAUTH_USER_AGENT: &str = "fast-slack-rust/0.1.0";
const MAX_CALLBACK_HTTP_BYTES: usize = 8192;

/// Default Bot scopes matching `docs/slack-app-manifest.yaml`.
#[allow(dead_code)]
pub const DEFAULT_BOT_SCOPES: &[&str] = &[
    "channels:history",
    "channels:join",
    "channels:manage",
    "channels:read",
    "chat:write",
    "emoji:read",
    "files:read",
    "files:write",
    "groups:history",
    "groups:read",
    "groups:write",
    "im:history",
    "im:read",
    "im:write",
    "mpim:history",
    "mpim:read",
    "pins:read",
    "pins:write",
    "reactions:read",
    "reactions:write",
    "users:read",
];

/// Default User scopes matching `docs/slack-app-manifest.yaml`.
#[allow(dead_code)]
pub const DEFAULT_USER_SCOPES: &[&str] = &[
    "channels:history",
    "channels:read",
    "channels:write",
    "chat:write",
    "emoji:read",
    "files:read",
    "files:write",
    "groups:history",
    "groups:read",
    "groups:write",
    "im:history",
    "im:read",
    "im:write",
    "mpim:history",
    "mpim:read",
    "pins:read",
    "pins:write",
    "reactions:read",
    "reactions:write",
    "search:read",
    "users:read",
    "users.profile:write",
];

/// Configuration for Slack OAuth v2 loopback authorization flow.
#[allow(dead_code)]
#[derive(Clone)]
pub struct OAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    /// Optional App-Level Socket Mode token (`xapp-...`) paired with this workspace install.
    pub app_token: Option<String>,
    /// Bot token scopes requested via `scope=...`.
    pub bot_scopes: Vec<String>,
    /// User token scopes requested via `user_scope=...`.
    pub user_scopes: Vec<String>,
    /// Slack authorize endpoint URL (defaults to [`SLACK_AUTHORIZE_URL`]).
    pub authorize_url: String,
    /// Slack token exchange endpoint URL (defaults to [`SLACK_OAUTH_ACCESS_URL`]).
    pub token_url: String,
    /// Maximum duration to wait for the browser callback before timing out.
    pub timeout: Duration,
    /// Whether `run_loopback_oauth` should open the system browser automatically.
    pub open_browser: bool,
}

impl OAuthConfig {
    #[allow(dead_code)]
    pub fn new(client_id: impl Into<String>, client_secret: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            app_token: None,
            bot_scopes: DEFAULT_BOT_SCOPES.iter().map(|s| (*s).to_string()).collect(),
            user_scopes: DEFAULT_USER_SCOPES.iter().map(|s| (*s).to_string()).collect(),
            authorize_url: SLACK_AUTHORIZE_URL.to_string(),
            token_url: SLACK_OAUTH_ACCESS_URL.to_string(),
            timeout: Duration::from_secs(300),
            open_browser: true,
        }
    }

    #[allow(dead_code)]
    pub fn with_app_token(mut self, app_token: impl Into<String>) -> Self {
        let trimmed = app_token.into().trim().to_string();
        self.app_token = (!trimmed.is_empty()).then_some(trimmed);
        self
    }
}

impl fmt::Debug for OAuthConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthConfig")
            .field("client_id", &self.client_id)
            .field("client_secret", &redact_secret(&self.client_secret))
            .field(
                "app_token",
                &self.app_token.as_deref().map(redact_secret),
            )
            .field("bot_scopes_count", &self.bot_scopes.len())
            .field("user_scopes_count", &self.user_scopes.len())
            .field("authorize_url", &self.authorize_url)
            .field("token_url", &self.token_url)
            .field("timeout", &self.timeout)
            .field("open_browser", &self.open_browser)
            .finish()
    }
}

/// Tokens and workspace identity returned by Slack's `oauth.v2.access` exchange.
#[allow(dead_code)]
#[derive(Clone)]
pub struct OAuthResult {
    pub team_id: String,
    pub team_name: String,
    pub enterprise_id: Option<String>,
    pub app_id: Option<String>,
    pub bot_user_id: Option<String>,
    pub bot_token: Option<String>,
    pub user_id: Option<String>,
    pub user_token: Option<String>,
    pub app_token: Option<String>,
    pub bot_scope: Option<String>,
    pub user_scope: Option<String>,
}

impl OAuthResult {
    /// Preferred Web API token `(token, is_bot)`, preferring user token (`xoxp-`) over bot (`xoxb-`).
    #[allow(dead_code)]
    pub fn preferred_api_token(&self) -> Option<(&str, bool)> {
        if let Some(tok) = self.user_token.as_deref().filter(|s| !s.is_empty()) {
            Some((tok, false))
        } else {
            self.bot_token
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|tok| (tok, true))
        }
    }
}

impl fmt::Debug for OAuthResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthResult")
            .field("team_id", &self.team_id)
            .field("team_name", &self.team_name)
            .field("enterprise_id", &self.enterprise_id)
            .field("app_id", &self.app_id)
            .field("bot_user_id", &self.bot_user_id)
            .field("bot_token", &self.bot_token.as_deref().map(redact_secret))
            .field("user_id", &self.user_id)
            .field("user_token", &self.user_token.as_deref().map(redact_secret))
            .field("app_token", &self.app_token.as_deref().map(redact_secret))
            .field("bot_scope", &self.bot_scope)
            .field("user_scope", &self.user_scope)
            .finish()
    }
}

/// PKCE S256 verifier and derived challenge (RFC 7636).
#[allow(dead_code)]
#[derive(Clone)]
pub struct PkceChallenge {
    pub verifier: String,
    pub challenge: String,
    pub method: &'static str,
}

impl fmt::Debug for PkceChallenge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PkceChallenge")
            .field("verifier", &"[REDACTED]")
            .field("challenge", &self.challenge)
            .field("method", &self.method)
            .finish()
    }
}

/// Verified non-secret workspace and user identity returned by [`verify_credentials`].
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub team_id: String,
    pub team_name: String,
    pub domain: String,
    pub user_id: String,
    pub user_name: String,
    pub bot_id: Option<String>,
    pub is_bot: bool,
    pub socket_mode_ok: bool,
}

/// Parsed query parameters from the loopback `/callback` HTTP request.
#[allow(dead_code)]
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

impl fmt::Debug for CallbackQuery {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CallbackQuery")
            .field("code", &self.code.as_deref().map(|_| "[REDACTED]"))
            .field("state", &self.state.as_deref().map(|_| "[REDACTED]"))
            .field("error", &self.error)
            .field("error_description", &self.error_description)
            .finish()
    }
}

/// Outcome of inspecting a single HTTP request arriving at the loopback listener.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackRequest {
    /// Request targeted `/callback` with parsed query parameters.
    Callback(CallbackQuery),
    /// Non-callback browser request (e.g. `/favicon.ico`) that should be answered 404 and ignored.
    Ignore { path: String },
}

#[derive(Deserialize)]
struct OAuthAccessResponse {
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    bot_user_id: Option<String>,
    #[serde(default)]
    team: Option<OAuthTeam>,
    #[serde(default)]
    enterprise: Option<OAuthEnterprise>,
    #[serde(default)]
    authed_user: Option<OAuthAuthedUser>,
}

#[derive(Deserialize)]
struct OAuthTeam {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct OAuthEnterprise {
    #[serde(default)]
    id: String,
}

#[derive(Deserialize)]
struct OAuthAuthedUser {
    #[serde(default)]
    id: String,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    access_token: Option<String>,
}

/// Generate a cryptographically random URL-safe base64 token from the OS CSPRNG.
#[allow(dead_code)]
pub fn generate_random_token(num_bytes: usize) -> Result<String> {
    if num_bytes == 0 {
        bail!("random token length must be greater than zero");
    }
    let mut bytes = vec![0u8; num_bytes];
    fill_os_random(&mut bytes)?;
    Ok(URL_SAFE_NO_PAD.encode(&bytes))
}

/// Compute an RFC 7636 PKCE S256 challenge from an existing verifier string.
#[allow(dead_code)]
pub fn pkce_challenge_from_verifier(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Generate a fresh PKCE S256 verifier (32 random bytes -> 43 base64url chars) and challenge.
#[allow(dead_code)]
pub fn generate_pkce() -> Result<PkceChallenge> {
    let verifier = generate_random_token(32)?;
    let challenge = pkce_challenge_from_verifier(&verifier);
    Ok(PkceChallenge {
        verifier,
        challenge,
        method: "S256",
    })
}

/// Build Slack's OAuth v2 authorize URL with CSRF `state` and optional PKCE S256 challenge.
#[allow(dead_code)]
pub fn build_authorize_url(
    config: &OAuthConfig,
    redirect_uri: &str,
    state: &str,
    pkce_challenge: Option<&str>,
) -> Result<String> {
    if config.client_id.trim().is_empty() {
        bail!("OAuth client_id cannot be empty");
    }
    if redirect_uri.trim().is_empty() {
        bail!("OAuth redirect_uri cannot be empty");
    }
    if state.trim().is_empty() {
        bail!("OAuth CSRF state cannot be empty");
    }

    let mut url = Url::parse(&config.authorize_url)
        .with_context(|| format!("invalid authorize_url: {}", config.authorize_url))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("client_id", config.client_id.trim());
        pairs.append_pair("redirect_uri", redirect_uri);
        pairs.append_pair("state", state);

        if !config.bot_scopes.is_empty() {
            pairs.append_pair("scope", &config.bot_scopes.join(","));
        }
        if !config.user_scopes.is_empty() {
            pairs.append_pair("user_scope", &config.user_scopes.join(","));
        }
        if let Some(challenge) = pkce_challenge.filter(|c| !c.is_empty()) {
            pairs.append_pair("code_challenge", challenge);
            pairs.append_pair("code_challenge_method", "S256");
        }
    }
    Ok(url.to_string())
}

/// Parse an incoming raw HTTP/1.1 request received on the local loopback server.
#[allow(dead_code)]
pub fn parse_callback_request(raw_http: &str) -> Result<CallbackRequest> {
    let request_line = raw_http
        .lines()
        .next()
        .ok_or_else(|| anyhow!("empty HTTP callback request"))?
        .trim();

    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| anyhow!("missing HTTP method in callback request"))?;
    let target = parts
        .next()
        .ok_or_else(|| anyhow!("missing request target in callback request"))?;

    if !method.eq_ignore_ascii_case("GET") {
        bail!("unsupported HTTP method on OAuth callback: {method}");
    }

    let parsed = Url::parse(&format!("http://127.0.0.1{target}"))
        .with_context(|| format!("parse callback request target `{target}`"))?;

    if parsed.path() != "/callback" {
        return Ok(CallbackRequest::Ignore {
            path: parsed.path().to_string(),
        });
    }

    let mut query = CallbackQuery::default();
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" if !v.is_empty() => query.code = Some(v.into_owned()),
            "state" if !v.is_empty() => query.state = Some(v.into_owned()),
            "error" if !v.is_empty() => query.error = Some(v.into_owned()),
            "error_description" if !v.is_empty() => query.error_description = Some(v.into_owned()),
            _ => {}
        }
    }

    Ok(CallbackRequest::Callback(query))
}

/// Validate the CSRF `state` token and extract the authorization `code` from a callback query.
#[allow(dead_code)]
pub fn validate_callback_state(expected_state: &str, query: &CallbackQuery) -> Result<String> {
    if let Some(err) = &query.error {
        if let Some(desc) = &query.error_description {
            bail!("Slack OAuth error ({err}): {desc}");
        }
        bail!("Slack OAuth error: {err}");
    }

    let received_state = query
        .state
        .as_deref()
        .ok_or_else(|| anyhow!("missing CSRF state in OAuth callback"))?;

    if !constant_time_eq(expected_state.as_bytes(), received_state.as_bytes()) {
        bail!("OAuth CSRF state mismatch — aborting sign-in");
    }

    let code = query
        .code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("missing authorization code in OAuth callback"))?;

    Ok(code.to_string())
}

/// Exchange a Slack OAuth v2 authorization `code` via `POST /api/oauth.v2.access`.
#[allow(dead_code)]
pub async fn exchange_oauth_code(
    http: &Client,
    config: &OAuthConfig,
    code: &str,
    redirect_uri: &str,
    code_verifier: Option<&str>,
) -> Result<OAuthResult> {
    let body = {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", config.client_id.trim());
        form.append_pair("client_secret", config.client_secret.trim());
        form.append_pair("code", code);
        form.append_pair("redirect_uri", redirect_uri);
        if let Some(verifier) = code_verifier.filter(|v| !v.is_empty()) {
            form.append_pair("code_verifier", verifier);
        }
        form.finish()
    };

    let resp = http
        .post(&config.token_url)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .context("POST oauth.v2.access")?;

    let status = resp.status();
    let raw = resp
        .text()
        .await
        .context("read oauth.v2.access response body")?;

    if !status.is_success() {
        bail!("oauth.v2.access returned HTTP {status}");
    }

    let parsed: OAuthAccessResponse =
        serde_json::from_str(&raw).context("decode oauth.v2.access JSON response")?;

    if !parsed.ok {
        bail!(
            "oauth.v2.access failed: {}",
            parsed.error.as_deref().unwrap_or("unknown_error")
        );
    }

    let team = parsed
        .team
        .ok_or_else(|| anyhow!("oauth.v2.access response missing team object"))?;
    let authed_user = parsed.authed_user;

    Ok(OAuthResult {
        team_id: team.id,
        team_name: team.name,
        enterprise_id: parsed.enterprise.map(|e| e.id).filter(|s| !s.is_empty()),
        app_id: parsed.app_id.filter(|s| !s.is_empty()),
        bot_user_id: parsed.bot_user_id.filter(|s| !s.is_empty()),
        bot_token: parsed.access_token.filter(|s| !s.is_empty()),
        user_id: authed_user
            .as_ref()
            .map(|u| u.id.clone())
            .filter(|s| !s.is_empty()),
        user_token: authed_user
            .as_ref()
            .and_then(|u| u.access_token.clone())
            .filter(|s| !s.is_empty()),
        app_token: config.app_token.clone(),
        bot_scope: parsed.scope.filter(|s| !s.is_empty()),
        user_scope: authed_user.and_then(|u| u.scope).filter(|s| !s.is_empty()),
    })
}

/// Run the full Slack OAuth v2 loopback flow on an ephemeral `127.0.0.1:0` listener.
///
/// Opens the system browser (when `config.open_browser` is true), validates CSRF `state`,
/// sends PKCE S256 verifier on exchange, and serves a clean confirmation HTML page.
#[allow(dead_code)]
pub async fn run_loopback_oauth(config: &OAuthConfig) -> Result<OAuthResult> {
    let should_open = config.open_browser;
    run_loopback_oauth_with_opener(config, move |url| {
        if should_open {
            open_system_browser(url)?;
        }
        Ok(())
    })
    .await
}

/// Variant of [`run_loopback_oauth`] accepting a custom callback to open or handle the authorize URL.
#[allow(dead_code)]
pub async fn run_loopback_oauth_with_opener<F>(
    config: &OAuthConfig,
    on_authorize_url: F,
) -> Result<OAuthResult>
where
    F: FnOnce(&str) -> Result<()>,
{
    if config.client_id.trim().is_empty() || config.client_secret.trim().is_empty() {
        bail!("OAuth client_id and client_secret are required");
    }
    if let Some(app_tok) = config.app_token.as_deref()
        && !app_tok.starts_with("xapp-")
    {
        bail!(
            "App-Level Token must start with `xapp-` (got `{}`)",
            redact_secret(app_tok)
        );
    }

    // Bind strictly to IPv4 loopback on an OS-assigned ephemeral port.
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind OAuth loopback listener on 127.0.0.1:0")?;
    let local_addr = listener.local_addr().context("read loopback local_addr")?;
    let redirect_uri = format!("http://127.0.0.1:{}/callback", local_addr.port());

    let state = generate_random_token(32)?;
    let pkce = generate_pkce()?;
    let authorize_url =
        build_authorize_url(config, &redirect_uri, &state, Some(&pkce.challenge))?;

    info!(
        port = local_addr.port(),
        "OAuth loopback listener ready on 127.0.0.1"
    );
    on_authorize_url(&authorize_url)?;

    let http = Client::builder()
        .user_agent(OAUTH_USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .context("build OAuth reqwest client")?;

    let deadline = tokio::time::timeout(config.timeout, async {
        loop {
            let (mut stream, peer) = listener
                .accept()
                .await
                .context("accept OAuth loopback connection")?;
            debug!(%peer, "accepted OAuth loopback connection");

            let raw_http = match read_http_request(&mut stream).await {
                Ok(raw) => raw,
                Err(err) => {
                    warn!(error = %err, "failed to read OAuth loopback HTTP request");
                    let _ = write_http_response(
                        &mut stream,
                        &error_html_response("Malformed HTTP request received."),
                    )
                    .await;
                    continue;
                }
            };

            let req = match parse_callback_request(&raw_http) {
                Ok(r) => r,
                Err(err) => {
                    let _ = write_http_response(
                        &mut stream,
                        &error_html_response("Invalid OAuth callback request."),
                    )
                    .await;
                    return Err(err);
                }
            };

            match req {
                CallbackRequest::Ignore { path } => {
                    debug!(%path, "ignoring non-callback browser request");
                    let _ = write_http_response(&mut stream, &not_found_response()).await;
                    continue;
                }
                CallbackRequest::Callback(query) => {
                    let code = match validate_callback_state(&state, &query) {
                        Ok(c) => c,
                        Err(err) => {
                            let _ = write_http_response(
                                &mut stream,
                                &error_html_response(&err.to_string()),
                            )
                            .await;
                            return Err(err);
                        }
                    };

                    match exchange_oauth_code(
                        &http,
                        config,
                        &code,
                        &redirect_uri,
                        Some(&pkce.verifier),
                    )
                    .await
                    {
                        Ok(result) => {
                            let _ = write_http_response(&mut stream, &success_html_response())
                                .await;
                            return Ok(result);
                        }
                        Err(err) => {
                            let _ = write_http_response(
                                &mut stream,
                                &error_html_response("Slack token exchange failed. Check your Client ID and Client Secret."),
                            )
                            .await;
                            return Err(err);
                        }
                    }
                }
            }
        }
    })
    .await;

    match deadline {
        Ok(res) => res,
        Err(_) => bail!(
            "timed out after {}s waiting for Slack OAuth callback",
            config.timeout.as_secs()
        ),
    }
}

/// Verify an App-Level token (`xapp-`) and Web API token (`xoxp-` / `xoxb-`) against Slack's
/// `auth.test` and `apps.connections.open` endpoints before saving credentials.
#[allow(dead_code)]
pub async fn verify_credentials(
    app_token: &str,
    api_token: &str,
    is_bot: bool,
) -> Result<VerifiedIdentity> {
    verify_credentials_with_base_url(app_token, api_token, is_bot, "https://slack.com/api").await
}

/// Testable variant of [`verify_credentials`] allowing a custom Slack API base URL.
#[allow(dead_code)]
pub async fn verify_credentials_with_base_url(
    app_token: &str,
    api_token: &str,
    is_bot: bool,
    base_url: &str,
) -> Result<VerifiedIdentity> {
    let app_token = app_token.trim();
    let api_token = api_token.trim();

    if !app_token.starts_with("xapp-") {
        bail!(
            "App-Level Token must start with `xapp-` (got `{}`)",
            redact_secret(app_token)
        );
    }
    if !api_token.starts_with("xoxp-") && !api_token.starts_with("xoxb-") {
        bail!(
            "API Token must start with `xoxp-` or `xoxb-` (got `{}`)",
            redact_secret(api_token)
        );
    }
    if is_bot && !api_token.starts_with("xoxb-") {
        bail!(
            "Expected a Bot token (`xoxb-`) when is_bot=true (got `{}`)",
            redact_secret(api_token)
        );
    }

    let creds = SlackCredentials {
        api_token: api_token.to_string(),
        app_token: app_token.to_string(),
        is_bot_token: is_bot || api_token.starts_with("xoxb-"),
        trace_wire: false,
        base_url: base_url.to_string(),
    };
    let client = SlackApiClient::new(creds)?;

    let auth = client
        .auth_test()
        .await
        .context("Slack auth.test verification failed")?;

    let _wss_url = client
        .apps_connections_open()
        .await
        .context("Slack apps.connections.open (Socket Mode) verification failed")?;

    let domain = auth
        .url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_string();

    Ok(VerifiedIdentity {
        team_id: auth.team_id,
        team_name: auth.team,
        domain,
        user_id: auth.user_id,
        user_name: auth.user,
        bot_id: auth.bot_id,
        is_bot: is_bot || api_token.starts_with("xoxb-"),
        socket_mode_ok: true,
    })
}

/// Launch the system browser for an authorization URL without blocking.
#[allow(dead_code)]
pub fn open_system_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("/usr/bin/open");
        c.arg(url);
        c
    };

    #[cfg(not(target_os = "macos"))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };

    cmd.spawn()
        .context("failed to launch system browser for Slack OAuth")?;
    Ok(())
}

/// Build the clean HTTP 200 HTML confirmation page served on `/callback` after sign-in.
pub fn success_html_response() -> Vec<u8> {
    let body = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Signed in to Rust Slack</title>
<style>
  body { margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background: #1A1D21; color: #D1D2D3; display: flex; align-items: center; justify-content: center; min-height: 100vh; }
  .card { background: #222529; border: 1px solid #383A3F; border-radius: 12px; padding: 32px 36px; max-width: 420px; text-align: center; box-shadow: 0 12px 32px rgba(0,0,0,0.45); }
  .badge { width: 48px; height: 48px; border-radius: 12px; background: #007A5A; color: #fff; font-size: 24px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; margin-bottom: 16px; }
  h1 { margin: 0 0 8px; font-size: 20px; color: #FFFFFF; }
  p { margin: 0; font-size: 14px; line-height: 1.5; color: #ABABAD; }
</style>
</head>
<body>
  <div class="card">
    <div class="badge">&#10003;</div>
    <h1>Signed in to Rust Slack</h1>
    <p>Signed in to Rust Slack &mdash; you may close this tab and return to the app.</p>
  </div>
</body>
</html>"#;

    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes()
}

/// Build an HTTP 400 HTML error page served on `/callback` when OAuth validation fails.
pub fn error_html_response(reason: &str) -> Vec<u8> {
    let escaped = escape_html(reason);
    let body = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>Rust Slack Sign-In Failed</title>
<style>
  body {{ margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif; background: #1A1D21; color: #D1D2D3; display: flex; align-items: center; justify-content: center; min-height: 100vh; }}
  .card {{ background: #222529; border: 1px solid #CD2553; border-radius: 12px; padding: 32px 36px; max-width: 440px; text-align: center; }}
  h1 {{ margin: 0 0 8px; font-size: 20px; color: #FFFFFF; }}
  p {{ margin: 0; font-size: 14px; line-height: 1.5; color: #ABABAD; }}
</style>
</head>
<body>
  <div class="card">
    <h1>Sign-in could not be completed</h1>
    <p>{escaped}</p>
  </div>
</body>
</html>"#
    );

    format!(
        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes()
}

fn not_found_response() -> Vec<u8> {
    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

async fn read_http_request(stream: &mut TcpStream) -> Result<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            stream.readable().await.context("wait for socket readable")?;
            match stream.try_read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    let take = n.min(MAX_CALLBACK_HTTP_BYTES.saturating_sub(buf.len()));
                    buf.extend_from_slice(&chunk[..take]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n")
                        || buf.len() >= MAX_CALLBACK_HTTP_BYTES
                    {
                        break;
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(e).context("read loopback HTTP request"),
            }
        }
        Ok::<(), anyhow::Error>(())
    })
    .await
    .context("timed out reading OAuth callback HTTP request")??;

    String::from_utf8(buf).context("OAuth callback request was not valid UTF-8")
}

async fn write_http_response(stream: &mut TcpStream, bytes: &[u8]) -> Result<()> {
    let mut written = 0;
    while written < bytes.len() {
        stream.writable().await.context("wait for socket writable")?;
        match stream.try_write(&bytes[written..]) {
            Ok(0) => break,
            Ok(n) => written += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(e) => return Err(e).context("write loopback HTTP response"),
        }
    }
    Ok(())
}

fn fill_os_random(buf: &mut [u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::fs::File;
        use std::io::Read;
        let mut f = File::open("/dev/urandom").context("open /dev/urandom")?;
        f.read_exact(buf).context("read random bytes from /dev/urandom")?;
        Ok(())
    }

    #[cfg(not(unix))]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let mut offset = 0;
        while offset < buf.len() {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let mut hasher = Sha256::new();
            hasher.update(now.to_le_bytes());
            hasher.update(seq.to_le_bytes());
            hasher.update(pid.to_le_bytes());
            let digest = hasher.finalize();
            let take = (buf.len() - offset).min(digest.len());
            buf[offset..offset + take].copy_from_slice(&digest[..take]);
            offset += take;
        }
        Ok(())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn redact_secret(secret: &str) -> String {
    let prefix: String = secret.chars().take(5).collect();
    if prefix.is_empty() {
        "[REDACTED]".into()
    } else {
        format!("{prefix}...[REDACTED]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_authorize_url_with_state_scopes_and_pkce() {
        let mut cfg = OAuthConfig::new("12345.67890", "super-secret-client");
        cfg.bot_scopes = vec!["channels:read".into(), "chat:write".into()];
        cfg.user_scopes = vec!["search:read".into(), "users:read".into()];

        let url_str = build_authorize_url(
            &cfg,
            "http://127.0.0.1:42069/callback",
            "csrf-state-xyz",
            Some("pkce-challenge-abc"),
        )
        .expect("build authorize URL");

        let parsed = Url::parse(&url_str).expect("valid URL");
        assert_eq!(parsed.scheme(), "https");
        assert_eq!(parsed.host_str(), Some("slack.com"));
        assert_eq!(parsed.path(), "/oauth/v2/authorize");

        let params: std::collections::HashMap<String, String> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(params.get("client_id").map(String::as_str), Some("12345.67890"));
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:42069/callback")
        );
        assert_eq!(params.get("state").map(String::as_str), Some("csrf-state-xyz"));
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some("channels:read,chat:write")
        );
        assert_eq!(
            params.get("user_scope").map(String::as_str),
            Some("search:read,users:read")
        );
        assert_eq!(
            params.get("code_challenge").map(String::as_str),
            Some("pkce-challenge-abc")
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
    }

    #[test]
    fn pkce_s256_matches_rfc7636_vector() {
        // RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_challenge_from_verifier(verifier), expected);

        let generated = generate_pkce().expect("generate pkce");
        assert_eq!(generated.method, "S256");
        assert!(generated.verifier.len() >= 43);
        assert_eq!(
            pkce_challenge_from_verifier(&generated.verifier),
            generated.challenge
        );
    }

    #[test]
    fn parses_callback_requests_and_validates_csrf_state() {
        let raw_ok = "GET /callback?code=temp-code-123&state=expected-state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        let req = parse_callback_request(raw_ok).expect("parse callback");
        let CallbackRequest::Callback(query) = req else {
            panic!("expected Callback");
        };
        let code = validate_callback_state("expected-state", &query).expect("valid state");
        assert_eq!(code, "temp-code-123");

        // Mismatched CSRF state must be rejected
        assert!(validate_callback_state("different-state", &query).is_err());

        // Missing state must be rejected
        let missing_state = CallbackQuery {
            code: Some("abc".into()),
            state: None,
            error: None,
            error_description: None,
        };
        assert!(validate_callback_state("expected-state", &missing_state).is_err());

        // User denied authorization error
        let denied = "GET /callback?error=access_denied&error_description=User+cancelled&state=expected-state HTTP/1.1\r\n\r\n";
        let CallbackRequest::Callback(denied_q) =
            parse_callback_request(denied).expect("parse denied")
        else {
            panic!("expected Callback");
        };
        let err = validate_callback_state("expected-state", &denied_q).unwrap_err();
        assert!(err.to_string().contains("access_denied"));

        // Favicon should be cleanly ignored
        let fav = "GET /favicon.ico HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
        assert_eq!(
            parse_callback_request(fav).expect("parse favicon"),
            CallbackRequest::Ignore {
                path: "/favicon.ico".into()
            }
        );
    }

    #[test]
    fn redacts_all_secrets_in_debug_output() {
        let cfg = OAuthConfig::new("cid-public", "very-secret-client-secret-999")
            .with_app_token("xapp-1-A0123-super-secret-app-token");
        let cfg_dbg = format!("{cfg:?}");
        assert!(cfg_dbg.contains("cid-public"));
        assert!(cfg_dbg.contains("[REDACTED]"));
        assert!(!cfg_dbg.contains("very-secret-client-secret-999"));
        assert!(!cfg_dbg.contains("super-secret-app-token"));

        let res = OAuthResult {
            team_id: "T0123".into(),
            team_name: "Rust Labs".into(),
            enterprise_id: None,
            app_id: Some("A0123".into()),
            bot_user_id: Some("U_BOT".into()),
            bot_token: Some("xoxb-secret-bot-token-777".into()),
            user_id: Some("U_USER".into()),
            user_token: Some("xoxp-secret-user-token-888".into()),
            app_token: Some("xapp-secret-app-token-999".into()),
            bot_scope: Some("channels:read".into()),
            user_scope: Some("search:read".into()),
        };
        let res_dbg = format!("{res:?}");
        assert!(res_dbg.contains("T0123"));
        assert!(res_dbg.contains("[REDACTED]"));
        assert!(!res_dbg.contains("secret-bot-token-777"));
        assert!(!res_dbg.contains("secret-user-token-888"));
        assert!(!res_dbg.contains("secret-app-token-999"));
        assert_eq!(
            res.preferred_api_token(),
            Some(("xoxp-secret-user-token-888", false))
        );

        let pkce = generate_pkce().expect("pkce");
        let pkce_dbg = format!("{pkce:?}");
        assert!(!pkce_dbg.contains(&pkce.verifier));
        assert!(pkce_dbg.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn loopback_oauth_exchanges_code_and_serves_confirmation_page() {
        // Spawn a mock Slack `oauth.v2.access` HTTP server on 127.0.0.1:0
        let mock_slack = TcpListener::bind("127.0.0.1:0").await.expect("bind mock slack");
        let mock_addr = mock_slack.local_addr().expect("mock addr");

        let mock_task = tokio::spawn(async move {
            let (mut sock, _) = mock_slack.accept().await.expect("accept token exchange");
            let req = read_http_request(&mut sock).await.expect("read exchange req");
            assert!(req.starts_with("POST /api/oauth.v2.access HTTP/1.1"));

            let json_body = r#"{
                "ok": true,
                "app_id": "A999",
                "access_token": "xoxb-mock-bot-token",
                "scope": "channels:read",
                "bot_user_id": "UBOT1",
                "team": { "id": "T999", "name": "Mock Workspace" },
                "authed_user": {
                    "id": "UUSER1",
                    "scope": "search:read",
                    "access_token": "xoxp-mock-user-token"
                }
            }"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                json_body.len(),
                json_body
            );
            write_http_response(&mut sock, resp.as_bytes())
                .await
                .expect("write mock token response");
        });

        let mut cfg = OAuthConfig::new("client-123", "secret-456")
            .with_app_token("xapp-1-mock-app-token");
        cfg.token_url = format!("http://{mock_addr}/api/oauth.v2.access");
        cfg.open_browser = false;
        cfg.timeout = Duration::from_secs(5);

        let (url_tx, url_rx) = tokio::sync::oneshot::channel::<String>();

        let flow = tokio::spawn(async move {
            run_loopback_oauth_with_opener(&cfg, move |auth_url| {
                let _ = url_tx.send(auth_url.to_string());
                Ok(())
            })
            .await
        });

        let auth_url = url_rx.await.expect("receive authorize url");
        let parsed = Url::parse(&auth_url).expect("parse auth url");
        let params: std::collections::HashMap<String, String> = parsed
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let redirect_uri = params.get("redirect_uri").expect("redirect_uri");
        let state = params.get("state").expect("state");
        assert!(redirect_uri.starts_with("http://127.0.0.1:"));

        // First send a /favicon.ico request to ensure the server ignores it cleanly
        let cb_url = Url::parse(redirect_uri).expect("parse redirect_uri");
        let host_port = format!("127.0.0.1:{}", cb_url.port().expect("port"));
        let client = Client::new();
        let fav_resp = client
            .get(format!("http://{host_port}/favicon.ico"))
            .send()
            .await
            .expect("favicon request");
        assert_eq!(fav_resp.status(), reqwest::StatusCode::NOT_FOUND);

        // Now deliver the real /callback?code=...&state=...
        let cb_resp = client
            .get(format!("{redirect_uri}?code=auth-code-99&state={state}"))
            .send()
            .await
            .expect("callback request");
        assert_eq!(cb_resp.status(), reqwest::StatusCode::OK);
        let html = cb_resp.text().await.expect("callback html");
        assert!(html.contains("Signed in to Rust Slack"));

        let result = flow.await.expect("flow join").expect("oauth result");
        assert_eq!(result.team_id, "T999");
        assert_eq!(result.team_name, "Mock Workspace");
        assert_eq!(result.user_id.as_deref(), Some("UUSER1"));
        assert_eq!(result.user_token.as_deref(), Some("xoxp-mock-user-token"));
        assert_eq!(result.bot_token.as_deref(), Some("xoxb-mock-bot-token"));
        assert_eq!(result.app_token.as_deref(), Some("xapp-1-mock-app-token"));

        mock_task.await.expect("mock task");
    }

    #[tokio::test]
    async fn verify_credentials_checks_auth_test_and_socket_mode() {
        let mock_slack = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
        let mock_addr = mock_slack.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = mock_slack.accept().await.expect("accept");
                let req = read_http_request(&mut sock).await.expect("read req");
                let body = if req.contains("POST /api/auth.test") {
                    r#"{"ok":true,"url":"https://rust-test.slack.com/","team":"Rust Testing","user":"nash","team_id":"T123","user_id":"U123"}"#
                } else if req.contains("POST /api/apps.connections.open") {
                    r#"{"ok":true,"url":"wss://wss-primary.slack.com/link/?ticket=abc"}"#
                } else {
                    r#"{"ok":false,"error":"unexpected_endpoint"}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                write_http_response(&mut sock, resp.as_bytes())
                    .await
                    .expect("write resp");
            }
        });

        let base_url = format!("http://{mock_addr}/api");
        let verified = verify_credentials_with_base_url(
            "xapp-1-A123-valid",
            "xoxp-123-valid",
            false,
            &base_url,
        )
        .await
        .expect("verify credentials");

        assert_eq!(verified.team_id, "T123");
        assert_eq!(verified.team_name, "Rust Testing");
        assert_eq!(verified.domain, "rust-test.slack.com");
        assert_eq!(verified.user_id, "U123");
        assert!(!verified.is_bot);
        assert!(verified.socket_mode_ok);

        server.await.expect("server join");

        // Reject invalid prefixes immediately without network call
        assert!(
            verify_credentials_with_base_url("bad-app", "xoxp-123", false, &base_url)
                .await
                .is_err()
        );
        assert!(
            verify_credentials_with_base_url("xapp-123", "xoxc-123", false, &base_url)
                .await
                .is_err()
        );
    }
}
