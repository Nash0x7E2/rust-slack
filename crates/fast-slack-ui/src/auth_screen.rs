use crate::components::mono_icon;
use crate::text_input::SlackTextInput;
use crate::theme::SlackTheme;
use fast_slack_core::redact_token;
use gpui::{
    App, ClickEvent, ClipboardItem, Context, Entity, FontWeight, Window, div, prelude::*, px, rgb,
    rgba,
};
use std::fmt;

/// Embedded Slack App Manifest YAML for 1-click setup in Quick Token mode.
pub const SLACK_APP_MANIFEST_YAML: &str = include_str!("../../../docs/slack-app-manifest.yaml");

/// Direct Slack URL that opens the "Create an app" modal.
pub const SLACK_CREATE_APP_URL: &str = "https://api.slack.com/apps?new_app=1";

/// Active tab inside the onboarding / Add Workspace screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AuthTab {
    /// Frictionless default: copy manifest YAML & paste tokens directly into macOS Keychain.
    #[default]
    QuickToken,
    /// Browser-based Slack OAuth v2 loopback flow on `127.0.0.1:0`.
    OAuth,
}

/// Live progress / status banner shown above the active form.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AuthStatus {
    #[default]
    Idle,
    Verifying,
    WaitingForBrowser,
    Success(String),
    Error(String),
}

impl AuthStatus {
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Verifying | Self::WaitingForBrowser)
    }
}

/// Extracted values from the Quick Token Setup tab (redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct QuickTokenSubmission {
    pub app_token: String,
    pub user_token: Option<String>,
    pub bot_token: Option<String>,
}

impl QuickTokenSubmission {
    pub fn validate(&self) -> Result<(), String> {
        if !self.app_token.starts_with("xapp-") {
            return Err(
                "App-Level Token must start with `xapp-` (Basic Information → App-Level Tokens)."
                    .into(),
            );
        }
        if let Some(ref u) = self.user_token
            && !u.starts_with("xoxp-")
        {
            return Err("User Token must start with `xoxp-` (OAuth & Permissions).".into());
        }
        if let Some(ref b) = self.bot_token
            && !b.starts_with("xoxb-")
        {
            return Err("Bot Token must start with `xoxb-` (OAuth & Permissions).".into());
        }
        if self.user_token.is_none() && self.bot_token.is_none() {
            return Err(
                "Paste your User Token (`xoxp-...`) or Bot Token (`xoxb-...`) from OAuth & Permissions."
                    .into(),
            );
        }
        Ok(())
    }
}

impl fmt::Debug for QuickTokenSubmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuickTokenSubmission")
            .field("app_token", &redact_token(&self.app_token))
            .field("user_token", &self.user_token.as_deref().map(redact_token))
            .field("bot_token", &self.bot_token.as_deref().map(redact_token))
            .finish()
    }
}

/// Extracted values from the Sign in with Slack (OAuth) tab (redacted in `Debug`).
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthSubmission {
    pub client_id: String,
    pub client_secret: String,
    pub app_token: String,
}

impl OAuthSubmission {
    pub fn validate(&self) -> Result<(), String> {
        if self.client_id.is_empty() {
            return Err("Enter your Slack App Client ID (Basic Information → App Credentials).".into());
        }
        if self.client_secret.is_empty() {
            return Err("Enter your Slack App Client Secret.".into());
        }
        if !self.app_token.starts_with("xapp-") {
            return Err(
                "App-Level Token must start with `xapp-` (required for real-time Socket Mode)."
                    .into(),
            );
        }
        Ok(())
    }
}

impl fmt::Debug for OAuthSubmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthSubmission")
            .field("client_id", &self.client_id)
            .field("client_secret", &redact_token(&self.client_secret))
            .field("app_token", &redact_token(&self.app_token))
            .finish()
    }
}

/// Tokens extracted from a pasted `.env` block or single token on the clipboard.
#[derive(Default, PartialEq, Eq)]
pub struct ParsedClipboardTokens {
    pub app_token: Option<String>,
    pub user_token: Option<String>,
    pub bot_token: Option<String>,
}

