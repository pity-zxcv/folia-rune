//! The textured backgrounds' host wiring: `ImageHostState` over `AppState`.
//!
//! Mapping truth (upstream `backgrounds/monet` + the iced shell's
//! `artwork.rs prepare_background` and `image_background.rs`):
//!
//! - monet mode paints the cover through `monet_background::paint` (the
//!   verified three-stop wash / overlay / streaks pipeline) on a worker
//!   thread — upstream uses a painting worker for the same cost reason
//! - common mode with `useCoverColorBg` paints the cover through
//!   `common_cover_image` (320px blur pipeline, window-aspect crop)
//! - the poster repaints when the track, mode, tuning or theme changes;
//!   while the worker runs the shader shows its upstream no-image fallback
//! - drift is the 240 s sampled loop, moving only in the player view while
//!   playing with drift enabled — the iced shell's exact `moving` condition

use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use folia_visualizer::Background;
use folia_visualizer_rune::image_producer::{ImageHostState, ImageInput, NomandInput, PosterPixels};

use crate::state::AppState;

/// One in-flight or finished poster painting. The worker fills `result`;
/// the host clones the `Arc` pixels into the next frame's input.
pub struct PosterJob {
    key: u64,
    result: Arc<Mutex<Option<PosterPixels>>>,
}

fn hash_key(parts: impl Iterator<Item = u64>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in parts {
        hash ^= part;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl AppState {
    fn custom_background_path(&self) -> Option<std::path::PathBuf> {
        self.settings
            .visualizer
            .tables
            .get("custom_background_image")
            .and_then(|value| value.get("path"))
            .and_then(toml::Value::as_str)
            .map(std::path::PathBuf::from)
    }

    fn upload_file_key(path: &std::path::Path) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        path.hash(&mut hash);
        match std::fs::metadata(path) {
            Ok(metadata) => {
                true.hash(&mut hash);
                metadata.len().hash(&mut hash);
                metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|duration| duration.as_nanos())
                    .hash(&mut hash);
            }
            Err(_) => false.hash(&mut hash),
        }
        hash.finish()
    }

    /// Upstream `background_image::load`: decode the uploaded background uncropped at the 1920px
    /// asset ceiling. The rune store keeps the imported file path rather than an IndexedDB blob;
    /// successes and failures are both memoized by file metadata.
    fn uploaded_background(&mut self) -> Option<(u64, crate::playback::PortraitPixels)> {
        let path = self.custom_background_path()?;
        let key = Self::upload_file_key(&path);
        if let Some((cached_key, cached)) = &self.background_upload_cache
            && *cached_key == key
        {
            return cached.clone().map(|pixels| (key, pixels));
        }
        let decoded = std::fs::read(&path)
            .ok()
            .and_then(|bytes| folia_library::cover_uncropped(&bytes, 1920).ok())
            .map(|cover| crate::playback::PortraitPixels {
                width: cover.width,
                height: cover.height,
                rgba: cover.rgba.into(),
            });
        self.background_upload_cache = Some((key, decoded.clone()));
        decoded.map(|pixels| (key, pixels))
    }

    /// The poster for the current source/mode/tuning/theme, painting it on a
    /// worker when the inputs change. `None` until the first paint lands.
    fn image_poster(
        &mut self,
        common: bool,
        size: [f32; 2],
        source_key: u64,
        source: crate::playback::PortraitPixels,
    ) -> Option<PosterPixels> {
        let theme = self.config.theme.clone();
        let tuning = folia_visualizer::monet_background::Tuning::read(
            self.settings.visualizer.tables.get("monet_background_tuning"),
        );
        // The poster depends on the source, mode, every paint-affecting tuning
        // field, the theme colors and (common only) the window aspect.
        let key = hash_key(
            [
                source_key,
                common as u64,
                tuning.blur.to_bits() as u64,
                tuning.overlay.to_bits() as u64,
                tuning.grayscale.to_bits() as u64,
                tuning.saturation.to_bits() as u64,
                tuning.wash.to_bits() as u64,
                tuning.custom_wash as u64,
                tuning.streaks as u64,
                ((size[0] / size[1].max(1.0)) * 100.0) as u64,
                u64::from(theme.background.r) << 16
                    | u64::from(theme.background.g) << 8
                    | u64::from(theme.background.b),
                u64::from(theme.primary.r) << 16 | u64::from(theme.primary.g) << 8 | u64::from(theme.primary.b),
                u64::from(theme.accent.r) << 16 | u64::from(theme.accent.g) << 8 | u64::from(theme.accent.b),
            ]
            .into_iter(),
        );
        if let Some(job) = self.image_poster_job.borrow().as_ref()
            && job.key == key
        {
            return job.result.lock().ok().and_then(|ready| (*ready).clone());
        }
        let result: Arc<Mutex<Option<PosterPixels>>> = Arc::new(Mutex::new(None));
        let worker_result = Arc::clone(&result);
        std::thread::spawn(move || {
            let rgba = source.rgba.to_vec();
            let painted = if common {
                folia_visualizer::paint_common_poster(source.width, source.height, rgba, &theme, size)
            } else {
                folia_visualizer::paint_monet_poster(source.width, source.height, rgba, &theme, tuning)
            };
            if let Some((width, height, rgba)) = painted {
                if let Ok(mut slot) = worker_result.lock() {
                    *slot = Some(PosterPixels { id: key, width, height, rgba: rgba.into() });
                }
            }
        });
        self.image_poster_job.replace(Some(PosterJob { key, result }));
        None
    }
}

