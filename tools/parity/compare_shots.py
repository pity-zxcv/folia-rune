#!/usr/bin/env python3
"""Compare two parity screenshots and write normalized captures, a heatmap, and metrics."""
import argparse, json
from pathlib import Path
from PIL import Image, ImageChops
import numpy as np
from skimage.metrics import structural_similarity

ap = argparse.ArgumentParser()
ap.add_argument('electron')
ap.add_argument('rust')
ap.add_argument('outdir')
args = ap.parse_args()
out = Path(args.outdir); out.mkdir(parents=True, exist_ok=True)

def load(path):
    im = Image.open(path).convert('RGB')
    if im.size != (1200, 800):
        im = im.resize((1200, 800), Image.Resampling.LANCZOS)
    return im

left = load(args.electron)
right = load(args.rust)
left.save(out / 'electron.png', optimize=True)
right.save(out / 'rune.png', optimize=True)
a = np.asarray(left, dtype=np.int16)
b = np.asarray(right, dtype=np.int16)
absdiff = np.abs(a - b)
maxdiff = absdiff.max(axis=2)
changed = maxdiff > 16
ssim = structural_similarity(np.asarray(left), np.asarray(right), channel_axis=2, data_range=255)
# Red heat over a dimmed copy of the rust frame: readable both for geometry and color changes.
base = np.asarray(right, dtype=np.uint8) // 3
heat = base.copy()
heat[:, :, 0] = np.maximum(heat[:, :, 0], np.minimum(255, maxdiff.astype(np.int16) * 5).astype(np.uint8))
heat[:, :, 1] = np.where(changed, heat[:, :, 1] // 4, heat[:, :, 1])
heat[:, :, 2] = np.where(changed, heat[:, :, 2] // 4, heat[:, :, 2])
Image.fromarray(heat).save(out / 'diff.png', optimize=True)
side = Image.new('RGB', (2400, 800), (8, 8, 8))
side.paste(left, (0, 0)); side.paste(right, (1200, 0))
side.save(out / 'side-by-side.png', optimize=True)
# Region ratios help rank where the worst divergence lives.
regions = {}
for name, x0, y0, x1, y1 in [
    ('top bar / header', 0, 0, 1200, 70),
    ('left edge / drawer handle', 0, 70, 90, 720),
    ('central content', 90, 70, 1020, 720),
    ('right controls/content', 900, 70, 1200, 720),
    ('bottom strip / player', 0, 720, 1200, 800),
]:
    part = changed[y0:y1, x0:x1]
    regions[name] = round(float(part.mean()), 6)
metrics = {
    'ssim': round(float(ssim), 6),
    'pixel_diff_ratio': round(float(changed.mean()), 6),
    'mean_abs_diff': round(float(absdiff.mean()), 4),
    'max_channel_diff': int(maxdiff.max()),
    'regions': regions,
}
(out / 'metrics.json').write_text(json.dumps(metrics, indent=2), encoding='utf-8')
print(json.dumps(metrics))