impl ParsedClipboardTokens {
    pub fn count(&self) -> usize {
        usize::from(self.app_token.is_some())
            + usize::from(self.user_token.is_some())
            + usize::from(self.bot_token.is_some())
    }
}

/// Scan clipboard text (either a `.slack/creds.env` snippet or raw token) and route
/// `xapp-`, `xoxp-`, and `xoxb-` tokens into their corresponding fields automatically.
pub fn parse_tokens_from_clipboard_text(raw: &str) -> ParsedClipboardTokens {
    let mut out = ParsedClipboardTokens::default();
    for token in raw.split(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '=' | ',' | ';' | '`')
    }) {
        let t = token.trim();
        if t.starts_with("xapp-") && t.len() > 10 && out.app_token.is_none() {
            out.app_token = Some(t.to_string());
        } else if t.starts_with("xoxp-") && t.len() > 10 && out.user_token.is_none() {
            out.user_token = Some(t.to_string());
        } else if t.starts_with("xoxb-") && t.len() > 10 && out.bot_token.is_none() {
            out.bot_token = Some(t.to_string());
        }
    }
    out
}

/// Translate raw Slack API auth errors into actionable guidance for contributors.
pub fn friendly_auth_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("invalid_auth") || lower.contains("not_authed") || lower.contains("token_revoked")
    {
        format!(
            "{raw} — Tip: copy the User (`xoxp-`) or Bot (`xoxb-`) token from OAuth & Permissions (not App Credentials), and the `xapp-` token from Basic Information → App-Level Tokens."
        )
    } else if lower.contains("missing_scope") {
        format!(
            "{raw} — Tip: copy the latest App Manifest YAML above, paste it into App Manifest → YAML, and click Reinstall to Workspace."
        )
    } else {
        raw.to_string()
    }
}

/// UI state owned by `SlackApp` for first-run onboarding or `+ Add Workspace`.
pub struct AuthScreenState {
    pub active_tab: AuthTab,
    pub status: AuthStatus,
    pub can_dismiss: bool,
    pub manifest_copied: bool,
    pub app_token_input: Entity<SlackTextInput>,
    pub user_token_input: Entity<SlackTextInput>,
    pub bot_token_input: Entity<SlackTextInput>,
    pub oauth_client_id_input: Entity<SlackTextInput>,
    pub oauth_client_secret_input: Entity<SlackTextInput>,
    pub oauth_app_token_input: Entity<SlackTextInput>,
}

impl AuthScreenState {
    pub fn new<V>(can_dismiss: bool, cx: &mut Context<V>) -> Self {
        Self {
            active_tab: AuthTab::QuickToken,
            status: AuthStatus::Idle,
            can_dismiss,
            manifest_copied: false,
            app_token_input: cx
                .new(|cx| SlackTextInput::new("xapp-1-A0123456789-...", false, cx)),
            user_token_input: cx.new(|cx| SlackTextInput::new("xoxp-...", false, cx)),
            bot_token_input: cx.new(|cx| SlackTextInput::new("xoxb-... (optional)", false, cx)),
            oauth_client_id_input: cx
                .new(|cx| SlackTextInput::new("e.g. 1234567890.1234567890", false, cx)),
            oauth_client_secret_input: cx
                .new(|cx| SlackTextInput::new("Slack App Client Secret", false, cx)),
            oauth_app_token_input: cx.new(|cx| {
                SlackTextInput::new("xapp-1-A0123456789-... (for Socket Mode)", false, cx)
            }),
        }
    }

    pub fn sync_theme(&self, theme: SlackTheme, cx: &mut App) {
        for input in [
            &self.app_token_input,
            &self.user_token_input,
            &self.bot_token_input,
            &self.oauth_client_id_input,
            &self.oauth_client_secret_input,
            &self.oauth_app_token_input,
        ] {
            input.update(cx, |inp, cx| {
                inp.set_colors(theme.text_primary, theme.text_muted, theme.link_blue, cx);
            });
        }
    }

