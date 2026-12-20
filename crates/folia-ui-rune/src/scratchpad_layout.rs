//! Scratchpad canvas geometry, tilt coordinate conversion and history-day
//! grouping, ported from Electron `components/app/scratchpad/canvasLayout.ts`,
//! `scratchpadTilt.ts` and `historyDays.ts`. All pure; the host owns the DOM,
//! the paper's rotation transform and the drag/box-select input.

use serde_json::Value;

// ---- canvasLayout.ts ----

pub const CARD_WIDTH: f64 = 136.0;
pub const CARD_HEIGHT: f64 = 176.0;
pub const CARD_GAP: f64 = 12.0;
/// 画布内容左右的留白（与 CSS 的 .scratchpad-canvas-content 一致）。
pub const CONTENT_EDGE: f64 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScratchpadSpacing {
    pub x: f64,
    pub y: f64,
    /// None = CONTENT_EDGE.
    pub edge: Option<f64>,
    /// None = CARD_WIDTH × CARD_HEIGHT.
    pub card: Option<(f64, f64)>,
}

pub const DEFAULT_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: CARD_GAP, y: CARD_GAP, edge: None, card: None };
/// 速记簿展开整页的大卡：笔记本记录。
pub const NOTE_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 28.0, y: 56.0, edge: Some(10.0), card: Some((184.0, 220.0)) };
/// 播放历史：回忆相片（空隙留出歪出去的角）。
pub const PHOTO_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 28.0, y: 60.0, edge: Some(10.0), card: Some((152.0, 188.0)) };
/// 评论页展开整页的目录卡（设计稿 G 组 CommentsSheet）。
pub const CATALOG_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 28.0, y: 40.0, edge: Some(10.0), card: Some((172.0, 214.0)) };
/// 播放队列：电影胶片。宽是 28 的整数倍：齿孔每 28px 一个，一格接一格接得上。
pub const FILM_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 0.0, y: 56.0, edge: Some(28.0), card: Some((196.0, 176.0)) };
/// 总览里的小卡：四行排进一屏，卡都压到 102px 高。
pub const NOTE_ROW_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 14.0, y: 44.0, edge: Some(10.0), card: Some((104.0, 102.0)) };
pub const PHOTO_ROW_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 14.0, y: 48.0, edge: Some(10.0), card: Some((92.0, 102.0)) };
pub const FILM_ROW_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 0.0, y: 48.0, edge: Some(28.0), card: Some((112.0, 102.0)) };
pub const CATALOG_ROW_SPACING: ScratchpadSpacing = ScratchpadSpacing { x: 14.0, y: 44.0, edge: Some(10.0), card: Some((132.0, 102.0)) };

pub fn card_size(spacing: &ScratchpadSpacing) -> (f64, f64) {
    spacing.card.unwrap_or((CARD_WIDTH, CARD_HEIGHT))
}

/// 这么宽的网格放得下几列（至少一列）。
pub fn columns_for(width: f64, spacing: &ScratchpadSpacing) -> i64 {
    let (card_width, _) = card_size(spacing);
    (((width + spacing.x) / (card_width + spacing.x)).floor() as i64).max(1)
}

/// 第 index 个格子的左上角（相对网格原点）。
pub fn slot_position(index: i64, columns: i64, spacing: &ScratchpadSpacing) -> (f64, f64) {
    let (card_width, card_height) = card_size(spacing);
    (
        (index.rem_euclid(columns)) as f64 * (card_width + spacing.x),
        (index.div_euclid(columns)) as f64 * (card_height + spacing.y),
    )
}

/// count 张卡片的网格有多高（没有卡片时为 0）。
pub fn grid_height(count: i64, columns: i64, spacing: &ScratchpadSpacing) -> f64 {
    if count <= 0 {
        return 0.0;
    }
    let (_, card_height) = card_size(spacing);
    let rows = (count + columns - 1) / columns;
    rows as f64 * card_height + (rows - 1) as f64 * spacing.y
}

/// 落点该吸附到哪个序号：卡片中心最近的格子，夹进 [0, slotCount]。
pub fn drop_index_at(top_left: (f64, f64), columns: i64, slot_count: i64, spacing: &ScratchpadSpacing) -> i64 {
    let (card_width, card_height) = card_size(spacing);
    let column = ((top_left.0 / (card_width + spacing.x)).round() as i64).clamp(0, columns - 1);
    let row = ((top_left.1 / (card_height + spacing.y)).round() as i64).max(0);
    (row * columns + column).clamp(0, slot_count)
}

