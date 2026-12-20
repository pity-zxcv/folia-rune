#!/usr/bin/env node
// Phase-1 memory baseline: private working-set measurements for the upstream Electron build
// and the Rune release build, using isolated profiles and the same mock-library scenario.
import fs from 'node:fs';
import path from 'node:path';
import { spawn, execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { fileURLToPath } from 'node:url';
import os from 'node:os';
import { randomBytes } from 'node:crypto';

const execFileAsync = promisify(execFile);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const DRIVER_PORT = Number(process.env.FOLIA_DRIVER_PORT || 9231);
const RUNE_DEBUG_PORT = Number(process.env.FOLIA_RUNE_DEBUG_PORT || 4791);
const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKTREE_ROOT = path.resolve(process.env.FOLIA_PARITY_WORKTREE || path.join(SCRIPT_DIR, '..', '..'));
const RUNTIME_ROOT = path.resolve(process.env.FOLIA_PARITY_RUNTIME || path.join(path.dirname(WORKTREE_ROOT), `${path.basename(WORKTREE_ROOT)}-runtime`));
const INSTANCE = ((process.env.FOLIA_CAPTURE_INSTANCE || process.env.FOLIA_PARITY_INSTANCE || 'w3zz').toLowerCase().replace(/[^a-z0-9]/g, '') + 'xxxx').slice(0, 4);
const ELECTRON_REPO = path.resolve(process.env.FOLIA_REF_REPO || path.join(os.homedir(), 'folia-ref', 'folia-major'));
const DRIVER = process.env.FOLIA_DRIVER || path.join(WORKTREE_ROOT, 'tools', 'parity', 'folia-driver.mjs');
const RUNE_EXE = process.env.FOLIA_RUNE_COPY_EXE || path.join(RUNTIME_ROOT, `folia-rune-${INSTANCE}.exe`);
const RUST_TEST_PROFILE = process.env.FOLIA_RUNE_PROFILE || path.join(process.env.APPDATA || path.join(os.homedir(), 'AppData', 'Roaming'), `Folia-${INSTANCE}`);
const SEED_RUST_LIBRARY = path.join(WORKTREE_ROOT, 'tools', 'parity', 'generate-fixtures.py');
const RUST_FIXTURE_ROOT = process.env.FOLIA_RUST_FIXTURE_ROOT || path.join(RUNTIME_ROOT, 'fixture-library', 'Folia Dev Mock Library');
const ADJUST_WINDOW_SIZE_SCRIPT = path.join(WORKTREE_ROOT, 'tools', 'parity', 'adjust-window-size.ps1');
const MEMORY_PRIVATE_WS_SCRIPT = path.join(WORKTREE_ROOT, 'tools', 'parity', 'memory-private-ws.ps1');
const RUSTCTL = process.env.FOLIA_RUSTCTL || path.join(os.homedir(), 'folia-parity', 'compare', 'rustctl.exe');
const DEBUG_TOKEN = (() => {
  const asked = process.env.FOLIA_DEBUG_TOKEN;
  return asked && asked.trim().length >= 16 ? asked.trim() : randomBytes(16).toString('hex');
})();
const debugHeaders = (extra = {}) => ({ 'X-Folia-Debug-Token': DEBUG_TOKEN, ...extra });
const OUT = process.env.FOLIA_MEMORY_OUT || path.join(WORKTREE_ROOT, 'docs', 'parity', 'memory-results.json');
const RUN_SECONDS = Number(process.env.FOLIA_MEMORY_SECONDS || 60);
const RUNS = Number(process.env.FOLIA_MEMORY_RUNS || 3);

async function postJson(url, body, headers = {}) {
  const response = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify(body) });
  const text = await response.text();
  let json;
  try { json = JSON.parse(text); } catch { json = { raw: text }; }
  if (!response.ok) throw new Error(`${response.status}: ${text}`);
  return json;
}

async function driver(command, args = []) {
  const reply = await postJson(`http://127.0.0.1:${DRIVER_PORT}/cmd`, { cmd: command, args });
  if (!reply.ok) throw new Error(reply.error || `driver ${command} failed`);
  return reply.output || '';
}

