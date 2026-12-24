//! Live CLI POC against a real Slack workspace (Web API + Socket Mode).
//!
//! Usage:
//!   cargo run -p slack-api-rs --example live_ping -- [--as-bot] [--channel general] [--send "Hello from Rust!"]
//!
//! Reads SLACK_APP_TOKEN (xapp-...) and SLACK_USER_TOKEN (xoxp-...) / SLACK_BOT_TOKEN (xoxb-...)
//! from env vars or `.slack/creds.env`, enables live wire-traffic tracing so you can inspect
//! exact HTTP + WebSocket JSON shapes, optionally posts a message, and streams live replies
//! typed in `/Applications/Slack.app`.

use anyhow::Result;
use slack_api_rs::{SlackApiClient, SlackCredentials, SlackSocketEvent, SlackTokenMode};
use std::collections::HashMap;

#[tokio::main]
async fn main() -> Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "slack_api_rs=info,live_ping=info".into()),
        )
        .init();

    let mut mode = SlackTokenMode::Auto;
    let mut target_channel: Option<String> = None;
    let mut send_text: Option<String> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--as-bot" => mode = SlackTokenMode::Bot,
            "--as-user" => mode = SlackTokenMode::User,
            "--channel" | "-c" => target_channel = args.next(),
            "--send" | "-s" => send_text = args.next(),
            _ => {}
        }
    }

    let creds = SlackCredentials::load(mode, true)?;
    println!("Loaded Slack credentials: {creds:?}");

    let client = SlackApiClient::new(creds)?;
    let auth = client.auth_test().await?;
    println!(
        "\nAuthenticated to workspace '{}' (team_id={}, user='{}', user_id={}, url={})",
        auth.team, auth.team_id, auth.user, auth.user_id, auth.url
    );

    let users = client.list_users().await.unwrap_or_default();
    let user_names: HashMap<String, String> = users
        .iter()
        .map(|u| (u.id.clone(), u.display_name().to_string()))
        .collect();

    let convs = client
        .list_conversations("public_channel,private_channel,im,mpim")
        .await?;
    println!("\nAccessible conversations ({}):", convs.len());
    for c in &convs {
        let kind = if c.is_im {
            "DM"
        } else if c.is_private || c.is_group {
            "PRIVATE"
        } else {
            "PUBLIC"
        };
        let label = if c.is_im {
            c.user
                .as_deref()
                .and_then(|uid| user_names.get(uid))
                .cloned()
                .unwrap_or_else(|| c.id.clone())
        } else {
            format!("#{}", c.name)
        };
        println!("  [{kind:7}] {:12}  {label} (member={})", c.id, c.is_member);
    }

    let mut rx = client.subscribe();
    let conn = client.connect_socket_mode().await?;
    println!("\nSocket Mode connected ({conn}). Listening for live events from Slack.app...");

    if let Some(text) = send_text {
        let ch_id = if let Some(target) = target_channel {
            convs
                .iter()
                .find(|c| c.id == target || c.name.eq_ignore_ascii_case(target.trim_start_matches('#')))
                .map(|c| c.id.clone())
                .unwrap_or(target)
        } else {
            convs
                .iter()
                .find(|c| c.name == "general")
                .or_else(|| convs.first())
                .map(|c| c.id.clone())
                .expect("at least one channel available")
        };

        let sent = client.post_message(&ch_id, &text, None).await?;
        println!(
            "\n>>> Sent message to {ch_id} (ts={}): \"{text}\"",
            sent.ts
        );
    }

    println!("\nType a message in native Slack.app now (Ctrl-C to exit)...");
    while let Ok(ev) = rx.recv().await {
        match ev {
            SlackSocketEvent::Message {
                channel,
                message,
                is_edit,
            } => {
                let author = message
                    .user
                    .as_deref()
                    .and_then(|u| user_names.get(u))
                    .cloned()
                    .unwrap_or_else(|| message.author_id());
                let tag = if is_edit { "EDIT" } else { "MSG" };
                println!(
                    "<<< [{tag}] channel={channel} ts={} author={author}: {}",
                    message.ts, message.text
                );
            }
            SlackSocketEvent::ReactionAdded {
                channel,
                item_ts,
                reaction,
                user,
            } => {
                let who = user_names.get(&user).cloned().unwrap_or(user);
                println!("<<< [REACT+] channel={channel} ts={item_ts} :{reaction}: by {who}");
            }
            SlackSocketEvent::ReactionRemoved {
                channel,
                item_ts,
                reaction,
                user,
            } => {
                let who = user_names.get(&user).cloned().unwrap_or(user);
                println!("<<< [REACT-] channel={channel} ts={item_ts} :{reaction}: by {who}");
            }
            SlackSocketEvent::MessageDeleted {
                channel,
                deleted_ts,
            } => {
                println!("<<< [DEL] channel={channel} ts={deleted_ts}");
            }
            SlackSocketEvent::ChannelCreated { channel } => {
                println!("<<< [CH+] {} #{}", channel.id, channel.name);
            }
            SlackSocketEvent::ChannelRenamed {
                channel_id,
                new_name,
            } => {
                println!("<<< [CH~] {channel_id} -> #{new_name}");
            }
            SlackSocketEvent::ChannelArchived { channel_id } => {
                println!("<<< [CH-ARCH] {channel_id}");
            }
            SlackSocketEvent::MemberJoinedChannel {
                channel_id,
                user_id,
            } => {
                println!("<<< [JOIN] {user_id} -> {channel_id}");
            }
            SlackSocketEvent::MemberLeftChannel {
                channel_id,
                user_id,
            } => {
                println!("<<< [LEAVE] {user_id} <- {channel_id}");
            }
            SlackSocketEvent::Hello { .. }
            | SlackSocketEvent::Disconnect { .. }
            | SlackSocketEvent::UserChanged { .. } => {}
        }
    }
    Ok(())
}
