use serde_json::{Map, Value};

/// Current upstream `import.meta.glob` collection order for lyric-style tuning adapters
/// (alphabetical style-directory order). Background tunings intentionally do not belong here.
pub const VISUALIZER_TUNING_ADAPTERS: [(&str, &str, &str); 18] = [
    ("cadenza", "cadenzaTuning", "handleSetCadenzaTuning"),
    ("cappella", "cappellaTuning", "handleSetCappellaTuning"),
    ("claddagh", "claddaghTuning", "handleSetCladdaghTuning"),
    ("classic", "classicTuning", "handleSetClassicTuning"),
    ("diorama", "dioramaTuning", "handleSetDioramaTuning"),
    ("fume", "fumeTuning", "handleSetFumeTuning"),
    ("hanabi", "hanabiTuning", "handleSetHanabiTuning"),
    ("lumiere", "lumiereTuning", "handleSetLumiereTuning"),
    ("machi", "machiTuning", "handleSetMachiTuning"),
    ("metaphor", "metaphorTuning", "handleSetMetaphorTuning"),
    ("monet", "monetTuning", "handleSetMonetTuning"),
    ("nebbia", "nebbiaTuning", "handleSetNebbiaTuning"),
    ("partita", "partitaTuning", "handleSetPartitaTuning"),
    ("pendolo", "pendoloTuning", "handleSetPendoloTuning"),
    ("sonnet", "sonnetTuning", "handleSetSonnetTuning"),
    ("tempera", "temperaTuning", "handleSetTemperaTuning"),
    ("tilt", "tiltTuning", "handleSetTiltTuning"),
    ("tune", "tuneTuning", "handleSetTuneTuning"),
];

/// `collectVisualizerTunings`: collect present style tuning fields into the transport bundle.
pub fn collect_visualizer_tunings(settings: &Value) -> Value {
    let mut bundle = Map::new();
    for (mode, settings_key, _) in VISUALIZER_TUNING_ADAPTERS {
        if let Some(value) = settings.get(settings_key) {
            bundle.insert(mode.to_owned(), value.clone());
        }
    }
    bundle.into()
}
