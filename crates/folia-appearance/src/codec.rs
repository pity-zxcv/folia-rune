use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Map, Value, json};
use thiserror::Error;

use crate::helpers::{
    normalize_card_position, normalize_lumiere_tuning, normalize_lyric_render_quality,
    normalize_random_visualizer_modes,
};
use crate::jsjson::stringify_js_json;

#[derive(Debug, Error)]
pub enum AppearanceCodecError {
    #[error("Invalid format")]
    InvalidFormat,
    #[error("Invalid visual settings configuration")]
    InvalidVisualSettings,
    #[error("invalid compressed shortcode")]
    InvalidCompressed,
    #[error("invalid JSON")]
    InvalidJson,
}

fn object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    object(value).and_then(|object| object.get(key))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0 && !number.is_nan()),
        Value::String(value) => !value.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn truthy_or(value: Option<&Value>, fallback: Value) -> Value {
    value.filter(|value| truthy(value)).cloned().unwrap_or(fallback)
}

fn defined_or(value: Option<&Value>, fallback: Value) -> Value {
    value.cloned().unwrap_or(fallback)
}

fn put(object: &mut Map<String, Value>, key: &str, value: Value) {
    object.insert(key.to_owned(), value);
}

fn put_if_present(object: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), value.clone());
    }
}

fn compress_mapped(input: &Value, mappings: &[(&str, &str)]) -> Value {
    let mut out = Map::new();
    if let Some(input) = object(input) {
        for (long, short) in mappings {
            if let Some(value) = input.get(*long) {
                out.insert((*short).to_owned(), value.clone());
            }
        }
    }
    Value::Object(out)
}

fn decompress_mapped(input: &Value, mappings: &[(&str, &str, Value)]) -> Value {
    let mut out = Map::new();
    for (long, short, fallback) in mappings {
        out.insert((*long).to_owned(), defined_or(get(input, short), fallback.clone()));
    }
    Value::Object(out)
}

pub fn compress_theme(theme: &Value) -> Value {
    compress_mapped(
        theme,
        &[
            ("name", "n"),
            ("backgroundColor", "bg"),
            ("primaryColor", "pc"),
            ("accentColor", "ac"),
            ("secondaryColor", "sc"),
            ("fontStyle", "tfs"),
            ("fontFamily", "tff"),
            ("animationIntensity", "ai"),
            ("wordColors", "wc"),
            ("lyricsIcons", "li"),
            ("provider", "pv"),
            ("description", "tds"),
        ],
    )
}

pub fn decompress_theme(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "name", truthy_or(get(code, "n"), json!("Imported Theme")));
    put(&mut out, "backgroundColor", truthy_or(get(code, "bg"), json!("#000000")));
    put(&mut out, "primaryColor", truthy_or(get(code, "pc"), json!("#ffffff")));
    put(&mut out, "accentColor", truthy_or(get(code, "ac"), json!("#ffffff")));
    put(&mut out, "secondaryColor", truthy_or(get(code, "sc"), json!("#888888")));
    put(&mut out, "fontStyle", truthy_or(get(code, "tfs"), json!("sans")));
    put_if_present(&mut out, "fontFamily", get(code, "tff"));
    put(&mut out, "animationIntensity", truthy_or(get(code, "ai"), json!("normal")));
    put(&mut out, "wordColors", truthy_or(get(code, "wc"), json!([])));
    put(&mut out, "lyricsIcons", truthy_or(get(code, "li"), json!([])));
    put_if_present(&mut out, "provider", get(code, "pv"));
    put(&mut out, "description", truthy_or(get(code, "tds"), json!("")));
    Value::Object(out)
}

fn compress_classic(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("enableWordRotation", "ewr"),
            ("breathingFloatMultiplier", "bfm"),
            ("useLegacyLayout", "ull"),
            ("wordSpacing", "cws"),
        ],
    )
}

fn decompress_classic(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "enableWordRotation", defined_or(get(code, "ewr"), json!(true)));
    put(&mut out, "breathingFloatMultiplier", defined_or(get(code, "bfm"), json!(1)));
    put_if_present(&mut out, "useLegacyLayout", get(code, "ull"));
    put_if_present(&mut out, "wordSpacing", get(code, "cws"));
    Value::Object(out)
}

fn compress_cadenza(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("fontScale", "cfs"),
            ("widthRatio", "wr"),
            ("motionAmount", "ma"),
            ("glowIntensity", "gi"),
            ("beamIntensity", "bi"),
        ],
    )
}

fn decompress_cadenza(code: &Value) -> Value {
    decompress_mapped(
        code,
        &[
            ("fontScale", "cfs", json!(1.12)),
            ("widthRatio", "wr", json!(0.72)),
            ("motionAmount", "ma", json!(1)),
            ("glowIntensity", "gi", json!(1)),
            ("beamIntensity", "bi", json!(0)),
        ],
    )
}

fn compress_partita(input: &Value) -> Value {
    compress_mapped(
        input,
        &[("showGuideLines", "sgl"), ("useSemanticLayout", "usl"), ("staggerMin", "smi"), ("staggerMax", "sma")],
    )
}

fn decompress_partita(code: &Value) -> Value {
    decompress_mapped(
        code,
        &[
            ("showGuideLines", "sgl", json!(true)),
            ("useSemanticLayout", "usl", json!(true)),
            ("staggerMin", "smi", json!(20)),
            ("staggerMax", "sma", json!(100)),
        ],
    )
}

fn compress_fume(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("hidePrintSymbols", "hps"),
            ("disableGeometricBackground", "dgb"),
            ("backgroundObjectOpacity", "boo"),
            ("textHoldRatio", "thr"),
            ("cameraTrackingMode", "ctm"),
            ("cameraSpeed", "csp"),
            ("glowIntensity", "gi"),
            ("heroScale", "hs"),
        ],
    )
}

