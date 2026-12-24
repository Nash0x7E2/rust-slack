# Rust Slack (`experimental-slack-api`)

![Cold start comparison between Slack and Rust Slack](docs/assets/startup_comparison.gif)

An experiment to rebuild the macOS Slack desktop app in native Rust (zero Electron, zero WebViews) connected directly to the **real Slack Web API + Socket Mode** for live messaging, threads (`reply_broadcast`), reactions with hover tooltips, full emoji support (1,850+ Unicode emojis, jumbo emoji, skin tones, custom workspace emojis), live WYSIWYG Slack `mrkdwn` & `@mention` composer with collapsible formatting toolbar, red `New` unread divider & badges, clickable `@mention` Profile side panels, rich DMs tab, 120Hz resizable splitters, Block Kit & link unfurls, inline image previews + lightbox, file uploads (`Cmd+V` screenshot paste & `+` picker), server-side search, channel management, scheduled messages, macOS notifications & Dock badge, and an offline SQLite WAL cache with automatic outbox flush. Built with [GPUI](https://www.gpui.rs/) on Metal and a custom Rust Slack API client (`crates/slack-api-rs`).

## Benchmarks

Measured head-to-head against `/Applications/Slack.app` on an Apple M4 Pro (24 GB, macOS, both signed into the same live Slack workspace). Full methodology and `otool -L` linkage output are in [`docs/benchmarks/slack_vs_fast_slack.md`](docs/benchmarks/slack_vs_fast_slack.md).

| Metric | Slack (Electron) | Rust Slack (Native) | Diff |
|---|---:|---:|---:|
| Total RAM (RSS, all processes) | 855.5 MB | **106.8 MB** | 8.0× lower |
| Physical Memory (`footprint`) | 616.0 MB | **114.0 MB** | 5.4× lower |
| Cold Start (ready to use) | 2.95 s | **0.90 s** (50 ms first frame) | 3.3× faster |
| OS Processes | 7 | **1** | 7 → 1 |
| OS Threads | 139 | **13** | 10.7× fewer |
| Scroll Frame Time (`p50`) | Electron | **8.33 ms** | 120Hz Metal |
| App Size on Disk | 273.0 MB | **17.1 MB** | 16.0× smaller |
| WebView / JS Runtime Links | Chromium / Electron | **0** | Pure Metal |

## Setup

### Prerequisites
- macOS (Apple Silicon or Intel) with Xcode Command Line Tools
- Rust toolchain (`rustup` / `cargo`)
- A Slack workspace (a free test workspace works great)

### 1. Build & Launch

```bash
cargo build --release --bin fast_slack
./target/release/fast_slack
```

On first run (or anytime via `+ Add workspace` in the workspace switcher), Rust Slack opens its built-in **3-step onboarding screen**:

1. Click **Copy Manifest YAML** and **Open Slack Apps ↗** (`api.slack.com/apps?new_app=1`) → **From a manifest** → paste and install to your workspace (using [`docs/slack-app-manifest.yaml`](docs/slack-app-manifest.yaml)).
2. Generate an **App-Level Token** (`xapp-...` with `connections:write`) under **Basic Information → App-Level Tokens** and copy your **User Token** (`xoxp-...`) or **Bot Token** (`xoxb-...`) from **OAuth & Permissions**.
3. Paste your tokens (or click **Paste .env / Token** to auto-fill all fields from clipboard) and hit **Verify & Connect**.

Tokens are stored exclusively in **macOS Keychain** (`com.fast-slack.credentials`); only non-secret workspace metadata is saved in `~/Library/Application Support/fast_slack/workspaces.json`. A **Sign in with Slack (OAuth v2)** tab (local loopback `127.0.0.1` + PKCE S256) is also available in the same screen.

### 2. Optional CLI / `.slack/creds.env` Fallback

For headless CLI tools or quick dev switching, `.slack/creds.env` (gitignored) and environment variables are also read automatically:

```bash
mkdir -p .slack
cat <<'EOF' > .slack/creds.env
SLACK_APP_TOKEN="xapp-..."
SLACK_USER_TOKEN="xoxp-..."
SLACK_BOT_TOKEN="xoxb-..."
EOF
```

See [`docs/adr/0004-slack-api-protocol.md`](docs/adr/0004-slack-api-protocol.md) for the full Web API + Socket Mode wire protocol.

### Offline Cache & Keyboard Shortcuts

- **Offline SQLite WAL Cache:** Messages (pruned to newest 200/channel), users, channels, drafts, and queued offline messages are persisted in `~/Library/Application Support/fast_slack/cache.db` (zero tokens stored) for instant cold-start hydration and automatic reconnect outbox flushing. Remote avatars and thumbnails use an 8 MiB RAM LRU + 64 MiB disk cache (`~/Library/Caches/fast_slack/assets`).
- **Shortcuts:** `⌘K` Quick Switcher · `⌘F` Server Search (`in:#ch`, `from:@user`, `has:link`) · `⌘1`–`⌘9` Switch workspaces · `⌘[` / `⌘]` Back / Forward · `⌘V` Paste screenshot image to upload · `⌘C` Copy selected message · `@` / `#` / `:` Keyboard autocomplete (`↑`/`↓`/`Tab`/`Enter`/`Esc`) · Right-click or `⋮` Message context menu.

## Running

Build and launch against your Slack workspace:

```bash
cargo build --release --bin fast_slack
./target/release/fast_slack
```

Useful flags:

```bash
# Log every live Slack HTTP request/response & Socket Mode WSS frame (tokens redacted)
./target/release/fast_slack --trace-wire

# Force Bot identity (xoxb-) for 2-sided Bot <-> You testing in a single-user workspace
./target/release/fast_slack --as-bot --left

# Standalone CLI send/receive + wire-traffic inspector
cargo run -p slack-api-rs --example live_ping -- --as-user --channel general --send "Hello from Rust Slack!"
```

Re-run the head-to-head macOS benchmark against `/Applications/Slack.app`:

```bash
python3 tools/bench/benchmark_vs_slack.py
```

## Screenshots

### Main workspace
![Rust Slack main window](docs/assets/rust_slack_main.png)

### Live two-client messaging
![Two native Rust Slack clients messaging live](docs/assets/rust_slack_two_clients.png)
