# ADR-0004: Native Rust Slack Web API + Socket Mode Client (`slack-api-rs`)

- **Status:** Proposed (POC on branch `feat/slack-api-poc`)
- **Date:** 2026-12-24
- **Decision:** Add an optional native Rust Slack backend crate (`crates/slack-api-rs`) targeting Slack's **official Web API (HTTPS) + Socket Mode (WSS)** so `fast_slack` can send and receive real messages bidirectionally with `/Applications/Slack.app` in a real Slack workspace, with live wire-traffic tracing (`SLACK_TRACE_WIRE=1`).

---

## 1. Two Possible Protocols — Comparison

### A. Slack First-Party Desktop/Web Client Protocol (Internal / Undocumented)
How `/Applications/Slack.app` (Electron/Chromium) communicates over the wire:
- **Auth:** Browser session token (`xoxc-...`) paired with an `HttpOnly` cookie (`d=xoxd-...`), persisted in Chromium's encrypted storage / macOS Keychain.
- **Bootstrap:** `POST https://<team>.slack.com/api/client.boot` (or `client.userBoot` / `client.counts`) returns workspace metadata, channels, unreads, and edge endpoints.
- **Edge & History:** Reads route through `https://edgeapi.slack.com/cache/<team_id>/...` and `https://<team>.slack.com/api/conversations.history` / `conversations.view`.
- **Sending:** `POST https://<team>.slack.com/api/chat.postMessage` (multipart or JSON with `xoxc-` token + `d` cookie + `client_msg_id` UUID).
- **Real-time Receive:** Persistent WebSocket to `wss://wss-primary.slack.com/?token=xoxc-...&...` (served through Slack's global Envoy edge PoPs) carrying RTM-style JSON frames (`type: "message"`, `"user_typing"`, `"reaction_added"`, `"channel_marked"`).
- **Why we do NOT use this path:** Extracting `xoxc`/`d` cookies from `/Applications/Slack.app` or MITMing its TLS session relies on undocumented internal APIs, bypasses session storage boundaries, and violates Slack's Terms of Service.

### B. Official Slack Platform API — Web API + Socket Mode (Chosen)
100% documented, free on a standard free Slack workspace, zero public webhook server / ngrok needed, and uses the exact same `wss-primary.slack.com` WebSocket infrastructure and `chat.postMessage` / `conversations.*` HTTP endpoints:

| Capability | Endpoint / Transport | Auth Token |
|---|---|---|
| Identity & Workspace | `POST https://slack.com/api/auth.test` | `xoxp-...` or `xoxb-...` |
| Users & Profiles | `GET https://slack.com/api/users.list` | `xoxp-...` or `xoxb-...` |
| Channels / Groups / DMs | `GET https://slack.com/api/conversations.list` (`types=public_channel,private_channel,im,mpim`) | `xoxp-...` or `xoxb-...` |
| Channel History | `GET https://slack.com/api/conversations.history` (`channel`, `limit`) | `xoxp-...` or `xoxb-...` |
| Thread Replies | `GET https://slack.com/api/conversations.replies` (`channel`, `ts`, `limit`) | `xoxp-...` or `xoxb-...` |
| Send Message / Reply | `POST https://slack.com/api/chat.postMessage` (`channel`, `text`, optional `thread_ts`) | `xoxp-...` or `xoxb-...` |
| Reactions | `POST https://slack.com/api/reactions.add` / `reactions.remove` (`channel`, `timestamp`, `name`) | `xoxp-...` or `xoxb-...` |
| Mark Read | `POST https://slack.com/api/conversations.mark` (`channel`, `ts`) | `xoxp-...` |
| Open Real-Time WSS | `POST https://slack.com/api/apps.connections.open` | `xapp-...` (`connections:write`) |

---

## 2. Exact Wire Shapes (HTTP & WebSocket)

### 2.1 HTTP Request / Response Convention
Every Slack Web API method returns HTTP `200 OK` (except rate limits `429` with `Retry-After`) with a JSON envelope containing `"ok": true | false`:

**Send message (`POST https://slack.com/api/chat.postMessage`):**
```http
POST /api/chat.postMessage HTTP/1.1
Host: slack.com
Authorization: Bearer xoxp-... (or xoxb-...)
Content-Type: application/json; charset=utf-8

{
  "channel": "C0123456789",
  "text": "Hello from native Rust Slack!",
  "thread_ts": "1735060000.000100"
}
```
**Response:**
```json
{
  "ok": true,
  "channel": "C0123456789",
  "ts": "1735060123.000200",
  "message": {
    "type": "message",
    "user": "U0123456789",
    "text": "Hello from native Rust Slack!",
    "ts": "1735060123.000200"
  }
}
```

### 2.2 Socket Mode Real-Time WebSocket Lifecycle
1. **Ticket Handshake:**
   ```http
   POST /api/apps.connections.open HTTP/1.1
   Host: slack.com
   Authorization: Bearer xapp-1-...
   Content-Type: application/x-www-form-urlencoded
   ```
   Returns:
   ```json
   {
     "ok": true,
     "url": "wss://wss-primary.slack.com/link/?ticket=...&app_id=A0123456789"
   }
   ```
2. **Connect WSS** to `url` (optionally append `&debug_reconnects=true` while testing).
3. **Server `hello` frame:**
   ```json
   {
     "type": "hello",
     "num_connections": 1,
     "debug_info": { "host": "applink-...", "approximate_connection_time": 18060 },
     "connection_info": { "app_id": "A0123456789" }
   }
   ```
4. **Incoming `events_api` envelope (e.g. message typed in `/Applications/Slack.app`):**
   ```json
   {
     "envelope_id": "dbdd0ef3-1543-4f94-bfb4-133d0e6c1545",
     "type": "events_api",
     "accepts_response_payload": false,
     "payload": {
       "team_id": "T0123456789",
       "type": "event_callback",
       "event_id": "Ev0123456789",
       "event": {
         "type": "message",
         "channel": "C0123456789",
         "user": "U0123456789",
         "text": "Hello from native Slack.app!",
         "ts": "1735060200.000300",
         "event_ts": "1735060200.000300",
         "channel_type": "channel"
       }
     }
   }
   ```
5. **Mandatory ACK (must be sent back on the same WSS within 3 seconds):**
   ```json
   { "envelope_id": "dbdd0ef3-1543-4f94-bfb4-133d0e6c1545" }
   ```
6. **Graceful Refresh (`disconnect` frame):** Slack periodically sends `{"type":"disconnect","reason":"refresh_requested"}`. The client immediately calls `apps.connections.open` for a fresh ticket and reconnects with exponential backoff.

---

## 3. Mapping Slack → `fast-slack-core`

| Slack Concept | `fast-slack-core` Model |
|---|---|
| `team_id` / `team` (`auth.test`) | `WorkspaceInfo` (`id`, `name`, `short_name`, `domain`) |
| `channel.id` (`C...` / `G...` / `D...`) | `SlackChannel.id` + `ChannelKind` (`is_im` → `Dm`, `is_private`/`is_group` → `Private`, else `Public`) |
| `message.ts` (`"1735060200.000300"`) | `SlackMessage.id` (channel-unique ID) + parsed into local `display_time` / `date_label` |
| `message.thread_ts` (when `!= ts`) | `SlackMessage.parent_id` |
| `message.reply_count` | `SlackMessage.reply_count` |
| `message.reactions` (`name`, `count`, `users`) | `Vec<MessageReaction>` |
| `reaction_added` / `reaction_removed` | Re-fetch or patch reactions on target `(channel, item.ts)` → `BackendUpdate::MessageUpdated` |

### Token Modes for Single-User Test Workspace
- **Bot mode (`SLACK_BOT_TOKEN=xoxb-...` + `SLACK_APP_TOKEN=xapp-...`, or `--slack-as-bot`):** Messages sent from `fast_slack` appear as the Bot ("Rust Slack POC"), while messages you type in `/Applications/Slack.app` appear as you — ideal for a 2-sided chat test in a 1-person workspace! Invite the app to `#general` or DM the app directly in Slack.app.
- **User mode (`SLACK_USER_TOKEN=xoxp-...` + `SLACK_APP_TOKEN=xapp-...`):** `fast_slack` sees all your channels, private groups, and personal DMs (including your self-DM), and posts directly as your Slack user account.

---

## 4. Wire Traffic Inspection
Set `SLACK_TRACE_WIRE=1` (or pass `--trace-wire`) to log every outgoing Slack HTTP request/response JSON and every inbound/outbound Socket Mode WebSocket frame directly to stderr/tracing (with Bearer tokens redacted).