    pub fn quick_token_values(&self, cx: &App) -> QuickTokenSubmission {
        QuickTokenSubmission {
            app_token: self.app_token_input.read(cx).value().trim().to_string(),
            user_token: non_empty_trimmed(self.user_token_input.read(cx).value()),
            bot_token: non_empty_trimmed(self.bot_token_input.read(cx).value()),
        }
    }

    pub fn oauth_values(&self, cx: &App) -> OAuthSubmission {
        OAuthSubmission {
            client_id: self.oauth_client_id_input.read(cx).value().trim().to_string(),
            client_secret: self
                .oauth_client_secret_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
            app_token: self
                .oauth_app_token_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
        }
    }

    /// Auto-fill matching token fields from clipboard text; returns how many tokens were populated.
    pub fn autofill_from_clipboard(&mut self, cx: &mut App) -> usize {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return 0;
        };
        let parsed = parse_tokens_from_clipboard_text(&text);
        if let Some(tok) = parsed.app_token.clone() {
            self.app_token_input
                .update(cx, |inp, cx| inp.set_value(tok, cx));
        }
        if let Some(tok) = parsed.user_token.clone() {
            self.user_token_input
                .update(cx, |inp, cx| inp.set_value(tok, cx));
        }
        if let Some(tok) = parsed.bot_token.clone() {
            self.bot_token_input
                .update(cx, |inp, cx| inp.set_value(tok, cx));
        }
        parsed.count()
    }

    pub fn clear_inputs(&mut self, cx: &mut App) {
        for input in [
            &self.app_token_input,
            &self.user_token_input,
            &self.bot_token_input,
            &self.oauth_client_id_input,
            &self.oauth_client_secret_input,
            &self.oauth_app_token_input,
        ] {
            input.update(cx, |inp, cx| inp.clear(cx));
        }
        self.manifest_copied = false;
        self.status = AuthStatus::Idle;
    }
}

pub fn copy_manifest_to_clipboard(cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(
        SLACK_APP_MANIFEST_YAML.to_string(),
    ));
}

pub type AuthClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

pub struct AuthScreenCallbacks {
    pub on_select_quick_tab: AuthClickCallback,
    pub on_select_oauth_tab: AuthClickCallback,
    pub on_copy_manifest: AuthClickCallback,
    pub on_paste_clipboard: AuthClickCallback,
    pub on_submit_tokens: AuthClickCallback,
    pub on_start_oauth: AuthClickCallback,
    pub on_dismiss: Option<AuthClickCallback>,
}

