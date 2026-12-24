use crate::components::{icon_btn, mono_icon};
use crate::text_input::SlackTextInput;
use crate::theme::SlackTheme;
use fast_slack_core::SearchHit;
use gpui::{
    AnyElement, App, Entity, FontWeight, HighlightStyle, SharedString, StyledText, Window, div,
    prelude::*, px, rgb,
};
use std::ops::Range;
use std::rc::Rc;

const FILTER_TIPS: &[(&str, &str)] = &[
    ("in:#channel", "Narrow results to one channel"),
    ("from:@user", "Filter messages by author"),
    ("has:link", "Find messages containing URLs"),
    ("before:2026-01-01", "Search older messages by date"),
];

/// Read-only view model passed into [`render_search_pane`].
#[allow(dead_code)]
pub struct SearchPaneState<'a> {
    pub query: &'a str,
    pub hits: &'a [SearchHit],
    pub total: u32,
    pub page: u32,
    pub loading: bool,
    pub error: Option<&'a str>,
    pub search_input: Option<Entity<SlackTextInput>>,
}

#[allow(dead_code)]
pub type SearchHitCallback = Rc<dyn Fn(String, String, &mut Window, &mut App)>;
#[allow(dead_code)]
pub type SearchCloseCallback = Rc<dyn Fn(&mut Window, &mut App)>;
#[allow(dead_code)]
pub type SearchFilterCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;
#[allow(dead_code)]
pub type SearchPageCallback = Rc<dyn Fn(u32, &mut Window, &mut App)>;

/// Click handlers wired by Wave 2 (`SlackApp`) into [`render_search_pane`].
#[allow(dead_code)]
pub struct SearchPaneCallbacks {
    /// Invoked with `(channel_id, message_id)` when a result card is clicked.
    pub on_select_hit: SearchHitCallback,
    /// Invoked when the close button is clicked.
    pub on_close: SearchCloseCallback,
    /// Optional callback invoked when a Slack filter tip chip (e.g. `"in:#"`) is clicked.
    pub on_apply_filter: Option<SearchFilterCallback>,
    /// Optional callback invoked with the next page number when "Load more" is clicked.
    pub on_load_more: Option<SearchPageCallback>,
}

/// Extract searchable keyword terms from a Slack query, ignoring filter modifiers
/// such as `in:#general`, `from:@nash`, `has:link`, or `before:2026-01-01`.
#[allow(dead_code)]
pub fn extract_search_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter(|tok| !tok.contains(':'))
        .map(|tok| tok.trim_matches('"').trim())
        .filter(|tok| tok.len() >= 2)
        .map(str::to_lowercase)
        .collect()
}

/// Trim a message body into a concise snippet centered around the first query match.
#[allow(dead_code)]
pub fn build_search_snippet(text: &str, query: &str, max_chars: usize) -> String {
    let normalized = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let chars: Vec<char> = normalized.chars().collect();
    if chars.len() <= max_chars || max_chars < 16 {
        return normalized;
    }

    let terms = extract_search_terms(query);
    let lower = normalized.to_lowercase();
    let match_char_idx = terms
        .iter()
        .filter_map(|term| lower.find(term))
        .min()
        .map(|byte_pos| normalized[..byte_pos.min(normalized.len())].chars().count())
        .unwrap_or(0);

    let half = max_chars / 2;
    let start = match_char_idx.saturating_sub(half);
    let end = (start + max_chars).min(chars.len());
    let adjusted_start = end.saturating_sub(max_chars);

    let mut out = String::new();
    if adjusted_start > 0 {
        out.push('…');
    }
    for ch in &chars[adjusted_start..end] {
        out.push(*ch);
    }
    if end < chars.len() {
        out.push('…');
    }
    out
}

/// Compute non-overlapping byte ranges inside `snippet` that match `terms` case-insensitively.
fn highlight_ranges(snippet: &str, terms: &[String]) -> Vec<Range<usize>> {
    if terms.is_empty() || snippet.is_empty() {
        return Vec::new();
    }
    let lower = snippet.to_lowercase();
    // Guard against rare Unicode case-folding length mismatches so ranges are always valid UTF-8.
    if lower.len() != snippet.len() {
        return Vec::new();
    }

    let mut spans: Vec<Range<usize>> = Vec::new();
    for term in terms {
        if term.is_empty() {
            continue;
        }
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(term.as_str()) {
            let start = search_from + pos;
            let end = start + term.len();
            if snippet.is_char_boundary(start) && snippet.is_char_boundary(end) {
                spans.push(start..end);
            }
            search_from = end;
            if search_from >= lower.len() {
                break;
            }
        }
    }

    spans.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in spans {
        if let Some(last) = merged.last_mut()
            && r.start <= last.end
        {
            last.end = last.end.max(r.end);
            continue;
        }
        merged.push(r);
    }
    merged
}

