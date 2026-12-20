// The lyric animation styles that exist, with their stored ids and display names.

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Classic,
    Tune,
    Partita,
    Still,
    Tilt,
    Claddagh,
    Cadenza,
    Nebbia,
    Lumiere,
    Monet,
    Cappella,
    Fume,
    Metaphor,
    Pendolo,
    Sonnet,
    Tempera,
    Hanabi,
    Diorama,
    Machi,
}

impl Style {
    pub const ALL: [Style; 19] = [
        Style::Classic,
        Style::Tune,
        Style::Partita,
        Style::Still,
        Style::Tilt,
        Style::Claddagh,
        Style::Cadenza,
        Style::Nebbia,
        Style::Lumiere,
        Style::Monet,
        Style::Cappella,
        Style::Fume,
        Style::Metaphor,
        Style::Pendolo,
        Style::Sonnet,
        Style::Tempera,
        Style::Hanabi,
        Style::Diorama,
        Style::Machi,
    ];

    /// The styles compiled into this build, in registry order.
    pub const ENABLED: &[Style] = &[
        #[cfg(feature = "style-classic")]
        Style::Classic,
        #[cfg(feature = "style-tune")]
        Style::Tune,
        #[cfg(feature = "style-partita")]
        Style::Partita,
        #[cfg(feature = "style-still")]
        Style::Still,
        #[cfg(feature = "style-tilt")]
        Style::Tilt,
        #[cfg(feature = "style-claddagh")]
        Style::Claddagh,
        #[cfg(feature = "style-cadenza")]
        Style::Cadenza,
        #[cfg(feature = "style-nebbia")]
        Style::Nebbia,
        #[cfg(feature = "style-lumiere")]
        Style::Lumiere,
        #[cfg(feature = "style-monet")]
        Style::Monet,
        #[cfg(feature = "style-cappella")]
        Style::Cappella,
        #[cfg(feature = "style-fume")]
        Style::Fume,
        #[cfg(feature = "style-metaphor")]
        Style::Metaphor,
        #[cfg(feature = "style-pendolo")]
        Style::Pendolo,
        #[cfg(feature = "style-sonnet")]
        Style::Sonnet,
        #[cfg(feature = "style-tempera")]
        Style::Tempera,
        #[cfg(feature = "style-hanabi")]
        Style::Hanabi,
        #[cfg(feature = "style-diorama")]
        Style::Diorama,
        #[cfg(feature = "style-machi")]
        Style::Machi,
    ];

    pub fn is_enabled(self) -> bool {
        Self::ENABLED.contains(&self)
    }

    pub fn fallback() -> Style {
        Self::ENABLED.first().copied().unwrap_or_default()
    }

