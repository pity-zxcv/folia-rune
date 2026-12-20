// Lyric parsing: detects a lyric file's format and turns it into `folia_core::Lyrics`.

mod align;
mod alternate_text;
mod awlrc;
mod chorus;
mod chorus_effects;
mod chorus_resolver;
mod clock;
mod embedded;
mod estimated_line_timing;
pub mod export;
mod fia;
mod filter_preview;
mod filtering;
mod format_detection;
mod graphemes;
mod han_kana_text;
mod hints;
mod amll_db_candidates;
pub mod amll_db_transport;
mod auto_lyric_segmentation;
mod auto_match;
mod icu_folia;
mod layout;
mod library_scan;
mod line_rule_storage;
mod line_rules;
mod local_lyric_format_order;
mod local_song_match_context;
mod lrc;
mod lyric_file_decoding;
mod lyric_file_issues;
mod lyric_match_probe;
mod lyric_segmentation;
mod lyric_offset_memory;
mod lyric_sources;
mod lyric_validity;
mod lyricsfile;
mod match_score;
mod navidrome_structured;
mod netease_processing;
mod match_similarity;
mod own_word_timing;
mod paragraphs;
mod post_layout_json;
mod pure_music;
mod render_hint_migration;
mod romanization;
mod search_query;
mod sentences;
mod source_priority;
mod staff;
mod staff_policy;
mod subtitle_overlay_layout;
mod tagged;
mod timeline_splitter;
mod ttml;
mod ttml_conversion;
mod vtt;
mod words;

