use emojis::{Group, SkinTone};
use std::collections::HashMap;

/// Category used by the interactive Emoji Picker UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmojiCategory {
    Frequent,
    Smileys,
    People,
    Nature,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
    Custom,
}

impl EmojiCategory {
    pub const ALL: &'static [Self] = &[
        Self::Frequent,
        Self::Smileys,
        Self::People,
        Self::Nature,
        Self::Food,
        Self::Travel,
        Self::Activities,
        Self::Objects,
        Self::Symbols,
        Self::Flags,
        Self::Custom,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Self::Frequent => "🕒",
            Self::Smileys => "😀",
            Self::People => "👋",
            Self::Nature => "🦀",
            Self::Food => "🍕",
            Self::Travel => "🚀",
            Self::Activities => "🎉",
            Self::Objects => "💡",
            Self::Symbols => "✅",
            Self::Flags => "🏁",
            Self::Custom => "✨",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Frequent => "Frequently Used",
            Self::Smileys => "Smileys & Emotion",
            Self::People => "People & Body",
            Self::Nature => "Animals & Nature",
            Self::Food => "Food & Drink",
            Self::Travel => "Travel & Places",
            Self::Activities => "Activities",
            Self::Objects => "Objects",
            Self::Symbols => "Symbols",
            Self::Flags => "Flags",
            Self::Custom => "Workspace Custom",
        }
    }

    pub fn from_unicode_group(group: Group) -> Self {
        match group {
            Group::SmileysAndEmotion => Self::Smileys,
            Group::PeopleAndBody => Self::People,
            Group::AnimalsAndNature => Self::Nature,
            Group::FoodAndDrink => Self::Food,
            Group::TravelAndPlaces => Self::Travel,
            Group::Activities => Self::Activities,
            Group::Objects => Self::Objects,
            Group::Symbols => Self::Symbols,
            Group::Flags => Self::Flags,
        }
    }
}

/// Skin tone preference matching Slack's `::skin-tone-2..6` modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiSkinTone {
    #[default]
    Default,
    Light,       // skin-tone-2
    MediumLight, // skin-tone-3
    Medium,      // skin-tone-4
    MediumDark,  // skin-tone-5
    Dark,        // skin-tone-6
}

impl EmojiSkinTone {
    pub const ALL: &'static [Self] = &[
        Self::Default,
        Self::Light,
        Self::MediumLight,
        Self::Medium,
        Self::MediumDark,
        Self::Dark,
    ];

    pub fn preview(self) -> &'static str {
        match self {
            Self::Default => "👋",
            Self::Light => "👋🏻",
            Self::MediumLight => "👋🏼",
            Self::Medium => "👋🏽",
            Self::MediumDark => "👋🏾",
            Self::Dark => "👋🏿",
        }
    }

    pub fn slack_suffix(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Light => Some("skin-tone-2"),
            Self::MediumLight => Some("skin-tone-3"),
            Self::Medium => Some("skin-tone-4"),
            Self::MediumDark => Some("skin-tone-5"),
            Self::Dark => Some("skin-tone-6"),
        }
    }

    pub fn from_slack_suffix(s: &str) -> Option<Self> {
        match s {
            "skin-tone-2" => Some(Self::Light),
            "skin-tone-3" => Some(Self::MediumLight),
            "skin-tone-4" => Some(Self::Medium),
            "skin-tone-5" => Some(Self::MediumDark),
            "skin-tone-6" => Some(Self::Dark),
            _ => None,
        }
    }

    fn to_crate_tone(self) -> Option<SkinTone> {
        match self {
            Self::Default => None,
            Self::Light => Some(SkinTone::Light),
            Self::MediumLight => Some(SkinTone::MediumLight),
            Self::Medium => Some(SkinTone::Medium),
            Self::MediumDark => Some(SkinTone::MediumDark),
            Self::Dark => Some(SkinTone::Dark),
        }
    }
}

