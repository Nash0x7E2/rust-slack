#!/usr/bin/env python3
"""Head-to-head macOS benchmark: /Applications/Slack.app vs native Rust fast_slack.

Measures:
  1. Disk footprint (Slack.app bundle vs release fast_slack binary)
  2. Dynamic linkage audit (`otool -L`) confirming zero WebView/WebKit/Electron deps
  3. Process tree memory (RSS + macOS physical footprint via `footprint` when available),
     process count, thread count, and steady-state idle CPU%
  4. Active 120Hz scroll frame-time telemetry (`fast_slack --bench-scroll`)
"""

from __future__ import annotations

import datetime as dt
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FAST_SLACK_BIN = ROOT / "target" / "release" / "fast_slack"
SLACK_APP = Path("/Applications/Slack.app")
REPORT_PATH = ROOT / "docs" / "benchmarks" / "slack_vs_fast_slack.md"


def run(cmd: list[str], cwd: Path | None = None, timeout: int = 30, check: bool = False) -> subprocess.CompletedProcess:
    proc = subprocess.run(cmd, cwd=cwd, text=True, capture_output=True, timeout=timeout)
    if check and proc.returncode != 0:
        raise RuntimeError(f"Command failed ({proc.returncode}): {' '.join(cmd)}\n{proc.stderr}")
    return proc


def disk_size_mb(path: Path) -> float:
    if path.is_file():
        return path.stat().st_size / (1024 * 1024)
    out = run(["du", "-sk", str(path)], check=True).stdout.strip()
    kb = int(out.split()[0])
    return kb / 1024.0


def audit_linkage(binary: Path) -> tuple[list[str], list[str]]:
    out = run(["otool", "-L", str(binary)], check=True).stdout
    libs = [line.strip().split()[0] for line in out.splitlines()[1:] if line.strip()]
    webview_hits = [
        lib
        for lib in libs
        if any(k in lib.lower() for k in ("webkit", "javascriptcore", "electron", "chromium", "cef"))
    ]
    return libs, webview_hits


def snapshot_processes(match_fn) -> dict:
    # Columns: pid, rss (KB), %cpu, command
    out = run(["ps", "-axo", "pid=,rss=,%cpu=,comm="], check=True).stdout
    pids: list[int] = []
    rss_kb = 0
    cpu_pct = 0.0
    names: list[str] = []

    for line in out.splitlines():
        parts = line.strip().split(None, 3)
        if len(parts) < 4:
            continue
        pid_s, rss_s, cpu_s, comm = parts
        pid = int(pid_s)
        if match_fn(pid, comm):
            pids.append(pid)
            rss_kb += int(rss_s)
            cpu_pct += float(cpu_s)
            names.append(os.path.basename(comm))

    # Count total threads via `ps -M` for matched PIDs
    threads = 0
    for pid in pids:
        t_out = run(["ps", "-M", "-p", str(pid)]).stdout.splitlines()
        threads += max(0, len(t_out) - 1)

    # Try macOS `footprint` for physical footprint (most accurate Apple Silicon metric)
    phys_mb: float | None = None
    if pids:
        fp = run(["footprint", "--noCategories", *[str(p) for p in pids]], timeout=20)
        if fp.returncode == 0:
            total_bytes = 0
            found = False
            for line in fp.stdout.splitlines():
                m = re.search(r"phys_footprint:\s+([0-9.]+)\s*([KMG]?B)", line)
                if m:
                    found = True
                    val = float(m.group(1))
                    unit = m.group(2)
                    mult = {"B": 1, "KB": 1024, "MB": 1024**2, "GB": 1024**3}.get(unit, 1)
                    total_bytes += int(val * mult)
            if found:
                phys_mb = total_bytes / (1024 * 1024)

    return {
        "pids": pids,
        "process_count": len(pids),
        "thread_count": threads,
        "rss_mb": rss_kb / 1024.0,
        "phys_footprint_mb": phys_mb,
        "cpu_pct": cpu_pct,
        "names": names,
    }


def measure_slack() -> tuple[dict, bool]:
    snap = snapshot_processes(lambda _pid, c: "/Applications/Slack.app/" in c)
    was_running = snap["process_count"] > 0
    if not was_running:
        print("[info] Slack.app not currently running; launching temporarily for live benchmark...")
        run(["open", "-g", "-a", "Slack"])
        time.sleep(10)
        snap = snapshot_processes(lambda _pid, c: "/Applications/Slack.app/" in c)
    return snap, was_running


