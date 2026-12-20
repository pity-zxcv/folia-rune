//! The cinema seat-picker layout — a line-verified port of upstream's
//! `SeatMap.tsx` (81 lines): the hall seen from above, seats as squares whose
//! size follows the narrowest neighbour gap, the screen at the top, taken
//! seats unpressable, the best seat ringed, the chosen one filled. Upstream
//! reads the anchors' `lookAt` for the screen direction; every cinema seat
//! looks at the screen, so its constant z stands in here (same result).
//!
//! The math is resolution-independent fractions exactly like upstream's
//! percentage positioning; the view multiplies by its chosen width.

use folia_visualizer::cinema::{SCREEN_Z, Seat};

pub struct SeatCell {
    pub id: String,
    pub row: u8,
    pub number: u8,
    /// Center position as fractions of the box (0..1), matching upstream's
    /// percentage left/top after the translate-centering.
    pub left: f64,
    pub top: f64,
    pub occupied: bool,
    pub preferred: bool,
    pub chosen: bool,
}

pub struct SeatMapLayout {
    /// The box's height/width ratio — upstream's paddingBottom percentage.
    pub aspect: f64,
    /// Seat square width as a fraction of the box width (upstream's size%).
    pub size_frac: f64,
    pub seats: Vec<SeatCell>,
}

pub fn layout_seat_map(seats: &[Seat], chosen: Option<&str>) -> SeatMapLayout {
    if seats.is_empty() {
        return SeatMapLayout { aspect: 1.0, size_frac: 0.08, seats: Vec::new() };
    }
    let xs: Vec<f64> = seats.iter().map(|seat| seat.eye[0] as f64).collect();
    let zs: Vec<f64> = seats.iter().map(|seat| seat.eye[2] as f64).collect();
    let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
    let min_z = zs.iter().cloned().fold(f64::INFINITY, f64::min);
    let span_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - min_x;
    let span_z = zs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - min_z;
    let span_x = if span_x == 0.0 { 1.0 } else { span_x };
    let span_z = if span_z == 0.0 { 1.0 } else { span_z };
    // The screen is where the seats look; it goes at the top. Every seat
    // looks at the screen, so its z is the lookAt mean upstream computes.
    let mean_z = zs.iter().sum::<f64>() / seats.len().max(1) as f64;
    let screen_at_small_z = (SCREEN_Z as f64) < mean_z;
    // A seat is as wide as most of the gap to its neighbour.
    let mut sorted = xs.clone();
    sorted.sort_by(f64::total_cmp);
    let gaps: Vec<f64> = sorted.windows(2).map(|w| w[1] - w[0]).filter(|gap| *gap > 1e-3).collect();
    let min_gap = if gaps.is_empty() { span_x } else { gaps.iter().cloned().fold(f64::INFINITY, f64::min) };
    let size = (min_gap / span_x) * 80.0;
    let size = size.min(8.0);
    // null chosen shows the best seat as the one sat in — the camera rigs do
    // the same (upstream comment).
    let sitting = match chosen {
        Some(id) if seats.iter().any(|seat| seat.id == id && !seat.occupied) => Some(id.to_string()),
        _ => seats.iter().find(|seat| seat.preferred).map(|seat| seat.id.clone()),
    };
    let cells = seats
        .iter()
        .map(|seat| {
            let left = ((seat.eye[0] as f64 - min_x) / span_x) * 100.0;
            let depth = (seat.eye[2] as f64 - min_z) / span_z;
            let top = (if screen_at_small_z { depth } else { 1.0 - depth }) * 100.0;
            SeatCell {
                id: seat.id.clone(),
                row: seat.row,
                number: seat.number,
                left: left / 100.0,
                top: top / 100.0,
                occupied: seat.occupied,
                preferred: seat.preferred,
                chosen: sitting.as_deref() == Some(seat.id.as_str()),
            }
        })
        .collect();
    SeatMapLayout { aspect: span_z / span_x, size_frac: size / 100.0, seats: cells }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_upstream_math() {
        let layout = layout_seat_map(folia_visualizer::cinema::seats(), None);
        assert!(!layout.seats.is_empty());
        // The size cap: upstream caps at 8% — the cinema's gaps are wide
        // enough that the cap is what shows.
        assert!(layout.size_frac <= 0.08 + 1e-9);
        // Exactly one chosen seat: the preferred one when nothing is picked.
        assert_eq!(layout.seats.iter().filter(|cell| cell.chosen).count(), 1);
        assert!(layout.seats.iter().any(|cell| cell.preferred));
        // Positions inside the box.
        for cell in &layout.seats {
            assert!((0.0..=1.0).contains(&cell.left));
            assert!((0.0..=1.0).contains(&cell.top));
        }
    }

    #[test]
    fn occupied_choice_falls_to_preferred() {
        let seats = folia_visualizer::cinema::seats();
        let occupied = seats.iter().find(|seat| seat.occupied).map(|seat| seat.id.clone());
        if let Some(id) = occupied {
            let layout = layout_seat_map(seats, Some(&id));
            let chosen = layout.seats.iter().find(|cell| cell.chosen).expect("one sitting");
            assert_ne!(chosen.id, id, "an occupied pick never shows as yours");
        }
    }
}
