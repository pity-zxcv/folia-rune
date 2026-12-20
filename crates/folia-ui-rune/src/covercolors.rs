//! Cover color extraction for theme building, ported line-for-line from
//! Electron `src/utils/colorExtractor.ts`: OKLab binning, deterministic
//! weighted k-means, area×chroma×lightness scoring. Input is the cover's
//! pixels already at the probe resolution — upstream downscales to 50×50 with
//! the canvas high-quality filter, which is browser-specific; the port's
//! resampling is documented approximate at that one step.

use crate::oklab::{Oklab, oklab_distance, oklab_to_srgb, srgb_to_oklab};

const MIN_ALPHA: u8 = 128;
const BIN_LIGHTNESS: f64 = 0.04;
const BIN_CHROMA_AXIS: f64 = 0.025;
const CLUSTER_ITERATIONS: usize = 8;
const MIN_PICK_DISTANCE: f64 = 0.06;

#[derive(Clone, Copy, Debug)]
struct Cluster {
    lab: Oklab,
    weight: f64,
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let progress = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    progress * progress * (3.0 - 2.0 * progress)
}

fn bin_pixels(rgba: &[u8]) -> Vec<Cluster> {
    use std::collections::HashMap;
    let mut bins: HashMap<(i64, i64, i64), Cluster> = HashMap::new();
    for px in rgba.chunks_exact(4) {
        if px[3] < MIN_ALPHA {
            continue;
        }
        let lab = srgb_to_oklab(px[0] as f64, px[1] as f64, px[2] as f64);
        let key = (
            (lab.l / BIN_LIGHTNESS).round() as i64,
            (lab.a / BIN_CHROMA_AXIS).round() as i64,
            (lab.b / BIN_CHROMA_AXIS).round() as i64,
        );
        bins.entry(key)
            .and_modify(|bin| {
                bin.lab.l += lab.l;
                bin.lab.a += lab.a;
                bin.lab.b += lab.b;
                bin.weight += 1.0;
            })
            .or_insert(Cluster { lab, weight: 1.0 });
    }
    bins.values()
        .map(|bin| Cluster {
            lab: Oklab { l: bin.lab.l / bin.weight, a: bin.lab.a / bin.weight, b: bin.lab.b / bin.weight },
            weight: bin.weight,
        })
        .collect()
}

/// Weighted k-means over the bins, seeded deterministically: the heaviest bin
/// first, then each next seed where weight × squared distance to the seeds so
/// far is largest (k-means++ without dice).
fn cluster_bins(bins: &[Cluster], cluster_count: usize) -> Vec<Cluster> {
    if bins.is_empty() {
        return Vec::new();
    }
    let mut centers: Vec<Oklab> = Vec::new();
    let heaviest = bins.iter().max_by(|a, b| a.weight.partial_cmp(&b.weight).unwrap()).unwrap();
    centers.push(heaviest.lab);
    while centers.len() < cluster_count {
        let mut next: Option<Oklab> = None;
        let mut next_score = 0.0f64;
        for bin in bins {
            let nearest = centers.iter().map(|c| oklab_distance(bin.lab, *c)).fold(f64::INFINITY, f64::min);
            let score = bin.weight * nearest * nearest;
            if score > next_score {
                next_score = score;
                next = Some(bin.lab);
            }
        }
        let Some(next) = next else { break };
        centers.push(next);
    }

    let mut clusters: Vec<Cluster> = Vec::new();
    for _ in 0..CLUSTER_ITERATIONS {
        let mut sums = vec![(0.0f64, 0.0f64, 0.0f64, 0.0f64); centers.len()];
        for bin in bins {
            let mut nearest_index = 0usize;
            let mut nearest_distance = f64::INFINITY;
            for (index, center) in centers.iter().enumerate() {
                let distance = oklab_distance(bin.lab, *center);
                if distance < nearest_distance {
                    nearest_distance = distance;
                    nearest_index = index;
                }
            }
            let sum = &mut sums[nearest_index];
            sum.0 += bin.lab.l * bin.weight;
            sum.1 += bin.lab.a * bin.weight;
            sum.2 += bin.lab.b * bin.weight;
            sum.3 += bin.weight;
        }
        clusters = sums
            .iter()
            .filter(|sum| sum.3 > 0.0)
            .map(|sum| Cluster {
                lab: Oklab { l: sum.0 / sum.3, a: sum.1 / sum.3, b: sum.2 / sum.3 },
                weight: sum.3,
            })
            .collect();
        centers = clusters.iter().map(|c| c.lab).collect();
    }
    clusters
}

