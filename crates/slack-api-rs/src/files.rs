use crate::client::SlackApiClient;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tracing::info;

/// Default hard memory cap (8 MiB) for inline image thumbnail downloads.
pub const DEFAULT_MAX_THUMB_BYTES: usize = 8 * 1024 * 1024;

/// Response from `POST /api/files.getUploadURLExternal`.
#[derive(Debug, Clone, Deserialize)]
pub struct UploadUrlExternalResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub upload_url: String,
    #[serde(default)]
    pub file_id: String,
}

/// Individual completed file reference returned by `files.completeUploadExternal`.
#[derive(Debug, Clone, Deserialize)]
pub struct CompleteUploadFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
}

/// Response from `POST /api/files.completeUploadExternal`.
#[derive(Debug, Clone, Deserialize)]
pub struct CompleteUploadResponse {
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub files: Vec<CompleteUploadFile>,
}

/// Structured link unfurl / legacy attachment parsed from Slack's `message.attachments` JSON.
/// Mirrors `fast_slack_core::MessageUnfurl` field-for-field for clean Wave 2 mapping.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedUnfurl {
    pub service_name: Option<String>,
    pub title: Option<String>,
    pub title_link: Option<String>,
    pub text: Option<String>,
    pub fallback: Option<String>,
    pub color: Option<String>,
    pub image_url: Option<String>,
    pub thumb_url: Option<String>,
    pub footer: Option<String>,
}

/// Structured Block Kit element parsed from Slack's `message.blocks` JSON.
/// Mirrors `fast_slack_core::BlockCard` variant-for-variant for clean Wave 2 mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParsedBlockCard {
    Header {
        text: String,
    },
    Section {
        text: Option<String>,
        fields: Vec<String>,
        accessory_image_url: Option<String>,
        accessory_alt_text: Option<String>,
    },
    Divider,
    Context {
        elements: Vec<String>,
    },
    Image {
        image_url: String,
        alt_text: String,
        title: Option<String>,
    },
}

/// Encode `files.getUploadURLExternal` parameters as `application/x-www-form-urlencoded`.
/// Slack's `files.getUploadURLExternal` endpoint requires form-urlencoded (not JSON) parameters.
pub fn encode_upload_url_external_form(filename: &str, length: usize) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("filename", filename)
        .append_pair("length", &length.to_string())
        .finish()
}

/// Build the JSON request body for `POST /api/files.completeUploadExternal`.
pub fn build_complete_upload_payload(
    file_id: &str,
    title: Option<&str>,
    channel_id: &str,
    thread_ts: Option<&str>,
    initial_comment: Option<&str>,
) -> Value {
    let mut file_obj = json!({ "id": file_id });
    if let Some(t) = title.map(str::trim).filter(|s| !s.is_empty()) {
        file_obj["title"] = json!(t);
    }

    let mut body = json!({
        "files": [file_obj],
    });
    if !channel_id.trim().is_empty() {
        body["channel_id"] = json!(channel_id);
    }
    if let Some(ts) = thread_ts.map(str::trim).filter(|s| !s.is_empty()) {
        body["thread_ts"] = json!(ts);
    }
    if let Some(comment) = initial_comment.map(str::trim).filter(|s| !s.is_empty()) {
        body["initial_comment"] = json!(comment);
    }
    body
}

/// Guess a reasonable `Content-Type` header from a filename extension.
pub fn guess_mime_type(filename: &str) -> &'static str {
    let ext = filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        Some("txt" | "log" | "md") => "text/plain; charset=utf-8",
        Some("json") => "application/json",
        Some("csv") => "text/csv; charset=utf-8",
        Some("zip") => "application/zip",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

