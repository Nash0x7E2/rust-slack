import React from "react";
import {
  AbsoluteFill,
  OffthreadVideo,
  Sequence,
  interpolate,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "./fonts";

/**
 * 30.00s (1800 frames @ 60fps, 1920x1080, silent) Minimal X & LinkedIn Demo:
 *   Consistent spatial layout throughout: LEFT = Rust Slack, RIGHT = Slack.app
 *
 *   0.00s – 11.50s (0..690)    : Live 50/50 Slack API — wrapped live-formatted Markdown + @mention autocomplete + Notification + red New divider
 *  11.50s – 17.50s (690..1050) : Spacious Profile panel (1180px left Rust Slack) + Resizable splitter + Rich DMs tab
 *  17.50s – 22.50s (1050..1350): Cold Start speed race (LEFT = Rust Slack 0.90s, RIGHT = Slack.app 2.95s)
 *  22.50s – 30.00s (1350..1800): Clean two-column End Screen (Benchmarks + Features Built)
 */

const StudioBackdrop: React.FC = () => (
  <AbsoluteFill
    style={{
      background:
        "radial-gradient(1200px 680px at 50% -10%, rgba(56, 189, 248, 0.08), transparent 70%), #090B10",
    }}
  />
);

const LiveApiScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const enter = spring({ frame, fps, config: { damping: 24, stiffness: 140 } });
  const fadeOut = interpolate(frame, [674, 690], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const phaseTwo = t >= 6.8;
  const captionTitle = phaseTwo
    ? "Live Socket Mode · Red \"New\" Divider & Notifications"
    : "Real Slack Web API · Live Rich Composer, @Mentions & Markdown";
  const captionSub = phaseTwo
    ? "Real-time bidirectional sync between two Slack accounts"
    : "Formats bold, italic, code & @mentions live as you type";

  // Native 1800:1169 display aspect ratio -> 1460 x 948 inside 1920x1080
  const w = 1460;
  const h = 948;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeOut }}>
      <StudioBackdrop />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 14,
          transform: `translateY(${interpolate(enter, [0, 1], [12, 0])}px)`,
        }}
      >
        {/* Consistent Header Pills: LEFT = Rust Slack, RIGHT = Slack.app */}
        <div
          style={{
            width: w,
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            padding: "0 16px",
            boxSizing: "border-box",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span style={{ fontFamily: FONT_DISPLAY, fontSize: 21, fontWeight: 700, color: "#F8FAFC" }}>
              Rust Slack
            </span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 13.5,
                fontWeight: 600,
                color: "#4ADE80",
                backgroundColor: "rgba(74, 222, 128, 0.12)",
                border: "1px solid rgba(74, 222, 128, 0.30)",
                borderRadius: 999,
                padding: "3px 12px",
              }}
            >
              Native GPUI · 17.1 MB
            </span>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 13.5,
                fontWeight: 600,
                color: "#FCA5A5",
                backgroundColor: "rgba(248, 113, 113, 0.12)",
                border: "1px solid rgba(248, 113, 113, 0.28)",
                borderRadius: 999,
                padding: "3px 12px",
              }}
            >
              Electron · 273 MB
            </span>
            <span style={{ fontFamily: FONT_DISPLAY, fontSize: 21, fontWeight: 700, color: "#E2E8F0" }}>
              Slack.app
            </span>
          </div>
        </div>

        <div
          style={{
            width: w,
            height: h,
            borderRadius: 14,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1px solid rgba(255, 255, 255, 0.14)",
            boxShadow: "0 24px 60px rgba(0, 0, 0, 0.55)",
          }}
        >
          <OffthreadVideo
            src={staticFile("live_api_demo.mp4")}
            startFrom={96}
            muted
            style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
          />
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <span style={{ fontSize: 16.5, fontWeight: 600, color: "#F8FAFC" }}>{captionTitle}</span>
          <span style={{ fontSize: 15, color: "rgba(148, 163, 184, 0.85)" }}>· {captionSub}</span>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

const ProfileAndDmsScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const fadeIn = interpolate(frame, [0, 12], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [344, 360], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const inDms = t >= 3.4;
  const w = 1460;
  const h = 948;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <StudioBackdrop />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 14,
        }}
      >
        <div
          style={{
            width: w,
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            padding: "0 16px",
            boxSizing: "border-box",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
            <span style={{ fontFamily: FONT_DISPLAY, fontSize: 21, fontWeight: 700, color: "#F8FAFC" }}>
              Rust Slack
            </span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 13.5,
                fontWeight: 600,
                color: "#38BDF8",
                backgroundColor: "rgba(56, 189, 248, 0.12)",
                border: "1px solid rgba(56, 189, 248, 0.30)",
                borderRadius: 999,
                padding: "3px 12px",
              }}
            >
              {inDms ? "Rich DMs Inbox" : "Clickable @Mention Profile & Splitters"}
            </span>
          </div>

          <span style={{ fontFamily: FONT_DISPLAY, fontSize: 19, fontWeight: 600, color: "rgba(226, 232, 240, 0.72)" }}>
            Slack.app
          </span>
        </div>

        <div
          style={{
            width: w,
            height: h,
            borderRadius: 14,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1px solid rgba(255, 255, 255, 0.14)",
            boxShadow: "0 24px 60px rgba(0, 0, 0, 0.55)",
          }}
        >
          <OffthreadVideo
            src={staticFile("live_profile_demo.mp4")}
            startFrom={90}
            muted
            style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
          />
        </div>

        <div style={{ fontSize: 16.5, fontWeight: 500, color: "#E2E8F0" }}>
          {inDms
            ? "Rich DMs Tab · Live avatars, message previews, timestamps & unread badges"
            : "Native Profile Side Panel · Live user info, Message CTA & 120Hz resizable splitters"}
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

const ColdStartConsistentScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const fadeIn = interpolate(frame, [0, 12], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [284, 300], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const elapsed = Math.max(0, t - 0.35);
  const rustReady = 0.9;
  const slackReady = 2.95;
  const rustDone = elapsed >= rustReady;
  const slackDone = elapsed >= slackReady;

  const cardW = 876;
  const cardH = 569;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <StudioBackdrop />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "36px 56px",
        }}
      >
        <div
          style={{
            fontFamily: FONT_DISPLAY,
            fontSize: 32,
            fontWeight: 700,
            color: "#F8FAFC",
            letterSpacing: "-0.02em",
            marginBottom: 26,
          }}
        >
          Cold Start Speed Race · Apple M4 Pro
        </div>

        {/* CONSISTENT SIDES: LEFT = Rust Slack, RIGHT = Slack.app */}
        <div style={{ display: "flex", flexDirection: "row", gap: 40 }}>
          {/* LEFT: Rust Slack */}
          <div style={{ width: cardW, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 14,
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <span style={{ fontFamily: FONT_DISPLAY, fontSize: 26, fontWeight: 700, color: "#FFF" }}>
                  Rust Slack
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 14,
                    fontWeight: 700,
                    color: "#4ADE80",
                    backgroundColor: "rgba(74, 222, 128, 0.14)",
                    border: "1px solid rgba(74, 222, 128, 0.32)",
                    borderRadius: 8,
                    padding: "3px 10px",
                  }}
                >
                  106.8 MB RAM
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 22,
                  fontWeight: 700,
                  color: rustDone ? "#4ADE80" : "#F8FAFC",
                  backgroundColor: "#11141C",
                  border: rustDone
                    ? "1.5px solid rgba(74, 222, 128, 0.50)"
                    : "1.5px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "5px 16px",
                  minWidth: 108,
                  textAlign: "center",
                }}
              >
                {Math.min(elapsed, rustReady).toFixed(2)}s
              </div>
            </div>
            <div
              style={{
                width: cardW,
                height: cardH,
                borderRadius: 12,
                overflow: "hidden",
                border: rustDone
                  ? "1.5px solid rgba(74, 222, 128, 0.45)"
                  : "1px solid rgba(255, 255, 255, 0.14)",
                boxShadow: "0 20px 48px rgba(0, 0, 0, 0.45)",
              }}
            >
              <OffthreadVideo
                src={staticFile("rust_cold.mp4")}
                startFrom={24}
                muted
                style={{ width: "100%", height: "100%", objectFit: "cover" }}
              />
            </div>
          </div>

          {/* RIGHT: Official Slack */}
          <div style={{ width: cardW, display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginBottom: 14,
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                <span style={{ fontFamily: FONT_DISPLAY, fontSize: 26, fontWeight: 700, color: "#FFF" }}>
                  Slack.app
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 14,
                    fontWeight: 700,
                    color: "#FCA5A5",
                    backgroundColor: "rgba(248, 113, 113, 0.14)",
                    border: "1px solid rgba(248, 113, 113, 0.30)",
                    borderRadius: 8,
                    padding: "3px 10px",
                  }}
                >
                  855.5 MB RAM
                </span>
              </div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontVariantNumeric: "tabular-nums",
                  fontSize: 22,
                  fontWeight: 700,
                  color: slackDone ? "#FCD34D" : "#F8FAFC",
                  backgroundColor: "#11141C",
                  border: "1.5px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "5px 16px",
                  minWidth: 108,
                  textAlign: "center",
                }}
              >
                {Math.min(elapsed, slackReady).toFixed(2)}s
              </div>
            </div>
            <div
              style={{
                width: cardW,
                height: cardH,
                borderRadius: 12,
                overflow: "hidden",
                border: "1px solid rgba(255, 255, 255, 0.14)",
                boxShadow: "0 20px 48px rgba(0, 0, 0, 0.45)",
              }}
            >
              <OffthreadVideo
                src={staticFile("slack_cold.mp4")}
                startFrom={24}
                muted
                style={{ width: "100%", height: "100%", objectFit: "cover" }}
              />
            </div>
          </div>
        </div>

        <div style={{ marginTop: 26, fontSize: 18, fontWeight: 600, color: "#E2E8F0" }}>
          <span style={{ color: "#4ADE80" }}>3.3× faster cold start</span> · 50ms first frame · 0 WebViews
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

interface MetricRow {
  label: string;
  rust: string;
  slack: string;
  delta: string;
}

const METRIC_ROWS: MetricRow[] = [
  { label: "Total RAM (RSS)", rust: "106.8 MB", slack: "855.5 MB", delta: "8.0× lower" },
  { label: "Physical Footprint", rust: "114.0 MB", slack: "616.0 MB", delta: "5.4× lower" },
  { label: "App Size on Disk", rust: "17.1 MB", slack: "273.0 MB", delta: "16.0× smaller" },
  { label: "Cold Start (Ready)", rust: "0.90 s", slack: "2.95 s", delta: "3.3× faster" },
  { label: "Processes / Threads", rust: "1 / 13", slack: "7 / 139", delta: "10.7× fewer" },
  { label: "Scroll & WebViews", rust: "8.3ms · 0", slack: "Electron", delta: "120Hz Metal" },
];

interface FeatureBullet {
  title: string;
  detail: string;
}

const FEATURE_BULLETS: FeatureBullet[] = [
  {
    title: "Real Slack Web API + Socket Mode",
    detail: "Live channels, DMs, threads, reactions & edits across real Slack workspaces",
  },
  {
    title: "WYSIWYG Composer & Full Markdown",
    detail: "Live bold/italic/code, @/#/: autocomplete, jumbo emoji & collapsible toolbar",
  },
  {
    title: "Unreads, Notifications & Profiles",
    detail: "Red \"New\" divider, unread badges, macOS alerts, clickable @mention Profiles",
  },
  {
    title: "Media, Search & Channel Details",
    detail: "Inline images, lightbox, ⌘V screenshot uploads, ⌘F search, pins & members",
  },
  {
    title: "Auth, Multi-Workspace & Splitters",
    detail: "OAuth v2 + macOS Keychain, Sign Out / Switch Account, 120Hz resizable panes",
  },
  {
    title: "Offline-First SQLite WAL Cache",
    detail: "Instant cold-start hydration, persistent drafts & automatic outbox flush",
  },
];