/// 拖动中每张不动的卡显示在哪个格子：被拖的先拿走，剩下的按原顺序排，
/// 在 drop_index 处空出 moving_count 个位置。返回 (key, slot) 按 keys 顺序。
pub fn preview_slots(keys: &[String], moving: &std::collections::BTreeSet<String>, drop_index: i64) -> Vec<(String, i64)> {
    let mut slots = Vec::new();
    let mut index = 0i64;
    for key in keys {
        if moving.contains(key) {
            continue;
        }
        if index == drop_index {
            index += moving.len() as i64;
        }
        slots.push((key.clone(), index));
        index += 1;
    }
    slots
}

/// 总览里一行占的高度：信息条 72 + 往下 12 + 卡（102）。
pub const OVERVIEW_ROW_BLOCK: f64 = 186.0;
/// 两行之间至少隔多少（一行的高度再留 14）。
pub const OVERVIEW_ROW_MIN_STEP: f64 = 200.0;
/// 行距最多挤到多少：上一行卡片的底边压住下一行信息条顶上 24px。
pub const OVERVIEW_ROW_TUCKED_STEP: f64 = OVERVIEW_ROW_BLOCK - 24.0;
/// 第一行最高到哪（让开窗口标题栏）、最后一行的卡离窗口底边至少多少。
pub const OVERVIEW_TOP_MIN: f64 = 36.0;
pub const OVERVIEW_BOTTOM_GAP: f64 = 8.0;
/// 四行在窗口里的比例位置（设计稿 G 组 1440 × 900 的 63/261/459/657）。
pub const OVERVIEW_ROW_RATIOS: [f64; 4] = [0.07, 0.29, 0.51, 0.73];

/// 纸绕中心转 tilt 度时，离中线 offset 处在屏幕上比中线低多少。
pub fn tilt_drop(offset: f64, tilt_deg: f64) -> f64 {
    offset * (tilt_deg.to_radians()).sin()
}

/// 总览行尾（离纸右边约 200px）比中线低多少：排行时底下多留这一截。
pub fn overview_bottom_inset(sheet_width: f64, tilt_deg: f64) -> f64 {
    tilt_drop(sheet_width / 2.0 - 200.0, tilt_deg).ceil().max(0.0)
}

/// 总览每一行信息条的顶边，verbatim：按比例排；行距至少 MIN_STEP；放不下时
/// 先整体往上挪（不高过标题栏），再把行距挤到正好一行高，再不够让行叠一点。
pub fn overview_row_tops(view_height: f64, bottom_inset: f64) -> Vec<f64> {
    let mut tops: Vec<f64> = OVERVIEW_ROW_RATIOS.iter().map(|ratio| ratio * view_height).collect();
    for index in 1..tops.len() {
        tops[index] = tops[index].max(tops[index - 1] + OVERVIEW_ROW_MIN_STEP);
    }
    let room = view_height - OVERVIEW_BOTTOM_GAP - bottom_inset;
    let last = tops.len() - 1;
    let overflow = tops[last] + OVERVIEW_ROW_BLOCK - room;
    if overflow <= 0.0 {
        return tops;
    }
    let shift = overflow.min((tops[0] - OVERVIEW_TOP_MIN).max(0.0));
    let shifted: Vec<f64> = tops.iter().map(|top| top - shift).collect();
    if shifted[last] + OVERVIEW_ROW_BLOCK <= room {
        return shifted;
    }
    let step = OVERVIEW_ROW_TUCKED_STEP.max((room - OVERVIEW_ROW_BLOCK - shifted[0]) / last as f64);
    (0..tops.len()).map(|index| shifted[0] + index as f64 * step).collect()
}

