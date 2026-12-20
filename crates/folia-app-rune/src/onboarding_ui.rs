//! Onboarding prompt hosts: the four upstream startup prompts (playback entry view,
//! local folder access, legacy AI models, Qishui retired). Prompts appear in order once
//! per profile and record acknowledgements in `general.onboarding_seen`; each host
//! drives the real settings/action it offers.

use rune::{Color, El, TextStyle, col, el, row, text, Tx};

use crate::settings_ui::SettingsSection;
use crate::state::AppState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnboardingPrompt {
    PlaybackEntryView,
    LocalFolderAccess,
    LegacyModels,
    QishuiRetired,
}

pub const ORDER: [OnboardingPrompt; 4] = [
    OnboardingPrompt::PlaybackEntryView,
    OnboardingPrompt::LocalFolderAccess,
    OnboardingPrompt::LegacyModels,
    OnboardingPrompt::QishuiRetired,
];

impl OnboardingPrompt {
    pub fn id(self) -> &'static str {
        match self {
            Self::PlaybackEntryView => "playback-entry-view",
            Self::LocalFolderAccess => "local-folder-access",
            Self::LegacyModels => "legacy-models",
            Self::QishuiRetired => "qishui-retired",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        ORDER.into_iter().find(|prompt| prompt.id() == id)
    }

    fn title(self) -> &'static str {
        match self {
            Self::PlaybackEntryView => "When you press play",
            Self::LocalFolderAccess => "Bring your local library in",
            Self::LegacyModels => "Legacy AI models",
            Self::QishuiRetired => "Qishui Music is retired",
        }
    }

    fn body(self) -> &'static str {
        match self {
            Self::PlaybackEntryView => "Choose where Folia opens when a song starts: the Player, the Lattice queue collage, or stay on the page you are on. You can change this later in Settings → Player page.",
            Self::LocalFolderAccess => "Import a music folder and Folia indexes it, reads tags and watches it for changes. Files stay where they are; nothing is copied or uploaded.",
            Self::LegacyModels => "Older local AI model files are not loaded automatically. Configure a current provider/model in AI settings if you want lyrics and theme generation.",
            Self::QishuiRetired => "The Qishui Music source was retired upstream and is no longer bundled. Existing entries can be removed or hidden in Sources; other enabled providers keep working.",
        }
    }
}

fn srgba(hex: u32, a: f32) -> Color {
    let ch = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color { r: ch(16), g: ch(8), b: ch(0), a }
}

impl AppState {
    pub fn onboarding_seen(&self, prompt: OnboardingPrompt) -> bool {
        self.settings.general.onboarding_seen.iter().any(|seen| seen == prompt.id())
    }

    pub fn begin_fresh_onboarding(&mut self) {
        self.advance_onboarding();
    }

    /// Show the next unseen prompt in upstream order, if any.
    pub fn advance_onboarding(&mut self) {
        self.onboarding_prompt = ORDER.into_iter().find(|prompt| !self.onboarding_seen(*prompt));
    }

    pub fn show_onboarding_prompt(&mut self, prompt: OnboardingPrompt) {
        self.onboarding_prompt = Some(prompt);
    }

    pub fn ack_onboarding_prompt(&mut self, prompt: OnboardingPrompt) {
        if !self.onboarding_seen(prompt) {
            self.settings.general.onboarding_seen.push(prompt.id().to_owned());
            self.settings.save_general();
        }
    }

    pub fn dismiss_onboarding_prompt(&mut self) {
        if let Some(prompt) = self.onboarding_prompt.take() {
            self.ack_onboarding_prompt(prompt);
        }
        self.advance_onboarding();
    }

    pub fn onboarding_choose_entry_view(&mut self, view: folia_store::PlaybackEntryView) {
        self.settings.playback.entry_view = view;
        self.settings.save_playback();
        self.apply_settings_to_config();
        self.dismiss_onboarding_prompt();
    }

    pub fn onboarding_import_folder(&mut self) {
        if let Some(prompt) = self.onboarding_prompt.take() {
            self.ack_onboarding_prompt(prompt);
        }
        self.import_library_folder();
        self.advance_onboarding();
    }

    pub fn onboarding_open_ai_settings(&mut self) {
        if let Some(prompt) = self.onboarding_prompt.take() {
            self.ack_onboarding_prompt(prompt);
        }
        self.open_settings(SettingsSection::Ai);
        self.advance_onboarding();
    }
}

pub fn onboarding_overlay(s: &AppState) -> Option<El> {
    let prompt = s.onboarding_prompt?;
    let ink = srgba(0xf4f4f5, 1.0);
    let faint = srgba(0xa1a1aa, 0.95);
    let accent = srgba(0x7c5cff, 0.85);
    let button = |key: &'static str, label: &'static str, primary: bool, action: fn(&mut AppState, &mut Tx)| {
        el().key(key)
            .h(30.0).px(12.0).center().radius(8.0)
            .fill(if primary { accent } else { srgba(0xffffff, 0.08) })
            .child(text(label.to_owned()).font(TextStyle::new(12.0, if primary { 600.0 } else { 500.0 })).color(ink))
            .on_press(action)
    };
    let mut actions = row().w_full().gap(8.0).items_center();
    match prompt {
        OnboardingPrompt::PlaybackEntryView => {
            actions = actions
                .child(button("onboarding_entry_player", "Open Player", true, |st, _| st.onboarding_choose_entry_view(folia_store::PlaybackEntryView::Player)))
                .child(button("onboarding_entry_lattice", "Open Lattice", false, |st, _| st.onboarding_choose_entry_view(folia_store::PlaybackEntryView::Lattice)))
                .child(button("onboarding_entry_stay", "Stay here", false, |st, _| st.onboarding_choose_entry_view(folia_store::PlaybackEntryView::Stay)));
        }
        OnboardingPrompt::LocalFolderAccess => {
            actions = actions
                .child(button("onboarding_folder_import", "Import folder…", true, |st, _| st.onboarding_import_folder()))
                .child(button("onboarding_folder_later", "Later", false, |st, _| st.dismiss_onboarding_prompt()));
        }
        OnboardingPrompt::LegacyModels => {
            actions = actions
                .child(button("onboarding_models_configure", "Open AI settings", true, |st, _| st.onboarding_open_ai_settings()))
                .child(button("onboarding_models_keep", "Keep current", false, |st, _| st.dismiss_onboarding_prompt()));
        }
        OnboardingPrompt::QishuiRetired => {
            actions = actions
                .child(button("onboarding_qishui_ok", "Got it", true, |st, _| st.dismiss_onboarding_prompt()));
        }
    }
    let panel = col().key("onboarding_panel").w(500.0).padding(18.0).radius(14.0).gap(10.0)
        .fill(srgba(0x111118, 0.98))
        .border(1.0, srgba(0xffffff, 0.10))
        .child(text(prompt.title().to_owned()).font(TextStyle::new(18.0, 700.0)).color(ink))
        .child(text(prompt.body().to_owned()).font(TextStyle::new(12.5, 400.0)).color(faint))
        .child(actions);
    Some(
        el().key(format!("onboarding_overlay_{}", prompt.id()))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .fill(srgba(0x000000, 0.45))
            .center()
            .child(panel),
    )
}