pub use alternate_text::{
    SECONDARY_TRACK_FONT_WEIGHT_FALLBACK, SECONDARY_TRACK_GAP_EM, SECONDARY_TRACK_OPACITY,
    SECONDARY_TRACK_SIZE_FACTOR, cycle_subtitle_content_mode, resolve_lyric_alternate_text,
    resolve_lyric_subtitle_tracks, resolve_lyric_text_direction, resolve_single_track_subtitle_mode,
    resolve_subtitle_content_mode,
};
pub use auto_lyric_segmentation::{has_han_kana_lyrics, pick_auto_segmentation_lines};
pub use awlrc::{AwlrcContainer, extract_awlrc_container, parse_awlrc};
pub use chorus::{
    ChorusSource, chorus_ranges_of, detect_chorus_lines, mark_chorus_ranges, mark_chorus_text, resolve_chorus,
};
pub use chorus_effects::{
    apply_chorus_ranges_by_time_json, apply_detected_chorus_effects_json, apply_line_text_chorus_json,
    find_source_chorus_start_json,
};
pub use chorus_resolver::resolve_provider_lyrics_chorus_json;
pub use estimated_line_timing::{build_timed_words, estimate_lrc_line_end_time};
pub use embedded::{
    EmbeddedNormalization, UsltTag, normalize_embedded_lrc_text, normalize_embedded_structured_lyrics,
    normalize_embedded_uslt_tags, parse_embedded, parse_embedded_uslt,
};
pub use fia::{looks_like_folia_document, parse_fia};
pub use format_detection::{
    build_now_playing_lyric_source, detect_non_ttml_timed_lyric_format, detect_timed_lyric_format,
    resolve_explicit_file_timed_lyric_format,
};
pub use filter_preview::{
    LyricFilterPreviewModel, LyricFilterPreviewRow, MOVED_TIME_THRESHOLD_SECONDS, build_lyric_filter_preview_model,
};
pub use filtering::{
    LYRIC_FILTER_REGEX_EXAMPLE, build_lyric_filter_preview, compile_lyric_filter_pattern, get_lyric_filter_error,
    has_lyric_filter_pattern, resolve_lyric_processing_options,
};
pub use amll_db_candidates::{
    build_amll_db_search_queries, resolve_lyric_seek_media_time, to_amll_db_song_result, to_amll_db_song_results,
};
pub use auto_match::{
    AMLL_DB_SEARCH_END_SLACK_MS, AMLL_DB_SEARCH_MIN_END_RATIO, AUTO_MATCH_SEARCH_LIMIT, AutoMatchRunner,
    AutoMatchScenario, AutoMatchTrace, HostOutcome, MetadataCandidateScenario, ProviderCandidateScenario,
    PROVIDER_LYRIC_TIMEOUT_MS, PROVIDER_SEARCH_TIMEOUT_MS, SearchAliasScenario, SourceScenario, fits_song_duration,
    get_amll_db_music_ids, has_own_lyric_answer, run_auto_match_scenario, select_amll_db_search_candidate,
    select_best_candidate,
};
pub use han_kana_text::has_han_or_kana;
pub use graphemes::{
    GraphemeTiming, IndexedGrapheme, WordSpan, grapheme_timeline, grapheme_timeline_indexed, graphemes,
    lyric_word_spans, preferred_word_spans, word_grapheme_timings, word_spans,
};
pub use hints::{LinePhases, RenderHints, Reveal, Transition, active_line};
pub use icu_folia::{apply_auto_word_segmentation, budoux_parse, segment_with_icu_folia};
pub use layout::{LayoutUnit, display_words, layout_units};
pub use line_rule_storage::{
    LEGACY_LYRIC_RULE_ID, LYRIC_LINE_PRESETS, create_lyric_line_rule_id_at, get_lyric_line_preset_words,
    is_legacy_example_pattern, legacy_lyric_filter_setting, lyric_line_as_rule_sees, lyric_line_rule_words,
    lyric_line_rules_key, narrower_lyric_line_rule, read_lyric_line_rules, stored_lyric_line_rules,
    suggest_lyric_line_rules, with_lyric_line_rule_word,
};
pub use line_rules::{
    CompiledRule, LineRule, RuleShape, apply_line_rules, compile_rule, compile_rules, fold_width, is_mid_song_line,
    match_lyric_lines, parse_rules_json, rule_words,
};
pub use lyric_sources::{
    LYRIC_SOURCE_BUILT_IN_ORDER, LyricSourceFallbackPolicy, LyricSourceRegistry, is_lyric_source_id,
};
pub use local_lyric_format_order::{
    DEFAULT_LOCAL_LYRIC_FORMAT_ORDER, LOCAL_LYRIC_FILE_FORMATS, get_local_lyric_file_priority,
    is_same_local_lyric_format_order, normalize_local_lyric_format_order,
};
pub use local_song_match_context::{
    LocalSongMatchHost, build_local_song_lyric_match_context, should_refresh_local_song_lyrics_from_metadata,
    should_run_local_song_automatic_match,
};
pub use lyric_file_decoding::{decode_lyric_file_bytes, decode_lyric_text, is_encrypted_krc, krc_decrypt};
pub use lyric_file_issues::detect_lyric_file_issues;
pub use lyric_segmentation::{
    LYRIC_SEGMENTATION_RECORD_VERSION, LyricSegmentationRecord, LyricWordSegment, SEGMENTATION_DELIMITER,
    SegmentationImportError, SegmentationImportResult, apply_lyric_word_segmentation_json,
    build_segmentation_boundaries_json, build_segmentation_export_text_json, count_applied_segmentation_lines_json,
    create_lyric_segmentation_record, get_lyric_line_segmentation_key_json, has_word_segmentation_override_json,
    is_lyric_segmentation_record, is_valid_word_segmentation, parse_segmentation_import_json,
    realign_segments_to_text, segment_lyric_words_json, segment_text_words, segments_from_boundaries,
    word_segmentation_key_json,
};
pub use lyric_match_probe::{
    AMLL_DB_MAX_RESULTS, AMLL_DB_SEARCH_PAGE_SIZE, AmllProbe, AmllProbeAnswer, AmllProbeStep,
    MATCH_WINDOW_SEARCH_LIMIT, amll_chorus_ranges_needed, amll_db_platform_source, near_alias_candidates,
    sort_by_match_score,
};
pub use lyric_offset_memory::{LYRIC_OFFSET_MAX_ENTRIES, LYRIC_OFFSET_STORAGE_KEY, LyricOffsetMemory};
pub use lyric_validity::{has_renderable_lyrics, metadata_identity_of};
pub use lyricsfile::parse as parse_lyricsfile;
pub use navidrome_structured::{
    has_enhanced_navidrome_structured_lyrics, is_navidrome_structured_lyric_collection,
    parse_navidrome_structured_lyrics, parse_navidrome_structured_lyrics_collection,
    select_preferred_navidrome_structured_lyric,
};
pub use netease_processing::{extract_netease_lyric_payload, has_netease_pure_music_flag, parse_netease_chorus_ranges};
pub use match_score::{
    AUTO_MATCH_MIN_SCORE, MatchAliases, MatchScoreDetails, MatchScorePurpose, MatchTarget, SongTitleReading,
    calculate_match_score, calculate_match_score_details, is_cover_singers_recording, is_same_song_title_version,
    is_same_title_version, normalize_lyric_match_duration_ms, normalize_lyric_match_text, read_song_title,
};
pub use match_similarity::{
    ArtistCreditForMatch, ArtistNameForMatch, are_written_alike, is_same_artist_credit, is_same_artist_name,
    normalized_text_similarity, read_artist_name, traditional_to_simplified,
};
pub use own_word_timing::{
    DEFAULT_PREFERRED_LYRIC_SOURCE, asks_before_own_word_timing, first_lyric_source_asked, keeps_own_word_timing,
    settles_on_own_word_timing,
};
pub use render_hint_migration::{
    MICRO_LINE_DURATION_THRESHOLD, MICRO_LINE_RENDER_FLOOR, SHORT_LINE_DURATION_THRESHOLD, build_line_render_hints_json,
    migrate_local_songs_render_hints, migrate_lyric_data_render_hints, migrate_lyric_lines_render_hints,
    migrate_matched_lyrics_carrier_render_hints,
};
pub use paragraphs::{
    ParagraphBoundary, ParagraphDraft, ParagraphKind, ParagraphParams, StructureLine, classify, count_word_like,
    draft_paragraphs, gap_threshold, metadata_changed, split_oversized, structure_lines,
};
pub use post_layout_json::{
    apply_sticky_punctuation_layout_units_json, build_cjk_semantic_layout_units_json,
    build_display_words_from_layout_units_json, build_post_lyric_layout_units_json,
    create_single_word_layout_units_json,
};
pub use pure_music::{
    has_exportable_lyrics_json, has_netease_pure_music_flag_json, is_pure_music_lyric_lines_json,
    judge_lyrics_for_export_json, saved_before_chorus_origin_json,
};
pub use romanization::{
    Romanization, RomanizationScript, RomanizationSummary, romanizable_script, romanize_cyrillic,
    romanize_japanese_kana_only, romanize_kana, romanize_kana_preserve_non_kana, romanize_korean, romanize_lines,
    romanize_lyrics,
};
pub use search_query::{build_kugou_lyric_search_query, build_lyric_search_query, normalize_song_title_for_lyric_search};
pub use sentences::{is_js_space, split_sentences};
pub use subtitle_overlay_layout::{
    DEFAULT_SUBTITLE_OVERLAY_LAYOUT, SUBTITLE_OVERLAY_FOLLOW_ROWS, SUBTITLE_OVERLAY_SINGLE_ROWS,
    get_subtitle_overlay_row_count, get_subtitle_overlay_rows, parse_subtitle_overlay_layout,
    subtitle_overlay_layout_from_content_mode, subtitle_overlay_previews_upcoming,
    with_subtitle_overlay_row, with_subtitle_overlay_row_count, with_subtitle_overlay_upcoming_preview,
};
pub use source_priority::{build_lyric_source_order, migrate_preferred_lyric_source};
pub use staff::{is_pure_music_lyric_lines, is_pure_music_lyric_text, is_staff_credit_line};
pub use staff_policy::{
    AbsorbMode, StaffCreditBlock, StaffDecision, StaffPolicy, StaffPreviewLine, StaffPreviewResult, StaffVerdict,
    absorb_adjacent_lines, apply_lyric_staff_policy, build_lyric_staff_preview, detect_leading_staff_block,
    rebuild_staff_lines, resolve_staff_decision, retime_line,
};
pub use timeline_splitter::{SplitTimeline, has_cjk_script, is_romanization_candidate, split_combined_timeline};
pub use ttml_conversion::build_lyric_data_from_ttml_result;

