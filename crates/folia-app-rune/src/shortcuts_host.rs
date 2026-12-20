//! Developer, memory-monitor, and Ponder hint overlays plus the lattice
//! PageUp/PageDown section jump. These are the app-side hosts for the
//! upstream `usePlaybackInteractionBridge` Alt+Shift+D / Alt+Shift+M chords
//! and the `usePagePonderShortcut` Ctrl+G hint surface.

use rune::{Color, El, TextStyle, col, el, row, text};

use crate::state::{AppState, NavSurface};

fn panel_colors() -> (Color, Color, Color) {
    (
        Color { r: 0.07, g: 0.07, b: 0.09, a: 0.96 },
        Color { r: 0.95, g: 0.95, b: 0.96, a: 1.0 },
        Color { r: 0.72, g: 0.72, b: 0.76, a: 1.0 },
    )
}

fn overlay_shell(
    key: &'static str,
    title: &str,
    subtitle: &str,
    lines: Vec<String>,
    close_key: &'static str,
    close: fn(&mut AppState),
) -> El {
    let (fill, ink, soft) = panel_colors();
    let mut header = row().key(format!("{key}_header")).w_full().items_center().gap(8.0).child(
        col()
            .grow(1.0)
            .gap(2.0)
            .child(text(title.to_owned()).font(TextStyle::new(16.0, 700.0)).color(ink))
            .child(text(subtitle.to_owned()).font(TextStyle::new(11.5, 400.0)).color(soft)),
    );
    header = header.child(
        el().key(close_key)
            .size(26.0, 26.0)
            .radius(13.0)
            .center()
            .fill(Color { r: 1.0, g: 1.0, b: 1.0, a: 0.08 })
            .child(text("×".to_owned()).font(TextStyle::new(14.0, 600.0)).color(ink))
            .on_press(move |s: &mut AppState, _tx: &mut rune::Tx| close(s)),
    );
    let mut panel = col().key(key).gap(6.0).padding(16.0).radius(14.0).w(520.0).fill(fill).child(header);
    for line in lines {
        panel = panel.child(text(line).font(TextStyle::new(12.0, 400.0)).color(soft));
    }
    el().key(format!("{key}_backdrop"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.38 })
        .center()
        .child(panel)
}

impl AppState {
    pub fn toggle_dev_debug_overlay(&mut self) {
        self.dev_debug_overlay_open = !self.dev_debug_overlay_open;
    }

    pub fn close_dev_debug_overlay(&mut self) {
        self.dev_debug_overlay_open = false;
    }

    pub fn ensure_memory_monitor(&mut self) {
        if self.memory_monitor.is_some() {
            return;
        }
        let path = self.settings.store.dir().join("logs").join("memory").join("folia.log");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        self.memory_monitor = Some(folia_store::MemoryMonitor::new(path));
    }

    /// Keep the sampler thread running exactly while the setting is on or the
    /// Alt+Shift+M window is open; the interval setting restarts it live.
    pub fn sync_memory_monitor_sampler(&mut self) {
        let should_run = self.settings.developer.memory_monitor_enabled || self.memory_monitor_overlay_open;
        if should_run {
            self.ensure_memory_monitor();
            if let Some(monitor) = &self.memory_monitor {
                monitor.start(self.settings.developer.memory_interval_ms);
            }
        } else if let Some(monitor) = &self.memory_monitor {
            monitor.stop();
        }
    }

    pub fn toggle_memory_monitor_overlay(&mut self) {
        self.memory_monitor_overlay_open = !self.memory_monitor_overlay_open;
        self.sync_memory_monitor_sampler();
    }

    pub fn close_memory_monitor_overlay(&mut self) {
        self.memory_monitor_overlay_open = false;
        self.sync_memory_monitor_sampler();
    }

    pub fn memory_overlay_history(&self) -> folia_store::MemoryHistory {
        self.memory_monitor.as_ref().map(folia_store::MemoryMonitor::history).unwrap_or_default()
    }

    pub fn ponder_hint_available(&self) -> bool {
        self.settings.ponder.hint_visibility != folia_store::PonderHintVisibility::Off
    }

    /// Ctrl/Cmd+G page hint (upstream usePagePonderShortcut; the full
    /// hold-progress tutorial stage is not ported, so the page hint panel
    /// opens directly). Returns false when hints are turned off.
    pub fn toggle_ponder_hint(&mut self) -> bool {
        if !self.ponder_hint_available() {
            return false;
        }
        self.ponder_hint_open = !self.ponder_hint_open;
        true
    }

    pub fn close_ponder_hint(&mut self) {
        self.ponder_hint_open = false;
    }

