use crate::assets::{SlackAssets, has_dynamic_asset};
use crate::components::mono_icon;
use crate::theme::SlackTheme;
use fast_slack_core::MessageAttachment;
use gpui::{
    App, AssetSource, FontWeight, ObjectFit, SharedString, Window, div, img, prelude::*, px, rgb,
    rgba,
};
use std::path::PathBuf;
use std::sync::Arc;

/// Maximum inline image card dimensions inside the message feed.
#[allow(dead_code)]
pub const INLINE_IMAGE_MAX_W: f32 = 380.0;
#[allow(dead_code)]
pub const INLINE_IMAGE_MAX_H: f32 = 260.0;

/// Maximum PNG size accepted from the system clipboard (25 MiB safety guard).
#[allow(dead_code)]
const MAX_CLIPBOARD_PNG_BYTES: usize = 25 * 1024 * 1024;

/// State representing an image currently opened in the fullscreen Media Lightbox.
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightboxMedia {
    pub title: String,
    pub asset_key: String,
    pub url: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl LightboxMedia {
    /// Construct [`LightboxMedia`] from a [`MessageAttachment`], using its `thumb_asset_key`
    /// or falling back to the standard `remote/file/{id}` dynamic asset key.
    #[allow(dead_code)]
    pub fn from_attachment(attachment: &MessageAttachment) -> Self {
        let asset_key = attachment
            .thumb_asset_key
            .clone()
            .unwrap_or_else(|| format!("remote/file/{}", attachment.id));
        Self {
            title: attachment.name.clone(),
            asset_key,
            url: attachment.url.clone(),
            width: attachment.width,
            height: attachment.height,
        }
    }
}

/// Compute aspect-ratio-preserving display dimensions fitted inside `max_w × max_h`.
/// Never upscales smaller images; falls back to a clean 16:10 placeholder when dimensions
/// are unknown.
#[allow(dead_code)]
pub fn compute_fit_dimensions(
    width: Option<u32>,
    height: Option<u32>,
    max_w: f32,
    max_h: f32,
) -> (f32, f32) {
    match (width, height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => {
            let wf = w as f32;
            let hf = h as f32;
            let scale = (max_w / wf).min(max_h / hf).min(1.0);
            ((wf * scale).max(1.0), (hf * scale).max(1.0))
        }
        _ => (max_w.min(280.0), max_h.min(180.0)),
    }
}

/// Format a byte count into a compact human-readable file size (`42 KB`, `1.8 MB`).
#[allow(dead_code)]
pub fn format_file_size(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".into();
    }
    let kb = bytes as f64 / 1024.0;
    if kb >= 1024.0 {
        format!("{:.1} MB", kb / 1024.0)
    } else if kb >= 1.0 {
        format!("{kb:.0} KB")
    } else {
        format!("{bytes} B")
    }
}

