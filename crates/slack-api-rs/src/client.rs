use crate::auth::SlackCredentials;
use crate::models::*;
use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};

const USER_AGENT: &str = "fast-slack-rust/0.1.0";

#[derive(Clone)]
pub struct SlackApiClient {
    pub(crate) creds: Arc<SlackCredentials>,
    pub(crate) http: Client,
    events_tx: broadcast::Sender<SlackSocketEvent>,
    shutdown_tx: Arc<watch::Sender<bool>>,
}

impl SlackApiClient {
    pub fn new(creds: SlackCredentials) -> Result<Self> {
        let http = Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .context("build Slack reqwest client")?;

        let (events_tx, _) = broadcast::channel(512);
        let (shutdown_tx, _) = watch::channel(false);

        Ok(Self {
            creds: Arc::new(creds),
            http,
            events_tx,
            shutdown_tx: Arc::new(shutdown_tx),
        })
    }

    pub fn creds(&self) -> &SlackCredentials {
        &self.creds
    }

    pub fn subscribe(&self) -> broadcast::Receiver<SlackSocketEvent> {
        self.events_tx.subscribe()
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub(crate) async fn get_json<T: DeserializeOwned>(&self, method: &str, query: &[(&str, String)]) -> Result<T> {
        let url = format!("{}/{method}", self.creds.base_url.trim_end_matches('/'));
        if self.creds.trace_wire {
            info!(
                method = "GET",
                endpoint = %method,
                ?query,
                "[SLACK WIRE HTTP ->]"
            );
        }
        let resp = self
            .http
            .get(&url)
            .bearer_auth(&self.creds.api_token)
            .query(query)
            .send()
            .await
            .with_context(|| format!("GET {method}"))?;

        self.decode_response(method, resp).await
    }

    pub(crate) async fn post_json<T: DeserializeOwned>(
        &self,
        method: &str,
        bearer: &str,
        body: Option<&Value>,
    ) -> Result<T> {
        let url = format!("{}/{method}", self.creds.base_url.trim_end_matches('/'));
        if self.creds.trace_wire {
            info!(
                method = "POST",
                endpoint = %method,
                body = %body.map(|v| v.to_string()).unwrap_or_else(|| "{}".into()),
                "[SLACK WIRE HTTP ->]"
            );
        }
        let mut req = self.http.post(&url).bearer_auth(bearer);
        if let Some(b) = body {
            req = req.json(b);
        } else {
            req = req.header("Content-Type", "application/x-www-form-urlencoded");
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("POST {method}"))?;

        self.decode_response(method, resp).await
    }

    pub(crate) async fn decode_response<T: DeserializeOwned>(
        &self,
        method: &str,
        resp: reqwest::Response,
    ) -> Result<T> {
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|h| h.to_str().ok())
            .map(str::to_string);
        let body = resp
            .text()
            .await
            .with_context(|| format!("{method}: read response body"))?;

        if self.creds.trace_wire {
            let preview_end = body.floor_char_boundary(800);
            let suffix = if preview_end < body.len() { "...(truncated)" } else { "" };
            let safe_preview = redact_wire_secrets(&body[..preview_end]);
            info!(
                endpoint = %method,
                status = %status,
                body = %format!("{safe_preview}{suffix}"),
                "[SLACK WIRE HTTP <-]"
            );
        }

        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
            bail!(
                "{method} rate-limited (429, retry-after={}): {body}",
                retry_after.as_deref().unwrap_or("?")
            );
        }
        if !status.is_success() {
            bail!("{method} HTTP error ({status}): {body}");
        }

