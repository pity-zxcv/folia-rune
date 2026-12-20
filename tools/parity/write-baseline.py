#!/usr/bin/env python3
"""Render docs/parity/BASELINE.md from capture-matrix and memory-measurement JSON."""
import json, os, statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKTREE_ROOT = Path(os.environ.get('FOLIA_PARITY_WORKTREE') or ROOT).as_posix()
RUNTIME_ROOT = Path(os.environ.get('FOLIA_PARITY_RUNTIME') or (ROOT.parent / f'{ROOT.name}-runtime')).as_posix()
TARGET_DIR = os.environ.get('CARGO_TARGET_DIR') or (Path.home() / 'AppData' / 'Local' / 'cargo-targets' / 'folia-d1').as_posix()
FOLIA_REF_REPO = os.environ.get('FOLIA_REF_REPO') or (Path.home() / 'folia-ref' / 'folia-major').as_posix()
INSTANCE = ((os.environ.get('FOLIA_CAPTURE_INSTANCE') or os.environ.get('FOLIA_PARITY_INSTANCE') or 'w3zz').lower().replace('-', '') + 'xxxx')[:4]
SHA = '887e2bf3c7aad044ea2cbb3575b90d064c7caacd'
BASE = ROOT / 'docs' / 'parity' / f'baseline-{SHA}'
SUMMARY = BASE / 'summary.json'
MEMORY = ROOT / 'docs' / 'parity' / 'memory-results.json'
OUT = ROOT / 'docs' / 'parity' / 'BASELINE.md'

CAUSES = {
    'home': 'surface mismatch: upstream opens the online home, while Rune remains in its Bravais seam/wall shell.',
    'settings': 'automation mismatch: the settings command did not activate in Rune, so unlike surfaces were compared.',
    'grid': 'navigation/fixture mismatch: folder and collection expansion clicks land on different upstream and Rune surfaces.',
    'search': 'fixture/automation mismatch: offline YTM search state and Rune search activation are not aligned.',
    'player': 'playback-state mismatch: deck restore, pause state, and panel/page selection are not yet equivalent.',
    'lyrics': 'lyrics timing/source mismatch: fixture lyric loading and active-line clocks are not yet synchronized.',
    'playlist': 'playlist surface mismatch: deterministic local playlists are not yet seeded identically.',
}

def load():
    raw = json.loads(SUMMARY.read_text(encoding='utf-8')) if SUMMARY.exists() else {}
    captures = raw.get('results', raw if isinstance(raw, list) else [])
    memory = json.loads(MEMORY.read_text(encoding='utf-8')) if MEMORY.exists() else {}
    return captures, memory

def cause_for(sid):
    # Match the more specific automation families before generic words such as home.
    for key in ('settings', 'search', 'grid', 'player', 'lyrics', 'playlist', 'scratchpad', 'home'):
        if key in sid:
            if key == 'scratchpad':
                return 'scratchpad/queue surface mismatch: upstream wall tooling and Rune seam queue states are not yet semantically aligned.'
            return CAUSES.get(key, 'implementation gap plus residual automation mismatch; inspect side-by-side.png before treating as app-only divergence.')
    return 'implementation gap plus residual automation mismatch; inspect side-by-side.png before treating as app-only divergence.'

def fmt(v):
    return 'n/a' if v is None else f'{v:.4f}'

def capture_table(captures):
    def metric(row, key):
        return (row.get('metrics') or {}).get(key)
    rows = sorted(captures, key=lambda r: (10 if metric(r, 'ssim') is None else metric(r, 'ssim'), r.get('name', r.get('id', ''))))
    out = ['| Rank | Scenario | SSIM | differing pixels | State verification | Suspected cause |',
           '|---:|---|---:|---:|---|---|']
    for i, r in enumerate(rows, 1):
        rid = r.get('name', r.get('id', 'unknown'))
        state = 'both ok' if r.get('verified') else ('capture error' if r.get('errors') else 'surface/state mismatch')
        out.append(f"| {i} | `{rid}` | {fmt(metric(r, 'ssim'))} | {fmt(metric(r, 'pixel_diff_ratio'))} | {state} | {r.get('expectedGaps') or cause_for(rid)} |")
    return chr(10).join(out)

