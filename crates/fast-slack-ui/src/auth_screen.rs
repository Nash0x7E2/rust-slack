use crate::components::mono_icon;
use crate::text_input::SlackTextInput;
use crate::theme::SlackTheme;
use gpui::{
    App, ClickEvent, ClipboardItem, Context, Entity, FontWeight, Window, div, prelude::*, px, rgb,
    rgba,
};
use std::fmt;

/// Embedded Slack App Manifest YAML for 1-click setup in Quick Token mode.
#[allow(dead_code)]
pub const SLACK_APP_MANIFEST_YAML: &str = include_str!("../../../docs/slack-app-manifest.yaml");

/// Active tab inside the onboarding / Add Workspace screen.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AuthTab {
    /// Frictionless default: copy manifest YAML & paste tokens directly into macOS Keychain.
    #[default]
    QuickToken,
    /// Browser-based Slack OAuth v2 loopback flow on `127.0.0.1:0`.
    OAuth,
}

/// Live progress / status banner shown above the active form.
#[allow(dead_code)]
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
    #[allow(dead_code)]
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Verifying | Self::WaitingForBrowser)
    }
}

/// Extracted values from the Quick Token Setup tab (redacted in `Debug`).
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq)]
pub struct QuickTokenSubmission {
    pub app_token: String,
    pub user_token: Option<String>,
    pub bot_token: Option<String>,
}