use folia_core::Lyrics;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Lrc,
    EnhancedLrc,
    Vtt,
    Ttml,
    Yrc,
    Qrc,
    Krc,
}

impl Format {
    /// The format a file extension names outright; `.lrc` and unknown extensions return `None` so the content decides.
    pub fn from_extension(extension: &str) -> Option<Format> {
        match extension.to_ascii_lowercase().as_str() {
            "vtt" => Some(Format::Vtt),
            "ttml" => Some(Format::Ttml),
            "yrc" => Some(Format::Yrc),
            "qrc" => Some(Format::Qrc),
            "krc" => Some(Format::Krc),
            _ => None,
        }
    }

    /// Guesses the format of text-based lyrics from their content — upstream
    /// detectTimedLyricFormat exactly: enhanced needs `<mm:ss.xx>` with
    /// exactly two-digit minutes or inline `[ts]text[ts]` with text between
    /// the tags; VTT needs the header or a real three-digit-fraction timing
    /// line, so a bare `-->` inside lyric text never counts; TTML needs the
    /// root element plus a namespace/agent/role marker.
    pub fn detect(content: &str) -> Format {
        let content = content.trim_start_matches('\u{feff}').trim();
        if is_ttml(content) {
            Format::Ttml
        } else if content.starts_with("WEBVTT") || has_vtt_timing_line(content) {
            Format::Vtt
        } else if has_enhanced_angle_tag(content) || content.lines().any(has_inline_word_tags) {
            Format::EnhancedLrc
        } else {
            Format::Lrc
        }
    }
}