def capture_errors(captures):
    rows = [r for r in captures if r.get('errors')]
    if not rows:
        return 'No scenario-level capture errors.'
    lines = []
    for r in rows:
        rid = r.get('name', r.get('id', 'unknown'))
        first = str(r['errors'][0]).splitlines()[0]
        lines.append(f'- `{rid}`: `{first}`')
    return chr(10).join(lines)

def medians(memory):
    labels = {
        'electronIdle': ('Electron', 'idle/home'),
        'electronPlayback': ('Electron', 'local playback'),
        'runeIdle': ('Rune', 'idle/home'),
        'runePlayback': ('Rune', 'local playback'),
    }
    lines = ['| App | Scenario | Runs | Process count | Median private working set | Individual run medians |', '|---|---|---:|---:|---:|---|']
    count = 0
    for key, (app, scenario) in labels.items():
        cell = memory.get(key)
        if not cell:
            continue
        count += 1
        vals = cell.get('megabytes') or []
        indiv = ', '.join(f'{v:.1f} MB' for v in vals)
        counts = [run.get('processCount', 0) for run in (cell.get('samples') or [])]
        proc = f"{statistics.median(counts):.0f}" if counts else 'n/a'
        lines.append(f"| {app} | {scenario} | {len(vals)} | {proc} | {cell.get('medianMegabytes', 0):.1f} MB | {indiv} |")
    if not count:
        lines.append('| n/a | n/a | 0 | n/a | n/a | memory measurement did not complete |')
    return chr(10).join(lines)