/// Entry displayed inside the Emoji Picker or inline `:shortcode` autocomplete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiEntry {
    /// Canonical Slack shortcode without colons (e.g. `"rocket"`, `"+1"`, `"thumbsup::skin-tone-3"`).
    pub shortcode: String,
    /// Rendered Unicode glyph (or fallback label for custom image emojis).
    pub glyph: String,
    /// Human-readable name (e.g. `"rocket"`, `"thumbs up"`).
    pub name: String,
    /// Optional image URL for custom workspace emojis (`emoji.list`).
    pub custom_url: Option<String>,
}

/// Result of resolving a Slack shortcode against standard Unicode + custom workspace emojis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedEmoji {
    Unicode(String),
    CustomImage { name: String, url: String },
}

/// Curated frequently-used Slack shortcodes shown on the default picker tab.
const FREQUENT_SHORTCODES: &[&str] = &[
    "+1",
    "heart",
    "joy",
    "fire",
    "rocket",
    "eyes",
    "tada",
    "white_check_mark",
    "100",
    "crab",
    "sparkles",
    "clap",
    "pray",
    "thinking_face",
    "partying_face",
    "raised_hands",
    "wave",
    "smile",
    "sunglasses",
    "sob",
    "rofl",
    "melting_face",
    "saluting_face",
    "exploding_head",
    "thumbsdown",
    "muscle",
    "ok_hand",
    "zap",
    "bulb",
    "bug",
    "ship",
    "coffee",
    "pizza",
    "trophy",
    "warning",
    "lock",
];

/// Map Slack-specific shortcode names that differ from GitHub/CLDR shortcodes.
fn slack_alias_to_standard(name: &str) -> &str {
    match name {
        "check" => "white_check_mark",
        "thumbsup" => "+1",
        "thumbsdown" => "-1",
        "simple_smile" => "slightly_smiling_face",
        "laugh" => "joy",
        "rolling_on_the_floor_laughing" => "rofl",
        "face_with_tears_of_joy" => "joy",
        "party_popper" => "tada",
        "party" => "partying_face",
        "mind_blown" => "exploding_head",
        "chef_kiss" => "pinched_fingers",
        "shrug" => "woman_shrugging",
        "facepalm" => "woman_facepalming",
        "the_horns" => "metal",
        "spock-hand" => "vulcan_salute",
        "skin-tone-2" => "light_skin_tone",
        "skin-tone-3" => "medium_light_skin_tone",
        "skin-tone-4" => "medium_skin_tone",
        "skin-tone-5" => "medium_dark_skin_tone",
        "skin-tone-6" => "dark_skin_tone",
        "shipit" => "chipmunk",
        "partyparrot" => "parrot",
        "heart_eyes_cat" => "heart_eyes_cat",
        "heavy_heart_exclamation" => "heavy_heart_exclamation",
        "slightly_smiling" => "slightly_smiling_face",
        "upside_down" => "upside_down_face",
        "money_mouth" => "money_mouth_face",
        "nerd" => "nerd_face",
        "hugging" => "hugs",
        "thinking" => "thinking_face",
        "zipper_mouth" => "zipper_mouth_face",
        "rolling_eyes" => "roll_eyes",
        "thermometer_face" => "face_with_thermometer",
        "head_bandage" => "face_with_head_bandage",
        "robot_face" => "robot",
        "lion_face" => "lion",
        "unicorn_face" => "unicorn",
        "crab" => "crab",
        "star-struck" => "star_struck",
        "face_vomiting" => "vomiting_face",
        "zany_face" => "zany_face",
        "shushing_face" => "shushing_face",
        "face_with_hand_over_mouth" => "hand_over_mouth",
        "face_with_monocle" => "monocle_face",
        "face_with_raised_eyebrow" => "raised_eyebrow",
        "smiling_face_with_tear" => "smiling_face_with_tear",
        "face_holding_back_tears" => "face_holding_back_tears",
        "melting_face" => "melting_face",
        "saluting_face" => "saluting_face",
        "dotted_line_face" => "dotted_line_face",
        "shaking_face" => "shaking_face",
        "pink_heart" => "pink_heart",
        "light_blue_heart" => "light_blue_heart",
        "grey_heart" => "grey_heart",
        other => other,
    }
}