/// Parses `content` in `format`, matching optional translation and romanization tracks to its lines.
pub fn parse(format: Format, content: &str, translation: &str, romanization: &str) -> Lyrics {
    let mut lyrics = match format {
        Format::Lrc => lrc::parse(content, translation, romanization),
        Format::EnhancedLrc => lrc::parse_enhanced(content, translation, romanization),
        Format::Vtt => vtt::parse(content, translation, romanization),
        Format::Yrc => tagged::parse_yrc(content, translation, romanization),
        Format::Qrc => tagged::parse_qrc(content, translation, romanization),
        Format::Krc => tagged::parse_krc(content, translation, romanization),
        Format::Ttml => ttml::parse(content),
    };
    romanize_lyrics(&mut lyrics);
    lyrics
}

/// Detects the format, preferring what the file extension says, then parses.
pub fn parse_file(extension: &str, content: &str, translation: &str) -> Lyrics {
    let format = Format::from_extension(extension).unwrap_or_else(|| Format::detect(content));
    parse(format, content, translation, "")
}

/// Local sidecar ingestion, ported from upstream LocalFileLyricAdapter.parse:
/// the adapter pipeline order — awlrc container first (authoritative when
/// present, body skipped entirely), then combined-timeline splitting for
/// non-TTML content with format re-detection, then the format parsers.
/// `.fia` envelope sniffing happens in the library layer before this, as it
/// does upstream.
pub fn parse_local_file(extension: &str, content: &str, translation: &str) -> Lyrics {
    if let Some(container) = awlrc::extract_awlrc_container(content) {
        if container.awlrc.is_some() || container.lrc.is_some() {
            let translation =
                if translation.is_empty() { container.tlrc.as_deref().unwrap_or("") } else { translation };
            let romanization = container.rlrc.as_deref().unwrap_or("");
            if let Some(awlrc) = container.awlrc.as_deref() {
                return awlrc::parse_awlrc(awlrc, translation, romanization);
            }
            return parse(Format::Lrc, container.lrc.as_deref().unwrap_or_default(), translation, romanization);
        }
    }
    let mut main = content.to_owned();
    let mut translation = translation.to_owned();
    let mut romanization = String::new();
    let mut format = Format::from_extension(extension).unwrap_or_else(|| Format::detect(&main));
    // TTML skips the splitter upstream — combined timelines are an LRC-family shape.
    if format != Format::Ttml {
        let split = split_combined_timeline(&main);
        main = split.main;
        if translation.is_empty() {
            translation = split.trans;
        }
        if romanization.is_empty() {
            romanization = split.romanization;
        }
        format = Format::from_extension(extension).unwrap_or_else(|| Format::detect(&main));
    }
    parse(format, &main, &translation, &romanization)
}

/// Lines of a lyric file without a byte order mark or carriage returns.
fn text_lines(content: &str) -> std::str::Lines<'_> {
    content.trim_start_matches('\u{feff}').lines()
}

fn is_ttml(content: &str) -> bool {
    // Upstream TTML_ROOT_REGEX /<tt(?:\s|>)/i — any whitespace after `tt`, not just a space.
    let lower = content.to_ascii_lowercase();
    let has_root = lower
        .match_indices("<tt")
        .any(|(i, _)| lower.as_bytes().get(i + 3).is_some_and(|b| b.is_ascii_whitespace() || *b == b'>'));
    has_root
        && ["http://www.w3.org/ns/ttml", "itunes:timing=", "ttm:agent=", "ttm:role="]
            .iter()
            .any(|marker| content.contains(marker))
}