    /// Id used in settings files, the same as the original app's mode id.
    pub fn id(self) -> &'static str {
        match self {
            Style::Classic => "classic",
            Style::Tune => "tune",
            Style::Partita => "partita",
            Style::Still => "still",
            Style::Tilt => "tilt",
            Style::Claddagh => "claddagh",
            Style::Cadenza => "cadenza",
            Style::Nebbia => "nebbia",
            Style::Lumiere => "lumiere",
            Style::Monet => "monet",
            Style::Cappella => "cappella",
            Style::Fume => "fume",
            Style::Metaphor => "metaphor",
            Style::Pendolo => "pendolo",
            Style::Sonnet => "sonnet",
            Style::Tempera => "tempera",
            Style::Hanabi => "hanabi",
            Style::Diorama => "diorama",
            Style::Machi => "machi",
        }
    }

    pub fn from_id(id: &str) -> Option<Style> {
        Style::ENABLED.iter().copied().find(|style| style.id() == id)
    }

    /// Still, nebbia and machi set `background: false` on their entry. Machi is not in this build.
    pub fn shows_shared_background(self) -> bool {
        !matches!(self, Style::Still | Style::Nebbia | Style::Metaphor | Style::Machi | Style::Tune)
    }

    pub fn analysis_sources(
        self,
        _tables: &std::collections::BTreeMap<String, toml::Value>,
    ) -> folia_core::AnalysisSources {
        match self {
            #[cfg(feature = "style-nebbia")]
            Self::Nebbia => crate::styles::nebbia::analysis_sources(&self.load(_tables)),
            #[cfg(feature = "style-tune")]
            Self::Tune => folia_core::AnalysisSources { beats: true, stems: false },
            #[cfg(feature = "style-sonnet")]
            Self::Sonnet => folia_core::AnalysisSources { beats: true, stems: false },
            #[cfg(feature = "style-diorama")]
            Self::Diorama => folia_core::AnalysisSources { beats: true, stems: false },
            #[cfg(feature = "style-metaphor")]
            Self::Metaphor => folia_core::AnalysisSources { beats: true, stems: false },
            #[cfg(feature = "style-hanabi")]
            Self::Hanabi => folia_core::AnalysisSources { beats: true, stems: false },
            #[cfg(feature = "style-pendolo")]
            Self::Pendolo => folia_core::AnalysisSources { beats: false, stems: true },
            #[cfg(feature = "style-tempera")]
            Self::Tempera => folia_core::AnalysisSources { beats: false, stems: true },
            #[cfg(feature = "style-machi")]
            Self::Machi => folia_core::AnalysisSources { beats: true, stems: true },
            _ => folia_core::AnalysisSources::default(),
        }
    }

    /// The style a song draws when the random setting is on: stable for one song, spread over all styles.
    pub fn random_for(song_id: i64) -> Style {
        if Style::ENABLED.is_empty() {
            return Style::default();
        }
        let mixed = (song_id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        Style::ENABLED[(mixed % Style::ENABLED.len() as u64) as usize]
    }

    /// `resolveRandomLyricStyle`: one of `pool` for the song; the whole registry when the pool is empty.
    pub fn random_in(pool: &[Style], song_id: i64) -> Style {
        if pool.is_empty() {
            return Style::random_for(song_id);
        }
        let mixed = (song_id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        pool[(mixed % pool.len() as u64) as usize]
    }

    /// i18n key of the style's display name.
    /// The style's 24×24 line glyph from its original `entry.tsx`, as SVG; `modeGlyphs.tsx` frames it
    /// with `stroke-width: 1.6` and round caps.
    pub fn glyph_svg(self) -> &'static str {
        match self {
            Style::Classic => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M3 12h18" opacity="0.35"/><path d="M3 12h8"/></svg>"#
            ),
            Style::Tune => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4 6h9"/><path d="M15.5 6h4.5" opacity="0.5"/><path d="M9.5 11.5h5v4h-5z"/>"#,
                r#"<path d="M10.5 15.5v3M13.5 15.5v3"/><path d="M3 18.5h4M17 18.5h4" opacity="0.5"/></svg>"#
            ),
            Style::Partita => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4 7h7"/><path d="M8.5 12h7" opacity="0.7"/><path d="M13 17h7" opacity="0.45"/></svg>"#
            ),
            Style::Still => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M5 7.5h14" opacity="0.35"/><path d="M3 12h18"/><path d="M6 16.5h12" opacity="0.35"/></svg>"#
            ),
            Style::Tilt => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4 9h16"/><path d="M5 16.5l14-3" opacity="0.55"/></svg>"#
            ),
            Style::Claddagh => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<ellipse cx="12" cy="12" rx="9" ry="4.5" transform="rotate(-18 12 12)"/><circle cx="18" cy="9" r="1.5" fill="black" stroke="none"/></svg>"#
            ),
            Style::Cadenza => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<circle cx="9.5" cy="12.5" r="3.5"/><path d="M4 6.5h3.5" opacity="0.45"/><path d="M16 8h4" opacity="0.45"/><path d="M15 17h4.5" opacity="0.45"/></svg>"#
            ),
            Style::Nebbia => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M7 14c2-3.5 4-3.5 5 0s3 3 5-1" opacity="0.6"/><path d="M8 8v1.5M15.5 7.5v2" opacity="0.5"/></svg>"#
            ),
            Style::Lumiere => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M10 3.5 6 15M14 3.5 18 15" opacity="0.5"/><path d="M6 19h12"/></svg>"#
            ),
            Style::Monet => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M3 9.5h7"/><path d="M3 13.5h5" opacity="0.55"/><rect x="14" y="5" width="7" height="14" rx="1.5" opacity="0.55"/></svg>"#
            ),
            Style::Fume => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M6 7.5h9" opacity="0.3"/><path d="M1 12h22"/><path d="M9 16.5h9" opacity="0.3"/></svg>"#
            ),
            Style::Pendolo => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<circle cx="8" cy="12" r="5"/><circle cx="8" cy="12" r="1.4" fill="black" stroke="none"/>"#,
                r#"<path d="M16 10h5" opacity="0.55"/><path d="M16 14h4" opacity="0.55"/></svg>"#
            ),
            Style::Sonnet => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4 17h9" opacity="0.4"/><path d="M6 20h7" opacity="0.3"/>"#,
                r#"<path d="M8 4h8l-5 8h6" opacity="0.9"/></svg>"#
            ),
            Style::Tempera => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<rect x="4" y="4" width="10" height="10" opacity="0.85"/><path d="M9 16h11v4H9z" opacity="0.5"/><path d="M17 8l4-4" opacity="0.6"/></svg>"#
            ),
            Style::Metaphor => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4.5 10.5a4 4 0 0 1 7.2-2.4c.9 1.1 1.9 1.1 2.8.3a3 3 0 1 1 1.2 5c-1.6-.5-2.7.2-3.4 1.4A4 4 0 0 1 4.5 10.5z"/>"#,
                r#"<circle cx="19.5" cy="6" r="1" opacity="0.6"/><path d="M5 20h.01M9 20h.01M13 20h.01M17 20h.01" opacity="0.5"/></svg>"#
            ),
            Style::Cappella => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<rect x="3" y="5" width="12" height="6" rx="3"/><rect x="9" y="13.5" width="12" height="6" rx="3" opacity="0.5"/></svg>"#
            ),
            Style::Hanabi => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<circle cx="12" cy="12" r="2.2"/><path d="M12 3v4M12 17v4M3 12h4M17 12h4M5.6 5.6l2.8 2.8M15.6 15.6l2.8 2.8M18.4 5.6l-2.8 2.8M8.4 15.6l-2.8 2.8" opacity="0.75"/></svg>"#
            ),
            Style::Diorama => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<ellipse cx="12" cy="12" rx="9" ry="5.5" opacity="0.35"/><ellipse cx="12" cy="12" rx="5.5" ry="3.2" opacity="0.6"/><ellipse cx="12" cy="12" rx="2.2" ry="1.3"/></svg>"#
            ),
            Style::Machi => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#,
                r#"<path d="M4 20V8l5-3 5 3v12" opacity="0.75"/><path d="M14 20V6l6 3v11" opacity="0.55"/><path d="M7 11h1M11 11h1M7 15h1M11 15h1M17 12h1" opacity="0.8"/></svg>"#
            ),
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Style::Classic => "ui.visualizerClassic",
            Style::Tune => "ui.visualizerTune",
            Style::Partita => "ui.visualizerPartita",
            Style::Still => "ui.visualizerStill",
            Style::Tilt => "ui.visualizerTilt",
            Style::Claddagh => "ui.visualizerCladdagh",
            Style::Cadenza => "ui.visualizerCadenze",
            Style::Nebbia => "ui.visualizerNebbia",
            Style::Lumiere => "ui.visualizerLumiere",
            Style::Monet => "ui.visualizerMonet",
            Style::Cappella => "ui.visualizerCappella",
            Style::Fume => "ui.visualizerFume",
            Style::Metaphor => "ui.visualizerMetaphor",
            Style::Pendolo => "ui.visualizerPendolo",
            Style::Sonnet => "ui.visualizerSonnet",
            Style::Tempera => "ui.visualizerTempera",
            Style::Hanabi => "ui.visualizerHanabi",
            Style::Diorama => "ui.visualizerDiorama",
            Style::Machi => "ui.visualizerMachi",
        }
    }

    /// The settings this style draws, declared beside the style. Empty when it has none.
    #[allow(unreachable_patterns)]
    pub fn manifest(self) -> crate::tuning::Manifest {
        match self {
            #[cfg(feature = "style-classic")]
            Style::Classic => crate::styles::classic::manifest(),
            #[cfg(feature = "style-tune")]
            Style::Tune => crate::styles::tune::tuning::manifest(),
            #[cfg(feature = "style-partita")]
            Style::Partita => crate::styles::partita::manifest(),
            #[cfg(feature = "style-still")]
            Style::Still => crate::styles::still::manifest(),
            #[cfg(feature = "style-tilt")]
            Style::Tilt => crate::styles::tilt::manifest(),
            #[cfg(feature = "style-claddagh")]
            Style::Claddagh => crate::styles::claddagh::manifest(),
            #[cfg(feature = "style-cadenza")]
            Style::Cadenza => crate::styles::cadenza::manifest(),
            #[cfg(feature = "style-nebbia")]
            Style::Nebbia => crate::styles::nebbia::manifest(),
            #[cfg(feature = "style-lumiere")]
            Style::Lumiere => crate::styles::lumiere::manifest(),
            #[cfg(feature = "style-monet")]
            Style::Monet => crate::styles::monet::manifest(),
            #[cfg(feature = "style-cappella")]
            Style::Cappella => crate::styles::cappella::manifest(),
            #[cfg(feature = "style-fume")]
            Style::Fume => crate::styles::fume::tuning::manifest(),
            #[cfg(feature = "style-metaphor")]
            Style::Metaphor => crate::styles::metaphor::tuning::manifest(),
            #[cfg(feature = "style-pendolo")]
            Style::Pendolo => crate::styles::pendolo::tuning::manifest(),
            #[cfg(feature = "style-sonnet")]
            Style::Sonnet => crate::styles::sonnet::tuning::manifest(),
            #[cfg(feature = "style-tempera")]
            Style::Tempera => crate::styles::tempera::tuning::manifest(),
            #[cfg(feature = "style-hanabi")]
            Style::Hanabi => crate::styles::hanabi::tuning::manifest(),
            #[cfg(feature = "style-diorama")]
            Style::Diorama => crate::styles::diorama::tuning::manifest(),
            #[cfg(feature = "style-machi")]
            Style::Machi => crate::styles::machi::tuning::manifest(),
            _ => crate::tuning::Manifest::plain(self.id(), &[], &[]),
        }
    }

    /// Reads one style's table. `older_keys` fill in when the current key is absent.
    pub fn load(self, tables: &std::collections::BTreeMap<String, toml::Value>) -> crate::tuning::Values {
        let manifest = self.manifest();
        let table =
            tables.get(manifest.storage_key).or_else(|| manifest.older_keys.iter().find_map(|key| tables.get(*key)));
        let table = table.and_then(toml::Value::as_table);
        #[cfg(any(feature = "style-partita", feature = "style-nebbia"))]
        let mut values = crate::tuning::Values::from_table(manifest, table);
        #[cfg(not(any(feature = "style-partita", feature = "style-nebbia")))]
        let values = crate::tuning::Values::from_table(manifest, table);
        #[cfg(feature = "style-partita")]
        if self == Style::Partita {
            crate::styles::partita::normalize(&mut values);
        }
        #[cfg(feature = "style-nebbia")]
        if self == Style::Nebbia {
            crate::styles::nebbia::normalize(table, &mut values);
        }
        values
    }

    /// The most frames per second the style can use; static styles only need to notice line changes.
    pub fn max_fps(self) -> Option<u32> {
        match self {
            Style::Classic
            | Style::Tune
            | Style::Partita
            | Style::Tilt
            | Style::Claddagh
            | Style::Cadenza
            | Style::Nebbia
            | Style::Lumiere
            | Style::Monet
            | Style::Cappella
            | Style::Fume
            | Style::Metaphor
            | Style::Pendolo => None,
            Style::Sonnet => None,
            Style::Tempera => None,
            Style::Hanabi => None,
            Style::Diorama => None,
            Style::Machi => None,
            Style::Still => Some(10),
        }
    }

    /// Whether the shared bottom subtitle shows under this style. Still has none; Monet sets the translation
    /// inside its own rail (`VisualizerMonet.tsx:86`).
    pub fn shared_subtitle(self) -> bool {
        !matches!(self, Style::Still | Style::Monet)
    }

    /// The original `ownFontSizeNoticeKey`: the style sizes its own lyrics, so the font size row is off.
    pub fn own_font_size_notice(self) -> Option<&'static str> {
        match self {
            Style::Lumiere => Some("options.lumiereFontSizeAutoNotice"),
            Style::Metaphor => Some("options.metaphorFontSizeAutoNotice"),
            Style::Machi => Some("options.machiFontSizeAutoNotice"),
            _ => None,
        }
    }
}
