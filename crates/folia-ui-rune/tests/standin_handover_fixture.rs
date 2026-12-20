//! Fixture verification for artwork identity and handover-kind decisions
//! against captured upstream output, plus scenario tests of the handover
//! readiness state machine (upstream `handOverStandIn`).

use std::time::Instant;

use folia_ui_rune::morph::{MorphRect, handover_kind, same_artwork, HandoverKind};
use folia_ui_rune::morph_handover::{HandoverPoll, HandoverReadiness, HandoverStage, GIVES_WAY_AFTER_MS};
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/morphPlanFixture.json")).expect("fixture json")
}

fn rect(v: &Value) -> MorphRect {
    MorphRect::new(v["x"].as_f64().unwrap() as f32, v["y"].as_f64().unwrap() as f32, v["width"].as_f64().unwrap() as f32, v["height"].as_f64().unwrap() as f32)
}

#[test]
fn same_artwork_matches_upstream_fixture() {
    let f = fixture();
    for entry in f["sameArtwork"].as_array().unwrap() {
        let a = entry["a"].as_str().unwrap();
        let b = entry["b"].as_str().unwrap();
        let want = entry["want"].as_bool().unwrap();
        assert_eq!(same_artwork(Some(a), Some(b)), want, "same_artwork({a}, {b})");
    }
}

/// The production-semantics cases of upstream `standInHandover.test.ts`
/// (`@builtin-sources`: the covers@1 rules of the builtin sources are
/// registered). The port implements those rules unconditionally because the
/// production host always has them.
#[test]
fn same_artwork_matches_upstream_unit_suite() {
    // QQ album covers at any size bucket, including the original spelling.
    let qq = |size: &str| format!("https://y.gtimg.cn/music/photo_new/T002{size}M000album-mid.jpg");
    assert!(same_artwork(Some(&qq("R300x300")), Some(&qq("R800x800"))));
    assert!(same_artwork(Some(&qq("")), Some(&qq("R800x800"))));
    assert!(!same_artwork(Some(&qq("R300x300")), Some("https://y.gtimg.cn/music/photo_new/T002R300x300M000other-mid.jpg")));
    // NetEase hosts fold; the scheme normalizes to https.
    let netease = "https://p1.music.126.net/6y-UleORITEDbvrOLV0Q8A==/5639395138885805.jpg";
    assert!(same_artwork(Some(netease), Some(&netease.replace("p1.", "p2."))));
    assert!(same_artwork(Some(&netease.replace("https:", "http:")), Some(netease)));
    assert!(!same_artwork(Some(netease), Some("https://p1.music.126.net/6y-UleORITEDbvrOLV0Q8A==/109951163.jpg")));
    // YouTube Music covers: any size ending.
    let art = "https://lh3.googleusercontent.com/AbC-dEf_123";
    assert!(same_artwork(Some(&format!("{art}=w226-h226-l90-rj")), Some(&format!("{art}=w544-h544-l90-rj"))));
    assert!(same_artwork(Some(&format!("{art}=w226-h226-l90-rj")), Some(&format!("{art}=s576"))));
    assert!(same_artwork(Some(&format!("{art}=w576")), Some(art)));
    assert!(same_artwork(
        Some("https://yt3.ggpht.com/avatar=s88-c-k-c0x00ffffff-no-rj"),
        Some("https://yt3.ggpht.com/avatar=s176-c-k-c0x00ffffff-no-rj")
    ));
    assert!(!same_artwork(Some(&format!("{art}=w226-h226-l90-rj")), Some("https://lh3.googleusercontent.com/AbC-dEf_124=w226-h226-l90-rj")));
    // YouTube video stills.
    assert!(same_artwork(
        Some("https://i.ytimg.com/vi/m9SMT5ipbxk/hqdefault.jpg?sqp=cut&rs=signature"),
        Some("https://i.ytimg.com/vi/m9SMT5ipbxk/mqdefault.jpg")
    ));
    assert!(same_artwork(
        Some("https://i.ytimg.com/vi_webp/m9SMT5ipbxk/hqdefault.webp"),
        Some("https://i9.ytimg.com/vi/m9SMT5ipbxk/hq720.jpg")
    ));
    assert!(!same_artwork(
        Some("https://i.ytimg.com/vi/m9SMT5ipbxk/hqdefault.jpg"),
        Some("https://i.ytimg.com/vi/ZRtdQ81jPUQ/hqdefault.jpg")
    ));
    // KuGou, Navidrome and local covers converge across sizes.
    assert!(same_artwork(
        Some("https://imge.kugou.com/stdmusic/150/20200101/abc.jpg"),
        Some("https://imge.kugou.com/stdmusic/512/20200101/abc.jpg")
    ));
    assert!(same_artwork(
        Some("https://music.example/rest/getCoverArt?id=al-7&size=300"),
        Some("https://music.example/rest/getCoverArt?id=al-7&size=512")
    ));
    assert!(!same_artwork(
        Some("https://music.example/rest/getCoverArt?id=al-7&size=300"),
        Some("https://music.example/rest/getCoverArt?id=al-8&size=300")
    ));
    assert!(same_artwork(Some("folia-cover://local/abc?size=512"), Some("folia-cover://local/abc?size=1024")));
    // Data URIs compare whole.
    let blue = "data:image/svg+xml,%3Csvg%20fill%3D%22blue%22%2F%3E";
    assert!(same_artwork(Some(blue), Some(blue)));
    assert!(!same_artwork(Some(blue), Some("data:image/svg+xml,%3Csvg%20fill%3D%22green%22%2F%3E")));
    // Missing pictures are no artwork.
    assert!(!same_artwork(None, None));
    assert!(!same_artwork(Some(""), Some("https://lh3.googleusercontent.com/art=w226")));
    assert!(!same_artwork(Some("https://lh3.googleusercontent.com/art=w226"), None));
}

