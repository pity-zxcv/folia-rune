#!/usr/bin/env python3
"""Seed the isolated Folia-test-dev profile with fixtures mirroring Electron's dev mock library."""
import argparse, math, os, shutil, sqlite3, struct, sys, time, wave
from pathlib import Path
try:
    from PIL import Image, ImageDraw, ImageFont
except Exception:
    Image = None

WORKTREE_ROOT = Path(os.environ.get('FOLIA_PARITY_WORKTREE') or Path(__file__).resolve().parents[2])
RUNTIME_ROOT = Path(os.environ.get('FOLIA_PARITY_RUNTIME') or WORKTREE_ROOT.parent / f'{WORKTREE_ROOT.name}-runtime')
DEFAULT_FIXTURE_ROOT = Path(os.environ.get('FOLIA_RUST_FIXTURE_ROOT') or RUNTIME_ROOT / 'fixture-library' / 'Folia Dev Mock Library')

# folder, album, artist, cover label, transposition seed, cover colors, track words.
ALBUMS = [
    ('Mock Ensemble - First Light', 'First Light', 'Mock Ensemble', 'LIGHT', 0.00, ('#f7971e', '#ffd200', '#21d4fd'), ['One', 'Two', 'Three', 'Four']),
    ('Mock Ensemble - Night Shift', 'Night Shift', 'Mock Ensemble', 'NIGHT', -0.25, ('#141e30', '#243b55', '#7f53ac'), ['One', 'Two', 'Three', 'Four']),
    ('Dev Quartet - Fixtures', 'Fixtures', 'Dev Quartet', 'FIX', 0.18, ('#11998e', '#38ef7d', '#f9f871'), ['One', 'Two', 'Three', 'Four']),
    ('Dev Quartet - Edge Cases', 'Edge Cases', 'Dev Quartet', 'EDGE', 0.42, ('#ee0979', '#ff6a00', '#ffd452'), ['One', 'Two', 'Three', 'Four']),
    ('测试乐团 - 晨', '晨', '测试乐团', '晨', -0.42, ('#a1c4fd', '#c2e9fb', '#fbc2eb'), ['一', '二', '三', '四']),
    ('测试乐团 - 暮', '暮', '测试乐团', '暮', 0.58, ('#614385', '#516395', '#f093fb'), ['一', '二', '三', '四']),
]

def rgb(hexcolor):
    h = hexcolor.lstrip('#')
    return tuple(int(h[i:i+2], 16) for i in (0, 2, 4))

def write_wav(path: Path, seed: float):
    path.parent.mkdir(parents=True, exist_ok=True)
    framerate, duration = 22050, 20.0
    frames = int(framerate * duration)
    base = 164.0 + seed * 80.0
    with wave.open(str(path), 'wb') as f:
        f.setnchannels(2); f.setsampwidth(2); f.setframerate(framerate)
        out = bytearray()
        for i in range(frames):
            t = i / framerate
            env = min(1.0, t * 5.0, (duration - t) * 2.0)
            beat = 0.65 + 0.35 * math.sin(2 * math.pi * 2.0 * t)
            sample = env * beat * (0.42 * math.sin(2*math.pi*base*t) + 0.25*math.sin(2*math.pi*base*1.5*t) + 0.16*math.sin(2*math.pi*base*2.01*t))
            value = int(max(-1, min(1, sample)) * 16000)
            out += struct.pack('<hh', value, value)
        f.writeframes(bytes(out))