/// Render an aspect-constrained inline image preview card (max 380×260px) using Metal `gpui::img`,
/// with a rounded border, metadata caption, external link action, and a clean loading placeholder
/// while the private thumbnail is still downloading.
#[allow(dead_code)]
pub fn render_inline_image_card(
    attachment: &MessageAttachment,
    has_asset: bool,
    theme: SlackTheme,
    on_open_lightbox: impl Fn(LightboxMedia, &mut Window, &mut App) + 'static,
    on_open_url: impl Fn(String, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let (fit_w, fit_h) = compute_fit_dimensions(
        attachment.width,
        attachment.height,
        INLINE_IMAGE_MAX_W,
        INLINE_IMAGE_MAX_H,
    );
    let media = LightboxMedia::from_attachment(attachment);
    let asset_key = media.asset_key.clone();
    let open_url = attachment.url.clone();
    let on_open_url = Arc::new(on_open_url);

    let dim_suffix = match (attachment.width, attachment.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => format!(" · {w}×{h}"),
        _ => String::new(),
    };
    let meta_label = format!("{}{}", format_file_size(attachment.size), dim_suffix);

    let caption_row = div()
        .w(px(fit_w.clamp(220.0, INLINE_IMAGE_MAX_W)))
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap_1p5()
                .child(
                    div()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .truncate()
                        .child(attachment.name.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.0))
                        .text_color(theme.text_muted)
                        .child(meta_label),
                ),
        )
        .when_some(open_url.clone(), |d, url| {
            let open_cb = Arc::clone(&on_open_url);
            d.child(
                div()
                    .id(SharedString::from(format!(
                        "img-card-open-{}",
                        attachment.id
                    )))
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(11.0))
                    .text_color(theme.link_blue)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.surface_hover))
                    .on_click(move |_, window, cx| {
                        open_cb(url.clone(), window, cx);
                    })
                    .child(mono_icon("icons/link.svg", 11.0, theme.link_blue))
                    .child("Open"),
            )
        });

    let preview_box = if has_asset {
        div()
            .id(SharedString::from(format!(
                "img-preview-{}",
                attachment.id
            )))
            .w(px(fit_w))
            .h(px(fit_h))
            .max_w(px(INLINE_IMAGE_MAX_W))
            .max_h(px(INLINE_IMAGE_MAX_H))
            .rounded(px(8.0))
            .bg(theme.surface_bg)
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .cursor_pointer()
            .hover(|s| s.border_color(theme.link_blue))
            .on_click(move |_, window, cx| {
                on_open_lightbox(media.clone(), window, cx);
            })
            .child(
                img(SharedString::from(asset_key))
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else {
        let placeholder_url = open_url;
        let open_cb = Arc::clone(&on_open_url);
        let placeholder_bg = if theme.is_dark {
            rgba(0xFFFFFF0A)
        } else {
            rgba(0x00000008)
        };
        div()
            .id(SharedString::from(format!(
                "img-loading-{}",
                attachment.id
            )))
            .w(px(fit_w.clamp(200.0, INLINE_IMAGE_MAX_W)))
            .h(px(fit_h.clamp(110.0, INLINE_IMAGE_MAX_H)))
            .rounded(px(8.0))
            .bg(theme.surface_bg)
            .border_1()
            .border_color(theme.border_subtle)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .when(placeholder_url.is_some(), |d| d.cursor_pointer())
            .hover(|s| s.bg(theme.surface_hover))
            .on_click(move |_, window, cx| {
                if let Some(url) = &placeholder_url {
                    open_cb(url.clone(), window, cx);
                }
            })
            .child(
                div()
                    .size(px(36.0))
                    .rounded(px(8.0))
                    .bg(placeholder_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mono_icon("icons/files.svg", 18.0, theme.text_muted)),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme.text_muted)
                    .child("Loading preview…"),
            )
            .into_any_element()
    };

    div()
        .mt_1()
        .flex()
        .flex_col()
        .gap_1()
        .child(caption_row)
        .child(preview_box)
}