fn decompress_fume(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "hidePrintSymbols", defined_or(get(code, "hps"), json!(false)));
    put(&mut out, "disableGeometricBackground", defined_or(get(code, "dgb"), json!(true)));
    put(&mut out, "backgroundObjectOpacity", defined_or(get(code, "boo"), json!(0.5)));
    put(&mut out, "textHoldRatio", defined_or(get(code, "thr"), json!(1)));
    put(&mut out, "cameraTrackingMode", truthy_or(get(code, "ctm"), json!("smooth")));
    put(&mut out, "cameraSpeed", defined_or(get(code, "csp"), json!(1)));
    put(&mut out, "glowIntensity", defined_or(get(code, "gi"), json!(1)));
    put(&mut out, "heroScale", defined_or(get(code, "hs"), json!(1)));
    Value::Object(out)
}

fn compress_claddagh(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("focusScaleRatio", "fsr"),
            ("radiusScale", "rs"),
            ("ellipseTiltDeg", "etd"),
            ("positionX", "cpx"),
            ("positionY", "cpy"),
            ("showTranslation", "cst"),
            ("translationScale", "cts"),
            ("translationLetterSpacingOffset", "ctl"),
        ],
    )
}

fn decompress_claddagh(code: &Value) -> Value {
    decompress_mapped(
        code,
        &[
            ("focusScaleRatio", "fsr", json!(0.65)),
            ("radiusScale", "rs", json!(1.0)),
            ("ellipseTiltDeg", "etd", json!(45)),
            ("positionX", "cpx", json!(0)),
            ("positionY", "cpy", json!(0)),
            ("showTranslation", "cst", json!(false)),
            ("translationScale", "cts", json!(1)),
            ("translationLetterSpacingOffset", "ctl", json!(0)),
        ],
    )
}

fn compress_cappella(input: &Value) -> Value {
    compress_mapped(input, &[("showEmoMessages", "sem"), ("emojiPackSource", "eps"), ("avatarSource", "as")])
}

fn decompress_cappella(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "showEmoMessages", defined_or(get(code, "sem"), json!(true)));
    put(&mut out, "emojiPackSource", truthy_or(get(code, "eps"), json!("builtin")));
    put(&mut out, "avatarSource", truthy_or(get(code, "as"), json!("cover")));
    Value::Object(out)
}

fn compress_tilt(input: &Value) -> Value {
    compress_mapped(input, &[("splitProbability", "sp"), ("tiltStyleProbability", "tsp"), ("colorScheme", "tcs")])
}

fn decompress_tilt(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "splitProbability", defined_or(get(code, "sp"), json!(0.75)));
    put(&mut out, "tiltStyleProbability", defined_or(get(code, "tsp"), json!(0.35)));
    put(&mut out, "colorScheme", truthy_or(get(code, "tcs"), json!("default")));
    Value::Object(out)
}

fn compress_diorama(input: &Value) -> Value {
    let mut out = Map::new();
    for (long, short) in [("cameraSpeed", "cs"), ("motionAmount", "ma"), ("audioReactivity", "ar")] {
        put_if_present(&mut out, short, get(input, long));
    }
    if let Some(geometry) = get(input, "geometryVisibility") {
        let mut nested = Map::new();
        for (long, short) in
            [("enabled", "e"), ("mode", "m"), ("strands", "s"), ("blobs", "b"), ("ribbons", "r"), ("rings", "o")]
        {
            put_if_present(&mut nested, short, get(geometry, long));
        }
        out.insert("gv".to_owned(), Value::Object(nested));
    }
    for (long, short) in [
        ("particleDensity", "pd"),
        ("particleScale", "psz"),
        ("particleGlowEnabled", "pge"),
        ("particleGlowIntensity", "pgi"),
        ("showParticles", "spa"),
        ("backgroundParticleCircumference", "bpc"),
        ("backgroundParticleRadial", "bpr"),
        ("glowEnabled", "ge"),
        ("glowIntensity", "gi"),
        ("soulEnabled", "se"),
        ("soulIntensity", "si"),
        ("soulActiveEnabled", "sae"),
        ("gradientEnabled", "gre"),
        ("gradientIntensity", "gri"),
        ("keywordColoringEnabled", "kce"),
    ] {
        put_if_present(&mut out, short, get(input, long));
    }
    Value::Object(out)
}

fn decompress_diorama(code: &Value) -> Value {
    let geometry = get(code, "gv").cloned().unwrap_or(Value::Null);
    let mut out = Map::new();
    for (long, short, fallback) in
        [("cameraSpeed", "cs", json!(1)), ("motionAmount", "ma", json!(1)), ("audioReactivity", "ar", json!(1))]
    {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    put(
        &mut out,
        "geometryVisibility",
        json!({
            "enabled": defined_or(get(&geometry, "e"), json!(true)),
            "mode": defined_or(get(&geometry, "m"), json!("clouds")),
            "strands": defined_or(get(&geometry, "s"), json!(true)),
            "blobs": defined_or(get(&geometry, "b"), json!(true)),
            "ribbons": defined_or(get(&geometry, "r"), json!(true)),
            "rings": defined_or(get(&geometry, "o"), json!(true)),
        }),
    );
    for (long, short, fallback) in [
        ("particleDensity", "pd", json!(576)),
        ("particleScale", "psz", json!(1)),
        ("particleGlowEnabled", "pge", json!(true)),
        ("particleGlowIntensity", "pgi", json!(0.65)),
        ("showParticles", "spa", json!(true)),
        ("backgroundParticleCircumference", "bpc", json!(28)),
        ("backgroundParticleRadial", "bpr", json!(2)),
        ("glowEnabled", "ge", json!(true)),
        ("glowIntensity", "gi", json!(1)),
        ("soulEnabled", "se", json!(true)),
        ("soulIntensity", "si", json!(1)),
        ("soulActiveEnabled", "sae", json!(false)),
        ("gradientEnabled", "gre", json!(false)),
        ("gradientIntensity", "gri", json!(1)),
        ("keywordColoringEnabled", "kce", json!(true)),
    ] {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    Value::Object(out)
}

fn compress_monet_background(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("backgroundSource", "mbs"),
            ("backgroundLayout", "mbl"),
            ("backgroundBlurPx", "mbb"),
            ("backgroundOverlayOpacity", "mbo"),
            ("backgroundGrayscale", "mbg"),
            ("backgroundSaturation", "mbsat"),
            ("backgroundWash", "mbw"),
            ("backgroundHalfPaneOffsetX", "mbh"),
            ("backgroundWashColorMode", "mbwcm"),
            ("backgroundWashCustomColor", "mbwcc"),
            ("backgroundDriftEnabled", "mbde"),
            ("backgroundDriftStrength", "mbds"),
            ("backgroundStreaksEnabled", "mbse"),
        ],
    )
}