/// 两点拉出的矩形（不管哪个方向拉的）。Rect = (left, top, right, bottom).
pub fn rect_from_points(a: (f64, f64), b: (f64, f64)) -> (f64, f64, f64, f64) {
    (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
}

pub fn rects_intersect(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// 网格原点在 origin 时第 index 张卡的矩形。
pub fn card_rect(origin: (f64, f64), index: i64, columns: i64, spacing: &ScratchpadSpacing) -> (f64, f64, f64, f64) {
    let (x, y) = slot_position(index, columns, spacing);
    let (width, height) = card_size(spacing);
    (origin.0 + x, origin.1 + y, origin.0 + x + width, origin.1 + y + height)
}

// ---- scratchpadTilt.ts ----

/// 展开整页那张纸转几度（用户 2026-11-06 从设计稿的 6° 改小）。
pub const SCRATCHPAD_TILT_DEG: f64 = 4.0;

/// 绕原点转 deg 度（屏幕坐标系：y 朝下，正的角度顺时针）。
pub fn rotate_point(point: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return point;
    }
    let rad = deg.to_radians();
    let (cos, sin) = (rad.cos(), rad.sin());
    (point.0 * cos - point.1 * sin, point.0 * sin + point.1 * cos)
}

/// 屏幕上的一点落在元素自己坐标里的哪儿（左上角 0,0）。`rect` 是元素外接框
/// (left, top, width, height)，`element_size` 是 offsetWidth/Height。纸整个转了
/// deg 而元素不再另转时，外接框中心正是元素自己的中心转过去的位置。
pub fn client_to_local(rect: (f64, f64, f64, f64), element_size: (f64, f64), client: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return (client.0 - rect.0, client.1 - rect.1);
    }
    let turned = rotate_point(
        (client.0 - (rect.0 + rect.2 / 2.0), client.1 - (rect.1 + rect.3 / 2.0)),
        -deg,
    );
    (turned.0 + element_size.0 / 2.0, turned.1 + element_size.1 / 2.0)
}

/// 元素自己坐标里的一点在屏幕上的哪儿。
pub fn local_to_client(rect: (f64, f64, f64, f64), element_size: (f64, f64), local: (f64, f64), deg: f64) -> (f64, f64) {
    if deg == 0.0 {
        return (local.0 + rect.0, local.1 + rect.1);
    }
    let turned = rotate_point(
        (local.0 - element_size.0 / 2.0, local.1 - element_size.1 / 2.0),
        deg,
    );
    (turned.0 + rect.0 + rect.2 / 2.0, turned.1 + rect.1 + rect.3 / 2.0)
}

// ---- historyDays.ts ----

