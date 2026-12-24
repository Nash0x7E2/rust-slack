mod activity_view;
mod app;
mod assets;
mod auth_screen;
mod autocomplete;
mod channel_details;
mod components;
mod composer;
mod context_menu;
mod emoji_picker;
mod markdown;
mod media_viewer;
mod message_feed;
mod quick_switcher;
mod rail;
mod right_pane;
mod search_pane;
mod sidebar;
mod status_modal;
mod text_input;
mod theme;
mod top_bar;
mod unfurl;

use app::SlackApp;
use assets::SlackAssets;
use fast_slack_core::SlackTokenMode;
use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px,
    size,
};

struct CliArgs {
    token_mode: SlackTokenMode,
    trace_wire: bool,
    bench_scroll: bool,
    demo_tour: bool,
    demo_profile: bool,
    bounds: Option<(f32, f32, f32, f32)>,
    demo_send: Option<(u64, String)>,
}

fn parse_args() -> CliArgs {
    let mut token_mode = SlackTokenMode::Auto;
    let mut trace_wire = false;
    let mut bench_scroll = false;
    let mut demo_tour = false;
    let mut demo_profile = false;
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    let mut demo_send: Option<(u64, String)> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--as-bot" | "--slack-as-bot" => token_mode = SlackTokenMode::Bot,
            "--as-user" | "--slack-as-user" => token_mode = SlackTokenMode::User,
            "--trace-wire" => trace_wire = true,
            "--bench-scroll" => bench_scroll = true,
            "--demo-tour" => demo_tour = true,
            "--demo-profile" => demo_profile = true,
            "--left" => bounds = Some((24.0, 56.0, 710.0, 840.0)),
            "--right" => bounds = Some((746.0, 56.0, 710.0, 840.0)),
            "--bounds" => {
                if let Some(raw) = args.next() {
                    let parts: Vec<f32> = raw
                        .split(',')
                        .filter_map(|s| s.trim().parse::<f32>().ok())
                        .collect();
                    if parts.len() == 4 {
                        bounds = Some((parts[0], parts[1], parts[2], parts[3]));
                    }
                }
            }
            "--demo-send" => {
                if let Some(raw) = args.next()
                    && let Some((ms_str, msg)) = raw.split_once(':')
                    && let Ok(ms) = ms_str.trim().parse::<u64>()
                {
                    demo_send = Some((ms, msg.to_string()));
                }
            }
            _ => {}
        }
    }
    CliArgs {
        token_mode,
        trace_wire,
        bench_scroll,
        demo_tour,
        demo_profile,
        bounds,
        demo_send,
    }
}

fn main() {
    let CliArgs {
        token_mode,
        trace_wire,
        bench_scroll,
        demo_tour,
        demo_profile,
        bounds: bounds_override,
        demo_send,
    } = parse_args();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "fast_slack=info,fast_slack_core=info,slack_api_rs=info".into()),
        )
        .init();

    Application::new().with_assets(SlackAssets).run(move |cx: &mut App| {
        let bounds = match bounds_override {
            Some((x, y, w, h)) => Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            None => Bounds::centered(None, size(px(1380.0), px(880.0)), cx),
        };

        let demo_send_clone = demo_send.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Rust Slack".into()),
                    appears_transparent: true,
                    // Exact Slack Desktop 4.53 macOS traffic light offset
                    traffic_light_position: Some(point(px(14.0), px(11.0))),
                }),
                ..Default::default()
            },
            move |window, cx| {
                let app = cx.new(|cx| {
                    SlackApp::new(
                        token_mode,
                        trace_wire,
                        bench_scroll,
                        demo_tour,
                        demo_profile,
                        demo_send_clone,
                        window,
                        cx,
                    )
                });
                let fh = app.read(cx).focus_handle.clone();
                window.focus(&fh);
                app
            },
        )
        .ok();
        cx.activate(true);
    });
}