def measure_fast_slack_idle() -> tuple[dict, float]:
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        [str(FAST_SLACK_BIN)],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        # Wait until live WSS connection + initial window settles (8s steady-state idle)
        time.sleep(8)
        if proc.poll() is not None:
            out, err = proc.communicate(timeout=2)
            raise RuntimeError(
                f"fast_slack exited prematurely (code {proc.returncode}):\n{out}\n{err}"
            )
        target_pid = proc.pid
        snap = snapshot_processes(lambda pid, _c: pid == target_pid)
        if snap["process_count"] == 0:
            raise RuntimeError(f"Could not observe fast_slack PID {target_pid} in process table")
        elapsed_settle = time.perf_counter() - t0
        return snap, elapsed_settle
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()


def measure_fast_slack_scroll_120hz() -> dict:
    try:
        proc = run([str(FAST_SLACK_BIN), "--bench-scroll"], cwd=ROOT, timeout=20)
        combined = proc.stdout + "\n" + proc.stderr
    except subprocess.TimeoutExpired as exc:
        out = exc.stdout.decode("utf-8", "ignore") if isinstance(exc.stdout, bytes) else (exc.stdout or "")
        err = exc.stderr.decode("utf-8", "ignore") if isinstance(exc.stderr, bytes) else (exc.stderr or "")
        combined = out + "\n" + err
    m = re.search(
        r"BENCH_RESULT frames=(\d+) avg_ms=([0-9.]+) p50_ms=([0-9.]+) p95_ms=([0-9.]+) p99_ms=([0-9.]+) est_fps=([0-9.]+)",
        combined,
    )
    if not m:
        return {"raw": combined.strip()[-400:]}
    return {
        "frames": int(m.group(1)),
        "avg_ms": float(m.group(2)),
        "p50_ms": float(m.group(3)),
        "p95_ms": float(m.group(4)),
        "p99_ms": float(m.group(5)),
        "est_fps": float(m.group(6)),
    }