/// Render a fullscreen dark modal overlay displaying a large crisp image preview, filename,
/// dimensions, "Save As…", "Open in Browser", and Esc / backdrop / `×` close controls.
#[allow(dead_code)]
pub fn render_media_lightbox(
    media: &LightboxMedia,
    theme: SlackTheme,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_close = Arc::new(on_close);
    let close_backdrop = Arc::clone(&on_close);
    let close_btn = Arc::clone(&on_close);
    let close_key = Arc::clone(&on_close);

    let dim_label = match (media.width, media.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => Some(format!("{w} × {h}")),
        _ => None,
    };
    let can_save = has_dynamic_asset(&media.asset_key);
    let save_asset_key = media.asset_key.clone();
    let save_title = media.title.clone();
    let browser_url = media.url.clone();

    div()
        .id("media-lightbox-backdrop")
        .absolute()
        .inset_0()
        .bg(rgba(0x000000DC))
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .p_6()
        .on_key_down(move |ev, window, cx| {
            if ev.keystroke.key == "escape" {
                close_key(window, cx);
            }
        })
        .on_click(move |_, window, cx| {
            close_backdrop(window, cx);
        })
        // Top toolbar
        .child(
            div()
                .id("media-lightbox-toolbar")
                .w_full()
                .max_w(px(1120.0))
                .px_4()
                .py_2p5()
                .rounded(px(10.0))
                .bg(rgba(0x1A1D21EE))
                .border_1()
                .border_color(rgba(0xFFFFFF22))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(0xFFFFFF))
                                .truncate()
                                .child(media.title.clone()),
                        )
                        .when_some(dim_label, |d, dims| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(rgba(0xFFFFFF18))
                                    .text_size(px(11.0))
                                    .text_color(rgba(0xFFFFFFCC))
                                    .child(dims),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(can_save, |d| {
                            d.child(
                                div()
                                    .id("media-lightbox-save-btn")
                                    .h(px(30.0))
                                    .px_3()
                                    .rounded(px(6.0))
                                    .bg(rgba(0xFFFFFF1A))
                                    .hover(|s| s.bg(rgba(0xFFFFFF2E)))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_click(move |_, _, _| {
                                        if let Ok(Some(bytes)) = SlackAssets.load(&save_asset_key) {
                                            let owned = bytes.into_owned();
                                            let suggested = save_title.clone();
                                            std::thread::spawn(move || {
                                                let _ = save_file_dialog(&suggested, &owned);
                                            });
                                        }
                                    })
                                    .child("Save As…"),
                            )
                        })
                        .when_some(browser_url, |d, url| {
                            d.child(
                                div()
                                    .id("media-lightbox-browser-btn")
                                    .h(px(30.0))
                                    .px_3()
                                    .rounded(px(6.0))
                                    .bg(theme.link_blue)
                                    .hover(|s| s.opacity(0.9))
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .cursor_pointer()
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&url);
                                    })
                                    .child(mono_icon("icons/link.svg", 13.0, rgb(0xFFFFFF)))
                                    .child("Open in Browser"),
                            )
                        })
                        .child(
                            div()
                                .id("media-lightbox-close-btn")
                                .size(px(30.0))
                                .rounded(px(6.0))
                                .bg(rgba(0xFFFFFF18))
                                .hover(|s| s.bg(rgba(0xFFFFFF30)))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    close_btn(window, cx);
                                })
                                .child(mono_icon("icons/close.svg", 15.0, rgb(0xFFFFFF))),
                        ),
                ),
        )
        // Centered image preview stage
        .child(
            div()
                .id("media-lightbox-stage")
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .py_4()
                .child(
                    div()
                        .id("media-lightbox-frame")
                        .max_w(px(1080.0))
                        .max_h(px(720.0))
                        .p_2()
                        .rounded(px(10.0))
                        .bg(rgba(0x111316E6))
                        .border_1()
                        .border_color(rgba(0xFFFFFF22))
                        .shadow_lg()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            img(SharedString::from(media.asset_key.clone()))
                                .max_w(px(1060.0))
                                .max_h(px(700.0))
                                .rounded(px(6.0))
                                .object_fit(ObjectFit::Contain),
                        ),
                ),
        )
        // Subtle footer hint
        .child(
            div()
                .text_size(px(11.0))
                .text_color(rgba(0xFFFFFF99))
                .child("Click backdrop or press Esc to close"),
        )
}

/// Open a native macOS file picker dialog via `osascript` (`POSIX path of (choose file)`).
///
/// Invoke this helper on a background thread (e.g. `cx.background_executor().spawn(...)` or
/// `std::thread::spawn`) so the GPUI 120Hz render thread is never blocked.
#[allow(dead_code)]
pub fn pick_file_dialog() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("osascript")
            .args([
                "-e",
                r#"POSIX path of (choose file with prompt "Select a file to upload to Slack")"#,
            ])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }
        let path_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Open a native macOS "Save As…" dialog via `osascript` and write `bytes` to the chosen path.
///
/// Invoke on a background thread so the GPUI thread is never blocked.
#[allow(dead_code)]
pub fn save_file_dialog(suggested_name: &str, bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let safe_name = sanitize_filename(suggested_name);
        let output = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv\nset defaultName to item 1 of argv\nPOSIX path of (choose file name with prompt \"Save media as\" default name defaultName)\nend run",
                "--",
                &safe_name,
            ])
            .output()
            .ok()?;

        if !output.status.success() {
            return None;
        }
        let dest = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if dest.is_empty() {
            return None;
        }
        let path = PathBuf::from(dest);
        std::fs::write(&path, bytes).ok()?;
        Some(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (suggested_name, bytes);
        None
    }
}

