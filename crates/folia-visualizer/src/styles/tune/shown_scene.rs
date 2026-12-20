// Which scene is on screen, shared with the quick control. A player runtime wins over previews;
// among the same kind the newest report wins, matching shownScene.ts.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy)]
struct Entry {
    scene: usize,
    preview: bool,
    at: Instant,
}

fn entries() -> &'static Mutex<Vec<(usize, Entry)>> {
    static ENTRIES: OnceLock<Mutex<Vec<(usize, Entry)>>> = OnceLock::new();
    ENTRIES.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn report(owner: usize, scene: usize, preview: bool) {
    let mut entries = entries().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    entries.retain(|(key, _)| *key != owner);
    entries.push((owner, Entry { scene, preview, at: Instant::now() }));
}

pub fn withdraw(owner: usize) {
    entries().lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|(key, _)| *key != owner);
}

pub fn shown_scene() -> Option<usize> {
    let entries = entries().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut best: Option<(usize, Entry)> = None;
    for &(owner, entry) in entries.iter() {
        let wins = match best {
            None => true,
            Some((_, held)) if held.preview && !entry.preview => true,
            Some((_, held)) if held.preview == entry.preview && entry.at >= held.at => true,
            _ => false,
        };
        if wins {
            best = Some((owner, entry));
        }
    }
    best.map(|(_, entry)| entry.scene)
}