/// `scoreCluster`: area × chroma × usable lightness; grey clusters keep a
/// floor so an all-grey cover still yields its greys in area order.
fn score_cluster(cluster: &Cluster, total_weight: f64) -> f64 {
    let share = cluster.weight / total_weight;
    let area = share.sqrt() * (0.1 + 0.9 * smoothstep(0.004, 0.03, share));
    let chroma = 0.2 + 0.8 * smoothstep(0.02, 0.13, cluster.lab.a.hypot(cluster.lab.b));
    let lightness = 0.25 + 0.75 * (1.0 - ((cluster.lab.l - 0.62) / 0.42).powi(2)).max(0.0);
    area * chroma * lightness
}

fn to_hex(rgb: [f64; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0].round() as u32, rgb[1].round() as u32, rgb[2].round() as u32)
}

/// `extractThemeColorsFromPixels`: the cover's identity colours, best first.
/// Input is interleaved RGBA at the probe resolution.
pub fn extract_theme_colors_from_pixels(rgba: &[u8], count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let bins = bin_pixels(rgba);
    if bins.is_empty() {
        return Vec::new();
    }
    let clusters = cluster_bins(&bins, bins.len().min((count + 3).max(8)));
    let total_weight: f64 = clusters.iter().map(|c| c.weight).sum();
    let mut ranked: Vec<(Cluster, f64)> = clusters.iter().map(|c| (*c, score_cluster(c, total_weight))).collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let mut picks: Vec<Cluster> = Vec::new();
    for (cluster, _) in ranked {
        if picks.len() >= count {
            break;
        }
        if picks.iter().all(|pick| oklab_distance(pick.lab, cluster.lab) >= MIN_PICK_DISTANCE) {
            picks.push(cluster);
        }
    }
    picks.iter().map(|pick| to_hex(oklab_to_srgb(pick.lab))).collect()
}

// ---------------------------------------------------------------------------
// `extractRepresentativeColorsFromPixels` (colorPalette.ts): the population-
// weighted median-cut palette the backgrounds consume — a different algorithm
// from the theme identity colors above, ported line-by-line.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Weighted {
    r: f64,
    g: f64,
    b: f64,
    weight: f64,
}

struct Bucket {
    colors: Vec<Weighted>,
    weight: f64,
}

const REPRESENTATIVE_QUANT_SHIFT: u8 = 4;

fn channel_range(colors: &[Weighted], channel: usize) -> f64 {
    let mut min = 255.0f64;
    let mut max = 0.0f64;
    for color in colors {
        let value = match channel {
            0 => color.r,
            1 => color.g,
            _ => color.b,
        };
        min = min.min(value);
        max = max.max(value);
    }
    max - min
}

fn split_bucket(bucket: &Bucket) -> Option<(Bucket, Bucket)> {
    if bucket.colors.len() < 2 {
        return None;
    }
    let ranges = [channel_range(&bucket.colors, 0), channel_range(&bucket.colors, 1), channel_range(&bucket.colors, 2)];
    let mut channel = 0usize;
    for candidate in 1..3 {
        if ranges[candidate] > ranges[channel] {
            channel = candidate;
        }
    }
    let mut sorted = bucket.colors.clone();
    sorted.sort_by(|a, b| {
        let av = match channel {
            0 => a.r,
            1 => a.g,
            _ => a.b,
        };
        let bv = match channel {
            0 => b.r,
            1 => b.g,
            _ => b.b,
        };
        av.partial_cmp(&bv).unwrap_or(std::cmp::Ordering::Equal)
    });
    let midpoint = bucket.weight / 2.0;
    let mut accumulated = 0.0;
    let mut split_index = 1usize;
    for index in 0..sorted.len().saturating_sub(1) {
        accumulated += sorted[index].weight;
        split_index = index + 1;
        if accumulated >= midpoint {
            break;
        }
    }
    let left: Vec<Weighted> = sorted[..split_index].to_vec();
    let right: Vec<Weighted> = sorted[split_index..].to_vec();
    let left_weight = left.iter().map(|c| c.weight).sum();
    let right_weight = right.iter().map(|c| c.weight).sum();
    Some((Bucket { colors: left, weight: left_weight }, Bucket { colors: right, weight: right_weight }))
}