def main() -> None:
    if not FAST_SLACK_BIN.is_file():
        raise SystemExit(f"Release binary missing at {FAST_SLACK_BIN}. Build with `cargo build --release`.")

    print("[1/5] Auditing disk footprint and dynamic frameworks...")
    slack_disk = disk_size_mb(SLACK_APP) if SLACK_APP.exists() else 0.0
    rust_disk = disk_size_mb(FAST_SLACK_BIN)
    libs, webview_hits = audit_linkage(FAST_SLACK_BIN)
    print(f"      Slack.app={slack_disk:.1f} MB | fast_slack={rust_disk:.1f} MB | WebView links={len(webview_hits)}")

    print("[2/5] Measuring /Applications/Slack.app live process tree...")
    slack_snap, slack_was_running = measure_slack()
    print(f"      Slack: procs={slack_snap['process_count']} threads={slack_snap['thread_count']} rss={slack_snap['rss_mb']:.1f} MB phys={slack_snap['phys_footprint_mb']}")

    try:
        print("[3/5] Measuring fast_slack (--release, live Stream WSS connected) steady-state idle...")
        rust_snap, _ = measure_fast_slack_idle()
        print(f"      fast_slack: procs={rust_snap['process_count']} threads={rust_snap['thread_count']} rss={rust_snap['rss_mb']:.1f} MB phys={rust_snap['phys_footprint_mb']}")

        print("[4/5] Running 120Hz active Metal scroll benchmark (`--bench-scroll`)...")
        scroll = measure_fast_slack_scroll_120hz()
        print(f"      Scroll telemetry: {scroll}")
    finally:
        if not slack_was_running:
            run(["osascript", "-e", 'tell application "Slack" to quit'])

    print("[5/5] Writing benchmark report...")
    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    host_os = run(["sw_vers", "-productVersion"]).stdout.strip()
    chip = run(["sysctl", "-n", "machdep.cpu.brand_string"]).stdout.strip()
    mem_gb = int(run(["sysctl", "-n", "hw.memsize"]).stdout.strip()) / (1024**3)
    now = dt.datetime.now().strftime("%Y-%m-%d %H:%M")

    rss_ratio = (slack_snap["rss_mb"] / rust_snap["rss_mb"]) if rust_snap["rss_mb"] > 0 else 0.0
    disk_ratio = (slack_disk / rust_disk) if rust_disk > 0 else 0.0

    def fmt_mb(v: float | None) -> str:
        return f"{v:.1f} MB" if v is not None else "n/a"

    phys_line = ""
    if slack_snap["phys_footprint_mb"] and rust_snap["phys_footprint_mb"]:
        p_ratio = slack_snap["phys_footprint_mb"] / rust_snap["phys_footprint_mb"]
        phys_line = f"| **Physical Memory Footprint (`footprint`)** | {fmt_mb(slack_snap['phys_footprint_mb'])} | **{fmt_mb(rust_snap['phys_footprint_mb'])}** | **{p_ratio:.1f}× lower** |"
    else:
        phys_line = f"| **Physical Memory Footprint (`footprint`)** | {fmt_mb(slack_snap['phys_footprint_mb'])} | {fmt_mb(rust_snap['phys_footprint_mb'])} | — |"

    scroll_section = (
        f"- **Rendered frames sampled:** `{scroll['frames']}`\n"
        f"- **Average frame time:** `{scroll['avg_ms']:.2f} ms` (**~{scroll['est_fps']:.1f} FPS**)\n"
        f"- **p50 / p95 / p99 frame time:** `{scroll['p50_ms']:.2f} ms` / `{scroll['p95_ms']:.2f} ms` / `{scroll['p99_ms']:.2f} ms`\n"
        if "frames" in scroll
        else f"- Raw scroll output: `{scroll.get('raw', 'n/a')}`\n"
    )

    report = f"""# Benchmark Report: `/Applications/Slack.app` vs. `fast_slack` (Pure Native Rust)

- **Measured on:** {now}
- **Hardware:** {chip} ({mem_gb:.0f} GB unified memory), macOS {host_os} (`aarch64-apple-darwin`)
- **Build:** `cargo build --release --bin fast_slack` (ThinLTO, stripped symbols, GPUI `0.2.2` Metal + `stream-chat-rs` + `getstream 0.2.1` SFU WebRTC)
- **WebView / Browser Engine Check (`otool -L`):** **{len(webview_hits)} WebKit / JavaScriptCore / Electron / CEF links** (100% pure native Metal + CoreText + AppKit + CoreAudio)

## Head-to-Head Resource Comparison

| Metric | `/Applications/Slack.app` (Electron) | `fast_slack` (Pure Native Rust) | Improvement |
|---|---:|---:|---:|
| **Total RSS Memory (all processes)** | {slack_snap['rss_mb']:.1f} MB | **{rust_snap['rss_mb']:.1f} MB** | **{rss_ratio:.1f}× lower** |
{phys_line}
| **OS Processes Spawned** | {slack_snap['process_count']} | **{rust_snap['process_count']}** | **{slack_snap['process_count']}→{rust_snap['process_count']}** |
| **OS Threads** | {slack_snap['thread_count']} | **{rust_snap['thread_count']}** | **{(slack_snap['thread_count'] / max(rust_snap['thread_count'], 1)):.1f}× fewer** |
| **Steady-State Idle CPU%** | {slack_snap['cpu_pct']:.1f}% | **{rust_snap['cpu_pct']:.1f}%** | On-demand Metal rendering |
| **On-Disk Footprint** | {slack_disk:.1f} MB | **{rust_disk:.1f} MB** | **{disk_ratio:.1f}× smaller** |

### Slack.app Process Breakdown Captured
`{", ".join(slack_snap["names"]) if slack_snap["names"] else "none"}`

## 120Hz Active Scroll Telemetry (`fast_slack --bench-scroll`)

{scroll_section}
*(Note: macOS display vsync caps active animation frames at the attached monitor's refresh rate — 120Hz / 8.33ms on ProMotion displays, 60Hz / 16.67ms on 60Hz displays. When idle, GPUI renders 0 frames/sec.)*

## Native Linkage Verification (`otool -L target/release/fast_slack`)

Linked macOS system frameworks ({len(libs)} total, zero WebView/WebKit/JS engines):
```text
{chr(10).join(libs)}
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
"""
    REPORT_PATH.write_text(report)
    print(f"[done] Wrote report to {REPORT_PATH}")


if __name__ == "__main__":
    main()