impl SlackApiClient {
    /// Step 1 of Slack's external file upload flow (`POST /api/files.getUploadURLExternal`).
    ///
    /// Uses `application/x-www-form-urlencoded` with `filename` and `length` as required by Slack.
    #[allow(dead_code)]
    pub async fn get_upload_url_external(
        &self,
        filename: &str,
        length: usize,
    ) -> Result<UploadUrlExternalResponse> {
        if filename.trim().is_empty() {
            bail!("files.getUploadURLExternal requires a non-empty filename");
        }
        if length == 0 {
            bail!("files.getUploadURLExternal requires length > 0");
        }

        let url = format!(
            "{}/files.getUploadURLExternal",
            self.creds.base_url.trim_end_matches('/')
        );
        let form_body = encode_upload_url_external_form(filename, length);

        if self.creds.trace_wire {
            info!(
                method = "POST",
                endpoint = "files.getUploadURLExternal",
                filename = %filename,
                length,
                "[SLACK WIRE HTTP ->]"
            );
        }

        let resp = self
            .http
            .post(&url)
            .bearer_auth(&self.creds.api_token)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(form_body)
            .send()
            .await
            .context("POST files.getUploadURLExternal")?;

        let parsed: UploadUrlExternalResponse = self
            .decode_response("files.getUploadURLExternal", resp)
            .await?;

        if !parsed.ok || parsed.upload_url.is_empty() || parsed.file_id.is_empty() {
            bail!(
                "files.getUploadURLExternal failed: {}",
                parsed.error.as_deref().unwrap_or("missing_upload_url")
            );
        }
        Ok(parsed)
    }

    /// Step 2 of Slack's external file upload flow: POST raw bytes to Slack's presigned `upload_url`.
    ///
    /// Intentionally omits the Slack Bearer header since presigned URLs embed their own auth.
    #[allow(dead_code)]
    pub async fn upload_bytes_to_external_url(
        &self,
        upload_url: &str,
        filename: &str,
        bytes: Vec<u8>,
    ) -> Result<()> {
        let len = bytes.len();
        let content_type = guess_mime_type(filename);

        if self.creds.trace_wire {
            info!(
                method = "POST",
                endpoint = "files.upload_external_bytes",
                filename = %filename,
                length = len,
                content_type = %content_type,
                "[SLACK WIRE HTTP ->]"
            );
        }

        let resp = self
            .http
            .post(upload_url)
            .header("Content-Type", content_type)
            .body(bytes)
            .send()
            .await
            .context("POST external file upload URL")?;

        let status = resp.status();
        if !status.is_success() {
            let err_body = resp.text().await.unwrap_or_default();
            let end = err_body.floor_char_boundary(300);
            bail!(
                "external file upload failed ({status}): {}",
                &err_body[..end]
            );
        }
        Ok(())
    }