/// Render the contributor-friendly onboarding & Add Workspace modal overlay.
pub fn render_auth_screen(
    state: &AuthScreenState,
    theme: SlackTheme,
    quick_values: &QuickTokenSubmission,
    callbacks: AuthScreenCallbacks,
) -> impl IntoElement {
    let busy = state.status.is_busy();
    let is_quick = state.active_tab == AuthTab::QuickToken;
    let is_oauth = state.active_tab == AuthTab::OAuth;
    let dismiss_on_backdrop = state.can_dismiss;

    let AuthScreenCallbacks {
        on_select_quick_tab,
        on_select_oauth_tab,
        on_copy_manifest,
        on_paste_clipboard,
        on_submit_tokens,
        on_start_oauth,
        on_dismiss,
    } = callbacks;

    div()
        .id("auth-screen-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000A8))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            div()
                .id("auth-screen-card")
                .w(px(560.0))
                .max_w(px(580.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(14.0))
                .shadow_lg()
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .px_6()
                        .pt_5()
                        .pb_4()
                        .border_b_1()
                        .border_color(theme.border_subtle)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .size(px(38.0))
                                        .rounded(px(10.0))
                                        .bg(rgb(0x4A154B))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xFFFFFF))
                                        .child("RS"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_size(px(17.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(theme.text_primary)
                                                .child("Welcome to Rust Slack"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(theme.text_muted)
                                                .child("Connect any Slack workspace in ~60 seconds"),
                                        ),
                                ),
                        )
                        .when(dismiss_on_backdrop, |d| {
                            if let Some(cb) = on_dismiss {
                                d.child(
                                    div()
                                        .id("auth-screen-close")
                                        .size(px(28.0))
                                        .rounded(px(6.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(theme.surface_hover))
                                        .on_click(move |ev, window, cx| cb(ev, window, cx))
                                        .child(mono_icon("icons/close.svg", 15.0, theme.text_muted)),
                                )
                            } else {
                                d
                            }
                        }),
                )
                .child(
                    div()
                        .px_6()
                        .pt_4()
                        .pb_2()
                        .child(
                            div()
                                .p_1()
                                .rounded(px(9.0))
                                .bg(theme.canvas_bg)
                                .border_1()
                                .border_color(theme.border_subtle)
                                .flex()
                                .gap_1()
                                .child(render_tab_button(
                                    "auth-tab-quick",
                                    "Quick Setup (Recommended)",
                                    is_quick,
                                    theme,
                                    on_select_quick_tab,
                                ))
                                .child(render_tab_button(
                                    "auth-tab-oauth",
                                    "Sign in with Slack (OAuth)",
                                    is_oauth,
                                    theme,
                                    on_select_oauth_tab,
                                )),
                        ),
                )
                .when(!matches!(state.status, AuthStatus::Idle), |d| {
                    d.child(render_status_banner(&state.status, theme))
                })
                .child(
                    div()
                        .px_6()
                        .py_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .when(is_quick, |d| {
                            d.child(render_quick_token_tab(
                                state,
                                quick_values,
                                theme,
                                busy,
                                on_copy_manifest,
                                on_paste_clipboard,
                                on_submit_tokens,
                            ))
                        })
                        .when(is_oauth, |d| {
                            d.child(render_oauth_tab(state, theme, busy, on_start_oauth))
                        }),
                )
                .child(
                    div()
                        .px_6()
                        .py_3()
                        .border_t_1()
                        .border_color(theme.border_subtle)
                        .bg(theme.canvas_bg)
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(mono_icon("icons/lock.svg", 13.0, theme.presence_green))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(theme.text_muted)
                                .child("Tokens are saved only in macOS Keychain (never logged or written to cache.db)."),
                        ),
                ),
        )
}

