use gpui::{Hsla, rgb, rgba};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePreset {
    MidnightDark,
    AubergineDark,
    AubergineLight,
}

impl ThemePreset {
    pub fn next(self) -> Self {
        match self {
            Self::MidnightDark => Self::AubergineDark,
            Self::AubergineDark => Self::AubergineLight,
            Self::AubergineLight => Self::MidnightDark,
        }
    }
}

/// Faithful Slack IA4 Desktop color tokens pixel-sampled from installed Slack Desktop 4.53.304.
#[derive(Debug, Clone, Copy)]
pub struct SlackTheme {
    pub preset: ThemePreset,
    pub is_dark: bool,
    // Outer unified shell (top bar + far-left workspace/app rail)
    pub top_bar_bg: Hsla,
    pub rail_bg: Hsla,
    pub rail_border: Hsla,
    pub rail_active_bg: Hsla,
    pub rail_hover_bg: Hsla,
    pub rail_text: Hsla,
    pub rail_text_muted: Hsla,
    // Conversation sidebar
    pub sidebar_bg: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_hover: Hsla,
    pub sidebar_active: Hsla,
    pub sidebar_text: Hsla,
    pub sidebar_text_active: Hsla,
    pub sidebar_text_muted: Hsla,
    // Main canvas & right pane
    pub canvas_bg: Hsla,
    pub surface_bg: Hsla,
    pub surface_hover: Hsla,
    pub row_hover: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub composer_border: Hsla,
    pub composer_border_focused: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    // Accents & semantic tokens
    pub link_blue: Hsla,
    pub mention_pill_bg: Hsla,
    pub presence_green: Hsla,
    pub presence_away: Hsla,
    pub mention_red: Hsla,
    pub send_green: Hsla,
    pub send_green_hover: Hsla,
    pub reaction_bg: Hsla,
    pub reaction_active_bg: Hsla,
    pub reaction_active_border: Hsla,
    pub code_bg: Hsla,
    pub code_fg: Hsla,
    pub code_border: Hsla,
}

impl SlackTheme {
    pub fn from_preset(preset: ThemePreset) -> Self {
        match preset {
            ThemePreset::MidnightDark => Self::midnight_dark(),
            ThemePreset::AubergineDark => Self::aubergine_dark(),
            ThemePreset::AubergineLight => Self::aubergine_light(),
        }
    }

    /// Pixel-sampled from live Slack Desktop 4.53.304 (Midnight Indigo Dark theme).
    pub fn midnight_dark() -> Self {
        Self {
            preset: ThemePreset::MidnightDark,
            is_dark: true,
            top_bar_bg: rgb(0x131E4F).into(),
            rail_bg: rgb(0x0F1C52).into(),
            rail_border: rgba(0xFFFFFF18).into(),
            rail_active_bg: rgba(0xFFFFFF2E).into(),
            rail_hover_bg: rgba(0xFFFFFF18).into(),
            rail_text: rgb(0xFFFFFF).into(),
            rail_text_muted: rgba(0xFFFFFFC4).into(),

            sidebar_bg: rgb(0x131A38).into(),
            sidebar_border: rgba(0xFFFFFF16).into(),
            sidebar_hover: rgba(0xFFFFFF14).into(),
            sidebar_active: rgb(0x3950A7).into(),
            sidebar_text: rgb(0xC9D1EA).into(),
            sidebar_text_active: rgb(0xFFFFFF).into(),
            sidebar_text_muted: rgb(0x8E98BD).into(),

            canvas_bg: rgb(0x1A1D21).into(),
            surface_bg: rgb(0x222529).into(),
            surface_hover: rgb(0x2A2D32).into(),
            row_hover: rgb(0x222529).into(),
            border: rgb(0x3C3F45).into(),
            border_subtle: rgb(0x2F3237).into(),
            composer_border: rgb(0x565856).into(),
            composer_border_focused: rgb(0x818385).into(),
            text_primary: rgb(0xD1D2D3).into(),
            text_secondary: rgb(0xABABAD).into(),
            text_muted: rgb(0x9A9B9E).into(),

            link_blue: rgb(0x1D9BD1).into(),
            mention_pill_bg: rgba(0x1D9BD129).into(),
            presence_green: rgb(0x2BAC76).into(),
            presence_away: rgb(0xE8912D).into(),
            mention_red: rgb(0xCD2553).into(),
            send_green: rgb(0x007A5A).into(),
            send_green_hover: rgb(0x148567).into(),
            reaction_bg: rgb(0x222529).into(),
            reaction_active_bg: rgba(0x1D9BD12E).into(),
            reaction_active_border: rgb(0x1D9BD1).into(),
            code_bg: rgb(0x222529).into(),
            code_fg: rgb(0xE8912D).into(),
            code_border: rgba(0xE8E8E822).into(),
        }
    }

