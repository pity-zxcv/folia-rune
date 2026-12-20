// Original hanabi/hanabiSceneEntry.ts: the runtime-cached unit for one paragraph — compile
// output into createHanabiScene arguments (the adapter lumisynth's fireworks adapter calls
// buildUnit). Pixi's holder/blur bookkeeping is the GPU layer's business; what stays here is
// the pure conversion: paragraph shots → scene shots with resolved profiles, stitched lines
// and the interlude fallback the compiler guarantees is never needed but costs nothing.
use super::program::{Paragraph, Program, resolve_shot_profile, shot_line};
use super::scene::SceneShot;
use super::tuning::spin_direction;
use folia_core::Line;
use folia_lyrics::ParagraphKind;
/// One paragraph's shots converted for the scene builder: profiles resolved once (they bake
/// into burst counts and collage plans), bridge shots carry no text.
pub fn scene_shots_of_paragraph(lines: &[Line], paragraph: &Paragraph) -> Vec<SceneShot> {
    let mut shots: Vec<SceneShot> = paragraph
        .shots
        .iter()
        .map(|shot| SceneShot {
            id: shot.id.clone(),
            profile: resolve_shot_profile(shot),
            start_time: shot.start_time,
            end_time: shot.end_time,
            is_bridge: shot.is_bridge,
            line: if shot.is_bridge { None } else { shot_line(lines, &shot.slices) },
            text_hidden: shot.text_hidden,
        })
        .collect();
    if shots.is_empty() {
        // The compiler guarantees every paragraph has at least one shot; defence: one
        // interlude covering the whole paragraph.
        shots.push(SceneShot {
            id: paragraph.id.clone(),
            profile: resolve_shot_profile(&super::program::Shot {
                id: paragraph.id.clone(),
                kind: "",
                slices: Vec::new(),
                start_time: paragraph.start_time,
                end_time: paragraph.end_time,
                lyric_end_time: paragraph.end_time,
                is_bridge: true,
                typography: None,
                block: None,
                enter: None,
                burst: None,
                text_hidden: false,
            }),
            start_time: paragraph.start_time,
            end_time: paragraph.end_time,
            is_bridge: true,
            line: None,
            text_hidden: false,
        });
    }
    shots
}
/// The unit seed: program seed plus paragraph id — one song's paragraphs never share seeds.
pub fn unit_seed(program: &Program, paragraph: &Paragraph) -> String {
    format!("{}:{}", program.seed, paragraph.id)
}
/// The opening title card: only when the song starts with an instrumental lead-in (the first
/// paragraph is an interlude) does the first unit get the title.
pub fn opening_card<'a>(
    program: &Program,
    paragraph_index: usize,
    title: Option<&'a str>,
    artist: Option<&'a str>,
) -> Option<(&'a str, Option<&'a str>)> {
    if paragraph_index == 0
        && title.is_some()
        && program.paragraphs.first().is_some_and(|first| first.shots.iter().all(|shot| shot.is_bridge))
    {
        Some((title.expect("checked above"), artist))
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use folia_core::Word;
    fn line(text: &str, start: f64, end: f64) -> Line {
        Line {
            words: vec![Word { text: text.to_owned(), start, end, syllables: None }],
            start,
            end,
            text: text.to_owned(),
            translation: None,
            romanization: None,
            alternate_texts: None,
            word_segments: None,
            auto_word_segments: None,
            song_part: None,
            block_index: None,
            agent_id: None,
            background_vocals: Vec::new(),
            is_chorus: false,
        }
    }
    #[test]
    fn shots_resolve_profiles_and_lines() {
        let lines = vec![line("光る花火", 1.0, 3.0)];
        let mut paragraph = Paragraph {
            id: "p0".to_owned(),
            index: 0,
            kind: ParagraphKind::Verse,
            start_time: 0.5,
            end_time: 4.0,
            lyric_end_time: 3.0,
            line_indices: vec![0],
            shots: vec![super::super::program::Shot {
                id: "s0".to_owned(),
                kind: "",
                slices: vec![super::super::program::Slice { line_index: 0, start_offset: 0, end_offset: 12 }],
                start_time: 0.5,
                end_time: 4.0,
                lyric_end_time: 3.0,
                is_bridge: false,
                typography: None,
                block: None,
                enter: None,
                burst: None,
                text_hidden: false,
            }],
            transition_out: None,
        };
        let shots = scene_shots_of_paragraph(&lines, &paragraph);
        assert_eq!(shots.len(), 1);
        assert!(!shots[0].is_bridge);
        assert_eq!(shots[0].line.as_ref().map(|l| l.text.as_str()), Some("光る花火"));
        // A bridge shot carries no text even with slices.
        paragraph.shots[0].is_bridge = true;
        let shots = scene_shots_of_paragraph(&lines, &paragraph);
        assert!(shots[0].line.is_none());
    }
    #[test]
    fn empty_paragraph_gets_fallback_bridge() {
        let paragraph = Paragraph {
            id: "px".to_owned(),
            index: 0,
            kind: ParagraphKind::Verse,
            start_time: 2.0,
            end_time: 5.0,
            lyric_end_time: 5.0,
            line_indices: Vec::new(),
            shots: Vec::new(),
            transition_out: None,
        };
        let shots = scene_shots_of_paragraph(&[], &paragraph);
        assert_eq!(shots.len(), 1, "the interlude fallback");
        assert!(shots[0].is_bridge);
        assert!((shots[0].start_time - 2.0).abs() < 1e-9);
    }
    #[test]
    fn opening_needs_instrumental_lead() {
        let program = Program {
            seed: "s".to_owned(),
            instrumental: false,
            duration: 10.0,
            lyric_end_time: Some(9.0),
            paragraphs: vec![Paragraph {
                id: "p0".to_owned(),
                index: 0,
                kind: ParagraphKind::Verse,
                start_time: 0.0,
                end_time: 2.0,
                lyric_end_time: 2.0,
                line_indices: Vec::new(),
                shots: vec![super::super::program::Shot {
                    id: "b".to_owned(),
                    kind: "",
                    slices: Vec::new(),
                    start_time: 0.0,
                    end_time: 2.0,
                    lyric_end_time: 2.0,
                    is_bridge: true,
                    typography: None,
                    block: None,
                    enter: None,
                    burst: None,
                    text_hidden: false,
                }],
                transition_out: None,
            }],
            chorus: Vec::new(),
        };
        assert!(opening_card(&program, 0, Some("Title"), None).is_some(), "interlude opening gets the card");
        assert!(opening_card(&program, 1, Some("Title"), None).is_none(), "only the first paragraph");
        assert!(opening_card(&program, 0, None, None).is_none(), "no title no card");
    }
}