impl ImageHostState for AppState {
    fn image_input(&mut self, size: [f32; 2]) -> Option<ImageInput> {
        let mode = Background::resolve(self.settings.appearance.stored_background_mode());
        let common = mode == Background::Common && self.settings.appearance.use_cover_color_bg;
        let nomand_mode = mode == Background::Nomand;
        if !common && mode != Background::Monet && !nomand_mode {
            return None;
        }
        // Same scoping as latent: the cinema scene replaces the player surface,
        // and the shared background belongs to the lyric page only.
        if self.cinema_scene_active() {
            return None;
        }
        if !matches!(self.nav, crate::state::NavSurface::Player) {
            return None;
        }
        let tuning = folia_visualizer::monet_background::Tuning::read(
            self.settings.visualizer.tables.get("monet_background_tuning"),
        );
        // Upstream `prepare_background`'s source precedence, verbatim: common always uses the
        // cover; otherwise `uploaded` chooses whether the user image is preferred over the cover
        // or kept only as the no-cover fallback. Nomand reads its own `uploaded` switch.
        let cover = self
            .playback
            .portrait()
            .map(|pixels| (self.playback.current().map_or(1, |track| track.id as u64), pixels.clone()));
        let upload = self.uploaded_background();
        let nomand_tuning = nomand_mode.then(|| {
            folia_visualizer::nomand::Tuning::read(self.settings.visualizer.tables.get("nomand_background_tuning"))
        });
        let uploaded = nomand_tuning.as_ref().map_or(tuning.uploaded, |nomand| nomand.uploaded);
        let source = if common {
            cover
        } else if uploaded {
            upload.or(cover)
        } else {
            cover.or(upload)
        };
        // Nomand's poster is the raw source itself (upstream raw mode paints
        // no monet treatment) — zero-copy from the decoded pixels. Monet and
        // common paint on the worker.
        let (poster, nomand) = if nomand_mode {
            let tuning = nomand_tuning.expect("nomand tuning is read in nomand mode");
            let poster = source.map(|(id, pixels)| PosterPixels {
                id,
                width: pixels.width,
                height: pixels.height,
                rgba: pixels.rgba,
            });
            let aspect = poster.as_ref().map_or(1.0, |p| p.width as f32 / (p.height.max(1)) as f32);
            let params =
                folia_visualizer::nomand::uniforms(tuning, &self.config.theme, size, aspect, false, poster.is_some());
            (poster, Some(folia_visualizer_rune::image_producer::NomandInput { effect: tuning.effect.index(), params }))
        } else {
            (source.and_then(|(source_key, pixels)| self.image_poster(common, size, source_key, pixels)), None)
        };
        // The iced shell's moving condition: not common, in the player, not
        // static, drift enabled with nonzero strength. Paused playback keeps
        // drifting upstream (the wall clock drives it); static mode freezes.
        let player = matches!(self.nav, crate::state::NavSurface::Player);
        let moving = mode == Background::Monet
            && player
            && !self.config.static_mode
            && tuning.drift
            && tuning.drift_strength > 0.0;
        let drift = if moving {
            let origin = match self.image_drift_origin.get() {
                Some(origin) => origin,
                None => {
                    let now = std::time::Instant::now();
                    self.image_drift_origin.set(Some(now));
                    now
                }
            };
            let seconds = origin.elapsed().as_secs_f64();
            self.image_drift.at(seconds, tuning.drift_strength)
        } else {
            [0.0, 0.0, 1.0]
        };
        // Overlay truth (`image_background.rs` Layer::draw): common reads the
        // cover-background opacity setting (defaulting to 1.0 when the cover
        // layer is somehow on without it), monet reads its tuning overlay.
        let overlay = if common {
            if self.settings.appearance.use_cover_color_bg {
                self.settings.appearance.cover_background_opacity.clamp(0.0, 1.0)
            } else {
                1.0
            }
        } else {
            tuning.overlay
        };
        Some(ImageInput {
            theme: self.config.theme.clone(),
            poster,
            drift,
            overlay,
            half: tuning.half,
            offset: tuning.offset,
            daylight: false,
            common,
            nomand,
            // Upstream VignetteOverlay rides the common scene; the stored
            // flag is its opposite exactly like upstream's disableVignette.
            vignette: mode == Background::Common && !self.settings.appearance.disable_visualizer_vignette,
        })
    }

    fn image_animating(&self) -> bool {
        // Drift animates while moving; otherwise the poster is static.
        let mode = Background::resolve(self.settings.appearance.stored_background_mode());
        if mode != Background::Monet {
            return false;
        }
        let tuning = folia_visualizer::monet_background::Tuning::read(
            self.settings.visualizer.tables.get("monet_background_tuning"),
        );
        !self.config.static_mode && tuning.drift && tuning.drift_strength > 0.0
    }
}