fn decompress_monet_background(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "backgroundSource", truthy_or(get(code, "mbs"), json!("cover-derived")));
    put(&mut out, "backgroundLayout", truthy_or(get(code, "mbl"), json!("full-overlay")));
    for (long, short, fallback) in [
        ("backgroundBlurPx", "mbb", json!(6)),
        ("backgroundOverlayOpacity", "mbo", json!(0.74)),
        ("backgroundGrayscale", "mbg", json!(0)),
        ("backgroundSaturation", "mbsat", json!(1.05)),
        ("backgroundWash", "mbw", json!(0.34)),
        ("backgroundHalfPaneOffsetX", "mbh", json!(0)),
    ] {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    put(&mut out, "backgroundWashColorMode", truthy_or(get(code, "mbwcm"), json!("theme")));
    put(&mut out, "backgroundWashCustomColor", truthy_or(get(code, "mbwcc"), json!("#8fb7ff")));
    for (long, short, fallback) in [
        ("backgroundDriftEnabled", "mbde", json!(true)),
        ("backgroundDriftStrength", "mbds", json!(0.5)),
        ("backgroundStreaksEnabled", "mbse", json!(true)),
    ] {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    Value::Object(out)
}

fn compress_nomand_background(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("imageSource", "is"),
            ("effect", "e"),
            ("ditheringType", "dt"),
            ("size", "s"),
            ("colorSteps", "cs"),
            ("originalColors", "oc"),
            ("inverted", "i"),
            ("flutedGlassSize", "fgs"),
            ("flutedGlassDistortion", "fgd"),
            ("flutedGlassBlur", "fgb"),
            ("paperTextureContrast", "ptc"),
            ("paperTextureRoughness", "ptr"),
            ("paperTextureFiber", "ptf"),
            ("halftoneDotsSize", "hds"),
            ("halftoneDotsRadius", "hdr"),
            ("halftoneDotsContrast", "hdc"),
            ("halftoneDotsOriginalColors", "hdoc"),
            ("halftoneDotsInverted", "hdi"),
            ("lensDistortionSpread", "lds"),
            ("lensDistortionBulge", "ldb"),
            ("lensDistortionDispersion", "ldd"),
            ("asciiScale", "as"),
            ("asciiMotion", "am"),
            ("asciiOriginalColors", "aoc"),
            ("asciiInverted", "ai"),
            ("overlayEnabled", "oe"),
            ("overlayOpacity", "oo"),
        ],
    )
}

fn decompress_nomand_background(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "imageSource", truthy_or(get(code, "is"), json!("cover-derived")));
    put_if_present(&mut out, "effect", get(code, "e"));
    let dithering = get(code, "dt")
        .and_then(Value::as_str)
        .filter(|value| matches!(*value, "2x2" | "4x4" | "8x8"))
        .unwrap_or("8x8");
    put(&mut out, "ditheringType", json!(dithering));
    for (long, short, fallback) in [
        ("size", "s", json!(3)),
        ("colorSteps", "cs", json!(4)),
        ("originalColors", "oc", json!(false)),
        ("inverted", "i", json!(false)),
    ] {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    for (long, short) in [
        ("flutedGlassSize", "fgs"),
        ("flutedGlassDistortion", "fgd"),
        ("flutedGlassBlur", "fgb"),
        ("paperTextureContrast", "ptc"),
        ("paperTextureRoughness", "ptr"),
        ("paperTextureFiber", "ptf"),
        ("halftoneDotsSize", "hds"),
        ("halftoneDotsRadius", "hdr"),
        ("halftoneDotsContrast", "hdc"),
        ("halftoneDotsOriginalColors", "hdoc"),
        ("halftoneDotsInverted", "hdi"),
        ("lensDistortionSpread", "lds"),
        ("lensDistortionBulge", "ldb"),
        ("lensDistortionDispersion", "ldd"),
        ("asciiScale", "as"),
        ("asciiMotion", "am"),
        ("asciiOriginalColors", "aoc"),
        ("asciiInverted", "ai"),
    ] {
        put_if_present(&mut out, long, get(code, short));
    }
    put(&mut out, "overlayEnabled", defined_or(get(code, "oe"), json!(true)));
    put(&mut out, "overlayOpacity", defined_or(get(code, "oo"), json!(0.35)));
    Value::Object(out)
}

fn compress_latent_background(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("displayMode", "dm"),
            ("colorSource", "cs"),
            ("dynamicOnlyInPlayer", "dopv"),
            ("enhancedBeatResponse", "ebr"),
            ("ditheringSpeed", "ds"),
            ("ditheringAudioSpeed", "das"),
            ("ditheringSize", "dz"),
            ("ditheringOpacity", "dop"),
            ("meshSpeed", "ms"),
            ("meshAudioSpeed", "mas"),
            ("meshDistortion", "md"),
            ("meshSwirl", "mw"),
            ("overlayEnabled", "oe"),
            ("overlayOpacity", "oo"),
        ],
    )
}

fn decompress_latent_background(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "displayMode", truthy_or(get(code, "dm"), json!("both")));
    put(&mut out, "colorSource", truthy_or(get(code, "cs"), json!("cover-theme")));
    for (long, short, fallback) in [
        ("dynamicOnlyInPlayer", "dopv", json!(true)),
        ("enhancedBeatResponse", "ebr", json!(true)),
        ("ditheringSpeed", "ds", json!(0.1)),
        ("ditheringAudioSpeed", "das", json!(1.2)),
        ("ditheringSize", "dz", json!(2.5)),
        ("ditheringOpacity", "dop", json!(0.55)),
        ("meshSpeed", "ms", json!(0.3)),
        ("meshAudioSpeed", "mas", json!(2)),
        ("meshDistortion", "md", json!(0.8)),
        ("meshSwirl", "mw", json!(0.1)),
        ("overlayEnabled", "oe", json!(true)),
        ("overlayOpacity", "oo", json!(0.35)),
    ] {
        put(&mut out, long, defined_or(get(code, short), fallback));
    }
    Value::Object(out)
}

