#!/usr/bin/env node
// Automated Folia Electron/Rust screenshot parity matrix.
// Writes only to isolated runtime directories; it does not modify either application repository.

import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { execFile, spawn } from 'node:child_process';
import { promisify } from 'node:util';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { randomBytes } from 'node:crypto';

const execFileAsync = promisify(execFile);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// Reconciles W2/W3 harnesses. All paths/ports/profile/mutex ids are env-overridable so
// both worktrees and the integration worktree can run the same script safely.
const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKTREE_ROOT = path.resolve(process.env.FOLIA_PARITY_WORKTREE || path.join(SCRIPT_DIR, '..', '..'));
const RUNTIME_ROOT = path.resolve(process.env.FOLIA_PARITY_RUNTIME || path.join(path.dirname(WORKTREE_ROOT), `${path.basename(WORKTREE_ROOT)}-runtime`));
const INSTANCE = ((process.env.FOLIA_CAPTURE_INSTANCE || process.env.FOLIA_PARITY_INSTANCE || 'w3zz').toLowerCase().replace(/[^a-z0-9]/g, '') + 'xxxx').slice(0, 4);
const PROFILE_NAME = `Folia-${INSTANCE}`;
const MUTEX_ID = `top.izuna.folia${INSTANCE.slice(0, 2)}par`;
const ELECTRON_REPO = path.resolve(process.env.FOLIA_REF_REPO || path.join(os.homedir(), 'folia-ref', 'folia-major'));
const DRIVER_PORT = Number(process.env.FOLIA_DRIVER_PORT || 9231);
const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(os.homedir(), 'AppData', 'Local', 'cargo-targets', 'folia-d1');
const RUST_SOURCE_EXE = process.env.FOLIA_RUNE_SOURCE_EXE || path.join(TARGET_DIR, 'parity', 'folia-rune.exe');
// A same-length patch of the copied binary redirects its hardcoded app directory/profile name
// and single-instance mutex id to this harness instance. The cargo output and repository are never modified.
const RUST_EXE = process.env.FOLIA_RUNE_COPY_EXE || path.join(RUNTIME_ROOT, `folia-rune-${INSTANCE}.exe`);
const RUST_TEST_PROFILE = process.env.FOLIA_RUNE_PROFILE || path.join(process.env.APPDATA || path.join(os.homedir(), 'AppData', 'Roaming'), `Folia-${INSTANCE}`);
const RUSTCTL = process.env.FOLIA_RUSTCTL || path.join(os.homedir(), 'folia-parity', 'compare', 'rustctl.exe');
const DEBUG_TOKEN = (() => {
  const asked = process.env.FOLIA_DEBUG_TOKEN;
  return asked && asked.trim().length >= 16 ? asked.trim() : randomBytes(16).toString('hex');
})();
const debugHeaders = (extra = {}) => ({ 'X-Folia-Debug-Token': DEBUG_TOKEN, ...extra });
const THRESHOLD = 16;
// Software-rendered (WARP) machines such as cloud VMs need much longer startup windows.
// Set FOLIA_MATRIX_TIMEOUT_SCALE=6 (or higher) there; locally the default 1 keeps the fast path.
const TIMEOUT_SCALE = Math.max(1, Number(process.env.FOLIA_MATRIX_TIMEOUT_SCALE) || 1);
const SEED_RUST_LIBRARY = path.join(WORKTREE_ROOT, 'tools', 'parity', 'generate-fixtures.py');
const UPSTREAM_BUILTIN_MODS = path.join(ELECTRON_REPO, 'dist-mods');
const RUST_FIXTURE_ROOT = process.env.FOLIA_RUST_FIXTURE_ROOT || path.join(RUNTIME_ROOT, 'fixture-library', 'Folia Dev Mock Library');
const ADJUST_WINDOW_SIZE_SCRIPT = path.join(WORKTREE_ROOT, 'tools', 'parity', 'adjust-window-size.ps1');
const COMPARE_SHOTS_SCRIPT = path.join(WORKTREE_ROOT, 'tools', 'parity', 'compare_shots.py');
const electronRequire = createRequire(path.join(ELECTRON_REPO, 'package.json'));

// Rust coordinates are iced logical window coordinates at the default 1200x800 size.
// They were established from WGC captures of the same window. The settings modal is centered and stable at that size.
const RUST_HOME_GEAR_EMPTY = { x: 620, y: 711 };
const RUST_HOME_GEAR_WITH_PLAYER = { x: 620, y: 611 };
const RUST_SETTINGS_CLOSE = { x: 1049, y: 82 };
const RUST_NAV = {
  appearance: { x: 174, y: 122 },
  player: { x: 174, y: 156 },
  home: { x: 174, y: 187 },
  graphics: { x: 174, y: 216 },
  playback: { x: 174, y: 258 },
  lyrics: { x: 174, y: 287 },
  sources: { x: 174, y: 312 },
  general: { x: 174, y: 362 },
  shortcuts: { x: 174, y: 387 },
  integration: { x: 174, y: 413 },
  ai: { x: 174, y: 439 },
  storage: { x: 174, y: 465 },
  desktop: { x: 174, y: 491 },
  remote: { x: 174, y: 516 },
  about: { x: 174, y: 540 },
};

const clickSettingsNav = (key) => [
  { r: 'baselineHome' },
  { r: 'scene', patch: { settings: key } },
  { r: 'waitState', where: { settings_open: key }, timeout: 2500 },
  { r: 'wait', ms: 500 },
];


const rustConfigure = (suite, library) => ({ r: 'configure', suite, library });
const rustGridHomeScene = [
  { r: 'scene', patch: { collection_home: true, home_section: 'folders' } },
  { r: 'waitState', where: { page: 'library', collection_depth: 0, home_section: 'folders' }, timeout: 3500 },
  { r: 'wait', ms: 700 },
];
const rustFreshGridLibrary = () => [
  rustConfigure('grid', 'mock'),
  { r: 'relaunch' },
  { r: 'wait', ms: 2400 },
  ...rustGridHomeScene,
];
const rustOpenAllSongs = [
  { r: 'scene', patch: { home_open_card: 0 } },
  { r: 'waitState', where: { collection_depth: 1, collection_key: 'folder-__all-songs__' }, timeout: 3500 },
  { r: 'wait', ms: 1000 },
];

const electronGridEmptySteps = () => [
  { e: 'resetProfile' },
  { e: 'suite', suite: 'grid' },
  { e: 'wait', ms: 1400 },
  { e: 'clickText', text: 'Folder' },
  { e: 'wait', ms: 800 },
];

const electronGridLibrarySteps = () => [
  { e: 'suite', suite: 'grid' },
  { e: 'wait', ms: 1000 },
  { e: 'eval', js: `window.__foliaDev.loadMockLibrary().then(songs=>({count:songs.length,hash:location.hash}))` },
  { e: 'wait', ms: 2600 },
  // Freeze playback deterministically: the queue advances ~1 track per 20s otherwise, so the wall
  // tint would depend on capture timing. Any visible lucide-pause button pauses the same playback;
  // when autoplay was blocked there is none and the state is already paused. Rust seeds a paused
  // session (position 7s, first track) for the same comparison state.
  { e: 'eval', js: `(()=>{const icon=document.querySelector('svg.lucide-pause'); const btn=icon?.closest('button'); if(btn){btn.click(); return {paused:true}} return {paused:false,alreadyPaused:true}})()` },
  { e: 'wait', ms: 400 },
  { e: 'baselineHome' },
  { e: 'wait', ms: 500 },
  { e: 'clickText', text: 'Folder' },
  { e: 'wait', ms: 1900 },
];

const electronOpenAllSongs = [
  { e: 'eval', js: `(()=>{const h=Array.from(document.querySelectorAll('h3')).find(el=>el.innerText.trim()==='All Songs'&&el.closest('.cursor-pointer')); const card=h?.closest('.cursor-pointer'); if(card){card.click(); return {clicked:true}} return {clicked:false,missing:'All Songs card'}})()` },
  { e: 'wait', ms: 1700 },
];