#[test]
fn handover_kind_matches_upstream_fixture() {
    let f = fixture();
    for entry in f["handoverKind"].as_array().unwrap() {
        let hero = if entry["hero"].is_null() { None } else { Some(rect(&entry["hero"])) };
        let want = match entry["want"].as_str().unwrap() {
            "turn" => HandoverKind::Turn,
            "plain" => HandoverKind::Plain,
            _ => HandoverKind::Alone,
        };
        assert_eq!(handover_kind(rect(&entry["standIn"]), hero, entry["same"].as_bool().unwrap()), want);
    }
}

/// Upstream's own unit cases for the kind (centres, the 8px boundary).
#[test]
fn handover_kind_matches_upstream_unit_suite() {
    let at = |x: f32, y: f32, height: f32| MorphRect::new(x, y, 275.0, height);
    let stand_in = at(582.5, 343.75, 412.5);
    assert_eq!(handover_kind(stand_in, Some(at(582.5, 343.75, 412.5)), false), HandoverKind::Turn);
    assert_eq!(handover_kind(stand_in, Some(at(582.5, 323.75, 452.5)), false), HandoverKind::Turn);
    assert_eq!(handover_kind(stand_in, Some(at(582.5, 343.75, 412.5)), true), HandoverKind::Plain);
    assert_eq!(handover_kind(stand_in, Some(at(588.5, 348.75, 412.5)), false), HandoverKind::Turn);
    assert_eq!(handover_kind(stand_in, Some(at(589.5, 349.75, 412.5)), false), HandoverKind::Plain);
    assert_eq!(handover_kind(stand_in, Some(at(832.5, 343.75, 412.5)), false), HandoverKind::Plain);
    assert_eq!(handover_kind(stand_in, None, false), HandoverKind::Alone);
    assert_eq!(handover_kind(stand_in, None, true), HandoverKind::Alone);
}

// ---------------------------------------------------------------------------
// The readiness machine.
// ---------------------------------------------------------------------------

fn ms(instant: Instant, ms: u64) -> Instant {
    instant + std::time::Duration::from_millis(ms)
}

#[test]
fn starts_gives_way_after_landing_when_all_ready() {
    let t0 = Instant::now();
    // Picture complete, one artwork at both ends: likeness is known at once.
    let mut machine = HandoverReadiness::new(true, true, Some("https://x/a.jpg"), Some("https://x/a.jpg"), t0);
    assert_eq!(machine.stage(), HandoverStage::Waiting);
    machine.land(t0);
    // Half the carrier's dissolve (70 ms) must pass first.
    assert_eq!(machine.poll(ms(t0, 69)), HandoverPoll::Pending);
    assert_eq!(machine.poll(ms(t0, 70)), HandoverPoll::Start);
    assert!(machine.shows_same_picture());
    // Start is answered exactly once.
    assert_eq!(machine.poll(ms(t0, 200)), HandoverPoll::Pending);
}