async function driverEval(js) {
  const output = await driver('eval', [js]);
  try { return JSON.parse(output); } catch { return output; }
}

async function measureTree(rootPid) {
  const { stdout } = await execFileAsync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', MEMORY_PRIVATE_WS_SCRIPT, '-RootPid', String(rootPid)], { timeout: 15000, windowsHide: true });
  return JSON.parse(stdout);
}

async function sampleForSeconds(rootPid, seconds) {
  const samples = [];
  const started = Date.now();
  for (let i = 0; i < seconds; i += 1) {
    const at = Date.now();
    const sample = await measureTree(rootPid);
    samples.push({ second: i, bytes: sample.bytes, megabytes: sample.megabytes, processIds: sample.processIds, processCount: sample.processCount });
    const wait = Math.max(0, 1000 - (Date.now() - at));
    if (i + 1 < seconds) await sleep(wait);
  }
  const byteValues = samples.map((sample) => sample.bytes);
  const processCounts = samples.map((sample) => sample.processCount);
  const bytes = median(byteValues);
  return {
    rootPid,
    bytes,
    megabytes: bytes / 1048576,
    processCount: median(processCounts),
    processIds: samples.at(-1)?.processIds || [],
    samples,
    elapsedMs: Date.now() - started,
  };
}


async function ensureDriverPortFree() {
  const deadline = Date.now() + 8000;
  while (Date.now() < deadline) {
    try {
      await driver('quit');
    } catch {
      return;
    }
    await sleep(400);
  }
}

async function killHarnessElectrons() {
  const image = path.join(ELECTRON_REPO, 'node_modules', 'electron', 'dist', 'electron.exe');
  const command = `Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq '${image}' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`;
  try { await execFileAsync('powershell', ['-NoProfile', '-Command', command], { timeout: 10000, windowsHide: true }); } catch {}
}