fn compress_sora_background(input: &Value) -> Value {
    compress_mapped(input, &[("blank", "bl")])
}

fn decompress_sora_background(code: &Value) -> Value {
    json!({ "blank": defined_or(get(code, "bl"), json!(false)) })
}

fn compress_monet(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("keywordColoringEnabled", "kce"),
            ("showDescription", "msd"),
            ("showAudioVisualization", "mav"),
            ("audioStyle", "mas"),
            ("fontScale", "mfs"),
            ("portraitSource", "mps"),
            ("portraitOffsetX", "pox"),
            ("portraitStyle", "mpy"),
            ("showPortraitDragHanger", "mpdh"),
            ("mirrorLayout", "mmir"),
            ("customDescription", "mcd"),
            ("descriptionVisibility", "mdv"),
            ("portraitHangerVisibility", "mhv"),
        ],
    )
}

fn decompress_monet(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "keywordColoringEnabled", defined_or(get(code, "kce"), json!(true)));
    put(&mut out, "showDescription", defined_or(get(code, "msd"), json!(true)));
    put(&mut out, "showAudioVisualization", defined_or(get(code, "mav"), json!(true)));
    put(&mut out, "audioStyle", truthy_or(get(code, "mas"), json!("bar")));
    put(&mut out, "fontScale", defined_or(get(code, "mfs"), json!(1.2)));
    put(&mut out, "portraitSource", truthy_or(get(code, "mps"), json!("cover")));
    put(&mut out, "portraitOffsetX", defined_or(get(code, "pox"), json!(0)));
    put(&mut out, "portraitStyle", truthy_or(get(code, "mpy"), json!("square")));
    put(&mut out, "showPortraitDragHanger", defined_or(get(code, "mpdh"), json!(true)));
    put(&mut out, "mirrorLayout", defined_or(get(code, "mmir"), json!(false)));
    put(&mut out, "customDescription", defined_or(get(code, "mcd"), json!("")));
    put_if_present(&mut out, "descriptionVisibility", get(code, "mdv"));
    put_if_present(&mut out, "portraitHangerVisibility", get(code, "mhv"));
    Value::Object(out)
}

fn compress_pendolo(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("showGearDecor", "sgd"),
            ("showCenterGradient", "scg"),
            ("showCoverOnWatchFace", "sco"),
            ("enableLineGlow", "elg"),
        ],
    )
}

fn decompress_pendolo(code: &Value) -> Value {
    let mut out = Map::new();
    put(&mut out, "showGearDecor", truthy_or(get(code, "sgd"), json!("subtle")));
    put(&mut out, "showCenterGradient", defined_or(get(code, "scg"), json!(true)));
    put(&mut out, "showCoverOnWatchFace", defined_or(get(code, "sco"), json!(false)));
    put(&mut out, "enableLineGlow", defined_or(get(code, "elg"), json!(false)));
    Value::Object(out)
}

fn compress_sonnet(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("cameraIntensity", "ci"),
            ("typographyMotion", "tm"),
            ("mgDensity", "md"),
            ("showOnlyText", "sot"),
            ("showGuide", "sg"),
            ("showBackgroundMg", "sbm"),
            ("showFixedGeo", "sfg"),
            ("showGiantDecorativeText", "sgdt"),
            ("showBackgroundDecor", "sbd"),
            ("enableTransitions", "et"),
            ("outerFrameMode", "ofm"),
            ("textureResolution", "tr"),
            ("postProcessEnabled", "ppe"),
            ("postProcessGrain", "ppg"),
            ("postProcessContrast", "ppc"),
            ("postProcessRgbShift", "ppr"),
            ("postProcessHalftone", "pph"),
            ("postProcessVignette", "ppv"),
            ("postProcessLensDistortion", "ppld"),
            ("postProcessLensDispersion", "pplx"),
        ],
    )
}

fn decompress_sonnet(code: &Value) -> Value {
    decompress_mapped(
        code,
        &[
            ("cameraIntensity", "ci", json!(1)),
            ("typographyMotion", "tm", json!(1)),
            ("mgDensity", "md", json!(1)),
            ("showOnlyText", "sot", json!(false)),
            ("showGuide", "sg", json!(true)),
            ("showBackgroundMg", "sbm", json!(true)),
            ("showFixedGeo", "sfg", json!(true)),
            ("showGiantDecorativeText", "sgdt", json!(true)),
            ("showBackgroundDecor", "sbd", json!(true)),
            ("enableTransitions", "et", json!(true)),
            ("outerFrameMode", "ofm", json!("full")),
            ("textureResolution", "tr", json!(1.5)),
            ("postProcessEnabled", "ppe", json!(false)),
            ("postProcessGrain", "ppg", json!(0.2)),
            ("postProcessContrast", "ppc", json!(0)),
            ("postProcessRgbShift", "ppr", json!(0)),
            ("postProcessHalftone", "pph", json!(0)),
            ("postProcessVignette", "ppv", json!(0.85)),
            ("postProcessLensDistortion", "ppld", json!(0.3)),
            ("postProcessLensDispersion", "pplx", json!(0.6)),
        ],
    )
}

fn compress_smart_beat(input: &Value) -> Value {
    let mut out = Map::new();
    put_if_present(&mut out, "md", get(input, "mode"));
    let enabled = get(input, "enabled")
        .cloned()
        .unwrap_or_else(|| json!(get(input, "mode").and_then(Value::as_str) == Some("on")));
    out.insert("on".to_owned(), enabled);
    let mut effects = Map::new();
    if let Some(input_effects) = get(input, "effects").and_then(Value::as_object) {
        for (id, effect) in input_effects {
            let on = truthy_or(get(effect, "on"), json!(false));
            let on_number = if truthy(&on) { json!(1) } else { json!(0) };
            let strength = get(effect, "strength").cloned().unwrap_or(Value::Null);
            let encoded = if let Some(parts) = get(effect, "parts") {
                json!([on_number, strength, parts])
            } else {
                json!([on_number, strength])
            };
            effects.insert(id.clone(), encoded);
        }
    }
    out.insert("ef".to_owned(), Value::Object(effects));
    Value::Object(out)
}