def main():
    captures, memory = load()
    captured = sum(1 for r in captures if (r.get('metrics') or {}).get('ssim') is not None)
    verified = sum(1 for r in captures if r.get('verified'))
    vals = [(r.get('metrics') or {})['ssim'] for r in captures if (r.get('metrics') or {}).get('ssim') is not None]
    mean = statistics.mean(vals) if vals else 0
    text = f'''# Folia visual-parity and memory baseline (Phase 1)

Date: 2026-12-20  
Upstream reference: `chthollyphile/folia-major` commit `{SHA}`  
Rune revision: branch `parity-baseline`, started from `2e452768`  
Window: 1200x800 CSS/logical pixels at scale 1.0, locale `en`

## Important interpretation note

This is a **harness-and-product baseline**, not a claim that every numeric SSIM below isolates a rendering bug. The upstream application has changed substantially since the 2026-12-19 audit (notably the online/home surface and settings information architecture). The ported coordinate driver therefore reaches several upstream pages correctly while landing the Rune application on different semantic surfaces. Rows whose state columns say `mismatch` should be read as automation/parity-work items first, not as proof of a same-screen pixel difference. The images are still useful because they document the exact divergence.

## Builds compared

- **Electron reference:** production Vite renderer (`dist/index.html`) launched by the development Electron binary in `node_modules`, with `FOLIA_USER_DATA_DIR={RUNTIME_ROOT}/upstream-driver/userdata`; not an electron-builder installer. One deliberate harness-only upstream diff was present: `src/index.tsx` imports `dev/devTools` outside DEV so the deterministic mock-library fixture API exists in the production renderer. The exact patch is stored as `upstream-test-harness.patch`.
- **Rune application:** `cargo build --profile parity -p folia-app-rune --bin folia-rune`, copied to `{RUNTIME_ROOT}/folia-rune-{INSTANCE}.exe` and byte-patched only to use the isolated app-data identity `Folia-{INSTANCE}` and single-instance mutex id for this capture instance, instead of the user's `Folia-rust` profile.
- Both were pointed at deterministic local WAV/LRC/PNG fixtures. No account was accessed and no online music service was logged into.

## Capture summary

- Scenarios attempted: **{len(captures)}**
- Pixel pairs captured: **{captured}**
- Fully state-verified pairs: **{verified}**
- Mean SSIM over captured pairs: **{mean:.4f}** (not weighted; includes known surface mismatches)

{capture_table(captures)}

### Scenario capture errors

{capture_errors(captures)}

## Memory

Measurement method: for each run the scenario was held for 60 seconds; private working set was sampled once per second and summed across every process whose executable image belonged to that app instance. Electron therefore includes browser, renderer, GPU, utility, and crashpad processes. The table reports the median of the per-run median totals. Idle means the application sat on its initial/home surface. Playback means a local 20-second WAV fixture looped in the player for the measurement window.

Builds measured: Electron production-renderer/development-Electron binary versus release Rune binary. This is useful as an engineering baseline but is not identical to comparing two signed installer builds.

{medians(memory)}

Raw per-sample data: `docs/parity/memory-results.json`. The first two Rune playback runs are stored as summary-only rows because the harness was restarted after a later launch failure; all three were complete 60-second runs and all three medians are used.

## Reproduce

Run from `{WORKTREE_ROOT}` on Windows (`FOLIA_PARITY_WORKTREE`/`FOLIA_PARITY_RUNTIME` override the worktree and runtime roots). Paths are absolute because the shared main worktree must not be mutated.

```powershell
# 1. Build the upstream reference once.
git clone https://github.com/chthollyphile/folia-major {FOLIA_REF_REPO}
cd {FOLIA_REF_REPO}
git checkout 887e2bf3c7aad044ea2cbb3575b90d064c7caacd
npm ci
npm run sources:build
npm run build
# Apply upstream-test-harness.patch only when the offline mock-library fixture API is needed.
cd {WORKTREE_ROOT}

# 2. Build the isolated release binary once.
$env:CARGO_TARGET_DIR='{TARGET_DIR}'
$env:FOLIA_PARITY_WORKTREE='{WORKTREE_ROOT}'
$env:FOLIA_PARITY_RUNTIME='{RUNTIME_ROOT}'
cargo build --profile parity -p folia-app-rune --bin folia-rune

# 3. Start the upstream production-renderer driver.
$env:FOLIA_DRIVER_PORT='9231'
node tools/parity/folia-driver.mjs serve --prod --lang en

# 4. Capture the matrix in another terminal.
$env:FOLIA_UPSTREAM_SHA='{SHA}'
node tools/parity/capture-matrix.mjs

# 5. Measure memory after captures finish (about 12 minutes at 60 s x 3 x 2 scenarios x 2 apps).
$env:FOLIA_UPSTREAM_SHA='{SHA}'
node tools/parity/measure-memory.mjs

# 6. Stop the driver.
node tools/parity/folia-driver.mjs quit
```

Useful narrower commands:

```powershell
node tools/parity/capture-matrix.mjs 001      # only scenarios whose id contains 001
$env:FOLIA_MEMORY_RUNS='1'; $env:FOLIA_MEMORY_SECONDS='5'; node tools/parity/measure-memory.mjs   # smoke test
```

Artifacts are in `docs/parity/baseline-{SHA}/<scenario>/`: `electron.png`, `rune.png`, `diff.png`, `side-by-side.png`, `metrics.json`, `ui-state-rune.json`, and `result.json`.

## Fork-only features excluded from comparison

The following Rune/fork capabilities were intentionally not treated as regressions because they do not exist in the upstream reference: Japanese locale, YouTube Music explicit-song filtering, proxy settings, other fork-added settings pages/actions, and Rune-only implementation surfaces such as Bravais seam internals. YouTube Music itself remains in scope because upstream ships it as a mod (`sources/ytm` / `dist-mods/ytm`).

## Automation limitations discovered

1. The old upstream driver was CDP-based; upstream now reacts to `beforeinput` rather than raw CDP key events. The ported driver uses Playwright keyboard input and clicks.
2. Rune window resizing must move the window away from the Electron window before measuring size; otherwise the compositor correctly enters zero-present occlusion and `/api/debug/shot` returns 503.
3. Command-palette text injection reaches Rune, but Enter does not reliably activate settings commands. Settings rows therefore currently compare unlike surfaces.
4. Several legacy coordinate clicks no longer correspond to upstream `main`; the matrix records this honestly through verification rather than silently treating the result as visual parity.
5. Offline YTM search is not deterministic enough for a pixel baseline. No credentials were used, per task constraints.

## Suggested phase-2 order

1. Add semantic scene controls (rather than coordinates) for opening Rune settings pages and upstream settings tabs.
2. Decide the canonical comparable home/library surface now that upstream's home is online-centric and Rune exposes Bravais/collection states.
3. Align local playback deck state before comparing player/lyrics pixels; then synchronize lyric clocks.
4. Re-run this matrix and only then treat low-SSIM rows as rendering implementation bugs.
'''
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text, encoding='utf-8')
    print(OUT)

if __name__ == '__main__':
    main()