impl QuickTokenSubmission {
    /// Validate token prefixes client-side before sending a network verification request.
    #[allow(dead_code)]
    pub fn validate(&self) -> Result<(), String> {
        if !self.app_token.starts_with("xapp-") {
            return Err("App-Level Token must start with `xapp-`.".into());
        }
        if let Some(ref u) = self.user_token
            && !u.starts_with("xoxp-")
        {
            return Err("User Token must start with `xoxp-`.".into());
        }
        if let Some(ref b) = self.bot_token
            && !b.starts_with("xoxb-")
        {
            return Err("Bot Token must start with `xoxb-`.".into());
        }
        if self.user_token.is_none() && self.bot_token.is_none() {
            return Err(
                "Enter at least a User Token (`xoxp-...`) or Bot Token (`xoxb-...`).".into(),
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
#[allow(dead_code)]
#[derive(Clone, PartialEq, Eq)]
pub struct OAuthSubmission {
    pub client_id: String,
    pub client_secret: String,
    pub app_token: String,
}

impl OAuthSubmission {
    /// Validate required OAuth inputs before starting the loopback listener.
    #[allow(dead_code)]
    pub fn validate(&self) -> Result<(), String> {
        if self.client_id.is_empty() {
            return Err("Enter your Slack App Client ID.".into());
        }
        if self.client_secret.is_empty() {
            return Err("Enter your Slack App Client Secret.".into());
        }
        if !self.app_token.starts_with("xapp-") {
            return Err("App-Level Token must start with `xapp-` (required for Socket Mode).".into());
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

/// UI state owned by `SlackApp` (Wave 2) for first-run onboarding or `+ Add Workspace`.
#[allow(dead_code)]
pub struct AuthScreenState {
    pub active_tab: AuthTab,
    pub status: AuthStatus,
    pub can_dismiss: bool,
    pub manifest_copied: bool,
    // Quick Token Setup inputs
    pub app_token_input: Entity<SlackTextInput>,
    pub user_token_input: Entity<SlackTextInput>,
    pub bot_token_input: Entity<SlackTextInput>,
    // OAuth inputs
    pub oauth_client_id_input: Entity<SlackTextInput>,
    pub oauth_client_secret_input: Entity<SlackTextInput>,
    pub oauth_app_token_input: Entity<SlackTextInput>,
}

impl AuthScreenState {
    #[allow(dead_code)]
    pub fn new<V>(can_dismiss: bool, cx: &mut Context<V>) -> Self {
        Self {
            active_tab: AuthTab::QuickToken,
            status: AuthStatus::Idle,
            can_dismiss,
            manifest_copied: false,
            app_token_input: cx.new(|cx| {
                SlackTextInput::new("xapp-1-A0123456789-...", false, cx)
            }),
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

    /// Synchronize every input's text/placeholder/caret colors with the active [`SlackTheme`].
    #[allow(dead_code)]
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

    /// Read trimmed values from the Quick Token Setup tab.
    #[allow(dead_code)]
    pub fn quick_token_values(&self, cx: &App) -> QuickTokenSubmission {
        let app_token = self.app_token_input.read(cx).value().trim().to_string();
        let user_token = non_empty_trimmed(self.user_token_input.read(cx).value());
        let bot_token = non_empty_trimmed(self.bot_token_input.read(cx).value());
        QuickTokenSubmission {
            app_token,
            user_token,
            bot_token,
        }
    }

    /// Read trimmed values from the OAuth tab.
    #[allow(dead_code)]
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

    /// Clear all entered secrets from memory after saving or cancelling.
    #[allow(dead_code)]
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

/// Copy the embedded `docs/slack-app-manifest.yaml` directly into the system clipboard.
#[allow(dead_code)]
pub fn copy_manifest_to_clipboard(cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(
        SLACK_APP_MANIFEST_YAML.to_string(),
    ));
}

/// Callback type accepted by [`render_auth_screen`] (directly compatible with `cx.listener(...)`).
#[allow(dead_code)]
pub type AuthClickCallback = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Decoupled event callbacks so Wave 2 can mount `render_auth_screen` inside `SlackApp` cleanly.
#[allow(dead_code)]
pub struct AuthScreenCallbacks {
    pub on_select_quick_tab: AuthClickCallback,
    pub on_select_oauth_tab: AuthClickCallback,
    pub on_copy_manifest: AuthClickCallback,
    pub on_submit_tokens: AuthClickCallback,
    pub on_start_oauth: AuthClickCallback,
    pub on_dismiss: Option<AuthClickCallback>,
}

/// Render the Slack-polished onboarding & Add Workspace modal overlay.
#[allow(dead_code)]
pub fn render_auth_screen(
    state: &AuthScreenState,
    theme: SlackTheme,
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
                .w(px(540.0))
                .max_w(px(560.0))
                .bg(theme.surface_bg)
                .border_1()
                .border_color(theme.border)
                .rounded(px(14.0))
                .shadow_lg()
                .flex()
                .flex_col()
                .overflow_hidden()
                .on_click(|_, _, cx| cx.stop_propagation())
                // Header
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
                                                .child("Connect a Slack Workspace"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.0))
                                                .text_color(theme.text_muted)
                                                .child("Native Rust Slack · Stored in macOS Keychain"),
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
                // Segmented Tab Switcher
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
                                    "Quick Token Setup",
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
                // Live Status / Error Banner
                .when(!matches!(state.status, AuthStatus::Idle), |d| {
                    d.child(render_status_banner(&state.status, theme))
                })
                // Active Tab Body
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
                                theme,
                                busy,
                                on_copy_manifest,
                                on_submit_tokens,
                            ))
                        })
                        .when(is_oauth, |d| {
                            d.child(render_oauth_tab(state, theme, busy, on_start_oauth))
                        }),
                )
                // Security Footer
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
                                .child("Tokens are saved securely in macOS Keychain (com.fast-slack.credentials)."),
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
        AuthStatus::Success(msg) => (
            theme.presence_green,
            rgba(0x2BAC7622).into(),
            msg.clone(),
        ),
        AuthStatus::Error(msg) => (
            theme.mention_red,
            rgba(0xCD255324).into(),
            msg.clone(),
        ),
    };

    div().px_6().pt_2().child(
        div()
            .px_3()
            .py_2()
            .rounded(px(8.0))
            .bg(bg)
            .border_1()
            .border_color(accent)
            .text_size(px(12.5))
            .text_color(theme.text_primary)
            .child(text),
    )
}

fn render_quick_token_tab(
    state: &AuthScreenState,
    theme: SlackTheme,
    busy: bool,
    on_copy_manifest: AuthClickCallback,
    on_submit_tokens: AuthClickCallback,
) -> impl IntoElement {
    let copy_label = if state.manifest_copied {
        "Copied App Manifest YAML ✓"
    } else {
        "Copy App Manifest YAML"
    };
    let submit_label = if busy {
        "Verifying & Saving…"
    } else {
        "Connect & Save to Keychain"
    };

    div()
        .flex()
        .flex_col()
        .gap_3()
        // 1-click App Manifest helper card
        .child(
            div()
                .p_3()
                .rounded(px(9.0))
                .bg(theme.canvas_bg)
                .border_1()
                .border_color(theme.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.text_primary)
                                .child("Need a Slack App? Start in 30 seconds"),
                        )
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(theme.text_muted)
                                .child("Copy manifest → api.slack.com/apps → Create from Manifest."),
                        ),
                )
                .child(
                    div()
                        .id("auth-copy-manifest-btn")
                        .px_3()
                        .h(px(30.0))
                        .rounded(px(7.0))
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
                ),
        )
        // Token fields
        .child(render_labeled_input(
            "SLACK_APP_TOKEN (xapp-...)",
            "Required · Socket Mode",
            &state.app_token_input,
            theme,
        ))
        .child(render_labeled_input(
            "SLACK_USER_TOKEN (xoxp-...)",
            "Recommended · Post as you",
            &state.user_token_input,
            theme,
        ))
        .child(render_labeled_input(
            "SLACK_BOT_TOKEN (xoxb-...)",
            "Optional · Bot fallback",
            &state.bot_token_input,
            theme,
        ))
        // Primary Submit CTA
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
                    "Starts a local 127.0.0.1 loopback server with PKCE S256 & CSRF verification, then exchanges your code directly with Slack.",
                ),
        )
        .child(render_labeled_input(
            "Client ID",
            "Required · App Credentials",
            &state.oauth_client_id_input,
            theme,
        ))
        .child(render_labeled_input(
            "Client Secret",
            "Required · Never written to disk",
            &state.oauth_client_secret_input,
            theme,
        ))
        .child(render_labeled_input(
            "App-Level Token (xapp-...)",
            "Required · Socket Mode events",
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
                        .text_color(theme.text_muted)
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
                .border_color(theme.composer_border)
                .child(input.clone()),
        )
}