    pub fn ponder_page_id(&self) -> &'static str {
        match self.nav {
            NavSurface::Player => "player",
            NavSurface::Lattice => "lattice",
            NavSurface::Collection => match folia_ui_rune::bravais::LibrarySuiteId::from_str_opt(&self.settings.home.library_suite)
                .unwrap_or(folia_ui_rune::bravais::LibrarySuiteId::Bravais)
            {
                folia_ui_rune::bravais::LibrarySuiteId::Bravais => "bravais",
                folia_ui_rune::bravais::LibrarySuiteId::Grid => "grid",
                folia_ui_rune::bravais::LibrarySuiteId::Tui => "tui",
            },
        }
    }

    pub fn ponder_hint_lines(&self) -> Vec<String> {
        match self.ponder_page_id() {
            "player" => vec![
                "Space — play / pause".to_owned(),
                "← / → — seek back / forward 5s".to_owned(),
                "P — open or close the player panel".to_owned(),
                "Ctrl+K — command palette".to_owned(),
                "Esc — close panel, then back to home".to_owned(),
            ],
            "bravais" => vec![
                "Arrows — move focus on the wall".to_owned(),
                "Enter — open a card / play the focused song".to_owned(),
                "F6 / Shift+F6 — next / previous home tab".to_owned(),
                "Ctrl+F — filter this view".to_owned(),
                "S — type to filter, or open the palette with the grid_palette_hotkey setting".to_owned(),
                "Esc — collapse focus, clear filter, then go back".to_owned(),
            ],
            "grid" | "tui" => vec![
                "Ctrl+F — filter this view".to_owned(),
                "Enter — open the focused card".to_owned(),
                "F6 / Shift+F6 — next / previous home tab".to_owned(),
                "S — type to filter, or open the palette with the grid_palette_hotkey setting".to_owned(),
                "Esc — close the filter, then go back".to_owned(),
            ],
            _ => vec![
                "Arrows — move focus on the wall".to_owned(),
                "Enter — grow the focused poster / play it".to_owned(),
                "PageUp / PageDown — jump between sections".to_owned(),
                "Space — grow the focused poster".to_owned(),
                "Esc — collapse the grown poster, then go back".to_owned(),
            ],
        }
    }

    /// Lattice PageUp/PageDown section jump (upstream `useWallSections`):
    /// moves focus and the camera to the next / previous non-empty section
    /// (Played, Now, Upcoming) around the wall.
    pub fn lattice_jump_section(&mut self, forward: bool) -> bool {
        use folia_ui_rune::lattice::{LatticeCamera, Section};
        use folia_ui_rune::lattice_wall as wall;
        self.lattice_sync_tiles();
        let total = self.lattice.tiles.len();
        if total == 0 {
            return false;
        }
        let focused_queue = self
            .lattice_focused_queue_index()
            .or_else(|| self.queue_index.map(|index| index.min(total - 1)))
            .unwrap_or(0);
        let current_section = self.lattice.tiles.get(focused_queue).map(|tile| tile.section).unwrap_or(Section::Upcoming);
        let order = [Section::Played, Section::Now, Section::Upcoming];
        let available: Vec<Section> = order.into_iter().filter(|section| self.lattice.tiles.iter().any(|tile| tile.section == *section)).collect();
        if available.is_empty() {
            return false;
        }
        let current_pos = available.iter().position(|section| *section == current_section).unwrap_or(0);
        let target_pos = if forward {
            (current_pos + 1) % available.len()
        } else {
            (current_pos + available.len() - 1) % available.len()
        };
        let target_section = available[target_pos];
        let Some(target_queue) = self.lattice.tiles.iter().position(|tile| tile.section == target_section) else {
            return false;
        };
        let metrics = folia_ui_rune::lattice::LATTICE_METRICS;
        let geometry = wall::get_lattice_geometry(total, metrics);
        let camera = self.lattice.camera;
        let (vw, vh) = (self.collection.viewport.0 as f64, self.collection.viewport.1 as f64);
        let bounds = folia_ui_rune::lattice::world_bounds(camera, (vw, vh));
        let instances = wall::layout_lattice(geometry, total, bounds, folia_ui_rune::lattice::OVERSCAN, metrics);
        let copies: Vec<wall::Instance> = instances.iter().filter(|instance| instance.queue_index == target_queue).cloned().collect();
        let Some(instance) = wall::find_nearest_instance(&copies, folia_ui_rune::lattice::viewport_center(camera, (vw, vh))).or_else(|| copies.first().cloned()) else {
            return false;
        };
        let target = LatticeCamera {
            x: vw / 2.0 - (instance.x + instance.width / 2.0) * camera.scale,
            y: vh / 2.0 - (instance.y + instance.height / 2.0) * camera.scale,
            scale: camera.scale,
        };
        self.lattice.focused = Some(instance.instance_id.clone());
        if !self.settings.graphics.motion.lattice {
            self.lattice.camera = target;
            self.lattice.pan = None;
        } else {
            self.lattice.inertia = None;
            self.lattice.pan = Some((std::time::Instant::now(), camera, target));
        }
        true
    }
}