// W3's surface is the upstream Bravais library suite, not the default online
// landing tab. These steps put Electron on the equivalent Folder wall before
// comparing the home, collection, menu, and dialog surfaces.
const electronBravaisLibrarySteps = () => [
  { e: 'resetProfile' },
  { e: 'suite', suite: 'bravais' },
  { e: 'eval', js: `window.__foliaDev.loadMockLibrary().then(songs=>({count:songs.length,hash:location.hash}))` },
  { e: 'wait', ms: 2200 },
  { e: 'dismissStartupPrompt' },
  { e: 'eval', js: `(()=>{const icon=document.querySelector('svg.lucide-pause'); const btn=icon?.closest('button'); if(btn){btn.click(); return {paused:true}} return {paused:false,alreadyPaused:true}})()` },
  { e: 'wait', ms: 350 },
  { e: 'baselineHome' },
  { e: 'wait', ms: 450 },
  { e: 'eval', js: `(()=>{const btn=Array.from(document.querySelectorAll('button')).find(el=>el.innerText.trim()==='Folder'); if(btn){btn.click(); return {clicked:true}} return {clicked:false,missing:'Folder tab'}})()` },
  { e: 'wait', ms: 1900 },
];
const electronBravaisEmptySteps = () => [
  { e: 'resetProfile' },
  { e: 'suite', suite: 'bravais' },
  { e: 'baselineHome' },
  { e: 'wait', ms: 450 },
  { e: 'clickText', text: 'Folder' },
  { e: 'wait', ms: 1200 },
];
const rustFreshBravaisLibrary = () => [
  rustConfigure('bravais', 'mock'),
  { r: 'relaunch' },
  { r: 'waitState', where: { library_rows: 24 }, timeout: 10000 },
  { r: 'wait', ms: 500 },
  { r: 'baselineHome' },
  { r: 'wait', ms: 700 },
];
const clickUpstreamBravaisCard = (title) => ({
  e: 'eval',
  js: `(()=>{const title=${JSON.stringify(title)}; const strong=Array.from(document.querySelectorAll('strong')).find(el=>el.innerText.trim()===title); const card=strong?.closest('[data-library-card]'); const target=card?.querySelector('[role=button]')||card; if(target){target.click(); return {clicked:true,title,kind:card?.dataset?.bravaisKind}} return {clicked:false,title}})()`,
});
const clickUpstreamBravaisTab = (section) => ({
  e: 'eval',
  js: `(()=>{const wanted=${JSON.stringify(section)}; const btn=document.querySelector('[data-bravais-section="'+wanted+'"]'); if(btn){btn.click(); return {clicked:true,wanted}} return {clicked:false,wanted,sections:Array.from(document.querySelectorAll('[data-bravais-section]')).map(el=>el.getAttribute('data-bravais-section'))}})()`,
});

const electronSearchSteps = () => [
  ...electronGridLibrarySteps(),
  { e: 'fill', selector: 'input[placeholder="Search local songs..."]', text: 'First Light' },
  { e: 'press', key: 'Enter' },
  { e: 'wait', ms: 1300 },
];

const rustSearchSteps = () => [
  ...rustFreshGridLibrary(),
  // The Rune search workspace is an overlay surface; its input is a rune widget
  // that OS-level text injection cannot reliably focus. Drive the same open,
  // TextEdit insertion, and submit methods through the debug scene instead.
  { r: 'scene', patch: { search_open: true, search_query: 'First Light', search_submit: true } },
  { r: 'waitState', where: { search_open: true, search_submitted: 'First Light' }, timeout: 3500 },
  { r: 'wait', ms: 1200 },
];

const openElectronSettings = [
  { e: 'baselineHome' },
  { e: 'press', key: 'ControlOrMeta+k' },
  { e: 'wait', ms: 350 },
  { e: 'type', text: 'settings' },
  { e: 'wait', ms: 450 },
  // Click the visible command row. Enter is focus-dependent in the palette and can activate
  // an unrelated highlighted command in a fresh profile.
  { e: 'clickText', text: 'Open Options' },
  { e: 'wait', ms: 1100 },
];

const clickElectronSettingsNav = (label) => [
  ...openElectronSettings,
  { e: 'evalClickSettingsNav', label },
  { e: 'wait', ms: 800 },
];

