//! Replicates upstream seam-target expectations from
//! `test/unit/library/bravais/bravaisCollectionModels.test.ts` (seam target
//! section) plus the home/poster/horizontal rules read verbatim from
//! bravaisSeamTarget.ts.

use folia_ui_rune::bravais::*;

fn base() -> BravaisSeamTargetInput {
    BravaisSeamTargetInput::new(LayerSurface::Collection, SeamLevel::Spine, 1440.0)
}

#[test]
fn form_panel_filter_priority_matches_upstream() {
    let mut input = base();
    input.form_open = true;
    input.panel_open = true;
    assert_eq!(resolve_seam_target(&input), (300.0, SeamContentVariant::Form));

    input.form_open = false;
    assert_eq!(resolve_seam_target(&input), (420.0, SeamContentVariant::Panel));

    input.viewport_width = 400.0;
    assert_eq!(resolve_seam_target(&input), (348.0, SeamContentVariant::Panel));

    input.viewport_width = 1440.0;
    input.level = SeamLevel::Hidden;
    assert_eq!(resolve_seam_target(&input), (0.0, SeamContentVariant::None));

    input = base();
    input.filter_open = true;
    assert_eq!(resolve_seam_target(&input), (300.0, SeamContentVariant::Full));

    input.level = SeamLevel::Hidden;
    assert_eq!(resolve_seam_target(&input), (300.0, SeamContentVariant::Full));

    assert_eq!(resolve_seam_target(&base()), (64.0, SeamContentVariant::Spine));

    // The home directory-tree panel is the same opening as the list panel.
    let mut home = base();
    home.surface = LayerSurface::Home;
    home.panel_open = true;
    home.level = SeamLevel::Full;
    assert_eq!(resolve_seam_target(&home), (420.0, SeamContentVariant::Panel));

    assert_eq!(resolve_panel_width(120.0), 160.0);
}

#[test]
fn poster_only_on_the_users_own_full_level() {
    let mut input = base();
    input.level = SeamLevel::Full;
    input.poster = true;
    assert_eq!(resolve_seam_target(&input), (resolve_poster_width(1440.0), SeamContentVariant::Poster));
    assert_eq!(resolve_poster_width(1440.0), 662.0);
    // The filter expansion falls back to the plain full seam.
    input.filter_open = true;
    assert_eq!(resolve_seam_target(&input), (300.0, SeamContentVariant::Full));
    // Spine level never posters.
    input.filter_open = false;
    input.level = SeamLevel::Spine;
    assert_eq!(resolve_seam_target(&input), (64.0, SeamContentVariant::Spine));
}

#[test]
fn home_wide_only_vertical_and_past_threshold() {
    let mut input = BravaisSeamTargetInput::new(LayerSurface::Home, SeamLevel::Full, 1100.0);
    assert_eq!(resolve_seam_target(&input), (272.0, SeamContentVariant::HomeWide));
    input.viewport_width = 1099.0;
    assert_eq!(resolve_seam_target(&input), (120.0, SeamContentVariant::Home));
    input.viewport_width = 1440.0;
    input.horizontal = true;
    assert_eq!(resolve_seam_target(&input), (72.0, SeamContentVariant::Home));
}

#[test]
fn search_expands_the_home_seam_except_while_hidden() {
    let mut input = BravaisSeamTargetInput::new(LayerSurface::Home, SeamLevel::Spine, 1440.0);
    input.search_open = true;
    assert_eq!(resolve_seam_target(&input), (300.0, SeamContentVariant::Search));
    input.horizontal = true;
    assert_eq!(resolve_seam_target(&input), (BRAVAIS_SEAM_ROW_FULL_HEIGHT, SeamContentVariant::Search));
    input.level = SeamLevel::Hidden;
    assert_eq!(resolve_seam_target(&input), (0.0, SeamContentVariant::None));
    // Search is a home-only variant: collections ignore the flag.
    let mut collection = base();
    collection.search_open = true;
    assert_eq!(resolve_seam_target(&collection), (64.0, SeamContentVariant::Spine));
}

#[test]
fn variant_widths_match_upstream() {
    assert_eq!(resolve_variant_width(SeamContentVariant::Form, 1440.0, Some('x')), 300.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::Form, 1440.0, Some('y')), 300.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::HomeWide, 1440.0, Some('x')), 272.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::Panel, 1440.0, Some('x')), 420.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::Poster, 1440.0, Some('x')), 662.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::Search, 1440.0, Some('y')), BRAVAIS_SEAM_ROW_FULL_HEIGHT);
    assert_eq!(resolve_variant_width(SeamContentVariant::Full, 1440.0, Some('x')), 300.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::Full, 1440.0, Some('y')), BRAVAIS_SEAM_ROW_FULL_HEIGHT);
    assert_eq!(resolve_variant_width(SeamContentVariant::Spine, 1440.0, Some('x')), 64.0);
    assert_eq!(resolve_variant_width(SeamContentVariant::None, 1440.0, Some('x')), 0.0);
}

#[test]
fn seam_content_identity_collapses_online_tabs_only() {
    // Collection layers key by themselves.
    assert_eq!(resolve_seam_content_identity("c", LayerSurface::Collection), "c");
    // Online-group home tabs share one identity.
    for tab in ["playlist", "radio", "albums", "explore"] {
        let key = format!("home:{}", tab);
        assert_eq!(resolve_seam_content_identity(&key, LayerSurface::Home), "home:online");
    }
    // Local-group tabs keep their own identity.
    assert_eq!(resolve_seam_content_identity("home:local", LayerSurface::Home), "home:local");
    assert_eq!(resolve_seam_content_identity("home:folia", LayerSurface::Home), "home:folia");
    assert!(is_online_home_tab("radio"));
    assert!(!is_online_home_tab("local"));
    assert_eq!(home_group_of_tab("explore"), "online");
    assert_eq!(home_group_of_tab("folia"), "folia");
}

#[test]
fn home_wide_tilts_as_home() {
    assert_eq!(resolve_bravais_tilt_page(SeamContentVariant::HomeWide), Some(TiltPage::Home));
    // The horizontal-row set does not include home-wide: it is always vertical.
    assert_eq!(resolve_seam_axis(SeamContentVariant::HomeWide, true), Some('x'));
    assert_eq!(resolve_seam_axis(SeamContentVariant::Home, true), Some('y'));
    assert_eq!(resolve_seam_axis(SeamContentVariant::Panel, true), Some('x'));
    assert_eq!(resolve_seam_axis(SeamContentVariant::None, true), None);
}