fn decompress_smart_beat(code: &Value) -> Value {
    let mut out = Map::new();
    put_if_present(&mut out, "mode", get(code, "md"));
    put(&mut out, "enabled", defined_or(get(code, "on"), json!(false)));
    if let Some(encoded_effects) = get(code, "ef").and_then(Value::as_object) {
        let mut effects = Map::new();
        for (id, encoded) in encoded_effects {
            let decoded = if let Some(parts) = encoded.as_array() {
                let on = parts.first().and_then(Value::as_f64) == Some(1.0);
                let strength = parts.get(1).cloned().unwrap_or(Value::Null);
                let mut effect = Map::new();
                effect.insert("on".to_owned(), json!(on));
                effect.insert("strength".to_owned(), strength);
                if let Some(part_strengths) = parts.get(2).filter(|value| value.is_object()) {
                    effect.insert("parts".to_owned(), part_strengths.clone());
                }
                Value::Object(effect)
            } else {
                encoded.clone()
            };
            effects.insert(id.clone(), decoded);
        }
        out.insert("effects".to_owned(), Value::Object(effects));
    }
    put_if_present(&mut out, "beatIntensity", get(code, "bi"));
    put_if_present(&mut out, "downbeatIntensity", get(code, "dbi"));
    Value::Object(out)
}

fn compress_tempera(input: &Value) -> Value {
    compress_mapped(
        input,
        &[
            ("cameraIntensity", "ci"),
            ("glyphMotion", "gm"),
            ("wholeLineLyrics", "wll"),
            ("glyphSettleStretch", "gss"),
            ("depthOfField", "dof"),
            ("depthPan", "dpn"),
            ("glyphDepth", "gd"),
            ("colorMode", "cm"),
            ("showBlocks", "sb"),
            ("showDecor", "sd"),
            ("showCornerMarks", "scm"),
            ("textInversion", "ti"),
            ("layerImages", "li"),
            ("layerImageDepth", "lid"),
            ("layerImageFrequency", "lif"),
            ("enableTransitions", "et"),
            ("textureResolution", "tr"),
            ("postProcessEnabled", "ppe"),
            ("postProcessTextureCompression", "pptc"),
            ("postProcessGrain", "ppg"),
            ("postProcessContrast", "ppc"),
            ("postProcessRgbShift", "ppr"),
            ("postProcessVignette", "ppv"),
            ("postProcessLensDistortion", "ppld"),
        ],
    )
}

fn decompress_tempera(code: &Value) -> Value {
    decompress_mapped(
        code,
        &[
            ("cameraIntensity", "ci", json!(1)),
            ("glyphMotion", "gm", json!(1)),
            ("wholeLineLyrics", "wll", json!(false)),
            ("glyphSettleStretch", "gss", json!(0.5)),
            ("depthOfField", "dof", json!(1)),
            ("depthPan", "dpn", json!(1)),
            ("glyphDepth", "gd", json!(1)),
            ("colorMode", "cm", json!("duo")),
            ("showBlocks", "sb", json!(true)),
            ("showDecor", "sd", json!(true)),
            ("showCornerMarks", "scm", json!(true)),
            ("textInversion", "ti", json!(true)),
            ("layerImages", "li", json!([])),
            ("layerImageDepth", "lid", json!("back")),
            ("layerImageFrequency", "lif", json!(0.6)),
            ("enableTransitions", "et", json!(true)),
            ("textureResolution", "tr", json!(1.5)),
            ("postProcessEnabled", "ppe", json!(true)),
            ("postProcessTextureCompression", "pptc", json!(false)),
            ("postProcessGrain", "ppg", json!(0.2)),
            ("postProcessContrast", "ppc", json!(0)),
            ("postProcessRgbShift", "ppr", json!(0)),
            ("postProcessVignette", "ppv", json!(0.85)),
            ("postProcessLensDistortion", "ppld", json!(0.3)),
        ],
    )
}

const LUMIERE_KEYS: [(&str, &str); 23] = [
    ("lightIntensity", "li"),
    ("audioResponse", "ar"),
    ("fogDensity", "fd"),
    ("darkField", "df"),
    ("moteAmount", "ma"),
    ("bloom", "bl"),
    ("textBloom", "tb"),
    ("unlitOpacity", "uo"),
    ("windowNeighbors", "wn"),
    ("decay", "dc"),
    ("echo", "ec"),
    ("fogOctaves", "fo"),
    ("lineArt", "la"),
    ("frontBokeh", "fb"),
    ("trails", "tr"),
    ("hideTrails", "ht"),
    ("seamlessTransitions", "st"),
    ("overlayFrame", "of"),
    ("textOnly", "txo"),
    ("keywordColors", "kc"),
    ("themeIcons", "thi"),
    ("themeColorMix", "tcm"),
    ("renderQuality", "rq"),
];

fn compress_lumiere(input: &Value) -> Value {
    compress_mapped(input, &LUMIERE_KEYS)
}

fn decompress_lumiere(code: &Value) -> Value {
    let mut long_form = Map::new();
    for (long, short) in LUMIERE_KEYS {
        if let Some(value) = get(code, short) {
            long_form.insert(long.to_owned(), value.clone());
        }
    }
    normalize_lumiere_tuning(&Value::Object(long_form))
}

fn present(value: Option<&Value>) -> bool {
    value.is_some()
}

fn truthy_present(value: Option<&Value>) -> bool {
    value.is_some_and(truthy)
}

fn put_transformed(
    out: &mut Map<String, Value>,
    input: &Value,
    long: &str,
    short: &str,
    truthy_gate: bool,
    transform: fn(&Value) -> Value,
) {
    let value = get(input, long);
    if if truthy_gate { truthy_present(value) } else { present(value) } {
        out.insert(short.to_owned(), transform(value.unwrap_or(&Value::Null)));
    }
}

fn identity(value: &Value) -> Value {
    value.clone()
}

fn normalized_modes(value: &Value) -> Value {
    Value::Array(normalize_random_visualizer_modes(value).into_iter().map(Value::String).collect())
}

fn normalized_card_value(value: &Value) -> Value {
    normalize_card_position(value).map_or(Value::Null, |position| json!({ "x": position.x, "y": position.y }))
}