fn render_tab_button(
    id: &'static str,
    label: &'static str,
    active: bool,
    theme: SlackTheme,
    on_click: AuthClickCallback,
) -> impl IntoElement {
    div()
        .id(id)
        .flex_1()
        .h(px(32.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(13.0))
        .font_weight(if active {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .when(active, |d| {
            d.bg(theme.sidebar_active).text_color(rgb(0xFFFFFF))
        })
        .when(!active, |d| {
            d.text_color(theme.text_secondary)
                .hover(|s| s.bg(theme.surface_hover).text_color(theme.text_primary))
        })
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(label)
}

fn render_status_banner(status: &AuthStatus, theme: SlackTheme) -> impl IntoElement {
    let (accent, bg, text) = match status {
        AuthStatus::Idle => (theme.border, theme.canvas_bg, String::new()),
        AuthStatus::Verifying => (
            theme.link_blue,
            theme.mention_pill_bg,
            "Verifying tokens via Slack auth.test & Socket Mode…".to_string(),
        ),
        AuthStatus::WaitingForBrowser => (
            theme.link_blue,
            theme.mention_pill_bg,
            "Waiting for Slack sign-in in your browser (127.0.0.1 loopback)…".to_string(),
        ),
        AuthStatus::Success(msg) => (theme.presence_green, rgba(0x2BAC7622).into(), msg.clone()),
        AuthStatus::Error(msg) => (theme.mention_red, rgba(0xCD255324).into(), msg.clone()),
    };

    div().px_6().pt_2().child(
        div()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(accent)
            .text_size(px(12.0))
            .line_height(px(17.0))
            .text_color(theme.text_primary)
            .child(text),
    )
}

fn render_quick_token_tab(
    state: &AuthScreenState,
    values: &QuickTokenSubmission,
    theme: SlackTheme,
    busy: bool,
    on_copy_manifest: AuthClickCallback,
    on_paste_clipboard: AuthClickCallback,
    on_submit_tokens: AuthClickCallback,
) -> impl IntoElement {
    let copy_label = if state.manifest_copied {
        "Manifest Copied ✓"
    } else {
        "1. Copy Manifest YAML"
    };
    let submit_label = if busy {
        "Verifying & Connecting…"
    } else {
        "Connect & Save to Keychain"
    };

    let app_ok = values.app_token.starts_with("xapp-");
    let user_ok = values
        .user_token
        .as_deref()
        .is_some_and(|t| t.starts_with("xoxp-"));
    let bot_ok = values
        .bot_token
        .as_deref()
        .is_some_and(|t| t.starts_with("xoxb-"));

    div()
        .flex()
        .flex_col()
        .gap_3()
        // Guided 3-step quick-start card with 1-click Copy Manifest + Open Slack Apps
        .child(
            div()
                .p_3()
                .rounded(px(9.0))
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(12.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child("3-Step Free Setup (no server required)"),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(16.0))
                        .text_color(theme.text_secondary)
                        .child(
                            "1. Copy the manifest below & open Slack Apps → Create from Manifest.\n2. Basic Info → App-Level Tokens → Generate with `connections:write` (`xapp-`).\n3. OAuth & Permissions → Install to Workspace → copy User Token (`xoxp-`).",
                        ),
                )
                .child(
                    div()
                        .pt_1()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .id("auth-copy-manifest-btn")
                                .px_3()
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .bg(theme.surface_bg)
                                .border_1()
                                .border_color(if state.manifest_copied {
                                    theme.presence_green
                                } else {
                                    theme.border
                                })
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |ev, window, cx| on_copy_manifest(ev, window, cx))
                                .child(mono_icon("icons/canvas.svg", 13.0, theme.text_secondary))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if state.manifest_copied {
                                            theme.presence_green
                                        } else {
                                            theme.text_primary
                                        })
                                        .child(copy_label),
                                ),
                        )
                        .child(
                            div()
                                .id("auth-open-slack-apps-btn")
                                .px_3()
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .bg(theme.surface_bg)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(|_, _, cx| {
                                    cx.open_url(SLACK_CREATE_APP_URL);
                                })
                                .child(mono_icon("icons/link.svg", 13.0, theme.link_blue))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(theme.link_blue)
                                        .child("2. Open Slack Apps ↗"),
                                ),
                        )
                        .child(
                            div()
                                .id("auth-smart-paste-btn")
                                .ml_auto()
                                .px_2p5()
                                .h(px(28.0))
                                .rounded(px(6.0))
                                .bg(theme.surface_bg)
                                .border_1()
                                .border_color(theme.border)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.surface_hover))
                                .on_click(move |ev, window, cx| on_paste_clipboard(ev, window, cx))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(theme.text_secondary)
                                        .child("Paste .env / Token"),
                                ),
                        ),
                ),
        )
        .child(render_labeled_input(
            "App-Level Token (xapp-...)",
            if app_ok {
                "✓ Ready"
            } else {
                "Required · Socket Mode"
            },
            app_ok,
            &state.app_token_input,
            theme,
        ))
        .child(render_labeled_input(
            "User OAuth Token (xoxp-...)",
            if user_ok {
                "✓ Ready"
            } else {
                "Recommended · Post as you"
            },
            user_ok,
            &state.user_token_input,
            theme,
        ))
        .child(render_labeled_input(
            "Bot OAuth Token (xoxb-...)",
            if bot_ok {
                "✓ Ready"
            } else {
                "Optional · Bot testing mode"
            },
            bot_ok,
            &state.bot_token_input,
            theme,
        ))
        .child(
            div().pt_1().child(
                div()
                    .id("auth-submit-tokens-btn")
                    .w_full()
                    .h(px(38.0))
                    .rounded(px(8.0))
                    .bg(theme.send_green)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(!busy, |d| d.hover(|s| s.bg(theme.send_green_hover)))
                    .when(!busy, |d| {
                        d.on_click(move |ev, window, cx| on_submit_tokens(ev, window, cx))
                    })
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xFFFFFF))
                            .child(submit_label),
                    ),
            ),
        )
}