async function startElectron() {
  let lastError = null;
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    await ensureDriverPortFree();
    const child = spawn(process.execPath, [DRIVER, 'serve', '--prod', '--lang', 'en'], {
      cwd: WORKTREE_ROOT, windowsHide: true,
      env: { ...process.env, FOLIA_DRIVER_PORT: String(DRIVER_PORT) },
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    child.stdout.on('data', (chunk) => process.stdout.write(`[driver] ${chunk}`));
    child.stderr.on('data', (chunk) => process.stderr.write(`[driver:err] ${chunk}`));
    const deadline = Date.now() + 45000;
    let ready = false;
    while (Date.now() < deadline && !ready) {
      try { await driver('status'); ready = true; } catch { await sleep(400); }
    }
    if (ready) {
      for (let i = 0; i < 4; i += 1) {
        await driverEval(`(()=>{const b=Array.from(document.querySelectorAll('button')).find(x=>['Use this','Next','Done','Close'].includes(x.innerText.trim())); if(b)b.click(); return b?b.innerText.trim():'none'})()`).catch(() => null);
        await sleep(350);
      }
      const pidText = await driver('main-eval', ['process.pid']);
      const pid = Number(String(pidText).trim());
      return { child, pid };
    }
    lastError = new Error(`electron driver did not start on attempt ${attempt}; child exit ${child.exitCode}`);
    child.kill();
    await killHarnessElectrons();
    await sleep(1000);
  }
  throw lastError || new Error('electron driver did not start');
}

async function stopElectron(ctx) {
  try { await driver('quit'); } catch {}
  const deadline = Date.now() + 5000;
  while (Date.now() < deadline && ctx.child.exitCode === null) await sleep(200);
  if (ctx.child.exitCode === null) ctx.child.kill();
  await killHarnessElectrons();
  await ensureDriverPortFree();
  await sleep(500);
}

async function electronIdleRun() {
  const ctx = await startElectron();
  await driverEval(`(()=>{ if(location.hash) location.hash=''; return 'home' })()`);
  await sleep(2500);
  const sample = await sampleForSeconds(ctx.pid, RUN_SECONDS);
  await stopElectron(ctx);
  return sample;
}

async function electronPlaybackRun() {
  const ctx = await startElectron();
  const loaded = await driverEval(`window.__foliaDev.loadMockLibrary().then(songs=>({count:songs.length,hash:location.hash})).catch(e=>String(e))`);
  await sleep(2500);
  const play = await driverEval(`(()=>{const a=document.querySelector('audio'); if(!a) return {missing:true}; if(a.paused) a.play().catch(()=>{}); return {paused:a.paused,ct:a.currentTime,duration:a.duration}})()`);
  await sleep(1000);
  const state = await driverEval(`(()=>{const a=document.querySelector('audio'); return a?{paused:a.paused,ct:a.currentTime,duration:a.duration}:{missing:true}})()`);
  const sample = await sampleForSeconds(ctx.pid, RUN_SECONDS);
  sample.fixture = { loaded, play, state };
  await stopElectron(ctx);
  return sample;
}

async function rustScene(patch) {
  return postJson(`http://127.0.0.1:${RUNE_DEBUG_PORT}/api/debug/scene`, patch, debugHeaders());
}

async function rustState() {
  const response = await fetch(`http://127.0.0.1:${RUNE_DEBUG_PORT}/api/debug/ui-state`, { headers: debugHeaders() });
  if (!response.ok) throw new Error(`rune state ${response.status}`);
  return response.json();
}

function seedRuneProfile(mode) {
  fs.rmSync(RUST_TEST_PROFILE, { recursive: true, force: true });
  const config = path.join(RUST_TEST_PROFILE, 'config');
  fs.mkdirSync(config, { recursive: true });
  fs.writeFileSync(path.join(config, 'general.toml'), [
    'schema_version = 3',
    'language = "en"',
    'home_tab = "playlist"',
    'online_provider = "ytm"',
    'wall_tools_queue_island_open = false',
    'wall_randomize_on_entry = false',
    'auto_check_update = false',
    '',
  ].join('\n'));
  fs.writeFileSync(path.join(config, 'home.toml'), 'schema_version = 1\nlibrary_suite = "bravais"\n\n');
  return execFileAsync('python', [SEED_RUST_LIBRARY, '--profile', RUST_TEST_PROFILE, '--mode', mode, '--fixture-root', RUST_FIXTURE_ROOT], { timeout: 45000, windowsHide: true });
}

async function resizeRune(pid) {
  await execFileAsync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ADJUST_WINDOW_SIZE_SCRIPT, '-ProcessId', String(pid), '-X', '1260', '-Y', '20', '-DeltaWidth', '0', '-DeltaHeight', '0'], { timeout: 10000, windowsHide: true });
  await sleep(900);
  for (let i = 0; i < 5; i += 1) {
    const response = await fetch(`http://127.0.0.1:${RUNE_DEBUG_PORT}/api/debug/layout`, { headers: debugHeaders() });
    const layout = await response.json();
    const scale = Number(layout.scale || 1);
    const dw = Math.round((1200 - Number(layout.width)) * scale);
    const dh = Math.round((800 - Number(layout.height)) * scale);
    if (Math.abs(dw) <= 1 && Math.abs(dh) <= 1) break;
    await execFileAsync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ADJUST_WINDOW_SIZE_SCRIPT, '-ProcessId', String(pid), '-X', '1260', '-Y', '20', '-DeltaWidth', String(dw), '-DeltaHeight', String(dh)], { timeout: 10000, windowsHide: true });
    await sleep(400);
  }
}

async function startRune(mode) {
  await seedRuneProfile(mode);
  const log = fs.openSync(process.env.FOLIA_RUNE_LOG || path.join(RUNTIME_ROOT, 'rune-memory.log'), 'a');
  const child = spawn(RUNE_EXE, [], {
    windowsHide: true,
    env: {
      ...process.env,
      FOLIA_DEBUG_API: '1',
      FOLIA_DEBUG_PORT: String(RUNE_DEBUG_PORT),
      FOLIA_DEBUG_TOKEN: DEBUG_TOKEN,
    },
    stdio: ['ignore', log, log],
  });
  const deadline = Date.now() + 20000;
  let ready = false;
  while (Date.now() < deadline) {
    try { await rustState(); ready = true; break; } catch { await sleep(250); }
  }
  if (!ready) { child.kill(); throw new Error('rune debug API did not start'); }
  await resizeRune(child.pid);
  return { child, pid: child.pid };
}

