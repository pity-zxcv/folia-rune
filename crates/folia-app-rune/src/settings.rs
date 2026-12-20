//! The settings data layer: real `folia-store` domains behind one
//! application-facing facade, with the mutation+persistence logic ported
//! from the iced shell (which keeps it inline in `shell/visualizer.rs` and
//! `smart_beat.rs`).
//!
//! Everything here is iced-free: `Store` reads and writes the same
//! schema-versioned TOML files the iced app uses, so a rune build and the
//! production app can share a profile directory without loss.
//!
//! ## What this solves (Stage 4 settings surface)
//!
//! - **smart-beat**: the `visualizer_smart_beat` table inside
//!   `visualizer.toml`, mutated through [`SmartBeatChange`] — a port of
//!   `folia-ui/src/smart_beat.rs`'s `Change`/`change` pair minus the worker
//!   orchestration (which is Stage 6 analysis-engine work). Persistence
//!   semantics match: mode and enable changes commit to disk immediately,
//!   strength drags stay in memory until the caller commits.
//! - **cinema**: `scene.toml`'s `CinemaOptions` load/save. The cinema
//!   *widget* is an iced-coupled custom GPU surface and its rune port is a
//!   separate workstream; the settings surface is solved here so the port
//!   has its configuration ready.
//! - **appearance/graphics**: theme mode, font scale, the visualizer style
//!   picker — the fields `SceneConfig` already consumes.

use folia_store::{
    AiSettings, AppearanceSettings, ContentSettings, DesktopSettings, DeveloperSettings, GeneralSettings, GraphicsSettings,
    HomeSettings,
    LyricsSettings, LocalLibrarySettings, NetworkSettings,
    PlaybackSettings, PlayerSettings, RemoteSettings, SceneSettings, SMART_BEAT_KEY, SearchSettings, SmartBeatMode, SmartBeatSettings,
    SourceSettings, StorageSettings, Store,
    VisualizerSettings,
};
use folia_visualizer::{Style, Values};