    /// Slack IA4 Dark Aubergine (deep unified plum chrome + #1A1D21 canvas).
    pub fn aubergine_dark() -> Self {
        Self {
            preset: ThemePreset::AubergineDark,
            is_dark: true,
            top_bar_bg: rgb(0x200D22).into(),
            rail_bg: rgb(0x200D22).into(),
            rail_border: rgba(0xFFFFFF1A).into(),
            rail_active_bg: rgba(0xFFFFFF33).into(),
            rail_hover_bg: rgba(0xFFFFFF18).into(),
            rail_text: rgb(0xFFFFFF).into(),
            rail_text_muted: rgba(0xFFFFFFBF).into(),

            sidebar_bg: rgb(0x19101C).into(),
            sidebar_border: rgba(0xFFFFFF14).into(),
            sidebar_hover: rgba(0xFFFFFF14).into(),
            sidebar_active: rgb(0x532756).into(),
            sidebar_text: rgb(0xD5C7D7).into(),
            sidebar_text_active: rgb(0xFFFFFF).into(),
            sidebar_text_muted: rgb(0xA38FA6).into(),

            canvas_bg: rgb(0x1A1D21).into(),
            surface_bg: rgb(0x222529).into(),
            surface_hover: rgb(0x2A2D32).into(),
            row_hover: rgb(0x222529).into(),
            border: rgb(0x3C3F45).into(),
            border_subtle: rgb(0x2F3237).into(),
            composer_border: rgb(0x565856).into(),
            composer_border_focused: rgb(0x818385).into(),
            text_primary: rgb(0xD1D2D3).into(),
            text_secondary: rgb(0xABABAD).into(),
            text_muted: rgb(0x9A9B9E).into(),

            link_blue: rgb(0x1D9BD1).into(),
            mention_pill_bg: rgba(0x1D9BD129).into(),
            presence_green: rgb(0x2BAC76).into(),
            presence_away: rgb(0xE8912D).into(),
            mention_red: rgb(0xCD2553).into(),
            send_green: rgb(0x007A5A).into(),
            send_green_hover: rgb(0x148567).into(),
            reaction_bg: rgb(0x222529).into(),
            reaction_active_bg: rgba(0x1D9BD12E).into(),
            reaction_active_border: rgb(0x1D9BD1).into(),
            code_bg: rgb(0x222529).into(),
            code_fg: rgb(0xE8912D).into(),
            code_border: rgba(0xE8E8E822).into(),
        }
    }

    /// Slack IA4 Light Aubergine (#3F0E40 plum chrome + #FFFFFF canvas).
    pub fn aubergine_light() -> Self {
        Self {
            preset: ThemePreset::AubergineLight,
            is_dark: false,
            top_bar_bg: rgb(0x350D36).into(),
            rail_bg: rgb(0x3F0E40).into(),
            rail_border: rgba(0xFFFFFF1A).into(),
            rail_active_bg: rgba(0xFFFFFF33).into(),
            rail_hover_bg: rgba(0xFFFFFF18).into(),
            rail_text: rgb(0xFFFFFF).into(),
            rail_text_muted: rgba(0xFFFFFFC0).into(),

            sidebar_bg: rgb(0x3F0E40).into(),
            sidebar_border: rgb(0x522653).into(),
            sidebar_hover: rgb(0x350D36).into(),
            sidebar_active: rgb(0x1164A3).into(),
            sidebar_text: rgba(0xFFFFFFD8).into(),
            sidebar_text_active: rgb(0xFFFFFF).into(),
            sidebar_text_muted: rgba(0xFFFFFFA6).into(),

            canvas_bg: rgb(0xFFFFFF).into(),
            surface_bg: rgb(0xF8F8F8).into(),
            surface_hover: rgb(0xF0F0F0).into(),
            row_hover: rgb(0xF8F8F8).into(),
            border: rgb(0xDDDDDD).into(),
            border_subtle: rgb(0xE8E8E8).into(),
            composer_border: rgb(0xBBBCBE).into(),
            composer_border_focused: rgb(0x616061).into(),
            text_primary: rgb(0x1D1C1D).into(),
            text_secondary: rgb(0x616061).into(),
            text_muted: rgb(0x717274).into(),

            link_blue: rgb(0x1264A3).into(),
            mention_pill_bg: rgba(0x1264A31A).into(),
            presence_green: rgb(0x2BAC76).into(),
            presence_away: rgb(0xE8912D).into(),
            mention_red: rgb(0xE01E5A).into(),
            send_green: rgb(0x007A5A).into(),
            send_green_hover: rgb(0x148567).into(),
            reaction_bg: rgb(0xF2F2F2).into(),
            reaction_active_bg: rgba(0x1264A31F).into(),
            reaction_active_border: rgb(0x1264A3).into(),
            code_bg: rgb(0xF4F4F4).into(),
            code_fg: rgb(0xE01E5A).into(),
            code_border: rgba(0x1D1C1D22).into(),
        }
    }
}
