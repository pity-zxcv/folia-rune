use folia_core::{Line, Lyrics};
use folia_lyrics::{
    AbsorbMode, LineRule, StaffPolicy, StaffVerdict, build_lyric_filter_preview_model, compile_rules,
};
use serde::Deserialize;

#[derive(Deserialize)]
struct LineIn {
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "endTime")]
    end_time: f64,
    text: String,
}

#[derive(Deserialize)]
struct LyricsIn {
    title: Option<String>,
    artist: Option<String>,
    lines: Vec<LineIn>,
}

#[derive(Deserialize)]
struct StaffIn {
    policy: String,
    #[serde(rename = "absorbMode")]
    absorb_mode: String,
    #[serde(rename = "minDwellSeconds")]
    min_dwell_seconds: f64,
}

#[derive(Deserialize)]
struct ExpectedRow {
    index: usize,
    text: String,
    #[serde(rename = "removedByFilter")]
    removed_by_filter: bool,
    #[serde(rename = "ruleId")]
    rule_id: Option<String>,
    #[serde(rename = "midSong")]
    mid_song: bool,
    #[serde(rename = "inStaffBlock")]
    in_staff_block: bool,
    #[serde(rename = "removedByStaff")]
    removed_by_staff: bool,
    #[serde(rename = "startTime")]
    start_time: f64,
    #[serde(rename = "timeMoved")]
    time_moved: bool,
}

#[derive(Deserialize)]
struct Expected {
    #[serde(rename = "totalCount")]
    total_count: usize,
    #[serde(rename = "removedCount")]
    removed_count: usize,
    verdict: String,
    #[serde(rename = "staffIndexes")]
    staff_indexes: Vec<usize>,
    #[serde(rename = "memberIndexes")]
    member_indexes: Vec<usize>,
    #[serde(rename = "absorbedIndexes")]
    absorbed_indexes: Vec<usize>,
    rows: Vec<ExpectedRow>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    lyrics: Option<LyricsIn>,
    rules: Vec<LineRule>,
    staff: StaffIn,
    expected: Expected,
}

#[derive(Deserialize)]
struct Fixture {
    cases: Vec<Case>,
}

fn parse_policy(s: &str) -> StaffPolicy {
    match s {
        "keep" => StaffPolicy::Keep,
        "hide" => StaffPolicy::Hide,
        _ => StaffPolicy::Smart,
    }
}

fn parse_absorb(s: &str) -> AbsorbMode {
    match s {
        "before" => AbsorbMode::Before,
        "both" => AbsorbMode::Both,
        _ => AbsorbMode::Off,
    }
}

fn verdict_str(v: StaffVerdict) -> &'static str {
    match v {
        StaffVerdict::None => "none",
        StaffVerdict::Keep => "keep",
        StaffVerdict::Retime => "retime",
        StaffVerdict::Hide => "hide",
    }
}

#[test]
fn lyric_filter_preview_matches_upstream_fixture() {
    let fixture: Fixture = serde_json::from_str(include_str!("lyricFilterPreviewFixture.json")).unwrap();
    for case in &fixture.cases {
        let lyrics = case.lyrics.as_ref().map(|l| Lyrics {
            title: l.title.clone(),
            artist: l.artist.clone(),
            word_timed: false,
            lines: l
                .lines
                .iter()
                .map(|row| {
                    let mut line = Line::default();
                    line.start = row.start_time;
                    line.end = row.end_time;
                    line.text = row.text.clone();
                    line
                })
                .collect(),
        });
        let compiled = compile_rules(&case.rules);
        let got = build_lyric_filter_preview_model(
            lyrics.as_ref(),
            &compiled,
            parse_policy(&case.staff.policy),
            parse_absorb(&case.staff.absorb_mode),
            case.staff.min_dwell_seconds,
        );
        assert_eq!(got.total_count, case.expected.total_count, "{}: totalCount", case.name);
        assert_eq!(got.removed_count, case.expected.removed_count, "{}: removedCount", case.name);
        assert_eq!(verdict_str(got.staff.verdict), case.expected.verdict, "{}: verdict", case.name);
        assert_eq!(got.staff.staff_indexes, case.expected.staff_indexes, "{}: staffIndexes", case.name);
        assert_eq!(got.staff.member_indexes, case.expected.member_indexes, "{}: memberIndexes", case.name);
        assert_eq!(got.staff.absorbed_indexes, case.expected.absorbed_indexes, "{}: absorbedIndexes", case.name);
        assert_eq!(got.rows.len(), case.expected.rows.len(), "{}: rows.len", case.name);
        for (row, exp) in got.rows.iter().zip(&case.expected.rows) {
            assert_eq!(row.index, exp.index, "{}: row index", case.name);
            assert_eq!(row.line.text, exp.text, "{}: row[{}] text", case.name, exp.index);
            assert_eq!(row.removed_by_filter, exp.removed_by_filter, "{}: row[{}] removedByFilter", case.name, exp.index);
            assert_eq!(row.rule.as_ref().map(|r| r.id.as_str()), exp.rule_id.as_deref(), "{}: row[{}] ruleId", case.name, exp.index);
            assert_eq!(row.mid_song, exp.mid_song, "{}: row[{}] midSong", case.name, exp.index);
            assert_eq!(row.in_staff_block, exp.in_staff_block, "{}: row[{}] inStaffBlock", case.name, exp.index);
            assert_eq!(row.removed_by_staff, exp.removed_by_staff, "{}: row[{}] removedByStaff", case.name, exp.index);
            assert!((row.start_time - exp.start_time).abs() < 1e-9, "{}: row[{}] startTime {} vs {}", case.name, exp.index, row.start_time, exp.start_time);
            assert_eq!(row.time_moved, exp.time_moved, "{}: row[{}] timeMoved", case.name, exp.index);
        }
    }
}
