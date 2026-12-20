// Last-drawn lyric hit geometry, shared with the shell for wallpaper mouse dispatch.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use folia_visualizer_core::core::{Point, Rectangle};

use crate::Place;
#[cfg(feature = "style-pendolo")]
use crate::styles::pendolo::wheel;

const HIT_TTL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
enum Shape {
    Rect { index: usize, rect: Rectangle },
    #[cfg(feature = "style-pendolo")]
    Affine { index: usize, transform: wheel::Affine, width: f32, height: f32 },
}

struct Hits {
    at: Instant,
    place: Option<Place>,
    shapes: Vec<Shape>,
}

static HITS: OnceLock<Mutex<Option<Hits>>> = OnceLock::new();
static WHEEL: OnceLock<Mutex<Vec<(Point, f32, f32)>>> = OnceLock::new();

fn store() -> &'static Mutex<Option<Hits>> {
    HITS.get_or_init(|| Mutex::new(None))
}

pub(crate) fn clear() {
    if let Ok(mut hits) = store().lock() {
        *hits = None;
    }
}

/// Pendolo boxes are already in widget coordinates and use the same affine transform as drawing.
#[cfg(feature = "style-pendolo")]
pub(crate) fn publish_pendolo(boxes: &[wheel::HitBox]) {
    if let Ok(mut hits) = store().lock() {
        *hits = Some(Hits {
            at: Instant::now(),
            place: None,
            shapes: boxes
                .iter()
                .map(|hit| Shape::Affine {
                    index: hit.index,
                    transform: hit.transform,
                    width: hit.width,
                    height: hit.height,
                })
                .collect(),
        });
    }
}

/// Monet boxes are in stage coordinates; `place` converts them into the widget coordinates the shell sees.
pub(crate) fn publish_monet(boxes: &[(usize, Rectangle)], place: Place) {
    if let Ok(mut hits) = store().lock() {
        *hits = Some(Hits {
            at: Instant::now(),
            place: None,
            shapes: boxes
                .iter()
                .map(|(index, rect)| Shape::Rect { index: *index, rect: place.to_widget(*rect) })
                .collect(),
        });
    }
}

/// Queue a wallpaper wheel notch for the visualizer backend that published the current hit surface.
/// `pixels_down` uses the positive-down DOM wheel convention consumed by the lyric implementations.
pub fn push_wallpaper_wheel(point: Point, pixels_down: f32) {
    let Ok(hits) = store().lock() else { return };
    let Some(place) = hits.as_ref().and_then(|hits| hits.place) else { return };
    let stage = place.to_stage(point);
    drop(hits);
    if let Ok(mut wheel) = WHEEL.get_or_init(|| Mutex::new(Vec::new())).lock() {
        wheel.push((stage, 0.0, pixels_down));
    }
}

pub(crate) fn take_wallpaper_wheel() -> Option<(Point, f32, f32)> {
    WHEEL.get_or_init(|| Mutex::new(Vec::new())).lock().ok()?.pop()
}

/// Topmost lyric line at a window-local point, if a supported visualizer published one recently.
pub fn lyric_hit_at(point: Point) -> Option<usize> {
    let hits = store().lock().ok()?;
    let hits = hits.as_ref()?;
    if hits.at.elapsed() > HIT_TTL {
        return None;
    }
    hits.shapes.iter().rev().find_map(|shape| match *shape {
        Shape::Rect { index, rect } => rect.contains(point).then_some(index),
        #[cfg(feature = "style-pendolo")]
        Shape::Affine { index, transform, width, height } => {
            let inverse = transform.inverse()?;
            let (x, y) = inverse.apply(point.x, point.y);
            (x >= 0.0 && x <= width && y >= 0.0 && y <= height).then_some(index)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use folia_visualizer_core::core::Vector;

    #[test]
    fn monet_hits_use_stage_to_widget_transform() {
        clear();
        publish_monet(
            &[(3, Rectangle { x: 10.0, y: 20.0, width: 30.0, height: 10.0 })],
            Place { offset: Vector::new(100.0, 50.0), scale: 2.0 },
        );
        assert_eq!(lyric_hit_at(Point::new(121.0, 91.0)), Some(3));
        assert_eq!(lyric_hit_at(Point::new(119.0, 91.0)), None);
    }
}