fn render_oauth_tab(
    state: &AuthScreenState,
    theme: SlackTheme,
    busy: bool,
    on_start_oauth: AuthClickCallback,
) -> impl IntoElement {
    let oauth_label = if busy {
        "Waiting for Browser…"
    } else {
        "Sign in via Browser"
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .p_3()
                .rounded(px(9.0))
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.border_subtle)
                .text_size(px(12.0))
                .text_color(theme.text_secondary)
                .child(
                    "Starts a local 127.0.0.1 loopback server with PKCE S256 & CSRF verification, opens Slack in your browser, and saves your OAuth tokens to macOS Keychain.",
                ),
        )
        .child(render_labeled_input(
            "Client ID",
            "Required · App Credentials",
            false,
            &state.oauth_client_id_input,
            theme,
        ))
        .child(render_labeled_input(
            "Client Secret",
            "Required · Never written to disk",
            false,
            &state.oauth_client_secret_input,
            theme,
        ))
        .child(render_labeled_input(
            "App-Level Token (xapp-...)",
            "Required · Socket Mode events",
            false,
            &state.oauth_app_token_input,
            theme,
        ))
        .child(
            div().pt_1().child(
                div()
                    .id("auth-start-oauth-btn")
                    .w_full()
                    .h(px(38.0))
                    .rounded(px(8.0))
                    .bg(theme.send_green)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(!busy, |d| d.hover(|s| s.bg(theme.send_green_hover)))
                    .when(!busy, |d| {
                        d.on_click(move |ev, window, cx| on_start_oauth(ev, window, cx))
                    })
                    .child(mono_icon("icons/link.svg", 15.0, rgb(0xFFFFFF)))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xFFFFFF))
                            .child(oauth_label),
                    ),
            ),
        )
}

fn render_labeled_input(
    label: &'static str,
    hint: &'static str,
    ready: bool,
    input: &Entity<SlackTextInput>,
    theme: SlackTheme,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_primary)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(if ready {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if ready {
                            theme.presence_green
                        } else {
                            theme.text_muted
                        })
                        .child(hint),
                ),
        )
        .child(
            div()
                .px_3()
                .py_1p5()
                .rounded(px(7.0))
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(if ready {
                    theme.presence_green
                } else {
                    theme.composer_border
                })
                .child(input.clone()),
        )
}

fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_token_validation_and_clipboard_autofill() {
        let valid = QuickTokenSubmission {
            app_token: "xapp-1-secret-app-123".into(),
            user_token: Some("xoxp-secret-user-456".into()),
            bot_token: None,
        };
        assert!(valid.validate().is_ok());
        let dbg = format!("{valid:?}");
        assert!(dbg.contains("[REDACTED]") && !dbg.contains("secret-app-123"));

        let parsed = parse_tokens_from_clipboard_text(
            "SLACK_APP_TOKEN=\"xapp-1-aaa-bbb\"\nSLACK_USER_TOKEN='xoxp-111-222'\nSLACK_BOT_TOKEN=xoxb-333-444",
        );
        assert_eq!(parsed.count(), 3);
        assert_eq!(parsed.app_token.as_deref(), Some("xapp-1-aaa-bbb"));
        assert_eq!(parsed.user_token.as_deref(), Some("xoxp-111-222"));
        assert_eq!(parsed.bot_token.as_deref(), Some("xoxb-333-444"));
        assert!(friendly_auth_error("invalid_auth").contains("OAuth & Permissions"));
    }
}