/// Render the GPUI server-side Slack search results pane.
#[allow(dead_code)]
pub fn render_search_pane(
    theme: SlackTheme,
    state: SearchPaneState<'_>,
    callbacks: SearchPaneCallbacks,
) -> AnyElement {
    let t = theme;
    let terms = extract_search_terms(state.query);
    let query_trimmed = state.query.trim();
    let has_more = !state.loading
        && !state.hits.is_empty()
        && (state.hits.len() as u32) < state.total
        && callbacks.on_load_more.is_some();

    let count_badge = if state.loading {
        Some("Searching…".to_string())
    } else if !query_trimmed.is_empty() {
        let count = state.total.max(state.hits.len() as u32);
        Some(if count == 1 {
            "1 result".to_string()
        } else {
            format!("{count} results")
        })
    } else {
        None
    };

    let on_close = Rc::clone(&callbacks.on_close);
    let on_select = Rc::clone(&callbacks.on_select_hit);
    let on_apply_filter = callbacks.on_apply_filter.clone();
    let on_load_more = callbacks.on_load_more.clone();
    let next_page = state.page.max(1) + 1;

    div()
        .size_full()
        .bg(t.canvas_bg)
        .flex()
        .flex_col()
        // Header (49px matching main channel header and right pane)
        .child(
            div()
                .h(px(49.0))
                .flex_none()
                .px_4()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(mono_icon("icons/search.svg", 16.0, t.text_secondary))
                        .child(
                            div()
                                .text_size(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_primary)
                                .child("Search"),
                        )
                        .when_some(count_badge, |d, badge| {
                            d.child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(999.0))
                                    .bg(t.surface_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_muted)
                                    .child(badge),
                            )
                        }),
                )
                .child(
                    icon_btn(
                        "search-pane-close",
                        "icons/close.svg",
                        28.0,
                        16.0,
                        6.0,
                        t.text_secondary,
                        t.surface_hover,
                    )
                    .on_click(move |_, window, cx| on_close(window, cx)),
                ),
        )
        // Optional embedded search input
        .when_some(state.search_input, |d, input| {
            d.child(
                div()
                    .px_4()
                    .py_2p5()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(8.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.composer_border)
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/search.svg", 14.0, t.text_muted))
                            .child(div().flex_1().child(input)),
                    ),
            )
        })
        // Compact filter tips bar
        .child(
            div()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(t.border_subtle)
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text_muted)
                        .child("Filters:"),
                )
                .children(FILTER_TIPS.iter().enumerate().map(|(ix, (token, _desc))| {
                    let token_str = (*token).to_string();
                    let cb = on_apply_filter.clone();
                    div()
                        .id(("search-filter-chip", ix))
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(4.0))
                        .bg(t.surface_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .text_size(px(11.0))
                        .text_color(t.link_blue)
                        .when(cb.is_some(), |el| {
                            let cb = cb.unwrap();
                            el.cursor_pointer()
                                .hover(|s| s.bg(t.surface_hover))
                                .on_click(move |_, window, cx| {
                                    cb(token_str.clone(), window, cx);
                                })
                        })
                        .child(*token)
                })),
        )
        // Scrollable results area
        .child(
            div()
                .id("search-results-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4()
                .flex()
                .flex_col()
                .gap_2p5()
                // Error state
                .when_some(state.error, |d, err| {
                    let hint = if err.contains("missing_scope") {
                        "Your Slack token needs the `search:read` user scope for server-side search."
                    } else {
                        "Try adjusting your search query or reconnecting."
                    };
                    d.child(
                        div()
                            .p_3()
                            .rounded(px(8.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.mention_red)
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.mention_red)
                                    .child(format!("Search error: {err}")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(t.text_secondary)
                                    .child(hint),
                            ),
                    )
                })
                // Loading state
                .when(state.loading && state.hits.is_empty(), |d| {
                    d.child(
                        div()
                            .py_8()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_2()
                            .child(mono_icon("icons/search.svg", 22.0, t.text_muted))
                            .child(
                                div()
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text_secondary)
                                    .child(format!("Searching for \"{query_trimmed}\"…")),
                            ),
                    )
                })
                // Empty initial query state with Slack filter guide
                .when(!state.loading && query_trimmed.is_empty() && state.hits.is_empty(), |d| {
                    d.child(
                        div()
                            .py_6()
                            .px_3()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.text_primary)
                                    .child("Search workspace messages"),
                            )
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .text_color(t.text_secondary)
                                    .child("Use Slack search modifiers to pinpoint exact messages:"),
                            )
                            .children(FILTER_TIPS.iter().map(|(token, desc)| {
                                div()
                                    .p_2p5()
                                    .rounded(px(8.0))
                                    .bg(t.surface_bg)
                                    .border_1()
                                    .border_color(t.border_subtle)
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.link_blue)
                                            .child(*token),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(t.text_muted)
                                            .child(*desc),
                                    )
                            })),
                    )
                })
                // No results state
                .when(
                    !state.loading
                        && !query_trimmed.is_empty()
                        && state.hits.is_empty()
                        && state.error.is_none(),
                    |d| {
                        d.child(
                            div()
                                .py_8()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_size(px(15.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_primary)
                                        .child("No matching messages"),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.0))
                                        .text_color(t.text_muted)
                                        .child(format!(
                                            "Nothing matched \"{query_trimmed}\". Try `in:#channel` or `from:@user`."
                                        )),
                                ),
                        )
                    },
                )
                // Hit cards
                .children(state.hits.iter().enumerate().map(|(ix, hit)| {
                    let cb = Rc::clone(&on_select);
                    let ch_id = hit.channel_id.clone();
                    let msg_id = hit.message_id.clone();
                    let channel_badge = if hit.channel_name.is_empty() {
                        format!("#{}", hit.channel_id)
                    } else if hit.channel_id.starts_with('D') {
                        hit.channel_name.clone()
                    } else {
                        format!("#{}", hit.channel_name)
                    };
                    let author = if hit.username.is_empty() {
                        hit.user_id.clone()
                    } else {
                        hit.username.clone()
                    };
                    let snippet = build_search_snippet(&hit.text, state.query, 220);
                    let ranges = highlight_ranges(&snippet, &terms);
                    let hl_style = HighlightStyle {
                        font_weight: Some(FontWeight::BOLD),
                        background_color: Some(t.mention_pill_bg),
                        color: Some(t.text_primary),
                        ..Default::default()
                    };
                    let styled_snippet = StyledText::new(SharedString::from(snippet))
                        .with_highlights(ranges.into_iter().map(|r| (r, hl_style)));

                    div()
                        .id(SharedString::from(format!("search-hit-{ix}-{}", hit.message_id)))
                        .p_3()
                        .rounded(px(8.0))
                        .bg(t.surface_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .cursor_pointer()
                        .hover(|s| s.bg(t.surface_hover).border_color(t.border))
                        .on_click(move |_, window, cx| {
                            cb(ch_id.clone(), msg_id.clone(), window, cx);
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .px_1p5()
                                                .py_0p5()
                                                .rounded(px(4.0))
                                                .bg(t.mention_pill_bg)
                                                .text_size(px(11.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.link_blue)
                                                .child(channel_badge),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_primary)
                                                .truncate()
                                                .child(author),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(11.5))
                                        .text_color(t.text_muted)
                                        .child(hit.display_time.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(13.5))
                                .line_height(px(19.0))
                                .text_color(t.text_secondary)
                                .child(styled_snippet),
                        )
                }))
                // Load more pagination button
                .when(has_more, |d| {
                    let cb = on_load_more.unwrap();
                    d.child(
                        div()
                            .id("search-load-more-btn")
                            .mt_1()
                            .py_2()
                            .rounded(px(6.0))
                            .bg(t.surface_bg)
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.link_blue)
                            .cursor_pointer()
                            .hover(|s| s.bg(t.surface_hover))
                            .on_click(move |_, window, cx| cb(next_page, window, cx))
                            .child(format!(
                                "Load more ({} of {} shown)",
                                state.hits.len(),
                                state.total
                            )),
                    )
                })
                // Subtle loading footer when paginating
                .when(state.loading && !state.hits.is_empty(), |d| {
                    d.child(
                        div()
                            .py_2()
                            .flex()
                            .justify_center()
                            .text_size(px(12.0))
                            .text_color(t.text_muted)
                            .child(
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(999.0))
                                    .bg(t.send_green)
                                    .text_color(rgb(0xFFFFFF))
                                    .child("Loading more results…"),
                            ),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_non_modifier_search_terms() {
        assert_eq!(
            extract_search_terms("in:#engineering from:@nash has:link \"rust\" GPUI"),
            vec!["rust", "gpui"]
        );
        assert!(extract_search_terms("in:#general from:@bot a").is_empty());
    }

    #[test]
    fn builds_centered_snippet_and_highlight_ranges() {
        let long_text = format!(
            "{} native Rust GPUI client benchmark {}",
            "alpha ".repeat(20),
            "omega ".repeat(20)
        );
        let snippet = build_search_snippet(&long_text, "in:#eng Rust GPUI", 60);
        assert!(snippet.contains("Rust GPUI"));
        assert!(snippet.starts_with('…'));
        assert!(snippet.ends_with('…'));

        let terms = extract_search_terms("in:#eng Rust GPUI");
        let ranges = highlight_ranges(&snippet, &terms);
        assert_eq!(ranges.len(), 2);
        assert_eq!(&snippet[ranges[0].clone()], "Rust");
        assert_eq!(&snippet[ranges[1].clone()], "GPUI");
    }
}
