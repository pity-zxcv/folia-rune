# perfbench

`perfbench.ps1` is Folia's performance-budget measurement harness. It launches
the real release Rune app (`folia-app-rune.exe`) and samples the OS from the
outside while driving the app through its existing loopback debug API.

## Run

```powershell
# from the repository root, after a release build
cargo build --release --locked -p folia-app-rune --bin folia-app-rune

# 3 runs, full 60s scenarios, gate against perf-budgets.toml
powershell -NoProfile -ExecutionPolicy Bypass -File tools/perfbench/perfbench.ps1 `
  -Exe target/release/folia-app-rune.exe `
  -OutDir docs/perf/results
```

`-Exe` defaults to `$env:CARGO_TARGET_DIR/release/folia-app-rune.exe` or
`target/release/folia-app-rune.exe`; `-BudgetsPath` defaults to
`perf-budgets.toml` at the repo root; `-OutDir` defaults to `perf-results/`.

The tool writes `perf-<timestamp>.json` and `perf-<timestamp>.md` (plus
`latest.json` / `latest.md`) and exits non-zero when a budget is exceeded.
Useful switches:

| Switch | Meaning |
|---|---|
| `-Runs N` | runs per invocation (default 3; medians are taken across runs) |
| `-DurationSeconds N` | length of each timed scenario (default 60) |
| `-NavRounds N` | navigation rounds for the leak scenario (default 20; 3 switches per round) |
| `-NavDwellMs N` | dwell on each surface during the navigation loop (default 450) |
| `-FixtureSeconds N` | synthetic sine WAV length (default 180; must exceed two timed scenarios) |
| `-WarmupSeconds N` | settle time after navigating before a timed window (default 3) |
| `-SkipPreflight` | skip the discarded preflight launch (default preflight wakes the display and warms caches) |
| `-AudioDevice NAME` | seed `audio.toml` `output_device` (default: system default output) |
| `-AppLogLevel LEVEL` | `FOLIA_LOG` for the app (default `error`; `info` / `warn` for diagnostics) |
| `-StartupTrace` | sample the process tree while waiting for the first frame and record `startup_trace` |
| `-GpuOptional` | skip GPU performance-counter probes entirely and mark GPU metrics optional (CI); GPU metrics never gate anyway |
| `-NavKeepPlaying` | keep playback running during the navigation leak loop (default pauses it to isolate navigation allocations) |
| `-SkipGate` | report budget failures but exit 0 |
| `-KeepWork` | keep the isolated profiles/logs under `%TEMP%\folia-perfbench-*` |
| `-WorkRoot DIR` | explicit work root (fixtures, profiles, frame logs) |

Requirements: Windows PowerShell 5.1+ (x64), a release binary built with the
workspace's `rune` `frame-profile` feature enabled, and an interactive desktop
session in which the app window can be raised (the script brings it to the
topmost z-order and verifies `/api/debug/ui-state` reports visible and not
occluded).

## What it does

Before the measured runs, unless `-SkipPreflight` is passed, it performs one
discarded launch with the same setup. That launch wakes a powered-off monitor
and warms the OS/driver caches, so the three measured cold starts are normal
warm-disk cold starts and none of them is the display-wake run.

For each run it creates a fresh isolated profile at
`<work>/profiles/runN`, seeding:

* `config/general.toml`: `language = "en"`, `home_tab = "local"`,
  `auto_check_update = false`
* `config/desktop.toml`: `mod_system_enabled = false`,
  `mod_community_enabled = false`
* `config/mods.toml` / `config/sources.toml`: all built-in online providers
  (including the native `navidrome` provider) disabled and no custom sources.
  The built-in providers are network-backed
  (account/feed reads, cover downloads) and would otherwise make idle CPU,
  memory and the navigation leak depend on network timing. Local playback,
  lyrics, visualizer, home/library and wall remain fully active. This is a
  supported user setting, not an app code change.
* optionally `config/audio.toml` with `output_device = <NAME>` from
  `-AudioDevice`

It then launches the app with:

* `FOLIA_HOME=<profile>` (small opt-in hook in `folia-store`; config/data/cache
  live under `<profile>/config`, `<profile>/data`, `<profile>/cache`)
* `FOLIA_DEBUG_API=1`, a free loopback `FOLIA_DEBUG_PORT`, and a per-run
  `FOLIA_DEBUG_TOKEN` (at least 16 characters; generated when unset and sent as
  `X-Folia-Debug-Token` on every debug API request)
* `FOLIA_INSTANCE_ID=perf-<harness pid>-<run>` so parallel Folia instances on
  a shared machine cannot take the single-instance claim (the release build
  now honours this variable too, defaulting to the upstream id when unset)
* `RUNE_FRAME_LOG=<work>/runN/frames.jsonl` (one JSON line per drawn frame)