pub fn compress_config(config: &Value) -> String {
    let mut minified = Map::new();
    if let Some(theme) = get(config, "theme").filter(|value| truthy(value)) {
        let mut compressed_theme = Map::new();
        compressed_theme.insert("l".to_owned(), compress_theme(get(theme, "light").unwrap_or(&Value::Null)));
        compressed_theme.insert("d".to_owned(), compress_theme(get(theme, "dark").unwrap_or(&Value::Null)));
        minified.insert("t".to_owned(), Value::Object(compressed_theme));
    }

    put_transformed(&mut minified, config, "visualizerMode", "vm", true, identity);
    put_transformed(&mut minified, config, "randomVisualizerModePerSong", "rvms", false, identity);
    put_transformed(&mut minified, config, "randomVisualizerModes", "rvm", false, normalized_modes);
    put_transformed(&mut minified, config, "visualizerBackgroundMode", "vbm", true, identity);
    for (long, short) in [
        ("backgroundOpacity", "bo"),
        ("useCoverColorBg", "ccb"),
        ("disableVisualizerGeometricBackground", "dvgb"),
        ("disableVisualizerVignette", "dvv"),
        ("staticMode", "stm"),
        ("visualizerOpacity", "vo"),
        ("lyricRenderQuality", "lrq"),
        ("hidePlayerTranslationSubtitle", "hpts"),
        ("showSubtitleTranslation", "sst"),
        ("subtitleContentMode", "scm"),
        ("subtitleOverlayLayout", "sovl"),
        ("subtitleOverlayBackground", "sob"),
        ("subtitleUpcomingLyricsBlur", "sulb"),
        ("subtitleOverlayOpacity", "soo"),
        ("showHarmonySubtitle", "shs"),
        ("harmonySubtitleBackground", "hsb"),
    ] {
        put_transformed(&mut minified, config, long, short, false, identity);
    }
    put_transformed(&mut minified, config, "lyricsFontStyle", "lfs", true, identity);
    for (long, short) in [("lyricsFontScale", "lfn"), ("lyricsFontWeight", "lfw")] {
        put_transformed(&mut minified, config, long, short, false, identity);
    }
    if get(config, "lyricsFontFallbackFamilies").and_then(Value::as_array).is_some_and(|items| !items.is_empty()) {
        minified.insert("lff".to_owned(), get(config, "lyricsFontFallbackFamilies").cloned().unwrap_or(Value::Null));
    }
    put_transformed(&mut minified, config, "lyricsCustomFontFamily", "lcf", true, identity);
    for (long, short) in [("subtitleFontInheritsLyrics", "sfi"), ("subtitleFontScale", "sfsz")] {
        put_transformed(&mut minified, config, long, short, false, identity);
    }
    put_transformed(&mut minified, config, "subtitleFontStyle", "sfs", true, identity);
    put_transformed(&mut minified, config, "subtitleFontWeight", "sfw", false, identity);
    put_transformed(&mut minified, config, "subtitleFontFamily", "sff", true, identity);
    if get(config, "subtitleFontFallbackFamilies").and_then(Value::as_array).is_some_and(|items| !items.is_empty()) {
        minified.insert("sfff".to_owned(), get(config, "subtitleFontFallbackFamilies").cloned().unwrap_or(Value::Null));
    }

    put_transformed(&mut minified, config, "visualizerTunings", "vt", true, identity);
    put_transformed(&mut minified, config, "classicTuning", "ct", true, compress_classic);
    put_transformed(&mut minified, config, "cadenzaTuning", "cat", true, compress_cadenza);
    put_transformed(&mut minified, config, "partitaTuning", "pt", true, compress_partita);
    put_transformed(&mut minified, config, "fumeTuning", "ft", true, compress_fume);
    put_transformed(&mut minified, config, "claddaghTuning", "clt", true, compress_claddagh);
    put_transformed(&mut minified, config, "cappellaTuning", "cpt", true, compress_cappella);
    put_transformed(&mut minified, config, "tiltTuning", "tt", true, compress_tilt);
    put_transformed(&mut minified, config, "dioramaTuning", "dot", true, compress_diorama);
    put_transformed(&mut minified, config, "monetBackgroundTuning", "mbt", true, compress_monet_background);
    put_transformed(&mut minified, config, "nomandBackgroundTuning", "nbt", true, compress_nomand_background);
    put_transformed(&mut minified, config, "latentBackgroundTuning", "lbt", true, compress_latent_background);
    put_transformed(&mut minified, config, "soraBackgroundTuning", "sbt", true, compress_sora_background);
    put_transformed(&mut minified, config, "monetTuning", "mt", true, compress_monet);
    put_transformed(&mut minified, config, "pendoloTuning", "pdt", true, compress_pendolo);
    put_transformed(&mut minified, config, "sonnetTuning", "snt", true, compress_sonnet);
    put_transformed(&mut minified, config, "smartBeat", "smb", true, compress_smart_beat);
    put_transformed(&mut minified, config, "temperaTuning", "tmp", true, compress_tempera);
    put_transformed(&mut minified, config, "lumiereTuning", "lmt", true, compress_lumiere);
    put_transformed(&mut minified, config, "foliumParams", "fp", true, identity);
    put_transformed(&mut minified, config, "urlBackgroundList", "ubl", true, identity);
    put_transformed(&mut minified, config, "urlBackgroundSelectedId", "ubid", true, identity);
    for (long, short) in [
        ("songThemeAutoSwitchEnabled", "stas"),
        ("songThemeAutoGenerateEnabled", "stag"),
        ("themeGenerationSource", "tgs"),
        ("followSystemTheme", "fst"),
        ("stageTrackPillMode", "stp"),
        ("stageTrackPillTimeoutSec", "stpt"),
        ("stageTrackPillOnHome", "stph"),
        ("stageTrackPillInObs", "stpo"),
    ] {
        put_transformed(&mut minified, config, long, short, false, identity);
    }
    put_transformed(&mut minified, config, "stageTrackPillPosition", "stpp", false, normalized_card_value);
    for (long, short) in [
        ("libraryWallStackEdges", "lwse"),
        ("libraryWallSeamClear", "lwsc"),
        ("libraryWallSeamStyle", "lwss"),
        ("libraryWallBackdropLyrics", "lwbl"),
        ("libraryWallBackdropBlur", "lwbb"),
        ("libraryWallSeamDirection", "lwsd"),
        ("latticeBadgeCurrentOnly", "lbco"),
        ("playerHeaderBlur", "phb"),
        ("scratchpadHandleStyle", "sphs"),
    ] {
        put_transformed(&mut minified, config, long, short, false, identity);
    }

    let json = stringify_js_json(&Value::Object(minified));
    format!("folia-theme://{}", BASE64.encode(json.as_bytes()))
}

