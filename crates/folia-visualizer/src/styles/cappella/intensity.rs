// Cappella's per-intensity parameters, ported 1:1 from the original `cappellaIntensity.ts`.
// calm / normal / chaotic, sequencing (who speaks) and motion (how bubbles move).

use folia_core::AnimationIntensity;

use super::senders::Side;

/// `sequencing`: how the conversation assigns sides and reaction emojis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sequencing {
    pub force_right_every_lines: usize,
    pub short_line_carry_chance: f64,
    pub side_sequence: &'static [Side],
    pub side_flip_chance: f64,
    pub random_emo_chance: f64,
    pub min_lines_between_random_emos: usize,
    pub max_random_emo_ratio: f64,
}

/// `motion`: sizes, scales, springs and glow of the bubbles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub row_enter_y: f64,
    pub row_enter_scale: f64,
    pub row_enter_duration: f64,
    pub row_exit_y: f64,
    pub row_exit_scale: f64,
    pub row_exit_duration: f64,
    pub avatar_spring: [f64; 3],
    pub active_scale: f64,
    pub passed_scale: f64,
    pub passed_opacity: f64,
    pub active_font_multiplier: f64,
    pub inactive_font_multiplier: f64,
    pub active_padding_x: f32,
    pub active_padding_y: f32,
    pub inactive_padding_x: f32,
    pub inactive_padding_y: f32,
    pub active_min_height: f32,
    pub inactive_min_height: f32,
    pub glow_opacity: f64,
    pub glow_duration: f64,
    pub glow_right_alpha: f64,
    pub glow_left_alpha: f64,
    pub active_shadow_alpha: f64,
    pub emo_active_size: f32,
    pub emo_inactive_size: f32,
    pub emo_enter_scale: f64,
    pub emo_size_transition_duration: f64,
}

/// `CappellaIntensityConfig`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub sequencing: Sequencing,
    pub motion: Motion,
}

const CALM_SIDES: &[Side] = &[Side::Left, Side::Left, Side::Right, Side::Left, Side::Right];
const NORMAL_SIDES: &[Side] = &[Side::Left, Side::Right, Side::Left, Side::Right, Side::Right];
const CHAOTIC_SIDES: &[Side] = &[Side::Left, Side::Right, Side::Right, Side::Left, Side::Right, Side::Left];

/// The original's `getCappellaIntensityConfig`.
pub fn of(intensity: AnimationIntensity) -> Config {
    match intensity {
        AnimationIntensity::Calm => Config {
            sequencing: Sequencing {
                force_right_every_lines: 7,
                short_line_carry_chance: 0.92,
                side_sequence: CALM_SIDES,
                side_flip_chance: 0.08,
                random_emo_chance: 0.0,
                min_lines_between_random_emos: 6,
                max_random_emo_ratio: 0.0,
            },
            motion: Motion {
                row_enter_y: 14.0,
                row_enter_scale: 0.992,
                row_enter_duration: 0.28,
                row_exit_y: -10.0,
                row_exit_scale: 0.985,
                row_exit_duration: 0.22,
                avatar_spring: [280.0, 30.0, 0.78],
                active_scale: 1.07,
                passed_scale: 0.96,
                passed_opacity: 0.88,
                active_font_multiplier: 1.22,
                inactive_font_multiplier: 0.96,
                active_padding_x: 18.0,
                active_padding_y: 14.0,
                inactive_padding_x: 16.0,
                inactive_padding_y: 12.0,
                active_min_height: 58.0,
                inactive_min_height: 44.0,
                glow_opacity: 0.26,
                glow_duration: 2.2,
                glow_right_alpha: 0.26,
                glow_left_alpha: 0.14,
                active_shadow_alpha: 0.24,
                emo_active_size: 132.0,
                emo_inactive_size: 96.0,
                emo_enter_scale: 0.74,
                emo_size_transition_duration: 0.22,
            },
        },
        AnimationIntensity::Chaotic => Config {
            sequencing: Sequencing {
                force_right_every_lines: 3,
                short_line_carry_chance: 0.36,
                side_sequence: CHAOTIC_SIDES,
                side_flip_chance: 0.42,
                random_emo_chance: 0.22,
                min_lines_between_random_emos: 2,
                max_random_emo_ratio: 1.0 / 6.0,
            },
            motion: Motion {
                row_enter_y: 30.0,
                row_enter_scale: 0.968,
                row_enter_duration: 0.38,
                row_exit_y: -26.0,
                row_exit_scale: 0.94,
                row_exit_duration: 0.28,
                avatar_spring: [360.0, 24.0, 0.68],
                active_scale: 1.18,
                passed_scale: 0.88,
                passed_opacity: 0.76,
                active_font_multiplier: 1.4,
                inactive_font_multiplier: 0.92,
                active_padding_x: 22.0,
                active_padding_y: 17.0,
                inactive_padding_x: 15.0,
                inactive_padding_y: 11.0,
                active_min_height: 68.0,
                inactive_min_height: 42.0,
                glow_opacity: 0.52,
                glow_duration: 1.35,
                glow_right_alpha: 0.42,
                glow_left_alpha: 0.24,
                active_shadow_alpha: 0.42,
                emo_active_size: 178.0,
                emo_inactive_size: 122.0,
                emo_enter_scale: 0.54,
                emo_size_transition_duration: 0.28,
            },
        },
        AnimationIntensity::Normal => Config {
            sequencing: Sequencing {
                force_right_every_lines: 5,
                short_line_carry_chance: 0.68,
                side_sequence: NORMAL_SIDES,
                side_flip_chance: 0.18,
                random_emo_chance: 0.1,
                min_lines_between_random_emos: 3,
                max_random_emo_ratio: 1.0 / 8.0,
            },
            motion: Motion {
                row_enter_y: 22.0,
                row_enter_scale: 0.98,
                row_enter_duration: 0.32,
                row_exit_y: -18.0,
                row_exit_scale: 0.965,
                row_exit_duration: 0.24,
                avatar_spring: [340.0, 28.0, 0.72],
                active_scale: 1.12,
                passed_scale: 0.92,
                passed_opacity: 0.82,
                active_font_multiplier: 1.34,
                inactive_font_multiplier: 0.94,
                active_padding_x: 20.0,
                active_padding_y: 16.0,
                inactive_padding_x: 16.0,
                inactive_padding_y: 12.0,
                active_min_height: 64.0,
                inactive_min_height: 44.0,
                glow_opacity: 0.4,
                glow_duration: 1.8,
                glow_right_alpha: 0.34,
                glow_left_alpha: 0.18,
                active_shadow_alpha: 0.34,
                emo_active_size: 160.0,
                emo_inactive_size: 110.0,
                emo_enter_scale: 0.6,
                emo_size_transition_duration: 0.25,
            },
        },
    }
}
