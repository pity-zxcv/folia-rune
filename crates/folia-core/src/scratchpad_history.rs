//! Scratchpad history-page pure logic — verbatim port of
//! `components/app/scratchpad/historyDays.ts` and `historyGreeting.ts`.
//! Day bucketing follows the LOCAL calendar; timestamps are milliseconds.

/// `mergeRecentPlays`: several platforms' play records merged into one list,
/// latest first; the same song (same play key) kept once. Input lists are
/// concatenated then sorted by `at` descending — upstream's sort is not
/// stable across equal stamps, and neither is this one.
pub fn merge_recent_plays<T: Clone>(
    lists: &[Vec<T>],
    at_of: impl Fn(&T) -> i64,
    key_of: impl Fn(&T) -> String,
) -> Vec<T> {
    let mut all: Vec<T> = lists.iter().flatten().cloned().collect();
    all.sort_by_key(|play| -at_of(play));
    let mut seen = std::collections::HashSet::new();
    all.into_iter().filter(|play| seen.insert(key_of(play))).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryDayKind {
    Today,
    Yesterday,
    Earlier,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryDay<T> {
    /// Timestamp of that day's local midnight; also the section key.
    pub start: i64,
    pub kind: HistoryDayKind,
    pub plays: Vec<T>,
}

/// Local midnight (ms) for a timestamp, using a timezone offset in minutes
/// east of UTC (JS `new Date` semantics the host supplies; chrono-free).
fn start_of_day(at: i64, offset_minutes: i64) -> i64 {
    let local = at + offset_minutes * 60_000;
    let days = local.div_euclid(86_400_000);
    days * 86_400_000 - offset_minutes * 60_000
}

/// `groupPlaysByDay`: consecutive same-day runs of the newest-first list.
pub fn group_plays_by_day<T: Clone>(
    plays: &[T],
    at_of: impl Fn(&T) -> i64,
    now: i64,
    offset_minutes: i64,
) -> Vec<HistoryDay<T>> {
    let today = start_of_day(now, offset_minutes);
    let yesterday = start_of_day(today - 1, offset_minutes);
    let mut days: Vec<HistoryDay<T>> = Vec::new();
    for play in plays {
        let start = start_of_day(at_of(play), offset_minutes);
        let push_new = days.last().map(|day| day.start != start).unwrap_or(true);
        if push_new {
            let kind = if start >= today {
                HistoryDayKind::Today
            } else if start == yesterday {
                HistoryDayKind::Yesterday
            } else {
                HistoryDayKind::Earlier
            };
            days.push(HistoryDay { start, kind, plays: Vec::new() });
        }
        days.last_mut().unwrap().plays.push(play.clone());
    }
    days
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryGreetingSlot {
    LateNight,
    Dawn,
    Morning,
    Noon,
    Afternoon,
    Evening,
    Night,
}

const SLOT_STARTS: &[(u32, HistoryGreetingSlot)] = &[
    (0, HistoryGreetingSlot::LateNight),
    (5, HistoryGreetingSlot::Dawn),
    (8, HistoryGreetingSlot::Morning),
    (11, HistoryGreetingSlot::Noon),
    (14, HistoryGreetingSlot::Afternoon),
    (18, HistoryGreetingSlot::Evening),
    (22, HistoryGreetingSlot::Night),
];

/// `historyGreetingSlot` — the local hour decides.
pub fn history_greeting_slot(hour: u32) -> HistoryGreetingSlot {
    let mut slot = HistoryGreetingSlot::LateNight;
    for (start, name) in SLOT_STARTS {
        if hour >= *start {
            slot = *name;
        }
    }
    slot
}

pub const GREETING_VARIANTS: u32 = 6;
pub const GREETING_SHORT_VARIANTS: u32 = 4;

/// `pickGreetingVariant` — the copy-key suffix v1…v<count>.
pub fn pick_greeting_variant(random: f64, count: u32) -> String {
    format!("v{}", ((random * count as f64).floor() as u32 + 1).min(count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_verbatim() {
        let a = vec![("x", 100i64), ("y", 50)];
        let b = vec![("y", 200), ("z", 10)];
        let merged = merge_recent_plays(&[a, b], |p| p.1, |p| p.0.to_string());
        assert_eq!(merged, vec![("y", 200), ("x", 100), ("z", 10)]);
    }

    #[test]
    fn days_verbatim() {
        // UTC+0: now = day 2 noon; plays at day2 morning, day1, day1, day0.
        let day = 86_400_000i64;
        let now = 2 * day + 12 * 3_600_000;
        let plays = vec![
            2 * day + 3_600_000, // today
            day + 5 * 3_600_000, // yesterday
            day + 3_600_000,     // yesterday
            1000,                // earlier (day 0)
        ];
        let days = group_plays_by_day(&plays, |p| *p, now, 0);
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].kind, HistoryDayKind::Today);
        assert_eq!(days[1].kind, HistoryDayKind::Yesterday);
        assert_eq!(days[1].plays.len(), 2);
        assert_eq!(days[2].kind, HistoryDayKind::Earlier);
    }

    #[test]
    fn greeting_verbatim() {
        assert_eq!(history_greeting_slot(0), HistoryGreetingSlot::LateNight);
        assert_eq!(history_greeting_slot(4), HistoryGreetingSlot::LateNight);
        assert_eq!(history_greeting_slot(5), HistoryGreetingSlot::Dawn);
        assert_eq!(history_greeting_slot(12), HistoryGreetingSlot::Noon);
        assert_eq!(history_greeting_slot(23), HistoryGreetingSlot::Night);
        assert_eq!(pick_greeting_variant(0.0, 6), "v1");
        assert_eq!(pick_greeting_variant(0.999, 6), "v6");
    }
}