/// Read an image (PNG or TIFF converted to PNG) from the macOS system clipboard (`NSPasteboard`)
/// for `Cmd+V` screenshot pasting into the composer.
///
/// Returns `Some((filename, png_bytes))` when an image is present on the clipboard, or `None`
/// when the clipboard holds only text or is empty.
#[allow(dead_code)]
pub fn read_clipboard_png() -> Option<(String, Vec<u8>)> {
    #[cfg(target_os = "macos")]
    {
        let nanos = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
        let tmp_path = std::env::temp_dir().join(format!(
            "fast_slack_clipboard_{}_{}.png",
            std::process::id(),
            nanos
        ));
        let tmp_str = tmp_path.to_string_lossy().to_string();

        const JXA_CLIPBOARD_PNG: &str = r#"
ObjC.import("AppKit");
function run(argv) {
  var outPath = argv[0];
  var pb = $.NSPasteboard.generalPasteboard;
  var png = pb.dataForType($.NSPasteboardTypePNG);
  if (!png || png.isNil()) {
    var tiff = pb.dataForType($.NSPasteboardTypeTIFF);
    if (tiff && !tiff.isNil()) {
      var rep = $.NSBitmapImageRep.imageRepWithData(tiff);
      if (rep && !rep.isNil()) {
        png = rep.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $({}));
      }
    }
  }
  if (png && !png.isNil() && png.length > 0 && png.writeToFileAtomically(outPath, true)) {
    return "ok";
  }
  return "";
}
"#;

        let output = std::process::Command::new("osascript")
            .args(["-l", "JavaScript", "-e", JXA_CLIPBOARD_PNG, "--", &tmp_str])
            .output()
            .ok();

        let result = output.and_then(|out| {
            if !out.status.success() {
                return None;
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            if stdout.trim() != "ok" {
                return None;
            }
            let bytes = std::fs::read(&tmp_path).ok()?;
            if !is_valid_png_payload(&bytes, MAX_CLIPBOARD_PNG_BYTES) {
                return None;
            }
            let filename = format!(
                "clipboard-{}.png",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            );
            Some((filename, bytes))
        });

        let _ = std::fs::remove_file(&tmp_path);
        result
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Validate that a byte slice has the 8-byte PNG signature and fits within `max_bytes`.
#[allow(dead_code)]
pub fn is_valid_png_payload(bytes: &[u8], max_bytes: usize) -> bool {
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    bytes.len() >= PNG_MAGIC.len() && bytes.len() <= max_bytes && bytes.starts_with(PNG_MAGIC)
}

#[allow(dead_code)]
fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '"' | '\''))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "image.png".into()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_aspect_ratio_within_inline_bounds() {
        // Wide 16:9 image scales down to max width 380
        let (w, h) = compute_fit_dimensions(Some(1280), Some(720), 380.0, 260.0);
        assert!((w - 380.0).abs() < 0.01);
        assert!((h - 213.75).abs() < 0.01);

        // Tall portrait image scales down to max height 260
        let (w, h) = compute_fit_dimensions(Some(400), Some(800), 380.0, 260.0);
        assert!((w - 130.0).abs() < 0.01);
        assert!((h - 260.0).abs() < 0.01);

        // Small image is never upscaled
        let (w, h) = compute_fit_dimensions(Some(200), Some(120), 380.0, 260.0);
        assert!((w - 200.0).abs() < 0.01);
        assert!((h - 120.0).abs() < 0.01);

        // Unknown dimensions fall back safely within bounds
        let (w, h) = compute_fit_dimensions(None, None, 380.0, 260.0);
        assert!(w <= 380.0 && h <= 260.0);
    }

    #[test]
    fn validates_png_magic_and_size_bounds() {
        let valid = b"\x89PNG\r\n\x1a\nrest-of-image";
        assert!(is_valid_png_payload(valid, 1024));
        assert!(!is_valid_png_payload(valid, 10));
        assert!(!is_valid_png_payload(b"not a png file", 1024));
        assert!(!is_valid_png_payload(b"", 1024));
    }

    #[test]
    fn formats_file_sizes_and_sanitizes_filenames() {
        assert_eq!(format_file_size(0), "0 B");
        assert_eq!(format_file_size(512), "512 B");
        assert_eq!(format_file_size(4096), "4 KB");
        assert_eq!(format_file_size(2 * 1024 * 1024), "2.0 MB");

        assert_eq!(sanitize_filename("foo/bar:baz\".png"), "foobarbaz.png");
        assert_eq!(sanitize_filename("   "), "image.png");
    }

    #[test]
    fn lightbox_media_builds_from_attachment() {
        let att = MessageAttachment {
            id: "F01".into(),
            name: "screenshot.png".into(),
            mimetype: "image/png".into(),
            size: 120_000,
            url: Some("https://ws.slack.com/files/F01".into()),
            thumb_url: Some("https://files.slack.com/thumb.png".into()),
            thumb_asset_key: None,
            is_image: true,
            width: Some(1440),
            height: Some(900),
        };
        let media = LightboxMedia::from_attachment(&att);
        assert_eq!(media.title, "screenshot.png");
        assert_eq!(media.asset_key, "remote/file/F01");
        assert_eq!(media.width, Some(1440));
        assert_eq!(media.height, Some(900));
    }
}