pub fn dev_debug_overlay(s: &AppState) -> Option<El> {
    if !s.dev_debug_overlay_open {
        return None;
    }
    let status = *s.playback.status();
    let state_name = match status.state {
        folia_player::PlayerState::Playing => "Playing",
        folia_player::PlayerState::Paused => "Paused",
        folia_player::PlayerState::Idle => "Idle",
        folia_player::PlayerState::Ended => "Ended",
        folia_player::PlayerState::Failed => "Failed",
    };
    let track = s
        .playback
        .current()
        .map(|track| match track.artist.as_deref() {
            Some(artist) if !artist.is_empty() => format!("{} — {}", track.title, artist),
            _ => track.title.clone(),
        })
        .unwrap_or_else(|| "(no track)".to_owned());
    let lines = vec![
        format!("nav: {:?} · viewport: {:.0}×{:.0} · scale: {:.2}", s.nav, s.collection.viewport.0, s.collection.viewport.1, s.collection.scale),
        format!("playback: {state_name} · {:.2}s / {:.2}s · volume {:.0}%{}", status.position, status.duration, s.settings.playback.volume * 100.0, if s.settings.playback.muted { " · muted" } else { "" }),
        format!("track: {track}"),
        format!("queue: {} / {} · failures: {}", s.queue_index.map(|index| index + 1).unwrap_or(0), s.queue.len(), s.playback_failures),
        format!("library: {} tracks · {} rows · {} playlists", s.library_tracks.len(), s.library_rows.len(), s.playlist_order.len()),
        format!("collection: {} rows · {} · filter {:?}", s.collection.tracks.len(), if s.collection.list_open { "list open" } else { "wall" }, s.collection.query),
        format!("playlist host: {} · picker: {} · palette: {}", if s.playlist_host.is_some() { "open" } else { "closed" }, if s.add_picker.is_some() { "open" } else { "closed" }, if s.palette.open { "open" } else { "closed" }),
        format!("online: {} supplies · {} resources · {} likes", s.online_library.supplies.len(), s.online_library.resources.len(), s.online_library.liked.len()),
        format!("settings sheet: {:?} · search: {} · scratchpad: {}", s.settings_open, if s.search_workspace.open { "open" } else { "closed" }, if s.scratchpad_open { "open" } else { "closed" }),
        format!("player panel: {} · tab: {:?}", if s.player_panel_open { "open" } else { "closed" }, s.player_panel_tab),
        format!("pointer: {:?} · titlebar controls: {} · back button: {}", s.pointer_pos, s.titlebar_controls_visible(), s.player_back_button_visible()),
        format!("dev overlay: Alt+Shift+D · memory monitor: Alt+Shift+M · ponder hints: Ctrl+G"),
    ];
    Some(overlay_shell("dev_debug_overlay", "Developer overlay", "Alt+Shift+D toggles · Esc closes", lines, "dev_debug_close", AppState::close_dev_debug_overlay))
}

pub fn memory_monitor_overlay(s: &AppState) -> Option<El> {
    if !s.memory_monitor_overlay_open {
        return None;
    }
    let history = s.memory_overlay_history();
    let mut lines = Vec::new();
    lines.push(format!("sampling every {} ms · {} samples in history", folia_store::clamp_interval_ms(s.settings.developer.memory_interval_ms), history.points.len()));
    if let Some(latest) = &history.latest {
        lines.push(format!("working set: {} MB · private: {} MB", latest.working_set_mb, latest.private_mb.map(|mb| mb.to_string()).unwrap_or_else(|| "n/a".to_owned())));
        lines.push(format!("peak: {} MB · floor: {} MB · average: {} MB", latest.peak_mb, latest.floor_mb, latest.avg_mb));
        lines.push(format!("cpu: {:.1}% · samples: {} · pid: {} · uptime: {}s", latest.cpu_percent, latest.samples, latest.pid, latest.uptime_sec));
        lines.push(format!("process: {}", latest.name));
    } else {
        lines.push("waiting for the first sample…".to_owned());
    }
    lines.push("Alt+Shift+M toggles · Esc closes".to_owned());
    Some(overlay_shell("memory_monitor_overlay", "Memory monitor", "Alt+Shift+M toggles · Esc closes", lines, "memory_monitor_close", AppState::close_memory_monitor_overlay))
}

pub fn ponder_hint_overlay(s: &AppState) -> Option<El> {
    if !s.ponder_hint_open {
        return None;
    }
    let page = s.ponder_page_id();
    let title = match page {
        "player" => "Ponder · Player page",
        "bravais" => "Ponder · Bravais wall",
        "grid" => "Ponder · Grid collection",
        "tui" => "Ponder · TUI collection",
        _ => "Ponder · Lattice wall",
    };
    let subtitle = format!("Ctrl+G opens / closes this page hint · Esc closes · page: {page}");
    let lines = s.ponder_hint_lines();
    Some(overlay_shell("ponder_hint_overlay", title, &subtitle, lines, "ponder_hint_close", AppState::close_ponder_hint))
}
