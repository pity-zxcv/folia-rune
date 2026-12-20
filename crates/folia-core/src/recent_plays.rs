//! Recent-plays record model — verbatim port of the pure logic of
//! `components/app/home/explore/recentPlays.ts`. Times are milliseconds;
//! scope keys are strings (`#local:` for local files upstream).

pub const HOUR_MS: i64 = 60 * 60 * 1000;
pub const DAY_MS: i64 = 24 * HOUR_MS;
pub const PLAYS_KEPT_MS: i64 = 30 * DAY_MS;
pub const RECENT_PLAYS_KEPT_MS: i64 = 7 * DAY_MS;
pub const MAX_RECENT_PLAYS: usize = 300;
pub const MAX_REPLAYED_SONGS: usize = 30;
pub const LISTENING_HALF_LIFE_DAYS: i64 = 7;
/// The hour at which the listener's day begins: an evening past midnight is
/// one day.
pub const DAY_BEGINS_HOUR: i64 = 4;
pub const LISTENING_KEPT_DAYS: i64 = 30;

/// The number of the listener's day that a time falls in. `offset_minutes` is
/// the timezone offset minutes EAST of UTC — upstream reads
/// `new Date(at).getTimezoneOffset()`, which is WEST of UTC, hence the sign.
pub fn day_of(at: i64, offset_minutes_east: i64) -> i64 {
    (at + offset_minutes_east * 60 * 1000 - DAY_BEGINS_HOUR * HOUR_MS).div_euclid(DAY_MS)
}

pub fn is_kept(at: i64, now: i64) -> bool {
    now - at <= PLAYS_KEPT_MS
}

pub fn is_recent(at: i64, now: i64) -> bool {
    now - at <= RECENT_PLAYS_KEPT_MS
}

/// `countedOn`: the listenings that count on a day — those of the thirty days
/// up to it.
pub fn counted_on(days: &[(i64, i64)], day: i64) -> Vec<(i64, i64)> {
    days.iter().copied().filter(|(on, _)| day - on < LISTENING_KEPT_DAYS).collect()
}

pub fn listenings_in(days: &[(i64, i64)]) -> i64 {
    days.iter().map(|(_, count)| count).sum()
}

/// `withListening`: one more on `day`, entries counting no longer dropped.
pub fn with_listening(days: &[(i64, i64)], day: i64) -> Vec<(i64, i64)> {
    let counted = counted_on(days, day);
    let before = counted.iter().find(|(on, _)| *on == day).map(|(_, count)| *count).unwrap_or(0);
    let mut next = vec![(day, before + 1)];
    next.extend(counted.into_iter().filter(|(on, _)| *on != day));
    next
}

/// `weightOf`: log2(1 + count) per day, halving every seven days since —
/// a song come back to day after day stands before one looped for a night.
pub fn weight_of(days: &[(i64, i64)], day: i64) -> f64 {
    days.iter().fold(0.0, |sum, (on, count)| {
        sum + (1.0 + *count as f64).log2() * 0.5f64.powf((day - on).max(0) as f64 / LISTENING_HALF_LIFE_DAYS as f64)
    })
}

/// `goesOn`: a listening reported sooner after the last one counted than the
/// song lasts is the same one still going.
pub fn goes_on(heard_at: i64, now: i64, length_ms: i64) -> bool {
    now >= heard_at && now - heard_at < length_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_math_verbatim() {
        // UTC+0: 2026-01-02 03:59 is still day of Jan 1; 04:00 begins Jan 2.
        let jan1_4am = 4 * HOUR_MS; // 1970-01-01 04:00 UTC
        assert_eq!(day_of(jan1_4am - 1, 0), day_of(jan1_4am - HOUR_MS, 0));
        assert_eq!(day_of(jan1_4am, 0), day_of(jan1_4am - HOUR_MS, 0) + 1);
    }

    #[test]
    fn listening_verbatim() {
        let day = 100i64;
        // One listening today, two yesterday.
        let days = with_listening(&[(day - 1, 2)], day);
        assert_eq!(days, vec![(day, 1), (day - 1, 2)]);
        // A second on the same day increments the head.
        let days = with_listening(&days, day);
        assert_eq!(days, vec![(day, 2), (day - 1, 2)]);
        // Entries older than 30 days drop out.
        let days = with_listening(&[(day - 31, 5)], day);
        assert_eq!(days, vec![(day, 1)]);
    }

    #[test]
    fn weight_verbatim() {
        let day = 100i64;
        // One listening today weighs exactly 1.
        assert!((weight_of(&[(day, 1)], day) - 1.0).abs() < 1e-12);
        // Thirty listenings in one day weigh log2(31) ≈ 4.95 that day.
        assert!((weight_of(&[(day, 30)], day) - 31f64.log2()).abs() < 1e-12);
        // Seven days later, half.
        assert!((weight_of(&[(day, 1)], day + 7) - 0.5).abs() < 1e-12);
        // A day AHEAD (clock set back) weighs as the day itself.
        assert!((weight_of(&[(day + 3, 1)], day) - 1.0).abs() < 1e-12);
        assert!(goes_on(1000, 1500, 2000));
        assert!(!goes_on(1000, 3000, 2000));
    }
}