The synthetic fixtures (`perf-fixture-220hz.wav`, 180s 44.1kHz mono 16-bit
220Hz sine at amplitude 0.05, plus a matching `.lrc`) are generated in
`<work>/fixtures`; no copyrighted music is used. The folder is imported through
the existing `/api/debug/scene {"import_folder": ...}` entry, the track is
started through `{"play_local": 0, "play": true}`, and surfaces are switched
through `{"nav": "collection"|"lattice"|"player"}`.

Scenarios, in order, in one app lifetime:

1. `cold_start` - process launch to first drawn frame. Measured with the
   frame-profile log's first line (`t + total`) minus a QPC timestamp taken
   immediately after `Process.Start` returns. The debug API is not involved.
2. `idle_home` - 60s paused on the Collection (library/home) surface after the
   import settles. Gates idle private bytes and idle CPU.
3. `playing_home` - 60s playing the fixture while the Collection surface is
   visible. Gates playing private bytes. The rune app opens the audio engine
   lazily on the first play intent (or auto-playing session restore), so the
   harness records `engine_available_at_startup` (false is expected) and waits
   up to 10s after `Playing` for `engine_diag` to appear before sampling; a
   headless runner without an output device proceeds on the mock seam and
   records `engine_available: false` for the playing scenarios.
4. `player_visualizer` - 60s playing on the Player surface (lyrics + visualizer).
   Informational (memory, CPU, frame timings, GPU).
5. `navigation_loop` - from Player, the transport is paused (unless
   `-NavKeepPlaying`) so continuous visualizer animation is not mixed into the
   navigation allocation result; five warm-up rounds absorb one-time surface
   caches, then a 3s baseline memory
   window, 20 rounds of Collection -> Lattice -> Player (60 surface switches,
   450ms dwell each) with a memory sample after each round, a final 3s window,
   and the private-bytes growth between the two windows. Gates leak growth.

Samples are taken once per second in timed windows (every 400ms in leak
windows) over the app's whole process tree (Win32 Toolhelp snapshot; with
console inheritance the release app is normally the only member):
private bytes / commit (`PagefileUsage`), private working set
(`NtQueryInformationProcess(ProcessVmCounters)` `PrivateWorkingSetSize`; falls
back to `GetProcessMemoryInfo` and marks it missing if unavailable), working
set, CPU time (kernel + user). GPU dedicated/shared memory is read from the
Windows `GPU Process Memory` performance counters by matching `pid_<pid>`
instances to tree PIDs when those counters exist; otherwise it is `null`.

Frame stats come from the frame-profile log sliced by QPC window boundaries:
frame count, FPS, inter-frame interval p50/p95/p99, per-frame total work
p50/p95/p99, and `animating` frames. Percentiles are nearest-rank. All
medians across runs are medians of the per-run values (and for memory/CPU,
each run value is itself the median/mean over its samples).

While running, the harness holds a per-thread `SetThreadExecutionState`
display/system-awake power request and asks the monitor to turn on before each
launch. This is scoped to the harness lifetime and changes no system power
setting; without it an unattended run can hit the machine's display-off
timeout, and DXGI present then stalls for seconds, corrupting frame timings and
the cold-start number. The app is started with `CreateNoWindow = false` so the
console-subsystem child inherits the harness console instead of spawning its
own hidden `conhost.exe` (that extra process would join the measured tree and,
observed on this machine, could add multi-second delays to cold start).

See `docs/perf/BUDGETS.md` for the budgets, the measured values and why some
metrics cannot be measured here.

## Startup and memory diagnostics (D2-2)

The release app accepts two opt-in diagnostic switches; both are inert unless
the environment variable is set (no extra threads or per-frame work):

* **Startup milestones.** Run the harness with
  `FOLIA_STARTUP_TRACE=1` in the environment and `-AppLogLevel info` (or
  `FOLIA_STARTUP_TRACE=1` with `FOLIA_LOG=info` for a manual launch). The app
  logs `folia_startup` records with `elapsed_ms` since `main` started:
  `run:*` (process start, font thread, single-instance claim, app built,
  shell services spawned), `init:*` (settings load, state built, session
  restore, online/mod host setup or skip, library scan spawn), `engine:*`
  (lazy async engine install), and `view:first_call` (first view build).
  Compare these with rune's own `RUNE_FRAME_LOG` first frame line to separate
  app-owned work from rune/wgpu/window startup and first-frame rendering.
* **Heap histogram.** Build with
  `cargo build --release --locked -p folia-app-rune --bin folia-app-rune --features alloc-count`
  and run with `FOLIA_ALLOC_STATS=<path>`. A counting `#[global_allocator]`
  overwrites `<path>` every 2s with JSON containing live requested bytes,
  peak requested bytes, allocation/free/realloc counts and a live-bytes
  histogram in log2 size buckets. The feature is off by default (zero
  overhead in normal/gated builds); use it to attribute idle heap before and
  after a trim. The process' Win32 private bytes include GPU driver commit,
  thread stacks, mapped images and allocator metadata, so compare the heap
  figure with the perfbench private-bytes figure rather than expecting them
  to match.