    /// Step 3 of Slack's external file upload flow (`POST /api/files.completeUploadExternal`).
    #[allow(dead_code)]
    pub async fn complete_upload_external(
        &self,
        file_id: &str,
        title: Option<&str>,
        channel_id: &str,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> Result<CompleteUploadResponse> {
        let body =
            build_complete_upload_payload(file_id, title, channel_id, thread_ts, initial_comment);
        let resp: CompleteUploadResponse = self
            .post_json(
                "files.completeUploadExternal",
                &self.creds.api_token,
                Some(&body),
            )
            .await?;

        if !resp.ok {
            bail!(
                "files.completeUploadExternal failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }

    /// High-level convenience helper executing Slack's full 3-step external file upload pipeline
    /// and returning the uploaded Slack `file_id`.
    #[allow(dead_code)]
    pub async fn upload_file(
        &self,
        channel_id: &str,
        filename: &str,
        bytes: Vec<u8>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> Result<String> {
        if bytes.is_empty() {
            bail!("cannot upload empty file `{filename}`");
        }
        let ext = self.get_upload_url_external(filename, bytes.len()).await?;
        self.upload_bytes_to_external_url(&ext.upload_url, filename, bytes)
            .await?;
        let completed = self
            .complete_upload_external(
                &ext.file_id,
                Some(filename),
                channel_id,
                thread_ts,
                initial_comment,
            )
            .await?;

        Ok(completed
            .files
            .into_iter()
            .next()
            .map(|f| f.id)
            .filter(|id| !id.is_empty())
            .unwrap_or(ext.file_id))
    }

    /// Download a private Slack image/thumbnail using Bearer auth while enforcing a hard byte cap
    /// (defaults to [`DEFAULT_MAX_THUMB_BYTES`] = 8 MiB when `max_bytes == 0`).
    ///
    /// Enforces the ceiling both before streaming (via `Content-Length`) and incrementally while
    /// reading chunks so chunked responses cannot exceed the RAM budget.
    #[allow(dead_code)]
    pub async fn download_private_thumb(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let cap = if max_bytes == 0 {
            DEFAULT_MAX_THUMB_BYTES
        } else {
            max_bytes
        };

        let mut resp = self
            .http
            .get(url)
            .bearer_auth(&self.creds.api_token)
            .send()
            .await
            .with_context(|| format!("GET private thumb {url}"))?;

        let status = resp.status();
        if !status.is_success() {
            bail!("GET private thumb failed with HTTP {status}");
        }

        if let Some(content_len) = resp.content_length()
            && content_len > cap as u64
        {
            bail!(
                "private thumbnail rejected: Content-Length {content_len} exceeds {cap} byte limit"
            );
        }

        let initial_cap = resp
            .content_length()
            .map(|n| (n as usize).min(cap))
            .unwrap_or(0);
        let mut buf = Vec::with_capacity(initial_cap);

        while let Some(chunk) = resp
            .chunk()
            .await
            .with_context(|| format!("read private thumb stream {url}"))?
        {
            if buf.len().saturating_add(chunk.len()) > cap {
                bail!("private thumbnail rejected: streamed body exceeds {cap} byte limit");
            }
            buf.extend_from_slice(&chunk);
        }

        Ok(buf)
    }
}

/// Extract structured link unfurls and Block Kit cards from raw Slack message `attachments`
/// and `blocks` JSON arrays.
#[allow(dead_code)]
pub fn parse_message_unfurls_and_blocks(
    raw_attachments: &[Value],
    raw_blocks: &[Value],
) -> (Vec<ParsedUnfurl>, Vec<ParsedBlockCard>) {
    (parse_unfurls(raw_attachments), parse_block_cards(raw_blocks))
}

/// Parse Slack's `message.attachments` JSON array into structured [`ParsedUnfurl`] cards.
#[allow(dead_code)]
pub fn parse_unfurls(raw_attachments: &[Value]) -> Vec<ParsedUnfurl> {
    let mut out = Vec::new();
    for att in raw_attachments {
        let Some(obj) = att.as_object() else {
            continue;
        };

        let service_name = non_empty_str(obj.get("service_name"))
            .or_else(|| non_empty_str(obj.get("author_name")));
        let title = non_empty_str(obj.get("title"));
        let title_link = non_empty_str(obj.get("title_link"))
            .or_else(|| non_empty_str(obj.get("from_url")))
            .or_else(|| non_empty_str(obj.get("original_url")));

        let mut text_parts = Vec::new();
        if let Some(pretext) = non_empty_str(obj.get("pretext")) {
            text_parts.push(pretext);
        }
        if let Some(body) = non_empty_str(obj.get("text")) {
            text_parts.push(body);
        }
        if let Some(fields) = obj.get("fields").and_then(Value::as_array) {
            for field in fields {
                let f_title = non_empty_str(field.get("title"));
                let f_val = non_empty_str(field.get("value"));
                match (f_title, f_val) {
                    (Some(k), Some(v)) => text_parts.push(format!("*{k}*: {v}")),
                    (None, Some(v)) => text_parts.push(v),
                    (Some(k), None) => text_parts.push(format!("*{k}*")),
                    (None, None) => {}
                }
            }
        }
        let text = if text_parts.is_empty() {
            None
        } else {
            Some(text_parts.join("\n"))
        };

        let fallback = non_empty_str(obj.get("fallback"));
        let color = non_empty_str(obj.get("color"));
        let image_url = non_empty_str(obj.get("image_url"));
        let thumb_url = non_empty_str(obj.get("thumb_url"));
        let footer = non_empty_str(obj.get("footer"));

        if title.is_none()
            && text.is_none()
            && fallback.is_none()
            && image_url.is_none()
            && thumb_url.is_none()
        {
            continue;
        }

        out.push(ParsedUnfurl {
            service_name,
            title,
            title_link,
            text,
            fallback,
            color,
            image_url,
            thumb_url,
            footer,
        });
    }
    out
}

/// Parse Slack's `message.blocks` JSON array into structured [`ParsedBlockCard`] elements.
///
/// Supports `header`, `section` (with text, fields, and image accessory), `divider`, `context`,
/// and `image` blocks. Intentionally skips `rich_text` blocks (which duplicate plain `msg.text`)
/// and ignores unrecognized block types safely.
#[allow(dead_code)]
pub fn parse_block_cards(raw_blocks: &[Value]) -> Vec<ParsedBlockCard> {
    let mut out = Vec::new();
    for block in raw_blocks {
        let Some(kind) = block.get("type").and_then(Value::as_str) else {
            continue;
        };
        match kind {
            "header" => {
                if let Some(text) = extract_text_object(block.get("text")) {
                    out.push(ParsedBlockCard::Header { text });
                }
            }
            "section" => {
                let text = extract_text_object(block.get("text"));
                let fields: Vec<String> = block
                    .get("fields")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| extract_text_object(Some(v)))
                            .collect()
                    })
                    .unwrap_or_default();

                let (accessory_image_url, accessory_alt_text) = match block.get("accessory") {
                    Some(acc) if acc.get("type").and_then(Value::as_str) == Some("image") => (
                        non_empty_str(acc.get("image_url")),
                        non_empty_str(acc.get("alt_text")),
                    ),
                    _ => (None, None),
                };

                if text.is_some() || !fields.is_empty() || accessory_image_url.is_some() {
                    out.push(ParsedBlockCard::Section {
                        text,
                        fields,
                        accessory_image_url,
                        accessory_alt_text,
                    });
                }
            }
            "divider" => {
                out.push(ParsedBlockCard::Divider);
            }
            "context" => {
                let elements: Vec<String> = block
                    .get("elements")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|el| match el.get("type").and_then(Value::as_str) {
                                Some("mrkdwn" | "plain_text") => non_empty_str(el.get("text")),
                                Some("image") => non_empty_str(el.get("alt_text")),
                                _ => extract_text_object(Some(el)),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !elements.is_empty() {
                    out.push(ParsedBlockCard::Context { elements });
                }
            }
            "image" => {
                if let Some(image_url) = non_empty_str(block.get("image_url")) {
                    let alt_text = non_empty_str(block.get("alt_text")).unwrap_or_default();
                    let title = extract_text_object(block.get("title"));
                    out.push(ParsedBlockCard::Image {
                        image_url,
                        alt_text,
                        title,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

fn non_empty_str(val: Option<&Value>) -> Option<String> {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_text_object(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_string());
    }
    non_empty_str(v.get("text"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::SlackCredentials;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn test_client(base_url: String) -> SlackApiClient {
        SlackApiClient::new(SlackCredentials {
            api_token: "xoxp-test-token-123".into(),
            app_token: "xapp-1-test-app".into(),
            is_bot_token: false,
            trace_wire: false,
            base_url,
        })
        .expect("build test client")
    }

    #[test]
    fn encodes_upload_url_external_form_and_complete_payload() {
        let form = encode_upload_url_external_form("screen shot #1.png", 4096);
        assert!(form.contains("filename=screen+shot+%231.png"));
        assert!(form.contains("length=4096"));

        let payload = build_complete_upload_payload(
            "F0123ABC",
            Some("Architecture Diagram"),
            "C0999",
            Some("1735060200.000100"),
            Some("Here is the trace"),
        );
        assert_eq!(payload["files"][0]["id"], "F0123ABC");
        assert_eq!(payload["files"][0]["title"], "Architecture Diagram");
        assert_eq!(payload["channel_id"], "C0999");
        assert_eq!(payload["thread_ts"], "1735060200.000100");
        assert_eq!(payload["initial_comment"], "Here is the trace");

        let minimal = build_complete_upload_payload("F0999", None, "C01", None, Some("   "));
        assert_eq!(minimal["files"][0]["id"], "F0999");
        assert!(minimal["files"][0].get("title").is_none());
        assert!(minimal.get("thread_ts").is_none());
        assert!(minimal.get("initial_comment").is_none());
    }

    #[test]
    fn decodes_slack_upload_responses() {
        let url_json = json!({
            "ok": true,
            "upload_url": "https://files.slack.com/upload/v1/abc123",
            "file_id": "F07UPLOAD1"
        });
        let ext: UploadUrlExternalResponse =
            serde_json::from_value(url_json).expect("decode getUploadURLExternal");
        assert!(ext.ok);
        assert_eq!(ext.file_id, "F07UPLOAD1");
        assert!(ext.upload_url.starts_with("https://files.slack.com/"));

        let err_json = json!({
            "ok": false,
            "error": "missing_scope"
        });
        let err: UploadUrlExternalResponse =
            serde_json::from_value(err_json).expect("decode error response");
        assert!(!err.ok);
        assert_eq!(err.error.as_deref(), Some("missing_scope"));

        let complete_json = json!({
            "ok": true,
            "files": [
                { "id": "F07UPLOAD1", "title": "trace.png" }
            ]
        });
        let done: CompleteUploadResponse =
            serde_json::from_value(complete_json).expect("decode completeUploadExternal");
        assert!(done.ok);
        assert_eq!(done.files.len(), 1);
        assert_eq!(done.files[0].id, "F07UPLOAD1");
        assert_eq!(done.files[0].title, "trace.png");
    }

    #[test]
    fn parses_attachments_and_blocks_into_unfurls_and_cards() {
        let raw_attachments = vec![
            json!({
                "service_name": "GitHub",
                "title": "fast-slack PR #42",
                "title_link": "https://github.com/org/fast-slack/pull/42",
                "text": "Native Metal image viewer + Slack uploads",
                "color": "#2eb67d",
                "thumb_url": "https://avatars.githubusercontent.com/u/1",
                "footer": "github.com",
                "fields": [
                    { "title": "Checks", "value": "All green" }
                ]
            }),
            json!({
                "color": "#cccccc"
            }),
        ];

        let raw_blocks = vec![
            json!({
                "type": "header",
                "text": { "type": "plain_text", "text": "Release v0.2.0 Deployed" }
            }),
            json!({
                "type": "section",
                "text": { "type": "mrkdwn", "text": "*Production* rollout completed cleanly." },
                "fields": [
                    { "type": "mrkdwn", "text": "*Region*\nus-east-1" },
                    { "type": "mrkdwn", "text": "*Latency*\n8.2 ms" }
                ],
                "accessory": {
                    "type": "image",
                    "image_url": "https://cdn.example.com/badge.png",
                    "alt_text": "Deploy badge"
                }
            }),
            json!({ "type": "divider" }),
            json!({
                "type": "context",
                "elements": [
                    { "type": "mrkdwn", "text": "Triggered by @nash" },
                    { "type": "plain_text", "text": "commit 9bd7939" }
                ]
            }),
            json!({
                "type": "image",
                "image_url": "https://cdn.example.com/chart.png",
                "alt_text": "Memory chart",
                "title": { "type": "plain_text", "text": "RSS Footprint" }
            }),
            json!({
                "type": "rich_text",
                "elements": []
            }),
        ];

        let (unfurls, blocks) = parse_message_unfurls_and_blocks(&raw_attachments, &raw_blocks);

        assert_eq!(unfurls.len(), 1);
        assert_eq!(unfurls[0].service_name.as_deref(), Some("GitHub"));
        assert_eq!(unfurls[0].title.as_deref(), Some("fast-slack PR #42"));
        assert_eq!(
            unfurls[0].title_link.as_deref(),
            Some("https://github.com/org/fast-slack/pull/42")
        );
        assert!(
            unfurls[0]
                .text
                .as_deref()
                .unwrap_or("")
                .contains("*Checks*: All green")
        );
        assert_eq!(unfurls[0].color.as_deref(), Some("#2eb67d"));
        assert_eq!(unfurls[0].footer.as_deref(), Some("github.com"));

        assert_eq!(blocks.len(), 5);
        assert_eq!(
            blocks[0],
            ParsedBlockCard::Header {
                text: "Release v0.2.0 Deployed".into()
            }
        );
        assert_eq!(
            blocks[1],
            ParsedBlockCard::Section {
                text: Some("*Production* rollout completed cleanly.".into()),
                fields: vec!["*Region*\nus-east-1".into(), "*Latency*\n8.2 ms".into()],
                accessory_image_url: Some("https://cdn.example.com/badge.png".into()),
                accessory_alt_text: Some("Deploy badge".into()),
            }
        );
        assert_eq!(blocks[2], ParsedBlockCard::Divider);
        assert_eq!(
            blocks[3],
            ParsedBlockCard::Context {
                elements: vec!["Triggered by @nash".into(), "commit 9bd7939".into()]
            }
        );
        assert_eq!(
            blocks[4],
            ParsedBlockCard::Image {
                image_url: "https://cdn.example.com/chart.png".into(),
                alt_text: "Memory chart".into(),
                title: Some("RSS Footprint".into()),
            }
        );
    }

    #[tokio::test]
    async fn download_private_thumb_enforces_size_guard_and_auth() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut socket, _) = listener.accept().await.expect("accept");
                let mut req_buf = [0u8; 2048];
                let n = socket.read(&mut req_buf).await.expect("read req");
                let req = String::from_utf8_lossy(&req_buf[..n]);
                assert!(
                    req.contains("authorization: Bearer xoxp-test-token-123")
                        || req.contains("Authorization: Bearer xoxp-test-token-123"),
                    "missing bearer header in request: {req}"
                );

                if req.starts_with("GET /small ") {
                    let body = b"PNGDATA1234";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    socket.write_all(resp.as_bytes()).await.expect("write hdr");
                    socket.write_all(body).await.expect("write body");
                } else if req.starts_with("GET /huge-header ") {
                    let resp = "HTTP/1.1 200 OK\r\nContent-Length: 10000\r\nConnection: close\r\n\r\n";
                    socket.write_all(resp.as_bytes()).await.expect("write hdr");
                } else if req.starts_with("GET /huge-stream ") {
                    let body = vec![b'x'; 256];
                    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n";
                    socket.write_all(resp.as_bytes()).await.expect("write hdr");
                    let _ = socket.write_all(&body).await;
                }
            }
        });

        let client = test_client(format!("http://{addr}"));

        // 1. Under limit succeeds
        let ok = client
            .download_private_thumb(&format!("http://{addr}/small"), 64)
            .await
            .expect("small download should succeed");
        assert_eq!(ok, b"PNGDATA1234");

        // 2. Content-Length over limit rejected immediately
        let err_hdr = client
            .download_private_thumb(&format!("http://{addr}/huge-header"), 64)
            .await
            .expect_err("over-limit Content-Length must fail");
        assert!(err_hdr.to_string().contains("exceeds 64 byte limit"));

        // 3. Streamed body without Content-Length over limit rejected
        let err_stream = client
            .download_private_thumb(&format!("http://{addr}/huge-stream"), 64)
            .await
            .expect_err("over-limit streamed body must fail");
        assert!(err_stream.to_string().contains("exceeds 64 byte limit"));

        server.await.expect("server task");
    }

    #[tokio::test]
    async fn full_three_step_upload_file_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local addr");

        let server = tokio::spawn(async move {
            // Step 1: files.getUploadURLExternal
            {
                let (mut socket, _) = listener.accept().await.expect("accept step 1");
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.expect("read step 1");
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("POST /api/files.getUploadURLExternal "));
                assert!(req.contains("application/x-www-form-urlencoded"));
                assert!(req.contains("filename=clip.png&length=8"));

                let body = json!({
                    "ok": true,
                    "upload_url": format!("http://{addr}/presigned/upload"),
                    "file_id": "F999TEST"
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(resp.as_bytes()).await.expect("write step 1");
            }

            // Step 2: presigned raw POST (must NOT contain Slack Bearer token)
            {
                let (mut socket, _) = listener.accept().await.expect("accept step 2");
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.expect("read step 2");
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("POST /presigned/upload "));
                assert!(!req.contains("xoxp-test-token-123"));

                let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK";
                socket.write_all(resp.as_bytes()).await.expect("write step 2");
            }

            // Step 3: files.completeUploadExternal
            {
                let (mut socket, _) = listener.accept().await.expect("accept step 3");
                let mut buf = [0u8; 4096];
                let n = socket.read(&mut buf).await.expect("read step 3");
                let req = String::from_utf8_lossy(&buf[..n]);
                assert!(req.starts_with("POST /api/files.completeUploadExternal "));
                assert!(req.contains("F999TEST"));
                assert!(req.contains("C0123"));

                let body = json!({
                    "ok": true,
                    "files": [{ "id": "F999TEST", "title": "clip.png" }]
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                socket.write_all(resp.as_bytes()).await.expect("write step 3");
            }
        });

        let client = test_client(format!("http://{addr}/api"));
        let file_id = client
            .upload_file(
                "C0123",
                "clip.png",
                b"12345678".to_vec(),
                None,
                Some("Pasted screenshot"),
            )
            .await
            .expect("upload_file roundtrip");
        assert_eq!(file_id, "F999TEST");
        server.await.expect("server task");
    }
}