// Wave 2 matrix. Each step is data: pairs intentionally reproduce the reference screenshots and
// reset only the state that would otherwise leak into the next capture.
const PAIRS = [
  {
    name: '001-home-empty-bravais',
    category: 'home',
    intended: 'Initial empty Bravais home wall, before any mock library is loaded.',
    electron: [{ e: 'resetProfile' }, { e: 'baselineHome' }, { e: 'wait', ms: 500 }],
    rust: [rustConfigure('bravais', 'empty'), { r: 'relaunch' }, { r: 'baselineHome' }, { r: 'wait', ms: 600 }],
    verifyElectron: `({ok:!document.querySelector('.st-window') && (!location.hash||location.hash==='#home'), detail:location.hash||'home'})`,
    verifyRust: { page: 'library', settings_open: false },
  },
  {
    name: '002-command-palette-open',
    category: 'command palette',
    intended: 'Command palette freshly opened with an empty query.',
    electron: [{ e: 'baselineHome' }, { e: 'press', key: 'ControlOrMeta+k' }, { e: 'wait', ms: 800 }],
    rust: [{ r: 'baselineHome' }, { r: 'key', key: 'k', modifiers: ['ctrl'] }, { r: 'wait', ms: 800 }],
    verifyElectron: `({ok:Array.from(document.querySelectorAll('input')).some(el=>el.offsetParent&&el.placeholder), detail:'visible palette input'})`,
    verifyRust: { palette_open: true, palette_mode: 'general' },
    expectedGaps: 'Rust palette rows currently expose untranslated commandPalette.* secondary strings and use a centered modal layout that differs from the original top-center palette.',
  },
  {
    name: '003-command-palette-settings-query',
    category: 'command palette',
    intended: 'Command palette with the query “settings”, before pressing Enter.',
    electron: [{ e: 'baselineHome' }, { e: 'press', key: 'ControlOrMeta+k' }, { e: 'wait', ms: 350 }, { e: 'type', text: 'settings' }, { e: 'wait', ms: 800 }],
    rust: [{ r: 'baselineHome' }, { r: 'key', key: 'k', modifiers: ['ctrl'] }, { r: 'wait', ms: 300 }, { r: 'text', text: 'settings' }, { r: 'wait', ms: 800 }],
    verifyElectron: `({ok:document.body.innerText.includes('Open Options'), detail:'settings results'})`,
    verifyRust: { palette_open: true, palette_query: 'settings' },
    expectedGaps: 'Rust result ordering and row metadata differ: settings jumps appear as bare section rows, while Electron shows a richer command hierarchy with Open Options first.',
  },
  {
    name: '004-settings-appearance',
    category: 'settings',
    intended: 'Settings modal Appearance section at its top.',
    electron: clickElectronSettingsNav('Appearance'),
    rust: clickSettingsNav('appearance'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Appearance'), detail:'settings appearance'})`,
    verifyRust: { settings_open: 'appearance' },
  },
  {
    name: '005-settings-player',
    category: 'settings',
    intended: 'Settings modal Player page section at its top.',
    electron: clickElectronSettingsNav('Player page'),
    rust: clickSettingsNav('player'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Player page'), detail:'settings player'})`,
    verifyRust: { settings_open: 'player' },
  },
  {
    name: '006-settings-home',
    category: 'settings',
    intended: 'New Home & playlists settings page at its top: suite choice, home wall and grid presentation, scratchpad handle.',
    electron: clickElectronSettingsNav('Home & playlists'),
    rust: clickSettingsNav('home'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Home'), detail:'settings home'})`,
    verifyRust: { settings_open: 'home' },
    expectedGaps: 'Rust implements the page but uses its own kit rows; expect missing descriptive copy, different control grouping, and incomplete scratchpad/grid controls compared with the original.',
  },
  {
    name: '007-settings-playback',
    category: 'settings',
    intended: 'New Playback settings page at its top.',
    electron: clickElectronSettingsNav('Playback'),
    rust: clickSettingsNav('playback'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Playback'), detail:'settings playback'})`,
    verifyRust: { settings_open: 'playback' },
    expectedGaps: 'Electron leads with playback-engine and output-device controls; the Rust page begins with transition settings, so the top-of-page information architecture is visibly different.',
  },
  {
    name: '008-settings-lyrics',
    category: 'settings',
    intended: 'New Lyrics settings page at its top.',
    electron: clickElectronSettingsNav('Lyrics'),
    rust: clickSettingsNav('lyrics'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Lyrics'), detail:'settings lyrics'})`,
    verifyRust: { settings_open: 'lyrics' },
  },
  {
    name: '009-settings-desktop',
    category: 'settings',
    intended: 'New Desktop settings page at its top.',
    electron: clickElectronSettingsNav('Desktop'),
    rust: clickSettingsNav('desktop'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Desktop'), detail:'settings desktop'})`,
    verifyRust: { settings_open: 'desktop' },
  },
  {
    name: '010-settings-mods',
    category: 'settings',
    intended: 'New Mods settings page. Rust navigation is reached through settings search because the advanced group is below the visible nav at 1200x800.',
    electron: clickElectronSettingsNav('Mods'),
    rust: clickSettingsNav('mods'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Mods'), detail:'settings mods'})`,
    verifyRust: { settings_open: 'mods' },
    expectedGaps: 'Rust Mods is a small placeholder-like page: two toggles plus a note that this build does not load mods, while Electron has the mod-system/community-mod manager entry points.',
  },
  {
    name: '011-settings-graphics',
    category: 'settings',
    intended: 'Electron Motion & performance compared with Rust Performance & motion settings.',
    electron: clickElectronSettingsNav('Motion & performance'),
    rust: clickSettingsNav('graphics'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('Motion & performance'), detail:'settings graphics'})`,
    verifyRust: { settings_open: 'graphics' },
  },
  {
    name: '012-grid-home-empty-folder',
    category: 'grid home',
    intended: 'Grid suite Folder home with no local music imported.',
    electron: electronGridEmptySteps(),
    rust: [rustConfigure('grid', 'empty'), { r: 'relaunch' }, { r: 'wait', ms: 2400 }, ...rustGridHomeScene],
    verifyElectron: `({ok:document.body.innerText.includes('No local music imported yet')&&document.body.innerText.includes('Import Folder'), detail:'grid folder empty'})`,
    verifyRust: { page: 'library' },
    expectedGaps: 'The Rust Grid home is a flat black surface with plain header controls; the original uses the blurred wall backdrop, centered tab pill, large empty-state icon/button, and collection-view chrome.',
  },
  {
    name: '013-grid-home-library-folder',
    category: 'grid home',
    intended: 'Grid suite Folder home populated with the same 24-track mock library on both sides.',
    electron: electronGridLibrarySteps(),
    rust: rustFreshGridLibrary(),
    verifyElectron: `({ok:document.body.innerText.includes('All Songs')&&document.body.innerText.includes('24 Tracks'), detail:'grid library home'})`,
    verifyRust: { page: 'library', collection_depth: 0, home_section: 'folders' },
    expectedGaps: 'Rust lacks the original segmented All/Folders controls and Import/Refresh buttons, lays the carousel out much larger, truncates/overlaps folder captions, and the All Songs card incorrectly uses the Edge Cases cover.',
  },
  {
    name: '014-grid-collection-all-songs',
    category: 'grid collection',
    intended: 'All Songs collection opened from Grid home.',
    electron: [...electronGridLibrarySteps(), ...electronOpenAllSongs],
    rust: [...rustFreshGridLibrary(), ...rustOpenAllSongs],
    verifyElectron: `({ok:location.hash.includes('folder-__all-songs__'), detail:location.hash})`,
    verifyRust: { page: 'library', collection_depth: 1, collection_key: 'folder-__all-songs__' },
    expectedGaps: 'Rust collection uses a rigid rows-of-cards layout instead of the original poster-wall composition, with different spacing, action strip, typography and missing wall tools; CJK cover fallback glyphs are tofu boxes.',
  },
  {
    name: '015-grid-collection-expanded',
    category: 'grid collection',
    intended: 'All Songs collection with the collection info/action panel expanded.',
    electron: [
      ...electronGridLibrarySteps(), ...electronOpenAllSongs,
      { e: 'eval', js: `(()=>{const el=Array.from(document.querySelectorAll('div')).find(x=>String(x.className).includes('group/grid-title')); if(el){el.click(); return {clicked:true}} return {clicked:false}})()` },
      { e: 'wait', ms: 1000 },
    ],
    rust: [...rustFreshGridLibrary(), ...rustOpenAllSongs, { r: 'scene', patch: { collection_info_open: true } }, { r: 'waitState', where: { collection_info_open: true }, timeout: 2500 }, { r: 'wait', ms: 700 }],
    verifyElectron: `({ok:document.body.innerText.includes('Play All')||document.body.innerText.includes('Play all'), detail:'expanded collection panel'})`,
    verifyRust: { page: 'library', collection_depth: 1, collection_key: 'folder-__all-songs__', collection_info_open: true },
    expectedGaps: 'Rust expanded panel is missing several original actions (notably Add all to scratchpad, Re-import and Set cover), repeats Add to queue, and has a much flatter info strip treatment.',
  },
  {
    name: '016-search-results-songs',
    category: 'search',
    intended: 'Local search results for “First Light”, Songs scope.',
    electron: electronSearchSteps(),
    rust: rustSearchSteps(),
    verifyElectron: `({ok:location.hash.includes('#search/First')&&document.body.innerText.includes('4 FOUND'), detail:location.hash})`,
    verifyRust: { search_open: true, search_submitted: 'First Light', search_kind: 'song' },
  },
  {
    name: '017-search-results-albums',
    category: 'search',
    intended: 'Local search results for “First Light”, Albums scope.',
    electron: [...electronSearchSteps(), { e: 'clickText', text: 'Albums' }, { e: 'wait', ms: 800 }],
    rust: [...rustSearchSteps(), { r: 'scene', patch: { search_kind: 'album' } }, { r: 'waitState', where: { search_kind: 'album' }, timeout: 2500 }, { r: 'wait', ms: 800 }],
    verifyElectron: `({ok:document.body.innerText.includes('1 FOUND')&&document.body.innerText.includes('4 tracks'), detail:'album scope'})`,
    verifyRust: { search_open: true, search_submitted: 'First Light', search_kind: 'album' },
  },
  {
    name: '018-search-results-playlists',
    category: 'search',
    intended: 'Local search results for “First Light”, Playlists scope (empty in the reference state).',
    electron: [...electronSearchSteps(), { e: 'clickText', text: 'Playlists' }, { e: 'wait', ms: 800 }],
    rust: [...rustSearchSteps(), { r: 'scene', patch: { search_kind: 'playlist' } }, { r: 'waitState', where: { search_kind: 'playlist' }, timeout: 2500 }, { r: 'wait', ms: 800 }],
    verifyElectron: `({ok:document.body.innerText.includes('No results found'), detail:'playlist empty scope'})`,
    verifyRust: { search_open: true, search_submitted: 'First Light', search_kind: 'playlist' },
  },
  {
    name: '019-scratchpad-open',
    category: 'scratchpad',
    intended: 'Scratchpad drawer opened over the library home.',
    electron: [...electronGridLibrarySteps(), { e: 'press', key: 'ControlOrMeta+j' }, { e: 'wait', ms: 1000 }],
    rust: [...rustFreshGridLibrary(), { r: 'scene', patch: { scratchpad_open: true, scratchpad_tab: 'notes' } }, { r: 'waitState', where: { scratchpad_open: true, scratchpad_tab: 'notes' }, timeout: 2500 }, { r: 'wait', ms: 500 }],
    verifyElectron: `({ok:!!document.querySelector('[data-testid="scratchpad-drawer"]'), detail:'scratchpad drawer'})`,
    verifyRust: { scratchpad_open: true, scratchpad_tab: 'notes' },
  },
  {
    name: '020-scratchpad-queue',
    category: 'scratchpad',
    intended: 'Scratchpad drawer opened at its Queue page.',
    electron: [...electronGridLibrarySteps(), { e: 'press', key: 'ControlOrMeta+j' }, { e: 'wait', ms: 700 }, { e: 'eval', js: `(()=>{const root=document.querySelector('[data-testid="scratchpad-drawer"]')||document;const el=Array.from(root.querySelectorAll('button,[role="button"]')).find(x=>x.innerText&&x.innerText.includes('Queue'));if(!el)return{clicked:false,wanted:'Queue'};(el.closest('button,[role="button"]')||el).click();return{clicked:true,wanted:'Queue'}})()` }, { e: 'wait', ms: 800 }],
    rust: [...rustFreshGridLibrary(), { r: 'scene', patch: { scratchpad_open: true, scratchpad_tab: 'queue' } }, { r: 'waitState', where: { scratchpad_open: true, scratchpad_tab: 'queue' }, timeout: 2500 }, { r: 'wait', ms: 500 }],
    verifyElectron: `({ok:document.body.innerText.includes('Shuffle queue'), detail:'scratchpad queue'})`,
    verifyRust: { scratchpad_open: true, scratchpad_tab: 'queue' },
  },
  {
    name: '021-settings-sources',
    category: 'settings',
    intended: 'Settings modal Sources section, showing the upstream YouTube Music mod entry without signing in.',
    electron: clickElectronSettingsNav('Sources'),
    rust: clickSettingsNav('sources'),
    verifyElectron: `({ok:!!document.querySelector('.st-window') && document.querySelector('.st-window').innerText.includes('YouTube Music'), detail:'settings sources'})`,
    verifyRust: { settings_open: 'sources' },
  },
  {
    name: '022-player-lyrics-visualizer',
    category: 'player',
    intended: 'Full player visualizer paused at 7.4 seconds on the first mock-library track, with local lyrics active.',
    electron: [
      ...electronGridLibrarySteps(),
      { e: 'eval', js: `(()=>{const a=document.querySelector('audio'); if(a){a.currentTime=7.4; a.dispatchEvent(new Event('timeupdate'))} const el=document.elementFromPoint(600,755); if(el) el.click(); return {ct:a?.currentTime,hash:location.hash}})()` },
      { e: 'wait', ms: 1400 },
    ],
    rust: [
      ...rustFreshGridLibrary(),
      { r: 'scene', patch: { nav: 'player', seek: 7.4, play: false } },
      { r: 'wait', ms: 1400 },
    ],
    verifyElectron: `({ok:location.hash==='#player'&&document.body.innerText.includes('First Light One'), detail:location.hash})`,
    verifyRust: { page: 'player' },
  },
  {
    name: '023-player-panel-controls',
    category: 'player',
    intended: 'Player panel opened on its Controls tab over the same paused visualizer state.',
    electron: [
      ...electronGridLibrarySteps(),
      { e: 'eval', js: `(()=>{const a=document.querySelector('audio'); if(a){a.currentTime=7; a.dispatchEvent(new Event('timeupdate'))} const el=document.elementFromPoint(600,755); if(el) el.click(); return {ct:a?.currentTime,hash:location.hash}})()` },
      { e: 'wait', ms: 900 },
      { e: 'eval', js: `(()=>{const el=document.elementFromPoint(1155,755); if(el) el.click(); return {clicked:!!el,tag:el?.tagName}})()` },
      { e: 'wait', ms: 1000 },
    ],
    rust: [
      ...rustFreshGridLibrary(),
      { r: 'scene', patch: { nav: 'player', seek: 7.0, play: false } },
      { r: 'wait', ms: 900 },
      { r: 'scene', patch: { player_panel_open: true, player_panel_tab: 'controls' } },
      { r: 'waitState', where: { player_panel_open: true, player_panel_tab: 'controls' }, timeout: 2500 },
      { r: 'wait', ms: 900 },
    ],
    verifyElectron: `({ok:document.body.innerText.includes('Smart transition')&&document.body.innerText.includes('Lyrics Style'), detail:'player controls panel'})`,
    verifyRust: { player_panel_open: true, player_panel_tab: 'controls' },
  },
  {
    name: '024-onboarding-sources',
    category: 'onboarding',
    intended: 'First-start sources onboarding prompt. Electron must start from a fresh driver profile; later scenarios intentionally answer this prompt.',
    electron: [{ e: 'wait', ms: 800 }],
    rust: [{ r: 'configure', suite: 'bravais', library: 'empty', fresh: true }, { r: 'relaunch' }, { r: 'wait', ms: 2200 }],
    verifyElectron: `({ok:document.body.innerText.includes('Which platforms do you listen on?'), detail:'sources onboarding'})`,
    verifyRust: {},
    expectedGaps: 'Electron carries several mod-only external source rows and exact onboarding copy; Rune has the ported native/mod row set. This scenario is only valid when the Electron driver profile is fresh.',
  },
  {
    name: '025-home-library-bravais',
    category: 'home',
    intended: 'Bravais Folder home wall populated with the mock library.',
    electron: electronBravaisLibrarySteps(),
    rust: [...rustFreshBravaisLibrary(), { r: 'baselineHome' }, { r: 'wait', ms: 700 }],
    verifyElectron: `({ok:!!document.querySelector('.bravais-root')&&document.body.innerText.includes('All Songs'), detail:document.querySelector('.bravais-root')?.getAttribute('data-bravais-layer')||'bravais'})`,
    verifyRust: { bravais_in_collection: false, library_rows: 24 },
  },
  {
    name: '026-album-detail-bravais',
    category: 'detail',
    intended: 'Album detail wall opened from the Bravais Albums home section.',
    electron: [
      ...electronBravaisLibrarySteps(),
      clickUpstreamBravaisTab('albums'),
      { e: 'wait', ms: 1200 },
      clickUpstreamBravaisCard('Edge Cases'),
      { e: 'wait', ms: 1800 },
    ],
    rust: [
      ...rustFreshBravaisLibrary(),
      { r: 'scene', patch: { home_select: 1 } },
      { r: 'wait', ms: 500 },
      { r: 'scene', patch: { home_open: 0 } },
      { r: 'wait', ms: 1800 },
    ],
    verifyElectron: `({ok:location.hash.includes('#collection/local/album/')&&document.body.innerText.includes('Edge Cases'), detail:location.hash})`,
    verifyRust: { bravais_in_collection: true },
  },
  {
    name: '027-artist-detail-bravais',
    category: 'detail',
    intended: 'Artist detail wall opened from the Bravais Artists home section.',
    electron: [
      ...electronBravaisLibrarySteps(),
      clickUpstreamBravaisTab('artists'),
      { e: 'wait', ms: 1200 },
      clickUpstreamBravaisCard('Dev Quartet'),
      { e: 'wait', ms: 1800 },
    ],
    rust: [
      ...rustFreshBravaisLibrary(),
      { r: 'scene', patch: { home_select: 2 } },
      { r: 'wait', ms: 500 },
      { r: 'scene', patch: { home_open: 0 } },
      { r: 'wait', ms: 1800 },
    ],
    verifyElectron: `({ok:location.hash.includes('#collection/local/artist/')&&document.body.innerText.includes('Dev Quartet'), detail:location.hash})`,
    verifyRust: { bravais_in_collection: true },
  },
  {
    name: '028-directory-detail-bravais',
    category: 'detail',
    intended: 'Imported-folder detail wall opened from the Bravais Folders home section.',
    electron: [
      ...electronBravaisLibrarySteps(),
      clickUpstreamBravaisCard('Folia Dev Mock Library/Dev Quartet - Edge Cases'),
      { e: 'wait', ms: 1800 },
    ],
    rust: [
      ...rustFreshBravaisLibrary(),
      { r: 'scene', patch: { home_select: 0 } },
      { r: 'wait', ms: 500 },
      { r: 'scene', patch: { home_open: 1 } },
      { r: 'wait', ms: 1800 },
    ],
    verifyElectron: `({ok:location.hash.includes('#collection/local/')&&document.body.innerText.includes('Edge Cases'), detail:location.hash})`,
    verifyRust: { bravais_in_collection: true },
  },
  {
    name: '029-directory-panel-menu',
    category: 'menu',
    intended: 'Bravais directory/batch panel opened from the home seam.',
    electron: [
      ...electronBravaisLibrarySteps(),
      { e: 'clickText', text: 'Directory' },
      { e: 'wait', ms: 1200 },
    ],
    rust: [
      ...rustFreshBravaisLibrary(),
      { r: 'scene', patch: { panel_toggle: true } },
      { r: 'wait', ms: 1200 },
    ],
    verifyElectron: `({ok:document.body.innerText.includes('Select all')||document.body.innerText.includes('Create Playlist'), detail:'directory panel'})`,
    verifyRust: {},
  },
  {
    name: '030-directory-create-dialog',
    category: 'dialog',
    intended: 'Create-playlist form open inside the Bravais directory panel.',
    electron: [
      ...electronBravaisLibrarySteps(),
      { e: 'clickText', text: 'Directory' },
      { e: 'wait', ms: 900 },
      { e: 'evalClickText', text: 'Select all' },
      { e: 'wait', ms: 300 },
      { e: 'evalClickText', text: 'Create Playlist' },
      { e: 'wait', ms: 900 },
    ],
    rust: [
      ...rustFreshBravaisLibrary(),
      { r: 'scene', patch: { panel_toggle: true } },
      { r: 'wait', ms: 700 },
      { r: 'scene', patch: { directory_action: 'select-all' } },
      { r: 'wait', ms: 250 },
      { r: 'scene', patch: { directory_action: 'create-playlist' } },
      { r: 'wait', ms: 900 },
    ],
    verifyElectron: `({ok:document.body.innerText.includes('Create Playlist')||document.body.innerText.includes('New playlist'), detail:'create playlist form'})`,
    verifyRust: { dir_create_open: true },
  },
  {
    name: '031-library-import-toast',
    category: 'toast',
    intended: 'Status toast produced by importing/replacing the mock library.',
    electron: [
      { e: 'resetProfile' },
      { e: 'suite', suite: 'bravais' },
      { e: 'baselineHome' },
      { e: 'clickText', text: 'Folder' },
    ],
    lateElectron: [
      { e: 'eval', js: `window.__foliaDev.loadMockLibrary().then(songs=>({count:songs.length}))` },
      { e: 'wait', ms: 700 },
    ],
    rust: [
      rustConfigure('bravais', 'empty'),
      { r: 'relaunch' },
      { r: 'wait', ms: 1600 },
      { r: 'scene', patch: { import_folder: RUST_FIXTURE_ROOT } },
      { r: 'waitState', where: { library_rows: 24 }, timeout: 16000 },
      { r: 'scene', patch: { play_local: 0 } },
      { r: 'wait', ms: 900 },
    ],
    verifyElectron: `({ok:document.body.innerText.includes('Local music loaded'), detail:'status toast'})`,
    verifyRust: {},
    expectedGaps: 'Toast copy and lifecycle are event-dependent; Electron’s dev mock replacement toast is not the same mutation wording as Rune’s folder-scan completion toast.',
  },
];

// ---- Rune-era capture engine -------------------------------------------------
// The scenario table above is carried over from the 2025 wave-2 matrix. This engine replaces the
// iced phone-remote harness with the production Rune debug API and writes one directory per pair.

const RUNE_DEBUG_PORT = Number(process.env.FOLIA_RUNE_DEBUG_PORT || 4791);
const RUNE_LOG = process.env.FOLIA_RUNE_LOG || path.join(RUNTIME_ROOT, 'rune-app.log');
const CAPTURE_ROOT = process.env.FOLIA_CAPTURE_ROOT || path.join(WORKTREE_ROOT, 'docs', 'parity', `baseline-${process.env.FOLIA_UPSTREAM_SHA || 'unknown'}`);
const WINDOW_TARGET = { x: 1260, y: 20, width: 1200, height: 800 };
const ELECTRON_BOUNDS = { x: 20, y: 20, width: 1200, height: 800 };

async function postJson(url, body, headers = {}) {
  const response = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...headers },
    body: JSON.stringify(body),
  });
  const text = await response.text();
  let json;
  try { json = JSON.parse(text); } catch { json = { raw: text }; }
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}: ${text}`);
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

async function rustState(port) {
  const response = await fetch(`http://127.0.0.1:${port}/api/debug/ui-state`, { headers: debugHeaders() });
  if (!response.ok) throw new Error(`rune ui-state ${response.status}`);
  return await response.json();
}

async function rustScene(port, patch) {
  return await postJson(`http://127.0.0.1:${port}/api/debug/scene`, patch, debugHeaders());
}

async function rustInput(port, body) {
  return await postJson(`http://127.0.0.1:${port}/api/debug/input`, body, debugHeaders());
}

function rustExpectedValue(state, key) {
  if (key === 'settings_open') return state.settings_open == null ? false : String(state.settings_open).toLowerCase();
  if (key === 'page') return state.nav === 'Collection' ? 'library' : String(state.nav || '').toLowerCase();
  if (key === 'palette_mode') return state.palette_open ? 'general' : null;
  if (key === 'palette_query') return state.palette_query;
  if (key === 'modal_open') return Boolean(state.signin_open || state.lyric_match);
  if (key === 'search_open') return Boolean(state.search_workspace?.open);
  if (key === 'search_submitted') return state.search_workspace?.submitted;
  if (key === 'search_kind') return String(state.search_workspace?.kind || '').toLowerCase();
  if (key === 'scratchpad_open') return Boolean(state.scratchpad?.open);
  if (key === 'scratchpad_tab') return String(state.scratchpad?.tab || '').toLowerCase();
  if (key === 'scratchpad_expanded') return Boolean(state.scratchpad?.expanded);
  if (key === 'collection_depth') return state.collection_nav?.depth;
  if (key === 'collection_key') return state.collection_nav?.key;
  if (key === 'home_section') return state.collection_nav?.home_section;
  if (key === 'collection_info_open') return Boolean(state.collection_nav?.info_open);
  return state[key];
}

function rustStateMatches(state, key, expected) {
  const actual = rustExpectedValue(state, key);
  if (expected === true) return Boolean(actual);
  if (expected === false) return !actual;
  return actual === expected;
}

async function waitRustState(port, expected, timeout = 5000) {
  const deadline = Date.now() + timeout * TIMEOUT_SCALE;
  let last = null;
  while (Date.now() < deadline) {
    try {
      last = await rustState(port);
      if (Object.entries(expected).every(([key, value]) => rustStateMatches(last, key, value))) return { ok: true, state: last };
    } catch {}
    await sleep(180);
  }
  return { ok: false, state: last };
}

function matchesState(state, expected) {
  if (!state) return { ok: false, missing: Object.keys(expected) };
  const missing = Object.entries(expected)
    .filter(([key, value]) => !rustStateMatches(state, key, value))
    .map(([key, value]) => `${key}=${rustExpectedValue(state, key)} expected ${value}`);
  return { ok: missing.length === 0, missing };
}

function seedRustProfile() {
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
}

function preparePatchedRust() {
  const source = fs.statSync(RUST_SOURCE_EXE);
  const patchVersion = `3-${INSTANCE}`;
  const patchStamp = `${RUST_EXE}.patch-v${patchVersion}`;
  let needsCopy = true;
  try {
    const target = fs.statSync(RUST_EXE);
    needsCopy = target.size !== source.size
      || target.mtimeMs < source.mtimeMs
      || fs.readFileSync(patchStamp, 'utf8') !== patchVersion;
  } catch {}
  if (!needsCopy) return;
  const binary = fs.readFileSync(RUST_SOURCE_EXE);
  const patchBytes = (beforeText, afterText, label) => {
    const before = Buffer.from(beforeText, 'utf8');
    const after = Buffer.from(afterText, 'utf8');
    if (before.length !== after.length) throw new Error(`internal ${label} patch length mismatch`);
    let at = -1;
    let count = 0;
    while ((at = binary.indexOf(before, at + 1)) >= 0) {
      binary.set(after, at);
      count += 1;
    }
    if (!count) throw new Error(`no ${beforeText} string found in ${RUST_SOURCE_EXE}`);
    return count;
  };
  const count = patchBytes('Folia-rust', PROFILE_NAME, 'profile-name');
  // Release builds use one fixed single-instance mutex id. Parallel parity workers each
  // patch their copied binary to a distinct same-length id so one stream's live app does
  // not make another stream's capture process exit before its debug server starts.
  const instances = patchBytes('top.izuna.foliamajor', MUTEX_ID, 'single-instance');
  fs.mkdirSync(path.dirname(RUST_EXE), { recursive: true });
  fs.writeFileSync(RUST_EXE, binary);
  fs.writeFileSync(patchStamp, patchVersion);
  console.log(`patched rune binary copy (${count} app-name occurrences, ${instances} instance id; profile=${PROFILE_NAME})`);
}

async function closeRustPid(ctx) {
  const pid = ctx?.pid;
  if (!pid) return;
  try { await execFileAsync(RUSTCTL, ['close', '--pid', String(pid)], { timeout: 5000, windowsHide: true }); } catch {}
  const deadline = Date.now() + 6000;
  while (Date.now() < deadline) {
    try {
      process.kill(pid, 0);
      await sleep(180);
    } catch { break; }
  }
  try { process.kill(pid); } catch {}
  try { await execFileAsync('powershell', ['-NoProfile', '-Command', `Stop-Process -Id ${pid} -Force -ErrorAction SilentlyContinue`], { timeout: 5000, windowsHide: true }); } catch {}
  const goneDeadline = Date.now() + 4000;
  while (Date.now() < goneDeadline) {
    try {
      process.kill(pid, 0);
      await sleep(160);
    } catch { break; }
  }
  if (ctx) ctx.pid = 0;
  await sleep(350);
}

async function adjustWindowSize(pid, x, y, deltaWidth, deltaHeight) {
  await execFileAsync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ADJUST_WINDOW_SIZE_SCRIPT, '-ProcessId', String(pid), '-X', String(x), '-Y', String(y), '-DeltaWidth', String(deltaWidth), '-DeltaHeight', String(deltaHeight)], { timeout: 10000, windowsHide: true });
}

async function rustLayout(port) {
  const response = await fetch(`http://127.0.0.1:${port}/api/debug/layout`, { headers: debugHeaders() });
  if (!response.ok) throw new Error(`rune layout ${response.status}`);
  return await response.json();
}

async function resizeRustWindow(ctx) {
  // Move first without resizing: the default centered position is underneath the Electron
  // window, and an occluded Rune window neither presents nor refreshes its layout. A
  // transient PowerShell/Add-Type or focus failure must not leave the capture at the
  // 1280px startup size: normalization would then rescale every geometry token.
  const adjust = async (dw, dh) => {
    try {
      await adjustWindowSize(ctx.pid, WINDOW_TARGET.x, WINDOW_TARGET.y, dw, dh);
      return true;
    } catch {
      return false;
    }
  };
  await adjust(0, 0);
  await sleep(900);
  // SetWindowPos takes outer-window physical pixels; the debug layout is in logical points.
  // Iterate because the fixed frame thickness is only visible after the first adjustment.
  const readLogical = (layout) => {
    const reportedScale = Number(layout.scale ?? 1);
    // The first compositor frame can run before rune knows the window scale. The shell then
    // divides by its 0.001 sentinel, reporting logical units one thousand times too large.
    // Treat that sentinel as scale 1 instead of resizing the window toward zero width.
    const scale = reportedScale > 0.01 ? reportedScale : 1;
    const logicalUnit = reportedScale > 0.01 ? 1 : 0.001;
    // layout.width/height are raw compositor extents and become garbage while the window is
    // zero-present occluded; the retained root element is the reliable logical client size.
    const root = layout.elements?.root || layout.elements?.['rune-frame'];
    const width = root ? Number(root.w || root.width) : Number(layout.width) * logicalUnit;
    const height = root ? Number(root.h || root.height) : Number(layout.height) * logicalUnit;
    return { scale, width, height };
  };
  for (let i = 0; i < 10; i += 1) {
    const layout = await rustLayout(ctx.port).catch(() => null);
    if (!layout) {
      await sleep(400);
      continue;
    }
    const { scale, width, height } = readLogical(layout);
    const dw = Math.round((WINDOW_TARGET.width - width) * scale);
    const dh = Math.round((WINDOW_TARGET.height - height) * scale);
    if (Math.abs(dw) <= 1 && Math.abs(dh) <= 1) break;
    // Apply the desired client delta to the live outer rectangle; no frame-thickness guess is needed.
    await adjust(dw, dh);
    await sleep(550);
  }
  const state = await waitRustState(ctx.port, {}, 1000);
  const layout = await rustLayout(ctx.port);
  const { width: finalWidth, height: finalHeight } = readLogical(layout);
  const widthError = Math.abs(finalWidth - WINDOW_TARGET.width);
  const heightError = Math.abs(finalHeight - WINDOW_TARGET.height);
  if (widthError > 2 || heightError > 2) {
    throw new Error(`rune window is ${finalWidth}x${finalHeight}, expected ${WINDOW_TARGET.width}x${WINDOW_TARGET.height}`);
  }
  return { state: state.state, layout };
}

async function launchRust() {
  const env = {
    ...process.env,
    FOLIA_DEBUG_API: '1',
    FOLIA_DEBUG_PORT: String(RUNE_DEBUG_PORT),
    FOLIA_DEBUG_TOKEN: DEBUG_TOKEN,
    RUST_BACKTRACE: '0',
    ...(fs.existsSync(UPSTREAM_BUILTIN_MODS) ? { FOLIA_BUILTIN_MODS_DIR: UPSTREAM_BUILTIN_MODS } : {}),
  };
  fs.mkdirSync(path.dirname(RUNE_LOG), { recursive: true });
  const out = fs.openSync(RUNE_LOG, 'a');
  const child = spawn(RUST_EXE, [], { env, stdio: ['ignore', out, out], windowsHide: true });
  const deadline = Date.now() + 20000 * TIMEOUT_SCALE;
  let ready = null;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(`http://127.0.0.1:${RUNE_DEBUG_PORT}/api/debug/version`, { headers: debugHeaders() });
      if (response.ok) { ready = await response.json(); break; }
    } catch {}
    if (child.exitCode !== null) break;
    await sleep(250);
  }
  if (!ready) throw new Error(`rune debug API did not come up on ${RUNE_DEBUG_PORT}; see ${RUNE_LOG}`);
  const ctx = { pid: child.pid, port: RUNE_DEBUG_PORT, child, version: ready };
  // The layout starts at zero until the first compositor frame. Resizing from that zero-size
  // snapshot would add the whole target size to the real window, so wait for a real visible frame.
  const visibleDeadline = Date.now() + 8000 * TIMEOUT_SCALE;
  for (;;) {
    const state = await rustState(ctx.port).catch(() => null);
    if (state && state.window_width > 0 && state.window_height > 0 && state.visible) break;
    if (Date.now() > visibleDeadline) break;
    await sleep(250);
  }
  await resizeRustWindow(ctx);
  return ctx;
}

async function electronDismissStartupPrompt() {
  // The sources answer arrives asynchronously from the main process. Keep clicking Next/Use this
  // through the whole startup prompt, and tolerate it mounting several seconds after the reload.
  let unseen = 0;
  for (let i = 0; i < 28 && unseen < 4; i += 1) {
    const result = await driverEval(`(()=>{
      const dialog=document.querySelector('[data-testid="playback-entry-view-prompt"]');
      if(!dialog) return {done:true};
      const btn=dialog.querySelector('[data-testid="playback-entry-view-prompt-confirm"],[data-testid="playback-entry-view-prompt-next"]');
      if(btn){btn.click(); return {clicked:btn.getAttribute('data-testid'),page:dialog.getAttribute('data-onboarding-page')}};
      return {waiting:true,page:dialog.getAttribute('data-onboarding-page')};
    })()`).catch(() => null);
    unseen = result?.done ? unseen + 1 : 0;
    await sleep(450);
  }
}

async function electronResetProfile() {
  await driver('main-eval', [`electron.session.defaultSession.clearStorageData().then(()=>'cleared')`]);
  const version = JSON.parse(fs.readFileSync(path.join(ELECTRON_REPO, 'package.json'), 'utf8')).version;
  await driverEval(`(()=>{
    localStorage.setItem('folia_last_seen_ponder_onboarding_version', ${JSON.stringify(version)});
    localStorage.setItem('library_suite_prompt_seen', 'true');
    localStorage.setItem('playback_entry_view_chosen', 'true');
    localStorage.setItem('playback_entry_view', 'player');
    localStorage.setItem('folia_app_language', 'en');
    return 'seeded';
  })()`);
  const url = await driver('reload');
  await sleep(1700);
  // Folium 2.0 keeps the "Which platforms do you listen on?" debt in the main-process
  // mod-system store, so clearStorageData does not reset it. Answer it with no optional
  // sources once for this isolated profile; otherwise the modal intercepts every palette click.
  await driverEval(`(async()=>{
    const mods=window.electron?.mods;
    const states=await mods?.getSourceStates?.();
    if(states?.sourcesOnboarding){ const answer=await mods.answerSourcesOnboarding({}); return {answered:answer?.ok===true}; }
    return {answered:false,owed:false};
  })()`).catch((error) => ({ answered: false, error: error.message }));
  await driver('reload');
  await sleep(1200);
  await electronDismissStartupPrompt();
  return url;
}

async function dismissPonderOnboarding() {
  // The 0.8.4 first-run guide is modal and deliberately cannot be escaped. If it wins the
  // startup race despite the seeded localStorage key, finish its one required interaction
  // (which writes the store-backed completion state) and immediately leave the tutorial.
  let state = null;
  try {
    state = await driverEval(`(()=>{
      const dialog=document.querySelector('[data-testid="ponder-onboarding"]');
      if(!dialog) return {present:false};
      const btn=Array.from(dialog.querySelectorAll('button')).find(el=>el.innerText.includes('Ponder this page'));
      if(btn) btn.click();
      return {present:true,clicked:!!btn};
    })()`);
  } catch {
    return { present: false, error: true };
  }
  if (!state?.present) return state;
  await sleep(650);
  await driverEval(`(()=>{
    const exit=document.querySelector('[data-testid="ponder-exit"]');
    if(exit){ exit.click(); return {exited:true}; }
    return {exited:false};
  })()`).catch((error) => ({ exited: false, error: error.message }));
  await sleep(450);
  return { ...state, exitAttempted: true };
}

async function electronBaseline() {
  await dismissPonderOnboarding();
  for (let i = 0; i < 2; i += 1) {
    try { await driver('press', ['Escape']); } catch {}
    await sleep(140);
  }
  await dismissPonderOnboarding();
  await driverEval(`(()=>{ if (location.hash) location.hash=''; return location.hash })()`);
  await sleep(220);
  try {
    const scratchpadOpen = await driverEval(`!!document.querySelector('[data-testid="scratchpad-drawer"]')`);
    if (scratchpadOpen === true) {
      await driver('press', ['ControlOrMeta+j']);
      await sleep(260);
    }
  } catch {}
}

async function rustBaseline(ctx) {
  for (let i = 0; i < 5; i += 1) {
    const state = await rustState(ctx.port);
    if (!state.settings_open && !state.palette_open && !state.search_workspace?.open && state.nav === 'Collection') return { ok: true, state };
    if (state.settings_open) {
      await rustScene(ctx.port, { settings_close: true });
    } else if (state.search_workspace?.open) {
      await rustScene(ctx.port, { search_close: true });
    } else if (state.palette_open) {
      await rustInput(ctx.port, { type: 'key', key: 'Escape' });
    } else if (state.nav !== 'Collection') {
      await rustScene(ctx.port, { nav: 'collection' });
    }
    await sleep(400);
  }
  return { ok: false, state: await rustState(ctx.port) };
}

async function configureRustProfile(step, ctx) {
  await closeRustPid(ctx);
  let removed = false;
  let removeError = null;
  for (let attempt = 0; attempt < 8 && !removed; attempt += 1) {
    try {
      fs.rmSync(RUST_TEST_PROFILE, { recursive: true, force: true });
      removed = true;
    } catch (error) {
      removeError = error;
      await sleep(450);
    }
  }
  if (!removed) throw removeError;
  if (step.fresh) {
    // First-start onboarding is keyed on whether the profile held user state before
    // the app wrote its first store. The interface language is renderer-local state
    // upstream, so seed only that key: English captures stay comparable without
    // making the mod-system profile judgment non-fresh.
    const config = path.join(RUST_TEST_PROFILE, 'config');
    fs.mkdirSync(config, { recursive: true });
    fs.writeFileSync(path.join(config, 'general.toml'), [
      'schema_version = 3',
      'language = "en"',
      '',
    ].join('\n'));
    return { suite: step.suite, library: 'empty', fresh: true };
  }
  seedRustProfile();
  const config = path.join(RUST_TEST_PROFILE, 'config');
  fs.writeFileSync(path.join(config, 'home.toml'), [
    'schema_version = 1',
    `library_suite = "${step.suite || 'bravais'}"`,
    '',
  ].join('\n'));
  const mode = step.library === 'mock' ? 'mock' : 'empty';
  const result = await execFileAsync('python', [SEED_RUST_LIBRARY, '--profile', RUST_TEST_PROFILE, '--mode', mode, '--fixture-root', RUST_FIXTURE_ROOT], { timeout: 45000, windowsHide: true });
  return { suite: step.suite, library: mode, seed: result.stdout.trim() };
}

async function runElectronStep(step) {
  // The guide can appear asynchronously when a later startup gate resolves. Check immediately
  // before each real action; otherwise the modal intercepts the next click and every following
  // scenario silently measures the wrong Electron state.
  if (step.e !== 'wait' && step.e !== 'resetProfile') await dismissPonderOnboarding();
  if (step.e === 'wait') return sleep(step.ms);
  if (step.e === 'baselineHome') return electronBaseline();
  if (step.e === 'reload') {
    const url = await driver('reload');
    await sleep(1400);
    return url;
  }
  if (step.e === 'resetProfile') return electronResetProfile();
  if (step.e === 'dismissStartupPrompt') return electronDismissStartupPrompt();
  if (step.e === 'press') return driver('press', [step.key]);
  if (step.e === 'type') return driver('type', [step.text]);
  if (step.e === 'click') return driver('click', [step.selector]);
  if (step.e === 'clickText') return driver('click-text', [step.text]);
  if (step.e === 'fill') return driver('fill', [step.selector, step.text]);
  if (step.e === 'hover') return driver('hover', [step.selector]);
  if (step.e === 'suite') {
    const result = await driverEval(`(()=>{localStorage.setItem('library_suite', ${JSON.stringify(step.suite)}); location.reload(); return {suite:localStorage.getItem('library_suite')}})()`);
    await sleep(1900);
    return result;
  }
  if (step.e === 'evalClickText') {
    return driverEval(`(()=>{
      const wanted=${JSON.stringify(step.text)};
      const el=Array.from(document.querySelectorAll('button,[role="button"],span,div')).find(x=>x.innerText&&x.innerText.trim()===wanted);
      if(!el) return {clicked:false,wanted};
      (el.closest('button,[role="button"]')||el).click();
      return {clicked:true,wanted};
    })()`);
  }
  if (step.e === 'eval') return driverEval(step.js);
  if (step.e === 'evalClickSettingsNav') {
    return driverEval(`(()=>{
      const label=${JSON.stringify(step.label)};
      const btn=Array.from(document.querySelectorAll('.st-window nav button')).find(el=>el.innerText.trim()===label);
      if(!btn) return {clicked:false,label,missing:true};
      btn.scrollIntoView({block:'nearest'}); btn.click(); return {clicked:true,label};
    })()`);
  }
  throw new Error(`unknown electron step ${step.e}`);
}

function normalizeRuneKey(key) {
  if (!key) return key;
  if (key.length === 1) return key;
  return key[0].toUpperCase() + key.slice(1).toLowerCase();
}

async function runRustStep(step, ctx) {
  if (step.r === 'wait') return sleep(step.ms);
  if (step.r === 'configure') return configureRustProfile(step, ctx);
  if (step.r === 'baselineHome') return rustBaseline(ctx);
  if (step.r === 'openSettings') {
    const state = await rustState(ctx.port);
    const at = !state.playback?.track_title ? RUST_HOME_GEAR_EMPTY : RUST_HOME_GEAR_WITH_PLAYER;
    return rustInput(ctx.port, { type: 'click', ...at, button: 'left' });
  }
  if (step.r === 'click') return rustInput(ctx.port, { type: 'click', x: step.x, y: step.y, button: step.button || 'left' });
  if (step.r === 'key') {
    const modifiers = step.modifiers || [];
    return rustInput(ctx.port, { type: 'key', key: normalizeRuneKey(step.key), ctrl: modifiers.includes('ctrl'), shift: modifiers.includes('shift'), alt: modifiers.includes('alt') });
  }
  // Rune's OS-level WM_CHAR path depends on widget focus, which the palette
  // does not reliably grant under automation. IME commit injection is the
  // harness contract for text state: the app runs the same TextEdit insertion
  // an input method commit performs.
  if (step.r === 'text') return rustInput(ctx.port, { type: 'ime', action: 'commit', text: step.text });
  if (step.r === 'scroll') return rustInput(ctx.port, { type: 'scroll', x: step.x, y: step.y, delta_y: step.delta });
  if (step.r === 'scene') return rustScene(ctx.port, step.patch);
  if (step.r === 'waitState') return waitRustState(ctx.port, step.where, step.timeout || 5000);
  if (step.r === 'relaunch') {
    await closeRustPid(ctx);
    const next = await launchRust();
    ctx.pid = next.pid;
    ctx.port = next.port;
    ctx.child = next.child;
    ctx.version = next.version;
    return { pid: next.pid, version: next.version };
  }
  throw new Error(`unknown rust step ${step.r}`);
}

async function verifyElectron(expr) {
  try {
    const result = await driverEval(expr);
    if (result && typeof result === 'object') return { ok: Boolean(result.ok), detail: result.detail ?? JSON.stringify(result) };
    return { ok: Boolean(result), detail: JSON.stringify(result) };
  } catch (error) {
    return { ok: false, detail: error.message };
  }
}

async function capturePair(pair, ctx, pairDir) {
  const electronShotName = `baseline-${pair.name}-electron`;
  const electronPathText = String(await driver('ss', [electronShotName])).trim();
  const electronSource = path.isAbsolute(electronPathText) ? electronPathText : path.join(ELECTRON_REPO, electronPathText);
  const electronRaw = path.join(pairDir, 'electron-raw.png');
  fs.copyFileSync(electronSource, electronRaw);

  const rustRaw = path.join(pairDir, 'rune-raw.png');
  // The apps intentionally share the same screen rectangle. CDP captures the
  // Electron page even while covered, but Rune's production shell honors its
  // zero-present occlusion contract, so make the Rune HWND topmost for the
  // frame-readback request rather than weakening that production behavior.
  await execFileAsync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', path.join(WORKTREE_ROOT, 'tools', 'parity', 'bring-window-top.ps1'), '-ProcessId', String(ctx.pid)], { timeout: 10000, windowsHide: true }).catch(() => null);
  await sleep(650);
  const response = await fetch(`http://127.0.0.1:${ctx.port}/api/debug/shot`, { headers: debugHeaders() });
  if (!response.ok) throw new Error(`rune shot ${response.status}: ${await response.text()}`);
  fs.writeFileSync(rustRaw, Buffer.from(await response.arrayBuffer()));
  await execFileAsync('python', [COMPARE_SHOTS_SCRIPT, electronRaw, rustRaw, pairDir], { timeout: 20000, windowsHide: true });
  const metrics = JSON.parse(fs.readFileSync(path.join(pairDir, 'metrics.json'), 'utf8'));
  fs.unlinkSync(electronRaw);
  fs.unlinkSync(rustRaw);
  return { metrics };
}

async function positionElectron() {
  await driver('main-eval', [`(()=>{const w=electron.BrowserWindow.getAllWindows()[0]; w.setContentSize(${ELECTRON_BOUNDS.width},${ELECTRON_BOUNDS.height}); w.setPosition(${ELECTRON_BOUNDS.x},${ELECTRON_BOUNDS.y}); return w.getBounds()})()`]);
  await sleep(400);
}

async function main() {
  const startedAt = new Date().toISOString();
  fs.mkdirSync(CAPTURE_ROOT, { recursive: true });
  preparePatchedRust();
  await positionElectron().catch((error) => console.warn('electron positioning failed:', error.message));
  // Filtered subsets must not depend on pair 001 having run first: reset the isolated
  // Electron profile here as well (it is cheap and idempotent).
  await electronResetProfile();
  // Every filtered subset starts from the same empty Bravais profile as the full matrix;
  // scenarios that need the mock library reconfigure and relaunch explicitly.
  await configureRustProfile({ suite: 'bravais', library: 'empty' }, null);
  const rust = await launchRust();
  const filter = process.argv[2] || '';
  const filters = filter.split(',').map((part) => part.trim()).filter(Boolean);
  const selectedPairs = (filters.length ? PAIRS.filter((pair) => filters.some((part) => pair.name.includes(part) || pair.category.includes(part))) : PAIRS)
    .slice()
    .sort((a, b) => Number(Boolean(b.name.startsWith('024-'))) - Number(Boolean(a.name.startsWith('024-'))));
  if (!selectedPairs.length) throw new Error(`no PAIRS match ${filter}`);
  const results = [];
  for (const pair of selectedPairs) {
    const pairDir = path.join(CAPTURE_ROOT, pair.name);
    fs.mkdirSync(pairDir, { recursive: true });
    const record = {
      name: pair.name,
      category: pair.category,
      intended: pair.intended,
      expectedGaps: pair.expectedGaps || null,
      startedAt: new Date().toISOString(),
      errors: [],
      transition: {},
    };
    try {
      for (const [index, step] of pair.electron.entries()) {
        try { record.transition[`electron:${index}`] = await runElectronStep(step); }
        catch (error) { record.errors.push(`electron step ${index} ${step.e}: ${error.message}`); }
      }
      for (const [index, step] of pair.rust.entries()) {
        try { record.transition[`rust:${index}`] = await runRustStep(step, rust); }
        catch (error) { record.errors.push(`rust step ${index} ${step.r}: ${error.message}`); }
      }
      for (const [index, step] of (pair.lateElectron || []).entries()) {
        try { record.transition[`lateElectron:${index}`] = await runElectronStep(step); }
        catch (error) { record.errors.push(`late electron step ${index} ${step.e}: ${error.message}`); }
      }
      const electronVerification = await verifyElectron(pair.verifyElectron);
      const rustBefore = await rustState(rust.port).catch(() => null);
      const rustVerification = matchesState(rustBefore, pair.verifyRust || {});
      record.verification = {
        electron: electronVerification,
        rust: { ok: rustVerification.ok, missing: rustVerification.missing },
      };
      fs.writeFileSync(path.join(pairDir, 'ui-state-rune.json'), JSON.stringify(rustBefore, null, 2));
      const captures = await capturePair(pair, rust, pairDir);
      record.metrics = captures.metrics;
      record.captureComplete = true;
      record.verified = Boolean(electronVerification.ok && rustVerification.ok);
    } catch (error) {
      record.errors.push(`pair failed: ${error.stack || error.message}`);
      record.captureComplete = false;
      record.verified = false;
    }
    record.finishedAt = new Date().toISOString();
    fs.writeFileSync(path.join(pairDir, 'result.json'), JSON.stringify(record, null, 2));
    results.push(record);
    console.log(`${record.captureComplete ? 'captured' : 'failed'} ${pair.name} ssim=${record.metrics?.ssim ?? 'n/a'} diff=${record.metrics?.pixel_diff_ratio ?? 'n/a'} verified=${record.verified} errors=${record.errors.length}`);
  }
  await closeRustPid(rust);
  const summary = {
    startedAt,
    finishedAt: new Date().toISOString(),
    upstreamSha: process.env.FOLIA_UPSTREAM_SHA || null,
    driver: `127.0.0.1:${DRIVER_PORT}`,
    rune: {
      sourceExe: RUST_SOURCE_EXE,
      patchedExe: RUST_EXE,
      profile: RUST_TEST_PROFILE,
      debugPort: RUNE_DEBUG_PORT,
      build: rust.version || null,
    },
    windowTarget: WINDOW_TARGET,
    results: results.map((r) => ({
      name: r.name,
      category: r.category,
      intended: r.intended,
      metrics: r.metrics || null,
      captureComplete: r.captureComplete,
      verified: r.verified,
      errors: r.errors,
      verification: r.verification || null,
      expectedGaps: r.expectedGaps || null,
    })),
  };
  fs.writeFileSync(path.join(CAPTURE_ROOT, 'summary.json'), JSON.stringify(summary, null, 2));
  console.log(`summary ${path.join(CAPTURE_ROOT, 'summary.json')}`);
}

main().catch(async (error) => {
  console.error(error.stack || error.message || error);
  process.exitCode = 1;
});