/// Lookup a single standard Unicode emoji by Slack shortcode (supporting `name::skin-tone-N`).
pub fn lookup_unicode_shortcode(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches(':');
    if trimmed.is_empty() {
        return None;
    }

    let (base, tone_opt) = match trimmed.split_once("::") {
        Some((b, tone)) => (b, EmojiSkinTone::from_slack_suffix(tone)),
        None => (trimmed, None),
    };

    let normalized = slack_alias_to_standard(base);
    let emoji = emojis::get_by_shortcode(normalized)
        .or_else(|| emojis::get_by_shortcode(base))
        .or_else(|| {
            // Try hyphen <-> underscore swap (Slack uses hyphens for a few emojis like `e-mail`, `t-rex`)
            if base.contains('-') {
                emojis::get_by_shortcode(&base.replace('-', "_"))
            } else if base.contains('_') {
                emojis::get_by_shortcode(&base.replace('_', "-"))
            } else {
                None
            }
        })?;

    if let Some(tone) = tone_opt.and_then(EmojiSkinTone::to_crate_tone)
        && let Some(toned) = emoji.with_skin_tone(tone)
    {
        return Some(toned.as_str().to_string());
    }

    Some(emoji.as_str().to_string())
}

/// Resolve a Slack shortcode against standard Unicode emojis AND workspace custom emojis
/// (including `alias:<target>` chains returned by Slack's `emoji.list`).
pub fn resolve_shortcode(
    raw: &str,
    custom_emojis: &HashMap<String, String>,
) -> Option<ResolvedEmoji> {
    let key = raw.trim().trim_matches(':');
    if key.is_empty() {
        return None;
    }

    // Check custom workspace emojis first (following up to 4 alias hops)
    let mut cur = key;
    for _ in 0..4 {
        if let Some(val) = custom_emojis.get(cur) {
            if let Some(target) = val.strip_prefix("alias:") {
                cur = target.trim();
                continue;
            }
            if val.starts_with("http://") || val.starts_with("https://") {
                return Some(ResolvedEmoji::CustomImage {
                    name: cur.to_string(),
                    url: val.clone(),
                });
            }
        }
        break;
    }

    lookup_unicode_shortcode(cur).map(ResolvedEmoji::Unicode)
}

/// Render a reaction pill glyph for `kind` (used in `message_feed.rs` and `model.rs`).
pub fn render_reaction_glyph(kind: &str, custom_emojis: &HashMap<String, String>) -> String {
    match resolve_shortcode(kind, custom_emojis) {
        Some(ResolvedEmoji::Unicode(u)) => u,
        Some(ResolvedEmoji::CustomImage { name, .. }) => format!(":{name}:"),
        None => format!(":{}:", kind.trim_matches(':')),
    }
}

