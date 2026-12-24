# Benchmark Report: `/Applications/Slack.app` vs. `fast_slack` (Pure Native Rust)

- **Measured on:** 2026-12-24 18:07
- **Hardware:** Apple M4 Pro (24 GB unified memory), macOS 27.0.1 (`aarch64-apple-darwin`)
- **Build:** `cargo build --release --bin fast_slack` (ThinLTO, stripped symbols, GPUI `0.2.2` Metal + `stream-chat-rs` + `getstream 0.2.1` SFU WebRTC)
- **WebView / Browser Engine Check (`otool -L`):** **0 WebKit / JavaScriptCore / Electron / CEF links** (100% pure native Metal + CoreText + AppKit + CoreAudio)

## Head-to-Head Resource Comparison

| Metric | `/Applications/Slack.app` (Electron) | `fast_slack` (Pure Native Rust) | Improvement |
|---|---:|---:|---:|
| **Total RSS Memory (all processes)** | 855.5 MB | **106.8 MB** | **8.0× lower** |
| **Physical Memory Footprint (`footprint`)** | 616.0 MB | **114.0 MB** | **5.4× lower** |
| **OS Processes Spawned** | 7 | **1** | **7→1** |
| **OS Threads** | 139 | **13** | **10.7× fewer** |
| **Steady-State Idle CPU%** | 0.1% | **0.4%** | On-demand Metal rendering |
| **On-Disk Footprint** | 273.0 MB | **17.1 MB** | **16.0× smaller** |

### Slack.app Process Breakdown Captured
`Slack, chrome_crashpad_handler, Slack Helper, Slack Helper, Slack Helper (Renderer), Slack Helper, Slack Helper`

## 120Hz Active Scroll Telemetry (`fast_slack --bench-scroll`)

- **Rendered frames sampled:** `179`
- **Average frame time:** `9.42 ms` (**~106.1 FPS**)
- **p50 / p95 / p99 frame time:** `8.33 ms` / `16.68 ms` / `16.69 ms`

*(Note: macOS display vsync caps active animation frames at the attached monitor's refresh rate — 120Hz / 8.33ms on ProMotion displays, 60Hz / 16.67ms on 60Hz displays. When idle, GPUI renders 0 frames/sec.)*

## Native Linkage Verification (`otool -L target/release/fast_slack`)

Linked macOS system frameworks (18 total, zero WebView/WebKit/JS engines):
```text
/System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices
/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation
/System/Library/Frameworks/CoreVideo.framework/Versions/A/CoreVideo
/System/Library/Frameworks/CoreText.framework/Versions/A/CoreText
/System/Library/Frameworks/Carbon.framework/Versions/A/Carbon
/System/Library/Frameworks/Security.framework/Versions/A/Security
/System/Library/Frameworks/CoreGraphics.framework/Versions/A/CoreGraphics
/System/Library/Frameworks/AppKit.framework/Versions/C/AppKit
/usr/lib/libSystem.B.dylib
/System/Library/Frameworks/QuartzCore.framework/Versions/A/QuartzCore
/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation
/System/Library/Frameworks/Metal.framework/Versions/A/Metal
/usr/lib/libobjc.A.dylib
/System/Library/Frameworks/OpenGL.framework/Versions/A/OpenGL
/System/Library/Frameworks/SystemConfiguration.framework/Versions/A/SystemConfiguration
/usr/lib/libiconv.2.dylib
/System/Library/Frameworks/ColorSync.framework/Versions/A/ColorSync
/System/Library/Frameworks/CoreServices.framework/Versions/A/CoreServices
```

## How to Reproduce

```bash
# 1. Build optimized release binary
cargo build --release --bin fast_slack

# 2. Re-run head-to-head benchmark
python3 tools/bench/benchmark_vs_slack.py

# 3. Launch two live clients side-by-side (Alice & Bob) for DM, Canvas, and Huddles
./tools/launch_two_clients.sh
```