/// 几个平台的播放记录合成一条：最后一次播放晚的在前；同一首（同一个播放键）
/// 只留一次。Plays are (key, at, payload) — upstream sorts the flat list by
/// `at` descending, which is a STABLE sort in JS; rust's sort_by is stable too.
pub fn merge_recent_plays(lists: &[Vec<Value>], key_of: &dyn Fn(&Value) -> String) -> Vec<Value> {
    let mut flat: Vec<Value> = lists.iter().flatten().cloned().collect();
    flat.sort_by(|one, other| {
        let at = |v: &Value| v.get("at").and_then(Value::as_f64).unwrap_or(0.0);
        at(other).partial_cmp(&at(one)).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen = std::collections::BTreeSet::new();
    flat.retain(|play| seen.insert(key_of(play)));
    flat
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryDayKind {
    Today,
    Yesterday,
    Earlier,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryDay {
    /// 那一天本地零点的时间戳，也当分段的 key。
    pub start: i64,
    pub kind: HistoryDayKind,
    pub plays: Vec<Value>,
}

/// Local midnight of a millisecond timestamp, using chrono's local offset —
/// upstream uses `new Date(at).setHours(0,0,0,0)` which is local-timezone.
pub fn start_of_day_local(at_ms: i64) -> i64 {
    use chrono::{Datelike, Local, TimeZone};
    let datetime = Local.timestamp_millis_opt(at_ms).single();
    match datetime {
        Some(datetime) => Local
            .with_ymd_and_hms(datetime.year(), datetime.month(), datetime.day(), 0, 0, 0)
            .single()
            .map(|midnight| midnight.timestamp_millis())
            .unwrap_or(at_ms - at_ms.rem_euclid(86_400_000)),
        None => at_ms - at_ms.rem_euclid(86_400_000),
    }
}

/// 按本地日历的天分段（零点为界）。plays 须新的在前。
/// `yesterday` = startOfDay(today - 1ms) verbatim — one millisecond before
/// midnight, i.e. the previous calendar day.
pub fn group_plays_by_day(plays: &[Value], now_ms: i64) -> Vec<HistoryDay> {
    let today = start_of_day_local(now_ms);
    let yesterday = start_of_day_local(today - 1);
    let mut days: Vec<HistoryDay> = Vec::new();
    for play in plays {
        let at = play.get("at").and_then(Value::as_i64).unwrap_or(0);
        let start = start_of_day_local(at);
        let kind = if start >= today {
            HistoryDayKind::Today
        } else if start == yesterday {
            HistoryDayKind::Yesterday
        } else {
            HistoryDayKind::Earlier
        };
        match days.last_mut() {
            Some(day) if day.start == start => day.plays.push(play.clone()),
            _ => days.push(HistoryDay { start, kind, plays: vec![play.clone()] }),
        }
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spacing() -> ScratchpadSpacing {
        DEFAULT_SPACING
    }

    // Replicates upstream canvasLayout scenarios.
    #[test]
    fn columns_and_slots() {
        // 3 columns of 136+12 in 440px: floor((440+12)/148) = 3.
        assert_eq!(columns_for(440.0, &spacing()), 3);
        assert_eq!(columns_for(100.0, &spacing()), 1, "always at least one");
        assert_eq!(slot_position(0, 3, &spacing()), (0.0, 0.0));
        assert_eq!(slot_position(4, 3, &spacing()), (148.0, 188.0));
        assert_eq!(grid_height(0, 3, &spacing()), 0.0);
        // 4 cards in 3 columns = 2 rows: 176*2 + 12.
        assert_eq!(grid_height(4, 3, &spacing()), 364.0);
    }

    #[test]
    fn drop_index_and_preview() {
        let s = spacing();
        // Near the second slot's center in a 3-column grid.
        assert_eq!(drop_index_at((150.0, 5.0), 3, 7, &s), 1);
        // Before the first slot clamps to 0; past the end clamps to slot_count.
        assert_eq!(drop_index_at((-50.0, -50.0), 3, 7, &s), 0);
        assert_eq!(drop_index_at((900.0, 900.0), 3, 7, &s), 7);

        let keys: Vec<String> = ["a", "b", "c", "d"].iter().map(|k| k.to_string()).collect();
        let moving: std::collections::BTreeSet<String> = ["b".to_owned()].into_iter().collect();
        let slots = preview_slots(&keys, &moving, 1);
        assert_eq!(
            slots,
            vec![("a".to_owned(), 0), ("c".to_owned(), 2), ("d".to_owned(), 3)],
            "the moving key is absent; the gap opens at the drop index"
        );
    }

    #[test]
    fn overview_rows_fit_or_tuck() {
        // Tall window: proportional positions, no adjustment.
        let tops = overview_row_tops(1200.0, 0.0);
        assert!((tops[0] - 84.0).abs() < 1e-9);
        assert!((tops[3] - 876.0).abs() < 1e-9);
        // Short window where ratios would crowd: rows forced apart by MIN_STEP.
        let tops = overview_row_tops(900.0, 0.0);
        for pair in tops.windows(2) {
            assert!(pair[1] - pair[0] >= OVERVIEW_ROW_MIN_STEP - 1e-9 || pair[1] - pair[0] >= OVERVIEW_ROW_TUCKED_STEP - 1e-9);
        }
        // Very short: rows tuck but stay inside above the bottom gap as far as possible.
        let tops = overview_row_tops(700.0, 0.0);
        assert!(tops[0] >= OVERVIEW_TOP_MIN - 1e-9 - 1.0);
    }

    #[test]
    fn tilt_roundtrip() {
        // A w×h element rotated 4° as part of the paper: its bounding box center
        // is its own rotated center; local<->client must round-trip.
        let w = 1200.0;
        let h = 600.0;
        // Compute the bounding rect of the element rotated by 4° about an arbitrary pivot.
        let pivot = (720.0, 450.0);
        let origin = (200.0, 300.0);
        let deg = 4.0;
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for (cx, cy) in [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)] {
            let turned = rotate_point((origin.0 + cx - pivot.0, origin.1 + cy - pivot.1), deg);
            xs.push(turned.0 + pivot.0);
            ys.push(turned.1 + pivot.1);
        }
        let left = xs.iter().cloned().fold(f64::INFINITY, f64::min);
        let top = ys.iter().cloned().fold(f64::INFINITY, f64::min);
        let rect = (left, top, xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - left, ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - top);

        for local in [(0.0, 0.0), (w, h), (w / 2.0, h / 2.0), (37.0, 411.0)] {
            let on_screen = local_to_client(rect, (w, h), local, deg);
            let back = client_to_local(rect, (w, h), on_screen, deg);
            assert!((back.0 - local.0).abs() < 1e-6, "x roundtrip at {local:?}");
            assert!((back.1 - local.1).abs() < 1e-6, "y roundtrip at {local:?}");
        }
        // deg 0 degenerates to the top-left subtraction.
        assert_eq!(client_to_local((100.0, 100.0, 50.0, 50.0), (50.0, 50.0), (130.0, 140.0), 0.0), (30.0, 40.0));
    }

    #[test]
    fn rect_helpers() {
        assert_eq!(rect_from_points((5.0, 9.0), (1.0, 2.0)), (1.0, 2.0, 5.0, 9.0));
        assert!(rects_intersect((0.0, 0.0, 10.0, 10.0), (5.0, 5.0, 15.0, 15.0)));
        assert!(!rects_intersect((0.0, 0.0, 10.0, 10.0), (10.0, 0.0, 20.0, 10.0)), "touching edges do not intersect");
        let rect = card_rect((16.0, 0.0), 1, 3, &spacing());
        assert_eq!(rect, (164.0, 0.0, 300.0, 176.0));
    }

    fn play(id: &str, at: i64) -> Value {
        json!({"song": {"id": id, "name": id}, "at": at})
    }

    #[test]
    fn merge_recent_plays_dedupes_by_key_latest_first() {
        let merged = merge_recent_plays(
            &[vec![play("a", 30), play("b", 10)], vec![play("c", 20), play("a", 5)]],
            &|entry| entry["song"]["id"].as_str().unwrap().to_owned(),
        );
        let keys: Vec<(&str, i64)> = merged
            .iter()
            .map(|entry| (entry["song"]["id"].as_str().unwrap(), entry["at"].as_i64().unwrap()))
            .collect();
        assert_eq!(keys, [("a", 30), ("c", 20), ("b", 10)]);
    }

    #[test]
    fn group_plays_by_day_local_midnight() {
        // Use the local timezone to build a day boundary, then check the split.
        let now = {
            // today at 09:00 local.
            let midnight = start_of_day_local(chrono::Local::now().timestamp_millis());
            midnight + 9 * 3_600_000
        };
        let today_start = start_of_day_local(now);
        let plays = vec![
            play("morning", today_start + 8 * 3_600_000),
            play("just after midnight", today_start + 30 * 60_000),
            play("late evening", today_start - 10 * 60_000),
            play("yesterday noon", today_start - 12 * 3_600_000),
            play("last week", today_start - 5 * 86_400_000 - 4 * 3_600_000),
        ];
        let days = group_plays_by_day(&plays, now);
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].kind, HistoryDayKind::Today);
        assert_eq!(days[0].plays.len(), 2);
        assert_eq!(days[1].kind, HistoryDayKind::Yesterday);
        assert_eq!(days[1].plays.len(), 2);
        assert_eq!(days[2].kind, HistoryDayKind::Earlier);
        assert_eq!(days[2].start, start_of_day_local(today_start - 5 * 86_400_000 - 4 * 3_600_000));
    }

    #[test]
    fn tilt_constants() {
        assert_eq!(SCRATCHPAD_TILT_DEG, 4.0);
        assert!((tilt_drop(100.0, 4.0) - 100.0 * (4.0_f64).to_radians().sin()).abs() < 1e-9);
        assert_eq!(overview_bottom_inset(1000.0, 0.0), 0.0, "no tilt, no inset");
        assert!(overview_bottom_inset(1000.0, 4.0) > 0.0);
    }
}

// --- historyGreeting.ts (appended: small, history-adjacent) ---

/// 问候分段：每一段从几点开始（本地时间，含这一点）；零点到第一段之前算深夜。
pub const GREETING_SLOT_STARTS: [(u32, &str); 7] = [
    (0, "lateNight"),
    (5, "dawn"),
    (8, "morning"),
    (11, "noon"),
    (14, "afternoon"),
    (18, "evening"),
    (22, "night"),
];

/// 这一刻（本地时间的小时）落在哪一段。
pub fn history_greeting_slot(local_hour: u32) -> &'static str {
    let mut slot = "lateNight";
    for (start, name) in GREETING_SLOT_STARTS {
        if local_hour >= start {
            slot = name;
        }
    }
    slot
}

/// 到下一段开始还有多少毫秒。`ms_into_hour` 是这一刻在整点之后过去的毫秒数；
/// 宿主用本地时钟算。结果至少 1000ms。
pub fn ms_until_next_greeting_slot(local_hour: u32, ms_into_hour: f64) -> f64 {
    let next_start = GREETING_SLOT_STARTS
        .iter()
        .map(|(start, _)| *start)
        .find(|start| *start > local_hour)
        .unwrap_or(24);
    let hours_left = (next_start - local_hour) as f64;
    (hours_left * 3_600_000.0 - ms_into_hour).max(1000.0)
}

/// 长版每一段有几句（文案键 v1 … v6）。
pub const GREETING_VARIANTS: u32 = 6;
/// 短版每一段有几句（文案键 v1 … v4）。
pub const GREETING_SHORT_VARIANTS: u32 = 4;

/// 随机挑一句：返回文案键的后缀（v1 … v<count>）。
pub fn pick_greeting_variant(random: f64, count: u32) -> String {
    format!("v{}", ((random * count as f64).floor() as u32 + 1).min(count))
}

// --- scratchpadModel.ts tips assembly ---

/// 展开整页右边那一列的操作提示的 i18n key 对（每页四条）：(key 文案, label 文案)
/// 都加 `scratchpad.` 前缀；mod 由宿主插值。comments 页单击是打开不是选。
pub fn scratchpad_tip_keys(tab: &str, can_reorder: bool) -> Vec<(&'static str, &'static str)> {
    let common = [("tipMarqueeKey", "tipMarquee"), ("tipAddKey", "tipAdd")];
    let rest: Vec<(&'static str, &'static str)> = match tab {
        "notes" => vec![("tipReorderKey", "tipReorderGroup"), ("tipEscKey", "tipEsc")],
        "history" => vec![("tipPlayKey", "tipPlay"), ("tipDeleteKey", "tipDelete")],
        "comments" => vec![("tipOpenKey", "tipOpen"), ("tipTagKey", "tipTag")],
        _ => {
            let mut tips = Vec::new();
            if can_reorder {
                tips.push(("tipReorderKey", "tipReorder"));
            }
            tips.push(("tipPlayKey", "tipPlay"));
            tips
        }
    };
    common.into_iter().chain(rest).collect()
}

/// `scratchpadSourceLabel` 的决定链：online → provider label（宿主给），
/// navidrome → `navidrome.title`，其他 → `scratchpad.sourceLocal`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScratchpadSourceLabel {
    OnlineProvider,
    Navidrome,
    Local,
}

pub fn scratchpad_source_label_kind(source_kind: &str) -> ScratchpadSourceLabel {
    match source_kind {
        "online" => ScratchpadSourceLabel::OnlineProvider,
        "navidrome" => ScratchpadSourceLabel::Navidrome,
        _ => ScratchpadSourceLabel::Local,
    }
}

// --- scratchpadCover.ts ---

/// `scratchpadCoverUrl` 的纯核：按显示大小（CSS px）乘设备像素比取最近的一档
/// 缩略图（256 / 512 / 1024，见 folia-core cover_url），不用原图——平台原图常有
/// 一两千像素，展开整页一屏一百多张卡每张都解码大图就卡。不认识的地址原样返回。
pub fn scratchpad_cover_url(url: &str, css_px: f64, device_pixel_ratio: f64) -> String {
    let ratio = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 { device_pixel_ratio } else { 1.0 };
    let step = crate::cover_url::resolve_cover_size_step(css_px * ratio);
    if step.is_finite() {
        let sized = crate::cover_url::sized_cover_url(url, step as u32);
        if !sized.is_empty() {
            return sized;
        }
    }
    url.to_owned()
}
