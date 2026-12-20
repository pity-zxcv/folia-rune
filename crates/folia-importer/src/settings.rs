//! The Rust settings bundle the importer produces: the real `folia-store` domain structs.
//! Keeping the native structs means every mapped value is type-checked and schema-versioned by
//! the same store the application uses.

use folia_store::{
    AiSettings, AppearanceSettings, AudioSettings, ContentSettings, DesktopSettings, DeveloperSettings, GeneralSettings,
    GraphicsSettings, HiddenCollections, HifiSettings, HomeSettings, InteractionSettings, LatticeSettings, LyricOffsets,
    LyricsSettings, ModsSettings, NavidromeSettings, NetworkSettings, ObsSettings, PaletteUsage, PlaybackSettings,
    PlayerSettings, PonderSettings, RecentPlays, RemoteSettings, SceneSettings, ScratchpadEntries, SearchSettings,
    SongThemeSettings, SourceSettings, StageSettings, StorageSettings, Store, ThemeSettings, TrackRatings,
    VisualizerSettings,
};

/// Every config domain the Electron profile can contribute to. Each field holds a real
/// `folia-store` struct with its default when no Electron value describes it.
#[derive(Debug, Clone, Default)]
pub struct ImportedSettings {
    pub appearance: AppearanceSettings,
    pub general: GeneralSettings,
    pub graphics: GraphicsSettings,
    pub visualizer: VisualizerSettings,
    pub scene: SceneSettings,
    pub lyrics: LyricsSettings,
    pub playback: PlaybackSettings,
    pub desktop: DesktopSettings,
    pub network: NetworkSettings,
    pub ai: AiSettings,
    pub song_theme: SongThemeSettings,
    pub developer: DeveloperSettings,
    pub content: ContentSettings,
    pub player: PlayerSettings,
    pub home: HomeSettings,
    pub sources: SourceSettings,
    pub remote: RemoteSettings,
    pub storage: StorageSettings,
    pub audio: AudioSettings,
    pub interaction: InteractionSettings,
    pub stage: StageSettings,
    pub obs: ObsSettings,
    pub theme: ThemeSettings,
    pub hifi: HifiSettings,
    pub ponder: PonderSettings,
    pub mods: ModsSettings,
    pub lattice: LatticeSettings,
    pub navidrome: NavidromeSettings,
    pub lyric_offsets: LyricOffsets,
    pub hidden: HiddenCollections,
    pub ratings: TrackRatings,
    pub recent_plays: RecentPlays,
    pub search: SearchSettings,
    pub palette: PaletteUsage,
    pub scratchpad: ScratchpadEntries,
}

impl ImportedSettings {
    /// Writes every domain through the normal schema-versioned store, atomically per file.
    pub fn save(&self, store: &Store) -> Result<(), folia_store::StoreError> {
        store.save(&self.appearance)?;
        store.save(&self.general)?;
        store.save(&self.graphics)?;
        store.save(&self.visualizer)?;
        store.save(&self.scene)?;
        store.save(&self.lyrics)?;
        store.save(&self.playback)?;
        store.save(&self.desktop)?;
        store.save(&self.network)?;
        store.save(&self.ai)?;
        store.save(&self.song_theme)?;
        store.save(&self.developer)?;
        store.save(&self.content)?;
        store.save(&self.player)?;
        store.save(&self.home)?;
        store.save(&self.sources)?;
        store.save(&self.remote)?;
        store.save(&self.storage)?;
        store.save(&self.audio)?;
        store.save(&self.interaction)?;
        store.save(&self.stage)?;
        store.save(&self.obs)?;
        store.save(&self.theme)?;
        store.save(&self.hifi)?;
        store.save(&self.ponder)?;
        store.save(&self.mods)?;
        store.save(&self.lattice)?;
        store.save(&self.navidrome)?;
        store.save(&self.lyric_offsets)?;
        store.save(&self.hidden)?;
        store.save(&self.ratings)?;
        store.save(&self.recent_plays)?;
        store.save(&self.search)?;
        store.save(&self.palette)?;
        store.save(&self.scratchpad)?;
        Ok(())
    }
}