/// `\d{2}:\d{2}[.:]\d{2,3}` — detection timestamps use exactly two-digit
/// minutes, tighter than the parser clocks.
fn detect_timestamp_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.len() < 8 || !bytes[0].is_ascii_digit() || !bytes[1].is_ascii_digit() {
        return None;
    }
    if bytes[2] != b':' || !bytes[3].is_ascii_digit() || !bytes[4].is_ascii_digit() {
        return None;
    }
    if !matches!(bytes[5], b'.' | b':') || !bytes[6].is_ascii_digit() || !bytes[7].is_ascii_digit() {
        return None;
    }
    let mut len = 8;
    if bytes.get(8).is_some_and(u8::is_ascii_digit) {
        len = 9;
    }
    Some(len)
}

/// Upstream ENHANCED_LRC_ANGLE_REGEX `<\d{2}:\d{2}[.:]\d{2,3}>`.
fn has_enhanced_angle_tag(content: &str) -> bool {
    let bytes = content.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(len) = detect_timestamp_len(&content[i + 1..]) {
                if bytes.get(i + 1 + len) == Some(&b'>') {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

/// Upstream VTT_TIMING_LINE_REGEX — exactly three fraction digits on both
/// ends, optional hours, whitespace-flexible, anywhere in the text.
fn has_vtt_timing_line(content: &str) -> bool {
    content.lines().any(|line| {
        let line = line.trim_start();
        vtt_time_len(line).is_some_and(|len| {
            let rest = line[len..].trim_start();
            rest.strip_prefix("-->").is_some_and(|after| vtt_time_len(after.trim_start()).is_some())
        })
    })
}

/// `(?:\d{2}:)?\d{2}:\d{2}\.\d{3}` at the start of `text`.
fn vtt_time_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let core = |start: usize| {
        if digit(start)
            && digit(start + 1)
            && bytes.get(start + 2) == Some(&b':')
            && digit(start + 3)
            && digit(start + 4)
        {
            let dot = start + 5;
            if bytes.get(dot) == Some(&b'.') && digit(dot + 1) && digit(dot + 2) && digit(dot + 3) && !digit(dot + 4) {
                return Some(dot + 4);
            }
        }
        None
    };
    // Hours-prefixed form first so its minutes aren't read as the core.
    if digit(0) && digit(1) && bytes.get(2) == Some(&b':') {
        if let Some(end) = core(3) {
            return Some(end);
        }
    }
    core(0)
}

/// Upstream ENHANCED_LRC_INLINE_BRACKET_REGEX per line:
/// `\s*\[ts\][^\[\]\n]+(?:\[ts\][^\[\]\n]*)+` with exactly two-digit-minute
/// timestamps — a timed line whose text is followed by another tag.
fn has_inline_word_tags(line: &str) -> bool {
    let line = line.trim_start();
    let bytes = line.as_bytes();
    if bytes.first() != Some(&b'[') {
        return false;
    }
    let Some(first_len) = detect_timestamp_len(&line[1..]) else { return false };
    if bytes.get(1 + first_len) != Some(&b']') {
        return false;
    }
    let mut pos = 1 + first_len + 1;
    // One or more non-tag characters must follow the first timestamp.
    let text_start = pos;
    while pos < bytes.len() && bytes[pos] != b'[' && bytes[pos] != b']' && bytes[pos] != b'\n' {
        pos += 1;
    }
    if pos == text_start {
        return false;
    }
    // The upstream regex is not end-anchored: one further `[timestamp]` group
    // opening (its text may be empty, trailing content irrelevant) already matches.
    if bytes.get(pos) != Some(&b'[') {
        return false;
    }
    let Some(len) = detect_timestamp_len(&line[pos + 1..]) else { return false };
    bytes.get(pos + 1 + len) == Some(&b']')
}

pub use library_scan::{LIBRARY_ROWS, LIBRARY_SCAN_PARTIAL_MS, run_library_scan_worker, scan_library_song, scan_library_song_refs, start_library_scan};

mod written_rule_check;

pub use written_rule_check::{WRITTEN_RULE_LIMIT_MS, WrittenRuleCheckProtocol, WrittenRuleCheckReaction, WrittenRuleVerdict, written_rule_expression, written_rule_state};

mod match_helpers;

pub use match_helpers::{local_song_match_failure_key, pick_navidrome_result, pick_online_result};