/// Port of `folia-ui/src/smart_beat.rs`'s `Change` — identical semantics.
#[derive(Clone, Copy, Debug)]
pub enum SmartBeatChange {
    Mode(SmartBeatMode),
    Enabled(&'static str, bool),
    Strength(&'static str, &'static str, f32),
    MasterStrength(&'static str, f32),
    Reset,
}

impl SmartBeatChange {
    /// Mode/enable/reset write through to disk at once; strength drags wait
    /// for an explicit commit so a slider doesn't rewrite the file sixty
    /// times a second. Matches the original's `commits()`.
    pub fn commits(self) -> bool {
        !matches!(self, Self::Strength(..))
    }
}

/// The application's settings: store-backed domains plus the derived state
/// the scene consumes every frame.
pub struct AppSettings {
    pub store: Store,
    pub appearance: AppearanceSettings,
    pub general: GeneralSettings,
    pub graphics: GraphicsSettings,
    pub visualizer: VisualizerSettings,
    pub scene: SceneSettings,
    pub lyrics: LyricsSettings,
    pub local_library: LocalLibrarySettings,
    pub playback: PlaybackSettings,
    pub desktop: DesktopSettings,
    pub network: NetworkSettings,
    pub ai: AiSettings,
    pub developer: DeveloperSettings,
    pub content: ContentSettings,
    pub player: PlayerSettings,
    pub home: HomeSettings,
    pub sources: SourceSettings,
    pub remote: RemoteSettings,
    pub navidrome: folia_store::NavidromeSettings,
    pub search: SearchSettings,
    pub storage: StorageSettings,
    pub audio: folia_store::AudioSettings,
    pub interaction: folia_store::InteractionSettings,
    pub stage: folia_store::StageSettings,
    pub obs: folia_store::ObsSettings,
    pub theme: folia_store::ThemeSettings,
    pub hifi: folia_store::HifiSettings,
    pub ponder: folia_store::PonderSettings,
    pub presence: folia_presence::PresenceSettings,
    /// Deserialized smart-beat settings, kept in step with the
    /// `visualizer_smart_beat` table on every mutation so the per-frame
    /// read is free.
    smart_beat: SmartBeatSettings,
    /// Ephemeral instances (tests, the pre-profile skeleton) never write:
    /// without this gate the first mutation would create the supposedly
    /// nonexistent temp profile and pollute every later load.
    ephemeral: bool,
}

impl AppSettings {
    pub fn load(store: Store) -> Self {
        let appearance = store.load_or_default();
        let general = store.load_or_default();
        let graphics = store.load_or_default();
        let visualizer: VisualizerSettings = store.load_or_default();
        let scene = store.load_or_default();
        let lyrics = store.load_or_default();
        let local_library: LocalLibrarySettings = store.load_or_default();
        let playback = store.load_or_default();
        let desktop = store.load_or_default();
        let network = store.load_or_default();
        let ai = store.load_or_default();
        let developer = store.load_or_default();
        let content = store.load_or_default();
        let player = store.load_or_default();
        let home = store.load_or_default();
        let sources = store.load_or_default();
        let remote = store.load_or_default();
        let navidrome = store.load_or_default();
        let search = store.load_or_default();
        let storage = store.load_or_default();
        let audio = store.load_or_default();
        let interaction = store.load_or_default();
        let stage = folia_store::StageSettings::normalized(store.load_or_default());
        let obs = folia_store::ObsSettings::normalized(store.load_or_default());
        let theme = store.load_or_default();
        let hifi = store.load_or_default();
        let ponder = store.load_or_default();
        let presence = store.load_or_default();
        let smart_beat = SmartBeatSettings::read(visualizer.tables.get(SMART_BEAT_KEY));
        Self {
            store,
            appearance,
            general,
            graphics,
            visualizer,
            scene,
            lyrics,
            local_library,
            playback,
            desktop,
            network,
            ai,
            developer,
            content,
            player,
            home,
            sources,
            remote,
            navidrome,
            search,
            storage,
            audio,
            interaction,
            stage,
            obs,
            theme,
            hifi,
            ponder,
            presence,
            smart_beat,
            ephemeral: false,
        }
    }

    /// An ephemeral instance with defaults, for tests and the skeleton
    /// before a profile directory exists. Saves are dropped, not written.
    pub fn in_memory() -> Self {
        let mut settings = Self::load(Store::at(std::env::temp_dir().join("folia-rune-nonexistent-profile")));
        settings.ephemeral = true;
        settings
    }

    /// The raw visualizer tuning tables — the style registry's
    /// `analysis_sources` reads these to decide the worker's appetite.
    pub fn visualizer_tables(&self) -> &std::collections::BTreeMap<String, toml::Value> {
        &self.visualizer.tables
    }

    pub fn smart_beat(&self) -> &SmartBeatSettings {
        &self.smart_beat
    }

    /// Port of `smart_beat::State::change`: mutate, mirror the table into
    /// `visualizer.toml`'s in-memory copy, and persist when the change kind
    /// commits. Save errors are logged, not fatal — the in-memory state is
    /// the one the running app uses, exactly as in the iced shell.
    pub fn apply_smart_beat(&mut self, change: SmartBeatChange) {
        match change {
            SmartBeatChange::Mode(mode) => self.smart_beat.mode = mode,
            SmartBeatChange::Enabled(effect, on) => self.smart_beat.set_enabled(effect, on),
            SmartBeatChange::Strength(effect, part, value) => self.smart_beat.set_part(effect, part, value),
            SmartBeatChange::MasterStrength(effect, value) => self.smart_beat.set_strength(effect, value),
            SmartBeatChange::Reset => self.smart_beat = SmartBeatSettings::default(),
        }
        let table = toml::Value::Table(self.smart_beat.table());
        self.visualizer.tables.insert(SMART_BEAT_KEY.to_owned(), table);
        if change.commits() {
            self.save_visualizer();
        }
    }

    /// Applies one checked Folium beat-effect patch as a single committed
    /// store write. Unlike the workbench drag path this is never an in-progress
    /// preview: mods write settled values only, as upstream's service requires.
    pub fn apply_smart_beat_effect_patch(&mut self, patch: &std::collections::BTreeMap<String, serde_json::Value>) {
        for (id, change) in patch {
            if let Some(on) = change.get("on").and_then(serde_json::Value::as_bool) {
                self.smart_beat.set_enabled(id, on);
            }
            if let Some(strength) = change.get("strength").and_then(serde_json::Value::as_f64) {
                self.smart_beat.set_strength(id, strength as f32);
            }
            if let Some(parts) = change.get("parts").and_then(serde_json::Value::as_object) {
                for (part, value) in parts {
                    if let Some(value) = value.as_f64() {
                        self.smart_beat.set_part(id, part, value as f32);
                    }
                }
            }
        }
        self.visualizer.tables.insert(SMART_BEAT_KEY.to_owned(), toml::Value::Table(self.smart_beat.table()));
        self.save_visualizer();
    }

    /// Rewrite one background-tuning table in place (latent/monet), the
    /// same store shape upstream writes through its tuning stores.
    pub fn set_background_tuning(&mut self, key: &str, table: toml::map::Map<String, toml::Value>) {
        self.visualizer.tables.insert(key.to_owned(), toml::Value::Table(table));
        self.save_visualizer();
    }

    /// Persist strength changes accumulated during a drag.
    pub fn commit_smart_beat(&mut self) {
        self.save_visualizer();
    }

    pub(crate) fn save_visualizer(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.visualizer) {
            tracing::warn!(error = &err as &dyn std::error::Error, "visualizer settings save failed");
        }
    }

    pub fn save_lyrics(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.lyrics) {
            tracing::warn!(error = &err as &dyn std::error::Error, "lyrics settings save failed");
        }
    }

