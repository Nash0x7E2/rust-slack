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
import { WallpaperBackdrop } from "./components/WallpaperBackdrop";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS } from "./fonts";

/**
 * 30.00s (1800 frames @ 60fps, 1920x1080, silent) X & LinkedIn Demo:
 *   0.00s – 11.50s (0..690)    : Live side-by-side Slack Web API + Markdown + Unread New line + Notification
 *  11.50s – 18.00s (690..1080) : Profile side panel + Resizable splitter + Rich DMs preview tab
 *  18.00s – 23.00s (1080..1380): Cold Start speed race (Slack.app 2.95s vs Rust Slack 0.90s)
 *  23.00s – 30.00s (1380..1800): Head-to-head Memory, Size & Speed scorecard (7.0s hold)
 */

const LiveApiScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const enter = spring({ frame, fps, config: { damping: 24, stiffness: 140 } });
  const fadeOut = interpolate(frame, [672, 690], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const phaseTwo = t >= 5.8;
  const captionTitle = phaseTwo
    ? "Live Socket Mode · Red \"New\" Divider & macOS Notifications"
    : "Real Slack Web API · Live Markdown, @Mentions & Jumbo Emoji";
  const captionSub = phaseTwo
    ? "Real-time bidirectional sync between two Slack accounts"
    : "Typing in Rust Slack → renders instantaneously in Slack.app";

  // Native 1800:1169 display aspect ratio -> 1440 x 935 inside 1920x1080
  const w = 1440;
  const h = 935;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeOut }}>
      <WallpaperBackdrop blurPx={18} dimOpacity={0.28} />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 16,
          transform: `translateY(${interpolate(enter, [0, 1], [14, 0])}px)`,
        }}
      >
        {/* Top app comparison pills */}
        <div
          style={{
            width: w,
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            padding: "0 24px",
            boxSizing: "border-box",
          }}
        >
          <div
            style={{
              backgroundColor: "rgba(14, 17, 24, 0.86)",
              backdropFilter: "blur(20px)",
              border: "1.5px solid rgba(74, 222, 128, 0.35)",
              borderRadius: 999,
              padding: "7px 20px",
              display: "flex",
              alignItems: "center",
              gap: 10,
            }}
          >
            <span style={{ fontFamily: FONT_DISPLAY, fontSize: 19, fontWeight: 700, color: "#FFFFFF" }}>
              Rust Slack
            </span>
            <span style={{ fontFamily: FONT_MONO, fontSize: 14, fontWeight: 600, color: "#4ADE80" }}>
              Native GPUI · 17.1 MB
            </span>
          </div>

          <div
            style={{
              backgroundColor: "rgba(14, 17, 24, 0.86)",
              backdropFilter: "blur(20px)",
              border: "1.5px solid rgba(255, 255, 255, 0.14)",
              borderRadius: 999,
              padding: "7px 20px",
              display: "flex",
              alignItems: "center",
              gap: 10,
            }}
          >
            <span style={{ fontFamily: FONT_DISPLAY, fontSize: 19, fontWeight: 700, color: "#FFFFFF" }}>
              Slack.app
            </span>
            <span style={{ fontFamily: FONT_MONO, fontSize: 14, fontWeight: 600, color: "#FCA5A5" }}>
              Electron · 273 MB
            </span>
          </div>
        </div>

        {/* Crisp Retina side-by-side live recording */}
        <div
          style={{
            width: w,
            height: h,
            borderRadius: 16,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1.5px solid rgba(255, 255, 255, 0.16)",
            boxShadow: "0 28px 64px rgba(0, 0, 0, 0.55)",
          }}
        >
          <OffthreadVideo
            src={staticFile("live_api_demo.mp4")}
            startFrom={60}
            muted
            style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
          />
        </div>

        {/* Dynamic bottom callout */}
        <div
          style={{
            backgroundColor: "rgba(14, 17, 24, 0.86)",
            backdropFilter: "blur(20px)",
            border: "1.5px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "8px 26px",
            display: "flex",
            alignItems: "center",
            gap: 12,
          }}
        >
          <span style={{ fontSize: 17, fontWeight: 600, color: "#F8FAFC" }}>{captionTitle}</span>
          <span style={{ fontSize: 15, color: "rgba(203, 213, 225, 0.72)" }}>· {captionSub}</span>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

const ProfileAndDmsScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const fadeIn = interpolate(frame, [0, 14], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [372, 390], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const inDms = t >= 4.2;
  const label = inDms
    ? "Rich DMs Inbox · Message Previews, Live Avatars & Unread Badges"
    : "Clickable @Mentions · Live Profile Side Panel & Resizable Splitters";

  const w = 1440;
  const h = 935;

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn * fadeOut }}>
      <WallpaperBackdrop blurPx={18} dimOpacity={0.28} />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          gap: 16,
        }}
      >
        <div
          style={{
            backgroundColor: "rgba(14, 17, 24, 0.86)",
            backdropFilter: "blur(20px)",
            border: "1.5px solid rgba(255, 255, 255, 0.14)",
            borderRadius: 999,
            padding: "7px 24px",
            fontSize: 18,
            fontWeight: 600,
            color: "#F8FAFC",
          }}
        >
          {inDms ? "Direct Messages & Unread Badges" : "Native Profile Panel & Resizable Splitters"}
        </div>

        <div
          style={{
            width: w,
            height: h,
            borderRadius: 16,
            overflow: "hidden",
            backgroundColor: "#0d0f14",
            border: "1.5px solid rgba(255, 255, 255, 0.16)",
            boxShadow: "0 28px 64px rgba(0, 0, 0, 0.55)",
          }}
        >
          <OffthreadVideo
            src={staticFile("live_api_demo.mp4")}
            startFrom={750}
            muted
            style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
          />
        </div>

        <div
          style={{
            backgroundColor: "rgba(14, 17, 24, 0.86)",
            backdropFilter: "blur(20px)",
            border: "1.5px solid rgba(255, 255, 255, 0.12)",
            borderRadius: 999,
            padding: "8px 26px",
            fontSize: 17,
            fontWeight: 500,
            color: "rgba(241, 245, 249, 0.92)",
          }}
        >
          {label}
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

const ColdStartCompactScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;

  const fadeIn = interpolate(frame, [0, 14], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const fadeOut = interpolate(frame, [282, 300], [1, 0], {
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
      <WallpaperBackdrop blurPx={22} dimOpacity={0.30} />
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
            fontSize: 34,
            fontWeight: 700,
            color: "#F8FAFC",
            letterSpacing: "-0.02em",
            marginBottom: 28,
          }}
        >
          Cold Start Speed Race · Apple M4 Pro
        </div>

        <div style={{ display: "flex", flexDirection: "row", gap: 40 }}>
          {/* LEFT: Official Slack */}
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
                <span style={{ fontFamily: FONT_DISPLAY, fontSize: 28, fontWeight: 700, color: "#FFF" }}>
                  Slack.app
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 15,
                    fontWeight: 700,
                    color: "#FCA5A5",
                    backgroundColor: "rgba(248, 113, 113, 0.16)",
                    border: "1px solid rgba(248, 113, 113, 0.32)",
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
                  backgroundColor: "rgba(14, 17, 24, 0.86)",
                  border: "1.5px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "5px 16px",
                  minWidth: 112,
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
                borderRadius: 14,
                overflow: "hidden",
                border: "1.5px solid rgba(255, 255, 255, 0.14)",
                boxShadow: "0 20px 50px rgba(0, 0, 0, 0.45)",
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

          {/* RIGHT: Rust Slack */}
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
                <span style={{ fontFamily: FONT_DISPLAY, fontSize: 28, fontWeight: 700, color: "#FFF" }}>
                  Rust Slack
                </span>
                <span
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 15,
                    fontWeight: 700,
                    color: "#4ADE80",
                    backgroundColor: "rgba(74, 222, 128, 0.16)",
                    border: "1px solid rgba(74, 222, 128, 0.35)",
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
                  backgroundColor: "rgba(14, 17, 24, 0.86)",
                  border: rustDone
                    ? "1.5px solid rgba(74, 222, 128, 0.5)"
                    : "1.5px solid rgba(255, 255, 255, 0.14)",
                  borderRadius: 10,
                  padding: "5px 16px",
                  minWidth: 112,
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
                borderRadius: 14,
                overflow: "hidden",
                border: rustDone
                  ? "1.5px solid rgba(74, 222, 128, 0.48)"
                  : "1.5px solid rgba(255, 255, 255, 0.14)",
                boxShadow: "0 20px 50px rgba(0, 0, 0, 0.45)",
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
        </div>

        <div
          style={{
            marginTop: 28,
            backgroundColor: "rgba(14, 17, 24, 0.86)",
            border: "1.5px solid rgba(74, 222, 128, 0.35)",
            borderRadius: 999,
            padding: "8px 28px",
            fontSize: 19,
            fontWeight: 600,
            color: "#F8FAFC",
          }}
        >
          <span style={{ color: "#4ADE80" }}>3.3× faster cold start</span> · 50ms first frame · 0 WebViews
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

interface MetricCard {
  label: string;
  after: string;
  before: string;
  delta: string;
  delayFrames: number;
}

const LIVE_METRICS: MetricCard[] = [
  { label: "Total RAM (RSS)", after: "106.8 MB", before: "855.5 MB", delta: "8.0× lower", delayFrames: 8 },
  { label: "Physical Footprint", after: "114.0 MB", before: "616.0 MB", delta: "5.4× lower", delayFrames: 16 },
  { label: "App Size on Disk", after: "17.1 MB", before: "273.0 MB", delta: "16.0× smaller", delayFrames: 24 },
  { label: "Cold Start (Ready)", after: "0.90 s", before: "2.95 s", delta: "3.3× faster", delayFrames: 32 },
  { label: "Processes / Threads", after: "1 / 13", before: "7 / 139", delta: "10.7× fewer", delayFrames: 40 },
  { label: "Frame Pacing", after: "8.33 ms", before: "Electron DOM", delta: "120Hz Metal", delayFrames: 48 },
];

const ScorecardScene: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  const fadeIn = interpolate(frame, [0, 18], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const headerSpring = spring({ frame, fps, config: { damping: 24, stiffness: 140 } });

  return (
    <AbsoluteFill style={{ fontFamily: FONT_SANS, opacity: fadeIn }}>
      <WallpaperBackdrop blurPx={34} dimOpacity={0.46} />
      <AbsoluteFill
        style={{
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          justifyContent: "center",
          padding: "56px 110px",
        }}
      >
        <div
          style={{
            textAlign: "center",
            marginBottom: 48,
            transform: `translateY(${interpolate(headerSpring, [0, 1], [18, 0])}px)`,
            opacity: interpolate(headerSpring, [0, 1], [0, 1]),
          }}
        >
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 56,
              fontWeight: 700,
              color: "#F8FAFC",
              letterSpacing: "-0.03em",
              lineHeight: 1.12,
            }}
          >
            Real Slack API.{" "}
            <span style={{ color: "#4ADE80" }}>8× less RAM.</span>{" "}
            <span style={{ color: "#38BDF8" }}>16× smaller.</span>
          </div>
          <div
            style={{
              marginTop: 14,
              fontSize: 22,
              fontWeight: 400,
              color: "rgba(226, 232, 240, 0.80)",
            }}
          >
            Measured head-to-head on Apple M4 Pro · Native Rust (GPUI) · Zero WebViews · Open Source
          </div>
        </div>

        <div
          style={{
            display: "grid",
            gridTemplateColumns: "repeat(3, 520px)",
            gap: 28,
          }}
        >
          {LIVE_METRICS.map((m) => {
            const s = spring({
              frame: Math.max(0, frame - m.delayFrames),
              fps,
              config: { damping: 22, stiffness: 150 },
            });
            return (
              <div
                key={m.label}
                style={{
                  backgroundColor: "rgba(14, 16, 22, 0.84)",
                  backdropFilter: "blur(28px)",
                  border: "1.5px solid rgba(255, 255, 255, 0.12)",
                  borderRadius: 20,
                  padding: "26px 30px",
                  height: 224,
                  boxSizing: "border-box",
                  display: "flex",
                  flexDirection: "column",
                  justifyContent: "space-between",
                  boxShadow: "0 16px 40px rgba(0, 0, 0, 0.36)",
                  transform: `translateY(${interpolate(s, [0, 1], [22, 0])}px)`,
                  opacity: interpolate(s, [0, 1], [0, 1]),
                }}
              >
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                  <span style={{ fontSize: 18, fontWeight: 500, color: "rgba(203, 213, 225, 0.88)" }}>
                    {m.label}
                  </span>
                  <span
                    style={{
                      fontFamily: FONT_MONO,
                      fontSize: 14,
                      fontWeight: 700,
                      color: "#4ADE80",
                      backgroundColor: "rgba(74, 222, 128, 0.14)",
                      padding: "4px 12px",
                      borderRadius: 10,
                    }}
                  >
                    {m.delta}
                  </span>
                </div>

                <div
                  style={{
                    fontFamily: FONT_DISPLAY,
                    fontSize: 58,
                    fontWeight: 700,
                    color: "#FFFFFF",
                    letterSpacing: "-0.03em",
                    lineHeight: 1.0,
                    fontVariantNumeric: "tabular-nums",
                  }}
                >
                  {m.after}
                </div>

                <div style={{ fontSize: 18, color: "rgba(148, 163, 184, 0.88)" }}>
                  Slack.app:{" "}
                  <span style={{ color: "#FCA5A5", fontWeight: 600 }}>{m.before}</span>
                </div>
              </div>
            );
          })}
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};

export const SlackApiDemo30s: React.FC = () => {
  return (
    <AbsoluteFill style={{ backgroundColor: "#0a0b10" }}>
      <Sequence from={0} durationInFrames={690}>
        <LiveApiScene />
      </Sequence>

      <Sequence from={690} durationInFrames={390}>
        <ProfileAndDmsScene />
      </Sequence>

      <Sequence from={1080} durationInFrames={300}>
        <ColdStartCompactScene />
      </Sequence>

      <Sequence from={1380} durationInFrames={420}>
        <ScorecardScene />
      </Sequence>
    </AbsoluteFill>
  );
};
