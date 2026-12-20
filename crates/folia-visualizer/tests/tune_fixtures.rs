#![cfg(feature = "style-tune")]

use folia_core::{Line, Word};
use folia_visualizer::styles::tune::grid::{Grid, digest, noise, terrain};
use folia_visualizer::styles::tune::lyrics::{
    Banner, Glyph, Letter, LyricLayout, PixelFont, Prepared, clear_lyrics, layout_lyrics, plan_lyrics, prepare_lyrics,
    sung_left, wrap_line,
};
use folia_visualizer::styles::tune::mood::{BeatKind, BeatMark, Hearing, Mood, Pose, lyric_cues};
use folia_visualizer::styles::tune::decorations::decorate;
use folia_visualizer::styles::tune::pet::{Pet, PetInput, TRICK_IDS, cooldown_of, keyword_in, keywords_in, weight_of};
use folia_visualizer::styles::tune::scenes::draw_scene;
use folia_visualizer::styles::tune::tuning::Character;
use folia_visualizer::styles::tune::stage::{act_at, hill_ground, stage};
use folia_visualizer::styles::tune::tricks::perform;
use serde_json::{Value, json};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/tune-port-fixtures.json")).expect("tune fixture json")
}

fn close(actual: &Value, expected: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap();
            let b = b.as_f64().unwrap();
            assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{path}: {a} != {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: array length");
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                close(a, b, &format!("{path}[{index}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: object keys {a:?} != {b:?}");
            for (key, b) in b {
                close(a.get(key).unwrap_or_else(|| panic!("{path}.{key} missing")), b, &format!("{path}.{key}"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

fn line(text: &str, start: f64, end: f64) -> Line {
    Line { text: text.to_string(), start, end, ..Default::default() }
}

fn glyph_json(glyph: &Glyph) -> Value {
    json!({
        "width": glyph.width,
        "pixels": glyph.pixels.iter().map(|(x,y,code)| json!([x,y,char::from_u32(*code).unwrap().to_string()])).collect::<Vec<_>>(),
    })
}

fn letter_json(letter: &Letter) -> Value {
    json!({
        "char": letter.char,
        "offset": letter.offset,
        "glyph": glyph_json(&letter.glyph),
        "startTime": letter.start_time,
        "at": letter.at,
    })
}

fn prepared_json(line: &Prepared) -> Value {
    json!({
        "index": line.index,
        "start": line.start,
        "end": line.end,
        "width": line.width,
        "letters": line.letters.iter().map(letter_json).collect::<Vec<_>>(),
    })
}

fn banner_json(item: &Banner) -> Value {
    let mut value = prepared_json(&item.prepared);
    value.as_object_mut().unwrap().extend([
        ("spawn".to_string(), json!(item.spawn)),
        ("y".to_string(), json!(item.y)),
        ("lane".to_string(), json!(item.lane)),
        ("exit".to_string(), json!(item.exit)),
    ]);
    value
}

fn layout_json(entry: &LyricLayout) -> Value {
    json!({"item": banner_json(&entry.item), "left": entry.left, "lit": entry.lit, "light": entry.light})
}

fn number_or_infinity(value: f64) -> Value {
    if value.is_finite() { json!(value) } else if value.is_sign_positive() { json!("Infinity") } else { json!("-Infinity") }
}

fn pose_json(pose: &Pose) -> Value {
    json!({
        "air": pose.air,
        "dip": pose.dip,
        "low": pose.low,
        "step": pose.step,
        "arms": pose.arms.as_str(),
        "side": pose.side,
        "up": pose.up,
        "halt": pose.halt,
        "eyes": pose.eyes.as_str(),
        "gaze": pose.gaze,
        "mouth": pose.mouth,
        "kick": pose.kick,
        "flip": pose.flip,
    })
}

fn doing_json(doing: Option<folia_visualizer::styles::tune::pet::Doing>) -> Value {
    doing.map_or(Value::Null, |doing| {
        json!({
            "id": doing.id.as_str(),
            "age": doing.age,
            "clock": doing.clock,
            "length": doing.length,
            "keyword": doing.keyword,
            "variant": doing.variant,
        })
    })
}

fn stage_json(value: &folia_visualizer::styles::tune::stage::Stage) -> Value {
    json!({
        "scene": value.scene,
        "t": value.t,
        "gait": value.gait,
        "world": value.world,
        "cam": value.cam,
        "x": value.x,
        "y": value.y,
        "act": value.act,
        "dir": value.dir,
        "time": value.time,
        "left": number_or_infinity(value.left),
        "spot": value.spot,
        "pose": pose_json(&value.pose),
        "trick": doing_json(value.trick),
    })
}

#[test]
fn tune_math_matches_upstream_fixture() {
    let fixture = fixture();
    let actual: Vec<_> = [[0, 0], [1, 0], [-1, 0], [12, 5], [-37, 91], [374761393, 668265263]]
        .into_iter()
        .map(|[x, y]| json!({"x": x, "y": y, "value": noise(x, y)}))
        .collect();
    close(&json!(actual), &fixture["math"]["noise"], "math.noise");
    let actual: Vec<_> = [[0.0, 5.0], [0.25, 5.0], [0.5, 5.0], [1.75, 5.0], [-2.3, 5.0], [12.75, 9.0]]
        .into_iter()
        .map(|[x, seed]| json!({"x": x, "seed": seed, "value": terrain(x, seed as i32)}))
        .collect();
    close(&json!(actual), &fixture["math"]["terrain"], "math.terrain");
}

#[test]
fn tune_font_matches_upstream_fixture() {
    let fixture = fixture();
    let tiny_bytes = [70, 80, 88, 49, 2, 0, 0, 0, 1, 0, 0, 0, 65, 0, 0, 0, 3, 0, 160, 0, 96];
    let tall_bytes = [70, 80, 88, 49, 14, 11, 0, 0, 0, 0, 0, 0];
    let tiny = PixelFont::new(&tiny_bytes).unwrap();
    let tall = PixelFont::new(&tall_bytes).unwrap();
    let shipped = PixelFont::new(include_bytes!("../src/styles/tune/fonts/fusion-pixel-10px.fpx")).unwrap();
    assert_eq!(tiny.height, fixture["font"]["tinyHeight"]);
    assert_eq!(tall.height, fixture["font"]["tallHeight"]);
    assert_eq!(shipped.height, fixture["font"]["shippedHeight"]);
    let glyph_list = |font: &PixelFont, chars: &str| {
        chars
            .chars()
            .map(|ch| {
                let glyph = font.glyph(ch);
                json!({
                    "char": ch.to_string(),
                    "width": glyph.width,
                    "pixels": glyph.pixels.iter().map(|(x,y,code)| json!([x,y,code])).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>()
    };
    close(&json!(glyph_list(&tiny, "A")), &fixture["font"]["tinyA"], "font.tinyA");
    close(&json!(glyph_list(&tall, "a\u{200b}b\u{fe0f} ")), &fixture["font"]["tallGlyphs"], "font.tallGlyphs");
    close(
        &json!(glyph_list(&shipped, "Aé你好調あア한ГΩ，「 ")),
        &fixture["font"]["shippedGlyphs"],
        "font.shippedGlyphs",
    );
}

#[test]
fn tune_stage_matches_upstream_fixture() {
    let fixture = fixture();
    let acts: Vec<_> = (0..4)
        .flat_map(|scene| {
            [0.0, 4.2, 13.7, 30.5, 61.25].into_iter().map(move |walk| {
                let actor = act_at(scene, walk);
                json!({"scene": scene, "walk": walk, "act": actor.act, "left": number_or_infinity(actor.left)})
            })
        })
        .collect::<Vec<_>>();
    close(&json!(acts), &fixture["stage"]["acts"], "stage.acts");
    let stages: Vec<_> = (0..4)
        .flat_map(|scene| {
            [0.0, 1.0 / 30.0, 4.2, 13.7, 30.5].into_iter().map(move |t| {
                json!({"scene": scene, "t": t, "value": stage_json(&stage(&Grid::new(120, 90), scene, t, None, None, None))})
            })
        })
        .collect::<Vec<_>>();
    close(&json!(stages), &fixture["stage"]["stages"], "stage.stages");
    let grid = Grid::new(120, 90);
    let hills: Vec<_> = [-20.0, 0.0, 3.0, 30.0, 119.0, 140.0]
        .into_iter()
        .map(|x| json!({"x": x, "value": hill_ground(&grid, x)}))
        .collect();
    close(&json!(hills), &fixture["grid"]["hillGround"], "grid.hillGround");
}

fn lyric_lines() -> Vec<Line> {
    let mut first = line("A  A", 1.0, 4.0);
    first.words = vec![
        Word { text: "A".into(), start: 1.0, end: 2.0, syllables: None },
        Word { text: "A".into(), start: 3.0, end: 4.0, syllables: None },
    ];
    vec![
        first,
        line("aaaa bbbb cccc dddd", 5.0, 13.0),
        line("星星星星，星星星星", 13.0, 17.0),
        line("a\u{200b}b\u{fe0f} love 愛你", 17.0, 23.0),
    ]
}

fn tall_font() -> PixelFont {
    PixelFont::new(&[70, 80, 88, 49, 14, 11, 0, 0, 0, 0, 0, 0]).unwrap()
}

#[test]
fn tune_lyrics_match_upstream_fixture() {
    let fixture = fixture();
    let font = tall_font();
    let song = prepare_lyrics(&lyric_lines(), &font);
    close(&json!(song.iter().map(prepared_json).collect::<Vec<_>>()), &fixture["lyrics"]["song"], "lyrics.song");
    close(
        &json!(wrap_line(&song[1], 100.0).iter().map(prepared_json).collect::<Vec<_>>()),
        &fixture["lyrics"]["wrapped"],
        "lyrics.wrapped",
    );
    let plan = plan_lyrics(&song, &Grid::new(120, 60), font.height, 0);
    let plan_json = json!({
        "items": plan.items.iter().map(banner_json).collect::<Vec<_>>(),
        "speed": plan.speed,
        "height": plan.height,
        "lanes": plan.lanes,
    });
    let expected_plan = json!({
        "items": fixture["lyrics"]["plan"]["items"],
        "speed": fixture["lyrics"]["plan"]["speed"],
        "height": fixture["lyrics"]["plan"]["height"],
        "lanes": fixture["lyrics"]["plan"]["lanes"],
    });
    close(&plan_json, &expected_plan, "lyrics.plan");
    let active_at = |now: f64| lyric_lines().iter().position(|line| line.start <= now && now < line.end).unwrap_or(usize::MAX);
    let layouts: Vec<_> = [0.0, 1.2, 2.0, 5.3, 8.75, 13.2, 17.4, 20.5]
        .into_iter()
        .map(|now| json!({"now": now, "layout": layout_lyrics(&plan, 120.0, now, active_at(now)).iter().map(layout_json).collect::<Vec<_>>()}))
        .collect();
    close(&json!(layouts), &fixture["lyrics"]["layouts"], "lyrics.layouts");
    let sung: Vec<_> = [0.0, 1.0, 2.0, 5.0, 6.0, 7.0]
        .into_iter()
        .map(|now| json!({"now": now, "value": sung_left(&plan.items[0], now, 120.0, plan.speed)}))
        .collect();
    close(&json!(sung), &fixture["lyrics"]["sungLeft"], "lyrics.sungLeft");
}


#[test]
fn tune_scenes_and_decorations_match_upstream_fixture() {
    let fixture = fixture();
    let characters = [
        Character::Original,
        Character::Chatgpt,
        Character::Claude,
        Character::Deepseek,
        Character::Gemini,
        Character::Folia,
        Character::Kimi,
        Character::Glm,
    ];
    for item in fixture["scenes"].as_array().unwrap() {
        let scene = item["scene"].as_u64().unwrap() as usize;
        let expected_scene = item["digest"].as_u64().unwrap() as u32;
        let mut grid = Grid::new(120, 90);
        draw_scene(&mut grid, scene, 4.2, None, None, None);
        assert_eq!(digest(&grid.data), expected_scene, "scene {scene}");
        for (character, expected) in characters.iter().zip(item["decorations"].as_array().unwrap()) {
            let mut decorated = Grid::new(120, 90);
            let stage = draw_scene(&mut decorated, scene, 4.2, None, None, None);
            decorate(&mut decorated, &stage, *character);
            assert_eq!(digest(&decorated.data), expected["digest"].as_u64().unwrap() as u32, "scene {scene} decoration {character:?}");
        }
    }
}

#[test]
fn tune_clear_lyrics_matches_upstream_fixture() {
    let fixture = fixture();
    let tiny = PixelFont::new(&[70, 80, 88, 49, 2, 0, 0, 0, 1, 0, 0, 0, 65, 0, 0, 0, 3, 0, 160, 0, 96]).unwrap();
    let mut grid = Grid::new(60, 20);
    grid.data.fill(9);
    let prepared = prepare_lyrics(&[line("AA", 0.0, 2.0)], &tiny).remove(0);
    let item = Banner { prepared, spawn: 0.0, y: 5, lane: 0, exit: 0.0 };
    clear_lyrics(&mut grid, &[LyricLayout { item, left: 10.5, lit: 0, light: 1.0 }], 1, 2);
    assert_eq!(digest(&grid.data), fixture["clearLyrics"]["digest"].as_u64().unwrap() as u32);
}

#[test]
fn tune_mood_matches_upstream_fixture() {
    let fixture = fixture();
    let lines = vec![line("sing it again", 10.0, 16.0), line("a verse", 17.0, 20.0), line("sing it again", 30.0, 36.0)];
    let cues = lyric_cues(&lines);
    close(
        &json!(cues.iter().map(|cue| json!({"start":cue.start,"end":cue.end,"hook":cue.hook})).collect::<Vec<_>>()),
        &fixture["mood"]["cues"],
        "mood.cues",
    );
    let beats: Vec<BeatMark> = (0..400)
        .map(|i| BeatMark { t: i as f64 * 0.5, kind: if i % 4 == 0 { BeatKind::Downbeat } else { BeatKind::Beat } })
        .collect();
    let mut mood = Mood::new();
    let frames: Vec<_> = (0..36 * 30)
        .map(|k| {
            let now = k as f64 / 30.0;
            let hearing = Hearing {
                now,
                dt: 1.0 / 30.0,
                power: if now < 20.0 { 90.0 } else { 200.0 },
                bass: if now < 20.0 { 90.0 } else { 200.0 },
                signal: true,
                beats: Some(&beats),
                heard: now,
                lift: 1.0,
                calm: false,
            };
            let frame = mood.step(hearing, &cues, "look");
            json!({"now":now,"pose":pose_json(&frame.pose),"beat":frame.beat,"hold":frame.hold,"kind":frame.kind.as_str()})
        })
        .collect();
    close(&json!(frames), &fixture["mood"]["frames"], "mood.frames");
}

fn input_at(_t: f64) -> PetInput<'static> {
    PetInput { dt: 1.0 / 30.0, act: "look", left: 1e9, standing: true, busy: false, calm: false, still: false, character: "claude", line: None }
}

#[test]
fn tune_pet_matches_upstream_fixture() {
    let fixture = fixture();
    let texts = [
        "窗外下着雨", "風が吹く", "Walking in the RAIN", "chúng ta tạm biệt nhau", "Kucing di jendela", "dưới ánh trăng",
        "a lovely day", "sao anh không đến", "跟你说goodbye", "一起dance吧", "the moon and the stars", "我爱你 下雨天",
        "那些时光", "时光里有光", "những vì sao",
    ];
    let keyword_json: Vec<_> = texts
        .iter()
        .map(|text| {
            json!({
                "text": text,
                "first": keyword_in(text).map(|(trick,word)| json!({"trick":trick.as_str(),"word":word})),
                "all": keywords_in(text).iter().map(|(trick,word)| json!({"trick":trick.as_str(),"word":word})).collect::<Vec<_>>(),
            })
        })
        .collect();
    close(&json!(keyword_json), &fixture["pet"]["keywords"], "pet.keywords");
    let weights: Vec<_> = TRICK_IDS
        .iter()
        .map(|id| json!({"id":id.as_str(),"claude":weight_of(*id,"claude"),"gemini":weight_of(*id,"gemini"),"cooldown":cooldown_of(*id,"claude")}))
        .collect();
    close(&json!(weights), &fixture["pet"]["weights"], "pet.weights");
    let mut pet = Pet::new(7);
    let idle: Vec<_> = (0..180 * 30)
        .map(|k| {
            let t = k as f64 / 30.0;
            json!({"t":t,"doing":doing_json(pet.step(input_at(t)))})
        })
        .collect();
    close(&json!(idle), &fixture["pet"]["idleFrames"], "pet.idleFrames");
    let mut rain = Pet::new(7);
    let rain_frames: Vec<_> = (0..90 * 30)
        .map(|k| {
            let t = k as f64 / 30.0;
            let mut input = input_at(t);
            let line_holder;
            if t % 10.0 < 6.0 {
                line_holder = Some(((t / 10.0).floor() as usize, "rain falls"));
                input.line = line_holder;
            }
            json!({"t":t,"doing":doing_json(rain.step(input))})
        })
        .collect();
    close(&json!(rain_frames), &fixture["pet"]["rainFrames"], "pet.rainFrames");
}

#[test]
fn tune_tricks_match_upstream_fixture() {
    let fixture = fixture();
    let sweep: Vec<_> = TRICK_IDS
        .iter()
        .map(|id| {
            [0.0, 0.15, 0.3, 1.0, 2.0, 3.8, 4.0]
                .into_iter()
                .map(|age| {
                    let doing = folia_visualizer::styles::tune::pet::Doing { id: *id, age, clock: age, length: 4.0, keyword: false, variant: 0.5 };
                    json!({"id":id.as_str(),"age":age,"pose":pose_json(&perform(folia_visualizer::styles::tune::mood::REST,Some(doing),true))})
                })
                .collect::<Vec<_>>()
        })
        .collect();
    close(&json!(sweep), &fixture["tricks"]["sweep"], "tricks.sweep");
}