fn average_bucket(bucket: &Bucket) -> Weighted {
    let mut r = 0.0;
    let mut g = 0.0;
    let mut b = 0.0;
    for color in &bucket.colors {
        r += color.r * color.weight;
        g += color.g * color.weight;
        b += color.b * color.weight;
    }
    Weighted {
        r: (r / bucket.weight).round(),
        g: (g / bucket.weight).round(),
        b: (b / bucket.weight).round(),
        weight: bucket.weight,
    }
}

/// `extractRepresentativeColorsFromPixels`: weighted median-cut, large cover
/// regions beating small saturated details. Input is interleaved RGBA.
pub fn extract_representative_colors_from_pixels(rgba: &[u8], count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    // 4-bit-per-channel histogram, alpha-filtered — insertion order is the
    // upstream Map's first-insertion order, which split ordering depends on.
    let mut histogram: Vec<(u32, Weighted)> = Vec::new();
    for px in rgba.chunks_exact(4) {
        if px[3] < MIN_ALPHA {
            continue;
        }
        let key = (((px[0] >> REPRESENTATIVE_QUANT_SHIFT) as u32) << 8)
            | (((px[1] >> REPRESENTATIVE_QUANT_SHIFT) as u32) << 4)
            | ((px[2] >> REPRESENTATIVE_QUANT_SHIFT) as u32);
        match histogram.iter_mut().find(|(k, _)| *k == key) {
            Some((_, existing)) => {
                existing.r += f64::from(px[0]);
                existing.g += f64::from(px[1]);
                existing.b += f64::from(px[2]);
                existing.weight += 1.0;
            }
            None => histogram.push((key, Weighted { r: f64::from(px[0]), g: f64::from(px[1]), b: f64::from(px[2]), weight: 1.0 })),
        }
    }
    let colors: Vec<Weighted> = histogram
        .iter()
        .map(|(_, c)| Weighted {
            r: (c.r / c.weight).round(),
            g: (c.g / c.weight).round(),
            b: (c.b / c.weight).round(),
            weight: c.weight,
        })
        .collect();
    if colors.is_empty() {
        return Vec::new();
    }
    let total: f64 = colors.iter().map(|c| c.weight).sum();
    let mut buckets: Vec<Bucket> = vec![Bucket { colors, weight: total }];
    while buckets.len() < count.min(buckets.iter().map(|b| b.colors.len()).sum()) {
        let mut bucket_index: i64 = -1;
        let mut best_score = -1.0f64;
        for (index, bucket) in buckets.iter().enumerate() {
            if bucket.colors.len() < 2 {
                continue;
            }
            let widest = channel_range(&bucket.colors, 0)
                .max(channel_range(&bucket.colors, 1))
                .max(channel_range(&bucket.colors, 2));
            let score = widest * bucket.weight.sqrt();
            if score > best_score {
                best_score = score;
                bucket_index = index as i64;
            }
        }
        if bucket_index < 0 {
            break;
        }
        let bucket = buckets.remove(bucket_index as usize);
        let Some((left, right)) = split_bucket(&bucket) else { break };
        buckets.insert(bucket_index as usize, right);
        buckets.insert(bucket_index as usize, left);
    }
    let mut averaged: Vec<Weighted> = buckets.iter().map(average_bucket).collect();
    averaged.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    averaged.iter().map(|c| format!("#{:02x}{:02x}{:02x}", c.r as u32, c.g as u32, c.b as u32)).collect()
}