#[allow(dead_code)]
fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[allow(dead_code)]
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

    #[test]
    fn embedded_manifest_yaml_is_valid_and_has_socket_mode() {
        assert!(SLACK_APP_MANIFEST_YAML.contains("socket_mode_enabled: true"));
        assert!(SLACK_APP_MANIFEST_YAML.contains("oauth_config:"));
        assert!(SLACK_APP_MANIFEST_YAML.contains("channels:history"));
    }

    #[test]
    fn quick_token_validation_and_redacted_debug() {
        let valid = QuickTokenSubmission {
            app_token: "xapp-1-secret-app-123".into(),
            user_token: Some("xoxp-secret-user-456".into()),
            bot_token: None,
        };
        assert!(valid.validate().is_ok());

        let dbg = format!("{valid:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("secret-app-123"));
        assert!(!dbg.contains("secret-user-456"));

        let missing_api = QuickTokenSubmission {
            app_token: "xapp-1-valid".into(),
            user_token: None,
            bot_token: None,
        };
        assert!(missing_api.validate().is_err());

        let bad_prefix = QuickTokenSubmission {
            app_token: "wrong-prefix".into(),
            user_token: Some("xoxp-123".into()),
            bot_token: None,
        };
        assert!(bad_prefix.validate().is_err());
    }

    #[test]
    fn oauth_submission_validation_and_redacted_debug() {
        let valid = OAuthSubmission {
            client_id: "12345.67890".into(),
            client_secret: "top-secret-client-value".into(),
            app_token: "xapp-1-secret-socket".into(),
        };
        assert!(valid.validate().is_ok());

        let dbg = format!("{valid:?}");
        assert!(dbg.contains("12345.67890"));
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("top-secret-client-value"));
        assert!(!dbg.contains("secret-socket"));

        let bad_app = OAuthSubmission {
            client_id: "123".into(),
            client_secret: "sec".into(),
            app_token: "xoxb-wrong".into(),
        };
        assert!(bad_app.validate().is_err());
    }
}