#[test]
fn waits_for_the_picture_and_the_brief_likeness_wait() {
    let t0 = Instant::now();
    // Two different pictures whose likeness must be compared: unknown at first.
    let mut machine = HandoverReadiness::new(true, false, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.land(t0);
    // The landing timer alone never starts it: the picture has not settled.
    assert_eq!(machine.poll(ms(t0, 1000)), HandoverPoll::Pending);
    // The picture loads at 1 s: the likeness verdict is waited for 150 ms more.
    machine.picture_settled(ms(t0, 1000));
    assert_eq!(machine.poll(ms(t0, 1149)), HandoverPoll::Pending);
    assert_eq!(machine.poll(ms(t0, 1150)), HandoverPoll::Start);
    // The likeness never resolved: taken for a picture of the hero's own.
    assert!(!machine.shows_same_picture());
}

#[test]
fn picture_deadline_settles_the_picture_at_1200ms() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, false, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.land(t0);
    assert_eq!(machine.poll(ms(t0, 1199)), HandoverPoll::Pending);
    // At 1200 ms the picture is given up on; the likeness wait runs from then.
    assert_eq!(machine.poll(ms(t0, 1200)), HandoverPoll::Pending);
    assert_eq!(machine.poll(ms(t0, 1349)), HandoverPoll::Pending);
    assert_eq!(machine.poll(ms(t0, 1350)), HandoverPoll::Start);
}

#[test]
fn likeness_verdict_is_heeded_until_the_start() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, false, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.land(t0);
    machine.picture_settled(ms(t0, 100));
    // The verdict lands before the brief wait is out: the machine knows the
    // pictures are one, and the start follows immediately (all ready).
    machine.likeness_resolved(true);
    assert_eq!(machine.poll(ms(t0, 101)), HandoverPoll::Start);
    assert!(machine.shows_same_picture());
}

#[test]
fn late_likeness_verdict_still_updates_the_picture_answer() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, false, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.picture_settled(ms(t0, 100));
    // The brief wait expires with no verdict: taken for a different picture.
    assert_eq!(machine.poll(ms(t0, 250)), HandoverPoll::Pending);
    // The flight has not landed yet, so the late verdict is still heeded.
    machine.likeness_resolved(true);
    assert!(machine.shows_same_picture());
    machine.land(ms(t0, 300));
    assert_eq!(machine.poll(ms(t0, 300 + GIVES_WAY_AFTER_MS as u64)), HandoverPoll::Start);
    assert!(machine.shows_same_picture());
}

#[test]
fn verdict_after_the_start_is_not_heeded() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, true, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.land(t0);
    machine.likeness_resolved(false);
    assert_eq!(machine.poll(ms(t0, 70)), HandoverPoll::Start);
    machine.likeness_resolved(true);
    assert!(!machine.shows_same_picture());
}

#[test]
fn cancel_before_the_start_leaves_nothing_armed() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, true, Some("https://x/a.jpg"), Some("https://x/a.jpg"), t0);
    machine.land(t0);
    machine.cancel();
    assert_eq!(machine.poll(ms(t0, 500)), HandoverPoll::Pending);
    // A landing after the cancel is nothing.
    machine.land(ms(t0, 600));
    assert_eq!(machine.poll(ms(t0, 700)), HandoverPoll::Pending);
}

#[test]
fn repeated_landing_is_a_noop_and_heroless_pages_are_settled() {
    let t0 = Instant::now();
    let mut machine = HandoverReadiness::new(true, true, Some("https://x/a.jpg"), Some("https://x/b.jpg"), t0);
    machine.land(t0);
    machine.land(ms(t0, 30));
    machine.likeness_resolved(false);
    // The timer runs from the FIRST landing: 70 ms after t0, not after the
    // repeated call at t0+30.
    assert_eq!(machine.poll(ms(t0, 69)), HandoverPoll::Pending);
    assert_eq!(machine.poll(ms(t0, 70)), HandoverPoll::Start);

    // No picture element at all: settled from the start, likeness trivially
    // known only where an address is missing.
    let mut bare = HandoverReadiness::new(false, false, Some("https://x/a.jpg"), None, t0);
    bare.land(t0);
    assert_eq!(bare.poll(ms(t0, 70)), HandoverPoll::Start);
}