const MINIFIED_KEYS: &[&str] = &[
    "t", "vm", "rvms", "rvm", "ccb", "dvgb", "dvv", "stm", "soo", "ct", "cat", "dot", "nbt", "lbt", "hpts", "sst",
    "sob", "shs", "hsb", "lfw", "sfw", "lff", "sfi", "pdt", "snt", "smb", "fst", "stp", "stpt", "stph", "stpp", "stpo",
    "lwse", "lwsc", "lwss", "lwbl", "lwbb", "lwsd", "lbco", "phb", "sphs",
];

fn is_minified(parsed: &Value, compressed: bool) -> bool {
    compressed || MINIFIED_KEYS.iter().any(|key| get(parsed, key).is_some())
}

fn decode_compressed(input: &str) -> Result<Value, AppearanceCodecError> {
    let encoded = input.strip_prefix("folia-theme://").ok_or(AppearanceCodecError::InvalidCompressed)?;
    let bytes = BASE64.decode(encoded.as_bytes()).map_err(|_| AppearanceCodecError::InvalidCompressed)?;
    let json = String::from_utf8_lossy(&bytes);
    serde_json::from_str(&json).map_err(|_| AppearanceCodecError::InvalidJson)
}

fn put_decoded(
    out: &mut Map<String, Value>,
    parsed: &Value,
    short: &str,
    long: &str,
    truthy_gate: bool,
    transform: fn(&Value) -> Value,
) {
    let value = get(parsed, short);
    if if truthy_gate { truthy_present(value) } else { present(value) } {
        out.insert(long.to_owned(), transform(value.unwrap_or(&Value::Null)));
    }
}

fn decompress_minified(parsed: &Value) -> Value {
    let mut out = Map::new();
    if let Some(theme) = get(parsed, "t").filter(|value| truthy(value)) {
        out.insert(
            "theme".to_owned(),
            json!({
                "light": decompress_theme(get(theme, "l").unwrap_or(&Value::Null)),
                "dark": decompress_theme(get(theme, "d").unwrap_or(&Value::Null)),
            }),
        );
    }
    put_decoded(&mut out, parsed, "vm", "visualizerMode", true, identity);
    put_decoded(&mut out, parsed, "rvms", "randomVisualizerModePerSong", false, identity);
    put_decoded(&mut out, parsed, "rvm", "randomVisualizerModes", false, normalized_modes);
    put_decoded(&mut out, parsed, "vbm", "visualizerBackgroundMode", true, identity);
    for (short, long) in [
        ("bo", "backgroundOpacity"),
        ("ccb", "useCoverColorBg"),
        ("dvgb", "disableVisualizerGeometricBackground"),
        ("dvv", "disableVisualizerVignette"),
        ("stm", "staticMode"),
        ("vo", "visualizerOpacity"),
    ] {
        put_decoded(&mut out, parsed, short, long, false, identity);
    }
    put_decoded(&mut out, parsed, "lrq", "lyricRenderQuality", false, |value| normalize_lyric_render_quality(value));
    for (short, long) in [
        ("hpts", "hidePlayerTranslationSubtitle"),
        ("sst", "showSubtitleTranslation"),
        ("scm", "subtitleContentMode"),
        ("sovl", "subtitleOverlayLayout"),
        ("sob", "subtitleOverlayBackground"),
        ("sulb", "subtitleUpcomingLyricsBlur"),
        ("soo", "subtitleOverlayOpacity"),
        ("shs", "showHarmonySubtitle"),
        ("hsb", "harmonySubtitleBackground"),
    ] {
        put_decoded(&mut out, parsed, short, long, false, identity);
    }
    put_decoded(&mut out, parsed, "lfs", "lyricsFontStyle", true, identity);
    for (short, long) in [("lfn", "lyricsFontScale"), ("lfw", "lyricsFontWeight")] {
        put_decoded(&mut out, parsed, short, long, false, identity);
    }
    put_decoded(&mut out, parsed, "lff", "lyricsFontFallbackFamilies", true, identity);
    put_decoded(&mut out, parsed, "lcf", "lyricsCustomFontFamily", true, identity);
    put_decoded(&mut out, parsed, "sfi", "subtitleFontInheritsLyrics", false, identity);
    put_decoded(&mut out, parsed, "sfsz", "subtitleFontScale", false, identity);
    put_decoded(&mut out, parsed, "sfs", "subtitleFontStyle", true, identity);
    put_decoded(&mut out, parsed, "sfw", "subtitleFontWeight", false, identity);
    put_decoded(&mut out, parsed, "sff", "subtitleFontFamily", true, identity);
    put_decoded(&mut out, parsed, "sfff", "subtitleFontFallbackFamilies", true, identity);

    put_decoded(&mut out, parsed, "ct", "classicTuning", true, decompress_classic);
    put_decoded(&mut out, parsed, "vt", "visualizerTunings", true, identity);
    put_decoded(&mut out, parsed, "cat", "cadenzaTuning", true, decompress_cadenza);
    put_decoded(&mut out, parsed, "pt", "partitaTuning", true, decompress_partita);
    put_decoded(&mut out, parsed, "ft", "fumeTuning", true, decompress_fume);
    put_decoded(&mut out, parsed, "clt", "claddaghTuning", true, decompress_claddagh);
    put_decoded(&mut out, parsed, "cpt", "cappellaTuning", true, decompress_cappella);
    put_decoded(&mut out, parsed, "tt", "tiltTuning", true, decompress_tilt);
    put_decoded(&mut out, parsed, "dot", "dioramaTuning", true, decompress_diorama);
    put_decoded(&mut out, parsed, "mbt", "monetBackgroundTuning", true, decompress_monet_background);
    put_decoded(&mut out, parsed, "nbt", "nomandBackgroundTuning", true, decompress_nomand_background);
    put_decoded(&mut out, parsed, "lbt", "latentBackgroundTuning", true, decompress_latent_background);
    put_decoded(&mut out, parsed, "sbt", "soraBackgroundTuning", true, decompress_sora_background);
    put_decoded(&mut out, parsed, "mt", "monetTuning", true, decompress_monet);
    put_decoded(&mut out, parsed, "pdt", "pendoloTuning", true, decompress_pendolo);
    put_decoded(&mut out, parsed, "snt", "sonnetTuning", true, decompress_sonnet);
    put_decoded(&mut out, parsed, "smb", "smartBeat", true, decompress_smart_beat);
    put_decoded(&mut out, parsed, "tmp", "temperaTuning", true, decompress_tempera);
    put_decoded(&mut out, parsed, "lmt", "lumiereTuning", true, decompress_lumiere);
    put_decoded(&mut out, parsed, "fp", "foliumParams", true, identity);
    put_decoded(&mut out, parsed, "ubl", "urlBackgroundList", true, identity);
    put_decoded(&mut out, parsed, "ubid", "urlBackgroundSelectedId", true, identity);
    for (short, long) in [
        ("stas", "songThemeAutoSwitchEnabled"),
        ("stag", "songThemeAutoGenerateEnabled"),
        ("tgs", "themeGenerationSource"),
        ("fst", "followSystemTheme"),
        ("stp", "stageTrackPillMode"),
        ("stpt", "stageTrackPillTimeoutSec"),
        ("stph", "stageTrackPillOnHome"),
        ("stpo", "stageTrackPillInObs"),
    ] {
        put_decoded(&mut out, parsed, short, long, false, identity);
    }
    put_decoded(&mut out, parsed, "stpp", "stageTrackPillPosition", false, normalized_card_value);
    for (short, long) in [
        ("lwse", "libraryWallStackEdges"),
        ("lwsc", "libraryWallSeamClear"),
        ("lwss", "libraryWallSeamStyle"),
        ("lwbl", "libraryWallBackdropLyrics"),
        ("lwbb", "libraryWallBackdropBlur"),
        ("lwsd", "libraryWallSeamDirection"),
        ("lbco", "latticeBadgeCurrentOnly"),
        ("phb", "playerHeaderBlur"),
        ("sphs", "scratchpadHandleStyle"),
    ] {
        put_decoded(&mut out, parsed, short, long, false, identity);
    }
    Value::Object(out)
}