async function stopRune(ctx) {
  try { await execFileAsync(RUSTCTL, ['close', '--pid', String(ctx.pid)], { timeout: 5000, windowsHide: true }); } catch {}
  const deadline = Date.now() + 3000;
  while (Date.now() < deadline) {
    try { process.kill(ctx.pid, 0); await sleep(200); } catch { break; }
  }
  try { process.kill(ctx.pid); } catch {}
  try { await execFileAsync('powershell', ['-NoProfile', '-Command', `Stop-Process -Id ${ctx.pid} -Force -ErrorAction SilentlyContinue`], { timeout: 5000, windowsHide: true }); } catch {}
  await sleep(500);
}

async function runeIdleRun() {
  const ctx = await startRune('empty');
  await rustScene({ nav: 'collection' }).catch(() => null);
  await sleep(2500);
  const sample = await sampleForSeconds(ctx.pid, RUN_SECONDS);
  sample.state = await rustState().catch(() => null);
  await stopRune(ctx);
  return sample;
}

async function runePlaybackRun() {
  const ctx = await startRune('mock');
  await sleep(3000);
  await rustScene({ nav: 'player', seek: 0, play: true });
  await sleep(1500);
  let initial = await rustState();
  if (initial.playback?.state !== 'Playing') {
    await rustScene({ play: true }).catch(() => null);
    await sleep(1000);
    initial = await rustState();
  }
  const sample = await sampleForSeconds(ctx.pid, RUN_SECONDS);
  sample.fixture = { initialPlayback: initial.playback, finalPlayback: (await rustState().catch(() => null))?.playback };
  await stopRune(ctx);
  return sample;
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.floor(sorted.length / 2)];
}

async function repeat(label, fn) {
  const samples = [];
  for (let i = 0; i < RUNS; i += 1) {
    console.log(`memory ${label} run ${i + 1}/${RUNS}`);
    samples.push(await fn());
    console.log(`  ${samples.at(-1).megabytes} MB across ${samples.at(-1).processCount} process(es)`);
  }
  return {
    samples,
    megabytes: samples.map((s) => s.megabytes),
    medianMegabytes: median(samples.map((s) => s.megabytes)),
    medianBytes: median(samples.map((s) => s.bytes)),
  };
}

async function main() {
  const only = process.argv[2] || '';
  let prior = {};
  try { prior = JSON.parse(fs.readFileSync(OUT, 'utf8')); } catch {}
  const result = {
    ...prior,
    method: 'Win32_PerfFormattedData_PerfProc_Process WorkingSetPrivate summed over the root process tree once per second; each run reports the median per-second total',
    dwellSeconds: RUN_SECONDS,
    runsPerCell: RUNS,
    builds: {
      electron: 'upstream production Vite build launched unpackaged by Electron (ELECTRON_DEV=false, dist/index.html), with test-only devtools exposure',
      rune: 'cargo --release folia-app-rune, byte-patched copy only for profile isolation',
    },
  };
  const writePartial = () => {
    fs.mkdirSync(path.dirname(OUT), { recursive: true });
    fs.writeFileSync(OUT, JSON.stringify(result, null, 2));
  };
  if (!only || only === 'electron-idle') { result.electronIdle = await repeat('electron idle', electronIdleRun); writePartial(); }
  if (!only || only === 'electron-playback') { result.electronPlayback = await repeat('electron playback', electronPlaybackRun); writePartial(); }
  if (!only || only === 'rune-idle') { result.runeIdle = await repeat('rune idle', runeIdleRun); writePartial(); }
  if (!only || only === 'rune-playback') { result.runePlayback = await repeat('rune playback', runePlaybackRun); writePartial(); }
  writePartial();
  console.log(`wrote ${OUT}`);
}

main().catch((error) => {
  console.error(error.stack || error.message || error);
  process.exitCode = 1;
});