const TwoColumnEndScreen: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const fadeIn = interpolate(frame, [0, 16], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const headerSpring = spring({ frame, fps, config: { damping: 24, stiffness: 140 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn }}>
      <StudioBackdrop />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "52px 88px",
        }}
      >
        {/* Minimal Punchy Header */}
        <div
          style={{
            textAlign: "center",
            marginBottom: 42,
            transform: `translateY(${interpolate(headerSpring, [0, 1], [14, 0])}px)`,
            opacity: interpolate(headerSpring, [0, 1], [0, 1]),
          }}
        >
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 52,
              fontWeight: 700,
              color: "#F8FAFC",
              letterSpacing: "-0.03em",
              lineHeight: 1.12,
            }}
          >
            Real Slack API.{" "}
            <span style={{ color: "#4ADE80" }}>Native Rust.</span>{" "}
            <span style={{ color: "#38BDF8" }}>Zero Electron.</span>
          </div>
          <div
            style={{
              marginTop: 12,
              fontSize: 20,
              color: "rgba(148, 163, 184, 0.90)",
            }}
          >
            Measured head-to-head on Apple M4 Pro · Built with GPUI on Metal · Open Source
          </div>
        </div>

        {/* Clean Two-Column Layout: Left = Benchmarks, Right = Features */}
        <div
          style={{
            width: "100%",
            maxWidth: 1680,
            display: "grid",
            gridTemplateColumns: "1fr 1fr",
            gap: 40,
            alignItems: "stretch",
          }}
        >
          {/* LEFT COLUMN: Head-to-Head Benchmarks */}
          <div
            style={{
              backgroundColor: "#11141C",
              border: "1px solid rgba(255, 255, 255, 0.10)",
              borderRadius: 18,
              padding: "28px 32px",
              display: "flex",
              flexDirection: "column",
              justifyContent: "space-between",
            }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                paddingBottom: 16,
                borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
                marginBottom: 8,
              }}
            >
              <span
                style={{
                  fontFamily: FONT_DISPLAY,
                  fontSize: 22,
                  fontWeight: 700,
                  color: "#F8FAFC",
                }}
              >
                Rust Slack vs Slack.app
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 13,
                  color: "rgba(148, 163, 184, 0.85)",
                }}
              >
                Apple M4 Pro · macOS
              </span>
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: "1.25fr 0.9fr 0.9fr 0.9fr",
                  padding: "6px 4px 10px",
                  fontFamily: FONT_MONO,
                  fontSize: 12,
                  fontWeight: 600,
                  textTransform: "uppercase",
                  letterSpacing: "0.06em",
                  color: "rgba(148, 163, 184, 0.72)",
                  borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
                }}
              >
                <span>Metric</span>
                <span>Rust Slack</span>
                <span>Slack.app</span>
                <span style={{ textAlign: "right" }}>Impact</span>
              </div>
              {METRIC_ROWS.map((row, idx) => {
                const s = spring({
                  frame: Math.max(0, frame - (8 + idx * 6)),
                  fps,
                  config: { damping: 24, stiffness: 160 },
                });
                return (
                  <div
                    key={row.label}
                    style={{
                      display: "grid",
                      gridTemplateColumns: "1.25fr 0.9fr 0.9fr 0.9fr",
                      alignItems: "center",
                      padding: "16px 4px",
                      borderBottom:
                        idx < METRIC_ROWS.length - 1
                          ? "1px solid rgba(255, 255, 255, 0.06)"
                          : "none",
                      opacity: interpolate(s, [0, 1], [0, 1]),
                      transform: `translateY(${interpolate(s, [0, 1], [10, 0])}px)`,
                    }}
                  >
                    <span style={{ fontSize: 17, fontWeight: 500, color: "#CBD5E1" }}>
                      {row.label}
                    </span>
                    <span
                      style={{
                        fontFamily: FONT_MONO,
                        fontSize: 20,
                        fontWeight: 700,
                        color: "#FFFFFF",
                        fontVariantNumeric: "tabular-nums",
                      }}
                    >
                      {row.rust}
                    </span>
                    <span
                      style={{
                        fontFamily: FONT_MONO,
                        fontSize: 16,
                        color: "#FCA5A5",
                        fontVariantNumeric: "tabular-nums",
                      }}
                    >
                      {row.slack}
                    </span>
                    <div style={{ display: "flex", justifyContent: "flex-end" }}>
                      <span
                        style={{
                          fontFamily: FONT_MONO,
                          fontSize: 13.5,
                          fontWeight: 700,
                          color: "#4ADE80",
                          backgroundColor: "rgba(74, 222, 128, 0.12)",
                          padding: "4px 10px",
                          borderRadius: 8,
                        }}
                      >
                        {row.delta}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* RIGHT COLUMN: Features Built */}
          <div
            style={{
              backgroundColor: "#11141C",
              border: "1px solid rgba(255, 255, 255, 0.10)",
              borderRadius: 18,
              padding: "28px 34px",
              display: "flex",
              flexDirection: "column",
              justifyContent: "space-between",
            }}
          >
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                paddingBottom: 16,
                borderBottom: "1px solid rgba(255, 255, 255, 0.08)",
                marginBottom: 8,
              }}
            >
              <span
                style={{
                  fontFamily: FONT_DISPLAY,
                  fontSize: 22,
                  fontWeight: 700,
                  color: "#F8FAFC",
                }}
              >
                What Works Today
              </span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 13,
                  color: "#38BDF8",
                }}
              >
                experimental-slack-api
              </span>
            </div>

            <div style={{ display: "flex", flexDirection: "column", gap: 16, paddingTop: 6 }}>
              {FEATURE_BULLETS.map((item, idx) => {
                const s = spring({
                  frame: Math.max(0, frame - (12 + idx * 6)),
                  fps,
                  config: { damping: 24, stiffness: 160 },
                });
                return (
                  <div
                    key={item.title}
                    style={{
                      display: "flex",
                      alignItems: "flex-start",
                      gap: 14,
                      opacity: interpolate(s, [0, 1], [0, 1]),
                      transform: `translateY(${interpolate(s, [0, 1], [10, 0])}px)`,
                    }}
                  >
                    <div
                      style={{
                        width: 22,
                        height: 22,
                        marginTop: 2,
                        borderRadius: 999,
                        backgroundColor: "rgba(74, 222, 128, 0.14)",
                        border: "1px solid rgba(74, 222, 128, 0.38)",
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                        color: "#4ADE80",
                        fontSize: 13,
                        fontWeight: 700,
                        flexShrink: 0,
                      }}
                    >
                      ✓
                    </div>
                    <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                      <span style={{ fontSize: 17.5, fontWeight: 600, color: "#F8FAFC" }}>
                        {item.title}
                      </span>
                      <span style={{ fontSize: 14.5, color: "rgba(148, 163, 184, 0.88)", lineHeight: 1.35 }}>
                        {item.detail}
                      </span>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

export const SlackApiDemo30s: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#090B10" }}>
      <Sequence from={0} durationInFrames={690}>
        <LiveApiScene />
      </Sequence>

      <Sequence from={690} durationInFrames={360}>
        <ProfileAndDmsScene />
      </Sequence>

      <Sequence from={1050} durationInFrames={300}>
        <ColdStartConsistentScene />
      </Sequence>

      <Sequence from={1350} durationInFrames={450}>
        <TwoColumnEndScreen />
      </Sequence>
    </AbsoluteFill>
  );
};