    pub fn save_local_library(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.local_library) {
            tracing::warn!(error = &err as &dyn std::error::Error, "local library settings save failed");
        }
    }

    pub fn save_search(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.search) {
            tracing::warn!(error = &err as &dyn std::error::Error, "search history save failed");
        }
    }

    pub fn save_navidrome(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.navidrome) {
            tracing::warn!(error = &err as &dyn std::error::Error, "navidrome settings save failed");
        }
    }

    pub fn ephemeral_session(&self) -> bool {
        self.ephemeral
    }

    pub fn save_session(&self, session: &folia_store::PlaybackSession) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(session) {
            tracing::warn!(error = &err as &dyn std::error::Error, "playback session save failed");
        }
    }

    pub fn save_audio(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.audio) {
            tracing::warn!(error = &err as &dyn std::error::Error, "audio settings save failed");
        }
    }

    pub fn save_hifi(&self) {
        if self.ephemeral {
            return;
        }
        self.store.save(&self.hifi).ok();
    }

    pub fn save_ponder(&self) {
        if self.ephemeral {
            return;
        }
        self.store.save(&self.ponder).ok();
    }

    pub fn save_presence(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.presence) {
            tracing::warn!(error = &err as &dyn std::error::Error, "presence settings save failed");
        }
    }

    pub fn save_theme(&self) {
        if self.ephemeral {
            return;
        }
        self.store.save(&self.theme).ok();
    }

    pub fn save_playback(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.playback) {
            tracing::warn!(error = &err as &dyn std::error::Error, "playback settings save failed");
        }
    }

    pub fn save_stage(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.stage) {
            tracing::warn!(error = &err as &dyn std::error::Error, "stage settings save failed");
        }
    }

    pub fn save_obs(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.obs) {
            tracing::warn!(error = &err as &dyn std::error::Error, "obs settings save failed");
        }
    }

    pub fn save_interaction(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.interaction) {
            tracing::warn!(error = &err as &dyn std::error::Error, "interaction settings save failed");
        }
    }

    pub fn save_desktop(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.desktop) {
            tracing::warn!(error = &err as &dyn std::error::Error, "desktop settings save failed");
        }
    }

    pub fn save_scene(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.scene) {
            tracing::warn!(error = &err as &dyn std::error::Error, "scene settings save failed");
        }
    }

    pub fn save_general(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.general) {
            tracing::warn!(error = &err as &dyn std::error::Error, "general settings save failed");
        }
    }

    pub fn save_network(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.network) {
            tracing::warn!(error = &err as &dyn std::error::Error, "network settings save failed");
        }
    }

    pub fn save_developer(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.developer) {
            tracing::warn!(error = &err as &dyn std::error::Error, "developer settings save failed");
        }
    }

    pub fn save_home(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.home) {
            tracing::warn!(error = &err as &dyn std::error::Error, "home settings save failed");
        }
    }

    pub fn save_sources(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.sources) {
            tracing::warn!(error = &err as &dyn std::error::Error, "sources settings save failed");
        }
    }

    pub fn save_ai(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.ai) {
            tracing::warn!(error = &err as &dyn std::error::Error, "ai settings save failed");
        }
    }

    pub fn save_remote(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.remote) {
            tracing::warn!(error = &err as &dyn std::error::Error, "remote settings save failed");
        }
    }

    pub fn save_storage(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.storage) {
            tracing::warn!(error = &err as &dyn std::error::Error, "storage settings save failed");
        }
    }

    pub fn save_content(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.content) {
            tracing::warn!(error = &err as &dyn std::error::Error, "content settings save failed");
        }
    }

    pub fn save_player(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.player) {
            tracing::warn!(error = &err as &dyn std::error::Error, "player settings save failed");
        }
    }

    pub fn save_graphics(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.graphics) {
            tracing::warn!(error = &err as &dyn std::error::Error, "graphics settings save failed");
        }
    }

    pub fn save_appearance(&self) {
        if self.ephemeral {
            return;
        }
        if let Err(err) = self.store.save(&self.appearance) {
            tracing::warn!(error = &err as &dyn std::error::Error, "appearance settings save failed");
        }
    }

    /// The scene's tuning for a style: the saved table or the manifest
    /// defaults. Same call the iced shell makes in `tuning_of`.
    pub fn tuning_of(&self, style: Style) -> Values {
        style.load(&self.visualizer.tables)
    }

    /// The configured visualizer style; `None` means random per song, as
    /// the original's `visualizer: "random"` preference.
    pub fn chosen_style(&self) -> Option<Style> {
        if self.appearance.visualizer == "random" {
            return None;
        }
        Some(Style::from_id(&self.appearance.visualizer).unwrap_or_else(Style::fallback))
    }
}