const VALID_LONG_KEYS: &[&str] = &[
    "theme",
    "visualizerMode",
    "randomVisualizerModePerSong",
    "randomVisualizerModes",
    "visualizerBackgroundMode",
    "backgroundOpacity",
    "useCoverColorBg",
    "disableVisualizerGeometricBackground",
    "disableVisualizerVignette",
    "staticMode",
    "visualizerOpacity",
    "lyricRenderQuality",
    "hidePlayerTranslationSubtitle",
    "showSubtitleTranslation",
    "subtitleContentMode",
    "subtitleOverlayLayout",
    "subtitleOverlayBackground",
    "subtitleUpcomingLyricsBlur",
    "subtitleOverlayOpacity",
    "showHarmonySubtitle",
    "harmonySubtitleBackground",
    "lyricsFontStyle",
    "lyricsFontScale",
    "lyricsFontWeight",
    "lyricsFontFallbackFamilies",
    "subtitleFontInheritsLyrics",
    "subtitleFontScale",
    "subtitleFontStyle",
    "subtitleFontWeight",
    "subtitleFontFamily",
    "subtitleFontFallbackFamilies",
    "visualizerTunings",
    "classicTuning",
    "cadenzaTuning",
    "partitaTuning",
    "fumeTuning",
    "claddaghTuning",
    "cappellaTuning",
    "tiltTuning",
    "dioramaTuning",
    "monetBackgroundTuning",
    "nomandBackgroundTuning",
    "latentBackgroundTuning",
    "soraBackgroundTuning",
    "monetTuning",
    "pendoloTuning",
    "sonnetTuning",
    "smartBeat",
    "temperaTuning",
    "lumiereTuning",
    "foliumParams",
    "urlBackgroundList",
    "urlBackgroundSelectedId",
    "songThemeAutoSwitchEnabled",
    "songThemeAutoGenerateEnabled",
    "themeGenerationSource",
    "followSystemTheme",
    "stageTrackPillMode",
    "stageTrackPillTimeoutSec",
    "stageTrackPillOnHome",
    "stageTrackPillPosition",
    "stageTrackPillInObs",
    "libraryWallStackEdges",
    "libraryWallSeamClear",
    "libraryWallSeamStyle",
    "libraryWallBackdropLyrics",
    "libraryWallBackdropBlur",
    "libraryWallSeamDirection",
    "latticeBadgeCurrentOnly",
    "playerHeaderBlur",
    "scratchpadHandleStyle",
];

pub fn decompress_config(input: &str) -> Result<Value, AppearanceCodecError> {
    let trimmed = input.trim();
    let compressed = trimmed.starts_with("folia-theme://");
    let mut parsed: Value = if compressed {
        decode_compressed(trimmed)?
    } else {
        serde_json::from_str(trimmed).map_err(|_| AppearanceCodecError::InvalidJson)?
    };
    if !parsed.is_object() {
        return Err(AppearanceCodecError::InvalidFormat);
    }
    if is_minified(&parsed, compressed) {
        return Ok(decompress_minified(&parsed));
    }

    if !VALID_LONG_KEYS.iter().any(|key| get(&parsed, key).is_some()) {
        return Err(AppearanceCodecError::InvalidVisualSettings);
    }
    if let Some(random_modes) = get(&parsed, "randomVisualizerModes").cloned() {
        if let Some(object) = parsed.as_object_mut() {
            object.insert("randomVisualizerModes".to_owned(), normalized_modes(&random_modes));
        }
    }
    if let Some(position) = get(&parsed, "stageTrackPillPosition").cloned() {
        if let Some(object) = parsed.as_object_mut() {
            object.insert("stageTrackPillPosition".to_owned(), normalized_card_value(&position));
        }
    }
    Ok(parsed)
}