/// Replace all `:shortcode:` and `:shortcode::skin-tone-N:` tokens inside message text
/// with their rendered Unicode emojis while leaving unknown shortcodes or URLs untouched.
pub fn expand_shortcodes_in_text(
    input: &str,
    custom_emojis: &HashMap<String, String>,
) -> String {
    if !input.contains(':') {
        return input.to_string();
    }

    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b':' {
            // Parse `:shortcode:` or `:shortcode::skin-tone-N:`
            if let Some((end, resolved)) = try_consume_shortcode(&input[i..], custom_emojis) {
                out.push_str(&resolved);
                i += end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn try_consume_shortcode(
    slice: &str,
    custom_emojis: &HashMap<String, String>,
) -> Option<(usize, String)> {
    let rest = slice.strip_prefix(':')?;
    for (pos, ch) in rest.char_indices() {
        if ch == ':' {
            if pos == 0 {
                return None;
            }
            let base = &rest[..pos];
            let after_first_close = &rest[pos + 1..];

            // Check for Slack skin-tone modifier immediately following: `:thumbsup::skin-tone-3:`
            if let Some(tone_rest) = after_first_close.strip_prefix(":skin-tone-")
                && let Some(tone_digit) = tone_rest.chars().next()
                && ('2'..='6').contains(&tone_digit)
                && tone_rest[1..].starts_with(':')
            {
                let combined = format!("{base}::skin-tone-{tone_digit}");
                if let Some(ResolvedEmoji::Unicode(glyph)) =
                    resolve_shortcode(&combined, custom_emojis)
                {
                    let total_len = 1 + pos + 1 + ":skin-tone-".len() + 1 + 1;
                    return Some((total_len, glyph));
                }
            }

            if let Some(ResolvedEmoji::Unicode(glyph)) = resolve_shortcode(base, custom_emojis) {
                return Some((1 + pos + 1, glyph));
            }
            return None;
        }
        if !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '+') {
            return None;
        }
        if pos + ch.len_utf8() > 64 {
            return None;
        }
    }
    None
}

/// Build an [`EmojiEntry`] for a standard crate emoji applying the user's selected skin tone.
fn entry_from_unicode(e: &'static emojis::Emoji, tone: EmojiSkinTone) -> EmojiEntry {
    let base_sc = e.shortcode().unwrap_or(e.name());
    if let Some(crate_tone) = tone.to_crate_tone()
        && let Some(toned) = e.with_skin_tone(crate_tone)
    {
        let sc = match tone.slack_suffix() {
            Some(suf) => format!("{base_sc}::{suf}"),
            None => base_sc.to_string(),
        };
        return EmojiEntry {
            shortcode: sc,
            glyph: toned.as_str().to_string(),
            name: e.name().to_string(),
            custom_url: None,
        };
    }

    EmojiEntry {
        shortcode: base_sc.to_string(),
        glyph: e.as_str().to_string(),
        name: e.name().to_string(),
        custom_url: None,
    }
}

/// Return emojis for the Emoji Picker filtered by `query` (or `category` when `query` is empty).
pub fn query_emoji_picker(
    query: &str,
    category: EmojiCategory,
    tone: EmojiSkinTone,
    custom_emojis: &HashMap<String, String>,
    limit: usize,
) -> Vec<EmojiEntry> {
    let q = query.trim().trim_matches(':').to_lowercase();
    let mut results = Vec::new();

    if !q.is_empty() {
        // 1. Custom workspace emojis matching query
        let mut custom_keys: Vec<&String> = custom_emojis
            .keys()
            .filter(|k| k.to_lowercase().contains(&q))
            .collect();
        custom_keys.sort();
        for key in custom_keys {
            if results.len() >= limit {
                return results;
            }
            match resolve_shortcode(key, custom_emojis) {
                Some(ResolvedEmoji::Unicode(u)) => results.push(EmojiEntry {
                    shortcode: key.clone(),
                    glyph: u,
                    name: key.clone(),
                    custom_url: None,
                }),
                Some(ResolvedEmoji::CustomImage { name, url }) => results.push(EmojiEntry {
                    shortcode: name.clone(),
                    glyph: format!(":{name}:"),
                    name,
                    custom_url: Some(url),
                }),
                None => {}
            }
        }

        // 2. Prefix matches on shortcodes first, then substring matches on shortcodes & names
        let mut prefix_matches = Vec::new();
        let mut contains_matches = Vec::new();
        for e in emojis::iter() {
            let sc_prefix = e.shortcodes().any(|sc| sc.starts_with(&q));
            if sc_prefix {
                prefix_matches.push(e);
            } else if e.shortcodes().any(|sc| sc.contains(&q))
                || e.name().to_lowercase().contains(&q)
            {
                contains_matches.push(e);
            }
        }

        for e in prefix_matches.into_iter().chain(contains_matches) {
            if results.len() >= limit {
                break;
            }
            results.push(entry_from_unicode(e, tone));
        }
        return results;
    }

    match category {
        EmojiCategory::Frequent => {
            for &sc in FREQUENT_SHORTCODES {
                if results.len() >= limit {
                    break;
                }
                let std_sc = slack_alias_to_standard(sc);
                if let Some(e) = emojis::get_by_shortcode(std_sc) {
                    let mut entry = entry_from_unicode(e, tone);
                    // Preserve Slack's preferred shortcode when no tone override applied
                    if tone == EmojiSkinTone::Default {
                        entry.shortcode = sc.to_string();
                    }
                    results.push(entry);
                }
            }
        }
        EmojiCategory::Custom => {
            let mut keys: Vec<&String> = custom_emojis.keys().collect();
            keys.sort();
            for key in keys.into_iter().take(limit) {
                match resolve_shortcode(key, custom_emojis) {
                    Some(ResolvedEmoji::Unicode(u)) => results.push(EmojiEntry {
                        shortcode: key.clone(),
                        glyph: u,
                        name: key.clone(),
                        custom_url: None,
                    }),
                    Some(ResolvedEmoji::CustomImage { name, url }) => results.push(EmojiEntry {
                        shortcode: name.clone(),
                        glyph: format!(":{name}:"),
                        name,
                        custom_url: Some(url),
                    }),
                    None => {}
                }
            }
        }
        cat => {
            for e in emojis::iter() {
                if EmojiCategory::from_unicode_group(e.group()) == cat {
                    results.push(entry_from_unicode(e, tone));
                    if results.len() >= limit {
                        break;
                    }
                }
            }
        }
    }

    results
}

/// Detect an active `:partial` emoji shortcode at the end of a composer string
/// (e.g. `"Hello :roc"` → `Some((6, "roc"))`), for Slack-style inline emoji autocomplete.
pub fn active_colon_query(text: &str) -> Option<(usize, &str)> {
    let colon_pos = text.rfind(':')?;
    // Require start-of-string or whitespace before `:` so URLs like `https://` don't trigger
    if colon_pos > 0 && !text[..colon_pos].ends_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let query = &text[colon_pos + 1..];
    if query.len() < 2 || query.len() > 32 {
        return None;
    }
    if query
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+')
    {
        Some((colon_pos, query))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_standard_slack_and_skin_tone_shortcodes() {
        assert_eq!(lookup_unicode_shortcode("crab").as_deref(), Some("🦀"));
        assert_eq!(lookup_unicode_shortcode("rocket").as_deref(), Some("🚀"));
        assert_eq!(lookup_unicode_shortcode("+1").as_deref(), Some("👍"));
        assert_eq!(lookup_unicode_shortcode("thumbsup").as_deref(), Some("👍"));
        assert_eq!(lookup_unicode_shortcode("check").as_deref(), Some("✅"));
        assert_eq!(
            lookup_unicode_shortcode("white_check_mark").as_deref(),
            Some("✅")
        );
        assert_eq!(
            lookup_unicode_shortcode("thumbsup::skin-tone-3").as_deref(),
            Some("👍🏼")
        );
        assert_eq!(
            lookup_unicode_shortcode("wave::skin-tone-5").as_deref(),
            Some("👋🏾")
        );
    }

    #[test]
    fn expands_shortcodes_in_message_text() {
        let mut custom = HashMap::new();
        custom.insert("ship_it".into(), "alias:rocket".into());

        let expanded = expand_shortcodes_in_text(
            "Hello from Rust :crab: :thumbsup::skin-tone-3: :ship_it: https://slack.com:443 :unknown_xyz:",
            &custom,
        );
        assert_eq!(
            expanded,
            "Hello from Rust 🦀 👍🏼 🚀 https://slack.com:443 :unknown_xyz:"
        );
    }

    #[test]
    fn search_and_inline_colon_autocomplete() {
        let custom = HashMap::new();
        let hits = query_emoji_picker("crab", EmojiCategory::Frequent, EmojiSkinTone::Default, &custom, 10);
        assert!(hits.iter().any(|e| e.glyph == "🦀" && e.shortcode == "crab"));

        assert_eq!(active_colon_query("hey :roc"), Some((4, "roc")));
        assert_eq!(active_colon_query("https://example.com"), None);
        assert_eq!(active_colon_query("done :a"), None);
    }
}