        serde_json::from_str(&body).with_context(|| {
            let end = body.floor_char_boundary(300);
            format!("{method}: decode JSON response: {}", &body[..end])
        })
    }

    /// Verify token & fetch workspace/user identity (`POST /api/auth.test`).
    pub async fn auth_test(&self) -> Result<AuthTestResponse> {
        let resp: AuthTestResponse = self
            .post_json("auth.test", &self.creds.api_token, None)
            .await?;
        if !resp.ok {
            bail!(
                "auth.test failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }

    /// List workspace members (`GET /api/users.list`).
    pub async fn list_users(&self) -> Result<Vec<SlackUser>> {
        let mut all = Vec::new();
        let mut cursor = String::new();
        for _ in 0..10 {
            let mut query = vec![("limit", "200".to_string())];
            if !cursor.is_empty() {
                query.push(("cursor", cursor.clone()));
            }
            let resp: UsersListResponse = self.get_json("users.list", &query).await?;
            if !resp.ok {
                bail!(
                    "users.list failed: {}",
                    resp.error.as_deref().unwrap_or("unknown_error")
                );
            }
            all.extend(resp.members);
            let next = resp
                .response_metadata
                .map(|m| m.next_cursor)
                .unwrap_or_default();
            if next.is_empty() {
                break;
            }
            cursor = next;
        }
        Ok(all)
    }

    /// List accessible channels, private groups, and DMs (`GET /api/conversations.list`).
    pub async fn list_conversations(&self, types: &str) -> Result<Vec<SlackConversation>> {
        let mut all = Vec::new();
        let mut cursor = String::new();
        for _ in 0..10 {
            let mut query = vec![
                ("types", types.to_string()),
                ("exclude_archived", "true".to_string()),
                ("limit", "200".to_string()),
            ];
            if !cursor.is_empty() {
                query.push(("cursor", cursor.clone()));
            }
            let resp: ConversationsListResponse = self.get_json("conversations.list", &query).await?;
            if !resp.ok {
                bail!(
                    "conversations.list failed: {}",
                    resp.error.as_deref().unwrap_or("unknown_error")
                );
            }
            all.extend(resp.channels);
            let next = resp
                .response_metadata
                .map(|m| m.next_cursor)
                .unwrap_or_default();
            if next.is_empty() {
                break;
            }
            cursor = next;
        }
        Ok(all)
    }

    /// Fetch recent messages for a channel in chronological (oldest-first) order.
    pub async fn conversations_history(
        &self,
        channel: &str,
        limit: u32,
    ) -> Result<Vec<SlackApiMessage>> {
        Ok(self
            .conversations_history_page(channel, limit, None)
            .await?
            .messages)
    }

    /// Fetch a paginated slice of messages in chronological (oldest-first) order.
    pub async fn conversations_history_page(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<HistoryPage> {
        let mut query = vec![
            ("channel", channel.to_string()),
            ("limit", limit.to_string()),
        ];
        if let Some(c) = cursor.filter(|s| !s.is_empty()) {
            query.push(("cursor", c.to_string()));
        }
        let resp: ConversationsHistoryResponse =
            self.get_json("conversations.history", &query).await?;
        if !resp.ok {
            bail!(
                "conversations.history({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        let mut messages = resp.messages;
        messages.reverse();
        let next_cursor = resp
            .response_metadata
            .map(|m| m.next_cursor)
            .filter(|s| !s.is_empty());
        Ok(HistoryPage {
            messages,
            has_more: resp.has_more && next_cursor.is_some(),
            next_cursor,
        })
    }

    /// Edit an existing message (`POST /api/chat.update`).
    pub async fn update_message(
        &self,
        channel: &str,
        ts: &str,
        text: &str,
    ) -> Result<ChatPostMessageResponse> {
        let body = json!({
            "channel": channel,
            "ts": ts,
            "text": text,
        });
        let resp: ChatPostMessageResponse = self
            .post_json("chat.update", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "chat.update({channel}, {ts}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }

    /// Delete an existing message (`POST /api/chat.delete`).
    pub async fn delete_message(&self, channel: &str, ts: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "ts": ts,
        });
        let resp: SlackOkResponse = self
            .post_json("chat.delete", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "chat.delete({channel}, {ts}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Join a public channel (`POST /api/conversations.join`).
    pub async fn join_conversation(&self, channel: &str) -> Result<SlackConversation> {
        let body = json!({ "channel": channel });
        let resp: ConversationResponse = self
            .post_json("conversations.join", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.join({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.channel
            .ok_or_else(|| anyhow!("conversations.join returned no channel"))
    }

    /// Create a new public or private channel (`POST /api/conversations.create`).
    pub async fn create_conversation(
        &self,
        name: &str,
        is_private: bool,
    ) -> Result<SlackConversation> {
        let body = json!({
            "name": name,
            "is_private": is_private,
        });
        let resp: ConversationResponse = self
            .post_json("conversations.create", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.create({name}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.channel
            .ok_or_else(|| anyhow!("conversations.create returned no channel"))
    }

    /// Open or resume a 1:1 DM with `user_id` (`POST /api/conversations.open`).
    pub async fn open_dm(&self, user_id: &str) -> Result<SlackConversation> {
        let body = json!({ "users": user_id });
        let resp: ConversationResponse = self
            .post_json("conversations.open", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.open({user_id}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        resp.channel
            .ok_or_else(|| anyhow!("conversations.open returned no channel"))
    }

    /// Fetch workspace custom emojis & aliases (`GET /api/emoji.list`).
    pub async fn list_emojis(&self) -> Result<HashMap<String, String>> {
        let resp: EmojiListResponse = self.get_json("emoji.list", &[]).await?;
        if !resp.ok {
            bail!(
                "emoji.list failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp.emoji)
    }

    /// Query online/away presence for a user (`GET /api/users.getPresence`).
    pub async fn get_user_presence(&self, user_id: &str) -> Result<bool> {
        let query = vec![("user", user_id.to_string())];
        let resp: UserPresenceResponse = self.get_json("users.getPresence", &query).await?;
        if !resp.ok {
            bail!(
                "users.getPresence({user_id}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp.presence == "active")
    }

    /// Download raw bytes (used for caching remote user avatars and custom emoji images).
    pub async fn download_bytes(&self, url: &str, send_auth: bool) -> Result<Vec<u8>> {
        self.download_bytes_bounded(url, send_auth, crate::files::DEFAULT_MAX_THUMB_BYTES)
            .await
    }

    /// Download raw bytes with a hard byte ceiling enforced both on `Content-Length` and
    /// incrementally while streaming chunks so oversized responses cannot spike memory.
    pub async fn download_bytes_bounded(
        &self,
        url: &str,
        send_auth: bool,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let cap = if max_bytes == 0 {
            crate::files::DEFAULT_MAX_THUMB_BYTES
        } else {
            max_bytes
        };
        let mut req = self.http.get(url);
        if send_auth {
            req = req.bearer_auth(&self.creds.api_token);
        }
        let mut resp = req.send().await.with_context(|| format!("GET {url}"))?;
        let status = resp.status();
        if !status.is_success() {
            bail!("GET {url} failed with HTTP {status}");
        }
        if let Some(content_len) = resp.content_length()
            && content_len > cap as u64
        {
            bail!("download rejected: Content-Length {content_len} exceeds {cap} byte limit");
        }
        let initial_cap = resp
            .content_length()
            .map(|n| (n as usize).min(cap))
            .unwrap_or(0);
        let mut buf = Vec::with_capacity(initial_cap);
        while let Some(chunk) = resp
            .chunk()
            .await
            .with_context(|| format!("read response stream {url}"))?
        {
            if buf.len().saturating_add(chunk.len()) > cap {
                bail!("download rejected: streamed body exceeds {cap} byte limit");
            }
            buf.extend_from_slice(&chunk);
        }
        Ok(buf)
    }

    /// Fetch replies for a thread parent `ts` (excluding the parent message itself).
    pub async fn conversations_replies(
        &self,
        channel: &str,
        parent_ts: &str,
        limit: u32,
    ) -> Result<Vec<SlackApiMessage>> {
        let query = vec![
            ("channel", channel.to_string()),
            ("ts", parent_ts.to_string()),
            ("limit", limit.to_string()),
        ];
        let resp: ConversationsRepliesResponse =
            self.get_json("conversations.replies", &query).await?;
        if !resp.ok {
            bail!(
                "conversations.replies({channel}, {parent_ts}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp
            .messages
            .into_iter()
            .filter(|m| m.ts != parent_ts)
            .collect())
    }

    /// Send a message or thread reply (`POST /api/chat.postMessage`).
    pub async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
    ) -> Result<ChatPostMessageResponse> {
        let mut body = json!({
            "channel": channel,
            "text": text,
        });
        if let Some(ts) = thread_ts {
            body["thread_ts"] = json!(ts);
        }
        let resp: ChatPostMessageResponse = self
            .post_json("chat.postMessage", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "chat.postMessage({channel}) failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(resp)
    }

    /// Add an emoji reaction to a message (`POST /api/reactions.add`).
    pub async fn add_reaction(&self, channel: &str, timestamp: &str, name: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "timestamp": timestamp,
            "name": name,
        });
        let resp: SlackOkResponse = self
            .post_json("reactions.add", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("already_reacted") {
            bail!(
                "reactions.add failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Remove an emoji reaction from a message (`POST /api/reactions.remove`).
    pub async fn remove_reaction(&self, channel: &str, timestamp: &str, name: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "timestamp": timestamp,
            "name": name,
        });
        let resp: SlackOkResponse = self
            .post_json("reactions.remove", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok && resp.error.as_deref() != Some("no_reaction") {
            bail!(
                "reactions.remove failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Mark a conversation read up to `ts` (`POST /api/conversations.mark`).
    pub async fn mark_conversation(&self, channel: &str, ts: &str) -> Result<()> {
        let body = json!({
            "channel": channel,
            "ts": ts,
        });
        let resp: SlackOkResponse = self
            .post_json("conversations.mark", &self.creds.api_token, Some(&body))
            .await?;
        if !resp.ok {
            bail!(
                "conversations.mark failed: {}",
                resp.error.as_deref().unwrap_or("unknown_error")
            );
        }
        Ok(())
    }

    /// Request a short-lived Socket Mode WebSocket URL (`POST /api/apps.connections.open`).
    pub async fn apps_connections_open(&self) -> Result<String> {
        let resp: AppsConnectionsOpenResponse = self
            .post_json("apps.connections.open", &self.creds.app_token, None)
            .await?;
        if !resp.ok || resp.url.is_empty() {
            bail!(
                "apps.connections.open failed: {}",
                resp.error.as_deref().unwrap_or("missing_url")
            );
        }
        Ok(resp.url)
    }

    /// Open a persistent Socket Mode WebSocket to `wss-primary.slack.com`, wait for the
    /// initial `hello` frame, and spawn a background ACK + reconnect loop.
    pub async fn connect_socket_mode(&self) -> Result<String> {
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<String>>();
        let mut ready_tx = Some(ready_tx);

        let client = self.clone();
        let events_tx = self.events_tx.clone();
        let mut shutdown_rx = self.shutdown_tx.subscribe();

        tokio::spawn(async move {
            let mut backoff_ms = 500u64;
            let mut seen_ids = EventDeduper::new(256);

            loop {
                if *shutdown_rx.borrow() {
                    break;
                }

                let wss_url = match client.apps_connections_open().await {
                    Ok(u) => u,
                    Err(e) => {
                        warn!(error = %e, "Slack apps.connections.open failed");
                        if let Some(tx) = ready_tx.take() {
                            let _ = tx.send(Err(e));
                            break;
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => break,
                            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                        }
                        backoff_ms = (backoff_ms * 2).min(15_000);
                        continue;
                    }
                };

                debug!("connecting Slack Socket Mode WebSocket");
                let (ws_stream, _) = match connect_async(&wss_url).await {
                    Ok(s) => {
                        backoff_ms = 500;
                        s
                    }
                    Err(e) => {
                        warn!(error = %e, "Slack WSS connect failed");
                        if let Some(tx) = ready_tx.take() {
                            let _ = tx.send(Err(anyhow!("Slack WSS connect failed: {e}")));
                            break;
                        }
                        tokio::select! {
                            _ = shutdown_rx.changed() => break,
                            _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                        }
                        backoff_ms = (backoff_ms * 2).min(15_000);
                        continue;
                    }
                };

                let (mut sink, mut stream) = ws_stream.split();

                loop {
                    tokio::select! {
                        _ = shutdown_rx.changed() => {
                            let _ = sink.close().await;
                            return;
                        }
                        frame = stream.next() => {
                            let Some(frame) = frame else {
                                warn!("Slack Socket Mode stream closed by server");
                                break;
                            };
                            match frame {
                                Ok(WsMessage::Text(txt)) => {
                                    if client.creds.trace_wire {
                                        let safe_txt = redact_wire_secrets(&txt);
                                        info!(raw = %safe_txt, "[SLACK WIRE WSS <-]");
                                    } else {
                                        debug!(len = txt.len(), "Slack WSS frame");
                                    }

                                    match serde_json::from_str::<SocketEnvelope>(&txt) {
                                        Ok(env) => {
                                            // Mandatory ACK within 3s for any envelope carrying `envelope_id`
                                            if let Some(eid) = env.envelope_id.as_deref() {
                                                let ack = json!({ "envelope_id": eid }).to_string();
                                                if client.creds.trace_wire {
                                                    info!(raw = %ack, "[SLACK WIRE WSS -> ACK]");
                                                }
                                                if let Err(e) = sink.send(WsMessage::Text(ack.into())).await {
                                                    warn!(error = %e, "failed to send Slack Socket Mode ACK");
                                                    break;
                                                }
                                            }

                                            let (event_id, parsed) = parse_socket_envelope(&env);
                                            if let Some(id) = event_id
                                                && !seen_ids.insert(id)
                                            {
                                                debug!("skipping duplicate Slack event_id");
                                                continue;
                                            }

                                            if let Some(ev) = parsed {
                                                match &ev {
                                                    SlackSocketEvent::Hello { app_id, num_connections } => {
                                                        let label = format!(
                                                            "slack-wss:{}",
                                                            app_id.as_deref().unwrap_or("connected")
                                                        );
                                                        info!(
                                                            app_id = app_id.as_deref().unwrap_or("?"),
                                                            num_connections = num_connections.unwrap_or(1),
                                                            "Slack Socket Mode hello received"
                                                        );
                                                        if let Some(tx) = ready_tx.take() {
                                                            let _ = tx.send(Ok(label));
                                                        }
                                                    }
                                                    SlackSocketEvent::Disconnect { reason } => {
                                                        info!(
                                                            reason = reason.as_deref().unwrap_or("unspecified"),
                                                            "Slack Socket Mode disconnect requested; reconnecting"
                                                        );
                                                        let _ = events_tx.send(ev);
                                                        break;
                                                    }
                                                    _ => {}
                                                }
                                                let _ = events_tx.send(ev);
                                            }
                                        }
                                        Err(e) => {
                                            debug!(error = %e, raw = %txt, "unparsed Slack WSS text frame");
                                        }
                                    }
                                }
                                Ok(WsMessage::Ping(payload)) => {
                                    let _ = sink.send(WsMessage::Pong(payload)).await;
                                }
                                Ok(WsMessage::Close(_)) => {
                                    warn!("Slack WSS close frame received");
                                    break;
                                }
                                Err(e) => {
                                    warn!(error = %e, "Slack WSS read error");
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                tokio::select! {
                    _ = shutdown_rx.changed() => break,
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                }
                backoff_ms = (backoff_ms * 2).min(15_000);
            }
        });

        tokio::time::timeout(Duration::from_secs(15), ready_rx)
            .await
            .context("timed out waiting for Slack Socket Mode `hello`")?
            .context("Slack Socket Mode task dropped before `hello`")?
    }
}

struct EventDeduper {
    cap: usize,
    order: VecDeque<String>,
    set: HashSet<String>,
}

impl EventDeduper {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            order: VecDeque::with_capacity(cap),
            set: HashSet::with_capacity(cap),
        }
    }

    /// Returns `true` if `id` is newly seen, `false` if duplicate.
    fn insert(&mut self, id: String) -> bool {
        if !self.set.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id);
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        true
    }
}

/// Scrub Slack tokens (`xapp-`, `xoxp-`, `xoxb-`) and Socket Mode `ticket=` query parameters
/// before logging `--trace-wire` payloads so secrets never appear in terminal logs.
pub(crate) fn redact_wire_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let next_secret = ["xapp-", "xoxp-", "xoxb-", "ticket="]
            .iter()
            .filter_map(|needle| rest.find(needle).map(|pos| (pos, *needle)))
            .min_by_key(|(pos, _)| *pos);

        let Some((pos, needle)) = next_secret else {
            out.push_str(rest);
            break;
        };

        out.push_str(&rest[..pos]);
        out.push_str(needle);
        out.push_str("[REDACTED]");

        let after_prefix = &rest[pos + needle.len()..];
        let secret_len = after_prefix
            .find(|c: char| {
                !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            })
            .unwrap_or(after_prefix.len());
        rest = &after_prefix[secret_len..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_deduper_evicts_oldest() {
        let mut d = EventDeduper::new(2);
        assert!(d.insert("Ev1".into()));
        assert!(!d.insert("Ev1".into()));
        assert!(d.insert("Ev2".into()));
        assert!(d.insert("Ev3".into()));
        // Ev1 was evicted when Ev3 entered
        assert!(d.insert("Ev1".into()));
    }

    #[test]
    fn redact_wire_secrets_masks_tokens_and_wss_tickets() {
        let sample = r#"{"ok":true,"url":"wss://wss-primary.slack.com/link/?ticket=abc123-SECRET_456&app_id=A01","t":"xoxp-111-222-secret","a":"xapp-1-A01-secret","b":"xoxb-999-secret"}"#;
        let scrubbed = redact_wire_secrets(sample);
        assert!(!scrubbed.contains("abc123-SECRET_456"));
        assert!(!scrubbed.contains("111-222-secret"));
        assert!(!scrubbed.contains("1-A01-secret"));
        assert!(!scrubbed.contains("999-secret"));
        assert!(scrubbed.contains("ticket=[REDACTED]&app_id=A01"));
        assert!(scrubbed.contains("xoxp-[REDACTED]"));
        assert!(scrubbed.contains("xapp-[REDACTED]"));
        assert!(scrubbed.contains("xoxb-[REDACTED]"));
    }
}
