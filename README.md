# Rust Slack (`experimental-slack-api`)

![Cold start comparison between Slack and Rust Slack](docs/assets/startup_comparison.gif)

An experiment to rebuild the macOS Slack desktop app in native Rust (zero Electron, zero WebViews) connected directly to the **real Slack Web API + Socket Mode** for live messaging, threads, reactions, full emoji support (all 1,850+ Unicode emojis, skin tones, custom workspace emojis), Slack `mrkdwn`, and message editing/deleting. Built with [GPUI](https://www.gpui.rs/) on Metal and a custom Rust Slack API client (`crates/slack-api-rs`).

## Benchmarks

Measured head-to-head against `/Applications/Slack.app` (v4.53.304) on an Apple M4 Pro (24 GB, macOS). Full methodology and `otool -L` linkage output are in [`docs/benchmarks/slack_vs_fast_slack.md`](docs/benchmarks/slack_vs_fast_slack.md).

| Metric | Slack (Electron) | Rust Slack (Native) | Diff |
|---|---:|---:|---:|
| Total RAM (RSS, all processes) | 1,172.4 MB | **70.5 MB** | 16.6× lower |
| Physical Memory (`footprint`) | 579.2 MB | **58.0 MB** | 10.0× lower |
| Cold Start (ready to use) | 2.95 s | **0.90 s** (50 ms first frame) | 3.3× faster |
| OS Processes | 7 | **1** | 7 → 1 |
| OS Threads | 131 | **9** | 14.6× fewer |
| Idle CPU | 2.2% | **0.0%** | — |
| App Size on Disk | 273.0 MB | **20.8 MB** | 13.1× smaller |
| WebView / JS Runtime Links | Chromium / Electron | **0** | Pure Metal |

## Setup

### Prerequisites
- macOS (Apple Silicon or Intel) with Xcode Command Line Tools
- Rust toolchain (`rustup` / `cargo`)
- A Slack workspace (a free test workspace works great)

### 1. Create a Slack App

1. Go to [api.slack.com/apps](https://api.slack.com/apps) → **Create New App** → **From a manifest** → pick your workspace and paste [`docs/slack-app-manifest.yaml`](docs/slack-app-manifest.yaml).
2. Under **Basic Information → App-Level Tokens**, click **Generate Token and Scopes**, add `connections:write`, and copy the `xapp-...` token.
3. Under **OAuth & Permissions**, click **Install to Workspace** and copy the **User OAuth Token** (`xoxp-...`) and/or **Bot User OAuth Token** (`xoxb-...`).

### 2. Configure Slack credentials

Save them in `.slack/creds.env` (gitignored):

```bash
mkdir -p .slack
cat <<'EOF' > .slack/creds.env
SLACK_APP_TOKEN="xapp-..."
SLACK_USER_TOKEN="xoxp-..."
SLACK_BOT_TOKEN="xoxb-..."
EOF
```

Or export the same variables in your shell. See [`docs/adr/0004-slack-api-protocol.md`](docs/adr/0004-slack-api-protocol.md) for the full Web API + Socket Mode wire protocol.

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