def write_cover(path: Path, label: str, colors):
    if Image is None: return
    path.parent.mkdir(parents=True, exist_ok=True)
    # Mirrors mockSongAssets.ts buildMockCover: 600px diagonal three-stop linear gradient,
    # a translucent white circle at (0.68, 0.36) r=0.22, and the bold white label at y=0.72.
    size = 600
    stops = [rgb(c) for c in colors]
    img = Image.new('RGB', (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            u = max(0.0, min(1.0, (x + y) / (2 * size)))
            if u < .5:
                a, b, v = stops[0], stops[1], u * 2
            else:
                a, b, v = stops[1], stops[2], (u - .5) * 2
            px[x, y] = tuple(min(255, int(a[i] * (1 - v) + b[i] * v)) for i in range(3))
    overlay = Image.new('RGBA', (size, size), (0, 0, 0, 0))
    od = ImageDraw.Draw(overlay)
    cx, cy, r = size * 0.68, size * 0.36, size * 0.22
    od.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(255, 255, 255, 46))
    img = Image.alpha_composite(img.convert('RGBA'), overlay).convert('RGB')
    d = ImageDraw.Draw(img)
    # CJK labels need a CJK-capable font; arialbd has no CJK glyphs and renders tofu boxes.
    font = None
    for candidate in ('arialbd.ttf', 'msgothic.ttc', 'msjh.ttc', 'YuGothB.ttc'):
        try:
            if any('　' <= ch <= '鿿' for ch in label) and candidate == 'arialbd.ttf':
                continue
            font = ImageFont.truetype(candidate, 84)
            break
        except Exception:
            continue
    bbox = d.textbbox((0, 0), label, font=font)
    d.text(((size - (bbox[2] - bbox[0])) / 2, size * 0.72 - (bbox[3] - bbox[1]) / 2), label, fill=(255, 255, 255), font=font)
    img.save(path, 'PNG')

def track_title(album, word):
    return f'{album}之{word}' if any('\u3000' <= ch <= '\u9fff' for ch in album) else f'{album} {word}'

def write_track_lrc(path: Path, title: str, artist: str, album: str, track: int):
    # Mirrors mockSongAssets.ts buildMockLyrics: enhanced LRC, words spread over
    # a three-second span and the line closed half a second later.
    def line_tag(seconds):
        centis = round(seconds * 100)
        return f'[{centis // 6000:02d}:{(centis // 100) % 60:02d}.{centis % 100:02d}]'
    def word_tag(seconds):
        millis = round(seconds * 1000)
        return f'<{millis // 60000:02d}:{(millis // 1000) % 60:02d}.{millis % 1000:03d}>'
    def enhanced_line(start, words, span=3.0):
        step = span / len(words)
        return line_tag(start) + ''.join(word_tag(start + i * step) + word for i, word in enumerate(words)) + word_tag(start + span + 0.5)
    if any('\u3000' <= ch <= '\u9fff' for ch in title):
        title_words = list(title)
    else:
        parts = title.split(' ')
        title_words = [word + (' ' if i < len(parts) - 1 else '') for i, word in enumerate(parts)]
    rows = [
        f'[ti:{title}]', f'[ar:{artist}]', f'[al:{album}]',
        enhanced_line(2.0, title_words),
        enhanced_line(6.0, [f'{artist} ', '· ', album]),
        enhanced_line(10.0, ['track ', str(track)]),
        enhanced_line(14.0, title_words),
        ''
    ]
    path.write_text('\n'.join(rows), encoding='utf-8')

def make_fixtures(root: Path):
    if len(list(root.glob("*/*.wav"))) == 24:
        return
    if root.exists(): shutil.rmtree(root)
    for folder, album, artist, label, seed, colors, words in ALBUMS:
        write_cover(root / folder / 'cover.png', label, colors)
        for n, word in enumerate(words, 1):
            title = track_title(album, word)
            base = f'{n:02d} {title}'
            write_wav(root / folder / f'{base}.wav', seed + n * .031)
            write_track_lrc(root / folder / f'{base}.lrc', title, artist, album, n)

def clear_db(db: Path):
    if not db.exists(): return
    con = sqlite3.connect(str(db))
    with con:
        for table in ('playlist_songs', 'playlists', 'tracks', 'folders'):
            try: con.execute(f'DELETE FROM {table}')
            except sqlite3.Error: pass
    con.close()

def scan_db(db: Path, fixture_root: Path):
    db.parent.mkdir(parents=True, exist_ok=True)
    con = sqlite3.connect(str(db))
    # The first launch normally creates these tables. Creating the small subset here makes the
    # fixture seed deterministic even before that first launch; folia-library fills newer columns.
    con.executescript("""CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    artist TEXT,
    album TEXT,
    album_artist TEXT,
    track_no INTEGER,
    disc_no INTEGER,
    duration REAL NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    replay_gain_track REAL,
    replay_gain_album REAL,
    replay_gain_track_peak REAL,
    replay_gain_album_peak REAL,
    bpm REAL,
    bpm_source TEXT,
    bpm_confidence REAL,
    cover_url TEXT,
    has_embedded_lyrics INTEGER NOT NULL DEFAULT 0
);""")
    rows = []
    for folder, album, artist, _label, _seed, _colors, words in ALBUMS:
        for n, word in enumerate(words, 1):
            title = track_title(album, word)
            p = fixture_root / folder / f'{n:02d} {title}.wav'
            st = p.stat()
            rows.append((str(p), title, artist, album, artist, n, 1, 20.0, st.st_size, int(st.st_mtime)))
    with con:
        con.execute('INSERT OR REPLACE INTO folders(path) VALUES (?)', (str(fixture_root),))
        con.executemany('''INSERT OR REPLACE INTO tracks
(path,title,artist,album,album_artist,track_no,disc_no,duration,size,mtime)
VALUES (?,?,?,?,?,?,?,?,?,?)''', rows)
        # Match folia-library's current schema version. Without this the first
        # launch treats the seeded index as a pre-schema database, drops the
        # tracks table, and rebuilds it from tagless WAV files — destroying
        # the mock library's album/artist metadata before the capture starts.
        # Version 7 is the newest legacy version: startup migrates the table in
        # place (adding the current columns) instead of rebuilding it.
        con.execute('PRAGMA user_version = 7')
    con.close()

def toml_literal(text):
    # TOML literal string; fixture metadata contains no single quotes or control characters.
    return "'" + text.replace(chr(13), ' ').replace(chr(10), ' ') + "'"

def write_playback_session(profile: Path, db: Path):
    # Mirrors the Electron dev mock: the whole library in album order becomes the queue and its
    # first track is the current one. Rust restores sessions paused, which is also what the
    # Electron side ends up in whenever autoplay is blocked, so neither side advances.
    con = sqlite3.connect(str(db))
    rows = con.execute('SELECT id,path,title,artist,album,album_artist,track_no,disc_no,duration,mtime FROM tracks ORDER BY id').fetchall()
    con.close()
    if not rows: return
    lines = ['schema_version = 1', 'position = 7.0', '', '[queue]', 'current = 0', '']
    for tid, path, title, artist, album, album_artist, track_no, disc_no, duration, mtime in rows:
        lines += [
            '[[queue.items]]',
            f'id = {tid}',
            f'path = {toml_literal(path)}',
            f'title = {toml_literal(title)}',
            f'artist = {toml_literal(artist)}',
            f'album = {toml_literal(album)}',
            f'album_artist = {toml_literal(album_artist)}',
            f'track_no = {track_no}',
            f'disc_no = {disc_no}',
            f'duration = {duration}',
            f'mtime = {mtime}',
            '',
        ]
    config = profile / 'config'
    config.mkdir(parents=True, exist_ok=True)
    (config / 'playback_session.toml').write_text(chr(10).join(lines), encoding='utf-8')

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--profile', required=True)
    ap.add_argument('--mode', choices=('empty', 'mock'), required=True)
    ap.add_argument('--fixture-root', default=str(DEFAULT_FIXTURE_ROOT))
    args = ap.parse_args()
    fixture_root, db = Path(args.fixture_root), Path(args.profile) / 'data' / 'library.db'
    if args.mode == 'empty':
        clear_db(db)
        session = Path(args.profile) / 'config' / 'playback_session.toml'
        if session.exists():
            session.unlink()
        print('empty'); return
    make_fixtures(fixture_root)
    clear_db(db)
    scan_db(db, fixture_root)
    write_playback_session(Path(args.profile), db)
    print(f'mock:{len(list(fixture_root.glob("*/*.wav")))}')

if __name__ == '__main__': main()
