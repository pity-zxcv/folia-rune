//! Fixture verification for `plan_flight` (the piece composition of a morph
//! flight) against captured upstream `morphFlight.ts` output. The upstream
//! fixture records DOM string forms (`translate(...) scale(...)`) because
//! that is what upstream emits; the port is numeric, so the strings are
//! parsed back to numbers — agreement within 1e-3 is exact equality of the
//! underlying math after upstream's 4-decimal string rounding.

use folia_ui_rune::morph_flight::*;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../tests/morphPlanFixture.json")).expect("fixture json")
}

fn close(actual: f32, expected: f64, label: &str) {
    let diff = (actual as f64 - expected).abs();
    assert!(diff <= 1e-3, "{label}: actual {actual} vs expected {expected}");
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect { x, y, width, height }
}

fn frame(x: f32, y: f32, width: f32, height: f32, radius: f32) -> FlightFrame {
    FlightFrame {
        rect: rect(x, y, width, height),
        radius,
        background: "rgb(20, 20, 24)".into(),
        border: "1px solid rgb(255, 255, 255)".into(),
        shadow: "0 8px 24px rgba(0,0,0,0.4)".into(),
        edge: "rgb(240, 240, 245)".into(),
    }
}

fn title(x: f32, y: f32, width: f32, height: f32, text: &str, font_size: f32) -> FlightTitle {
    FlightTitle { rect: rect(x, y, width, height), text: text.into(), width: width * 1.2, height, font_size }
}

/// Parse `translate(Xpx, Ypx) scale(S)` or `translate(Xpx, Ypx) scale(SX, SY)`.
fn parse_transform(css: &str) -> (f32, f32, f32, f32) {
    let inner = css.strip_prefix("translate(").expect("translate prefix");
    let (x, rest) = inner.split_once("px, ").expect("x split");
    let (y, rest) = rest.split_once("px) scale(").expect("y split");
    let scales = rest.strip_suffix(')').expect("scale suffix");
    let (sx, sy) = match scales.split_once(", ") {
        Some((a, b)) => (a, b),
        None => (scales, scales),
    };
    (x.parse().unwrap(), y.parse().unwrap(), sx.parse().unwrap(), sy.parse().unwrap())
}

fn check_keys(actual: &[(f32, f32)], expected: &Value, label: &str) {
    let want = expected.as_array().unwrap();
    assert_eq!(actual.len(), want.len(), "{label} key count");
    for (&(offset, opacity), key) in actual.iter().zip(want.iter()) {
        close(offset, key["offset"].as_f64().unwrap(), &format!("{label} offset"));
        close(opacity, key["opacity"].as_f64().unwrap(), &format!("{label} opacity"));
    }
}

fn check_move_endpoints(samples: &[TitleSample], first: &Value, last: &Value, label: &str) {
    let (fx, fy, fs, fsy) = parse_transform(first["transform"].as_str().unwrap());
    assert!((fs - fsy).abs() < 1e-6, "{label} uniform scale");
    let head = samples.first().unwrap();
    close(head.x, fx as f64, &format!("{label} first x"));
    close(head.y, fy as f64, &format!("{label} first y"));
    close(head.scale, fs as f64, &format!("{label} first scale"));
    let (lx, ly, ls, _) = parse_transform(last["transform"].as_str().unwrap());
    let tail = samples.last().unwrap();
    close(tail.x, lx as f64, &format!("{label} last x"));
    close(tail.y, ly as f64, &format!("{label} last y"));
    close(tail.scale, ls as f64, &format!("{label} last scale"));
}

fn full_card() -> FlightCard {
    FlightCard {
        rect: rect(100.0, 200.0, 160.0, 160.0),
        radius: 12.0,
        frame: Some(frame(96.0, 196.0, 168.0, 210.0, 16.0)),
        title: Some(title(100.0, 372.0, 160.0, 20.0, "Leaving", 13.0)),
        shade: Some("linear-gradient(rgba(0,0,0,0.3), rgba(0,0,0,0.6))".into()),
    }
}

fn landed_card() -> FlightCard {
    FlightCard {
        rect: rect(400.0, 80.0, 300.0, 300.0),
        radius: 16.0,
        frame: Some(frame(394.0, 74.0, 312.0, 356.0, 20.0)),
        title: Some(title(400.0, 392.0, 300.0, 26.0, "Arriving", 17.0)),
        shade: Some("linear-gradient(rgba(0,0,0,0.3), rgba(0,0,0,0.6))".into()),
    }
}

fn bare_from() -> FlightCard {
    FlightCard { rect: rect(50.0, 60.0, 120.0, 120.0), radius: 8.0, frame: None, title: None, shade: Some("shadeA".into()) }
}

fn framed_to() -> FlightCard {
    FlightCard {
        rect: rect(300.0, 100.0, 240.0, 240.0),
        radius: 14.0,
        frame: Some(frame(294.0, 94.0, 252.0, 290.0, 18.0)),
        title: None,
        shade: None,
    }
}

#[test]
fn both_ends_composition_matches_upstream() {
    let f = fixture();
    let want = &f["bothEnds"];
    let plan = plan_flight(&full_card(), &landed_card());

    // Both ends draw a frame and a shade: neither fades; the frame edge swells.
    let frame = plan.frame.as_ref().expect("frame flight");
    assert!(frame.fade.is_none(), "stays frame has no fade");
    assert!(want["frameFade"].is_null());
    check_keys(&frame.edge_keys, &want["frameEdge"], "frameEdge");
    assert!(plan.shade.as_ref().unwrap().fade.is_none(), "both-shaded flight keeps the shade");
    assert!(want["shadeFade"].is_null());

    // The carrier is laid out at the target end.
    close(plan.cover.rect.x, want["coverRect"]["x"].as_f64().unwrap(), "cover x");
    close(plan.cover.radius, want["coverRadius"].as_f64().unwrap(), "cover radius");
    close(frame.flight.rect.x, want["frameRect"]["x"].as_f64().unwrap(), "frame rect x");
    close(frame.flight.rect.width, want["frameRect"]["width"].as_f64().unwrap(), "frame rect width");
    close(frame.flight.radius, want["frameRadius"].as_f64().unwrap(), "frame radius");

    // Titles crossfade in the TURN window.
    check_keys(&plan.leaving_title.as_ref().unwrap().fade, &want["leavingFade"], "leavingFade");
    check_keys(&plan.arriving_title.as_ref().unwrap().fade, &want["arrivingFade"], "arrivingFade");
    check_move_endpoints(&plan.leaving_title.as_ref().unwrap().move_samples, &want["leavingFirst"], &want["leavingLast"], "leavingTitle");
    check_move_endpoints(&plan.arriving_title.as_ref().unwrap().move_samples, &want["arrivingFirst"], &want["arrivingLast"], "arrivingTitle");

    // Frame box first sample (transform-string parsed) and corner ellipse.
    let (bx, by, bsx, bsy) = parse_transform(want["frameBoxFirst"]["transform"].as_str().unwrap());
    let first = frame.flight.samples.first().unwrap();
    close(first.x, bx as f64, "frame box first x");
    close(first.y, by as f64, "frame box first y");
    close(first.scale_x, bsx as f64, "frame box first scaleX");
    close(first.scale_y, bsy as f64, "frame box first scaleY");
    let corners = want["frameCornersFirst"]["borderRadius"].as_str().unwrap();
    let (rx, rest) = corners.split_once("px / ").expect("corner rx split");
    let ry = rest.strip_suffix("px").expect("corner ry suffix");
    let first_corner = frame.flight.corners.first().unwrap();
    close(first_corner.radius_x, rx.parse::<f64>().unwrap(), "corner rx");
    close(first_corner.radius_y, ry.parse::<f64>().unwrap(), "corner ry");
}

#[test]
fn frame_comes_and_shade_goes_match_upstream() {
    let f = fixture();
    let want = &f["frameComes"];
    let plan = plan_flight(&bare_from(), &framed_to());
    let frame = plan.frame.as_ref().expect("frame flight");
    check_keys(frame.fade.as_ref().expect("comes fade"), &want["fade"], "comesFade");
    check_keys(&frame.edge_keys, &want["edge"], "comesEdge");
    check_keys(plan.shade.as_ref().unwrap().fade.as_ref().expect("shade goes"), &want["shadeFade"], "shadeFade");
    close(frame.flight.rect.x, want["frameRect"]["x"].as_f64().unwrap(), "frame rect x");
    close(frame.flight.rect.width, want["frameRect"]["width"].as_f64().unwrap(), "frame rect width");
    // No titles at either end: no title pieces at all.
    assert!(plan.leaving_title.is_none());
    assert!(plan.arriving_title.is_none());
}

#[test]
fn frame_goes_and_shade_comes_match_upstream() {
    let f = fixture();
    let want = &f["frameGoes"];
    let mut from = bare_from();
    from.frame = Some(frame(46.0, 56.0, 128.0, 160.0, 12.0));
    from.shade = None;
    let mut to = framed_to();
    to.frame = None;
    to.shade = Some("shadeB".into());
    let plan = plan_flight(&from, &to);
    let frame = plan.frame.as_ref().expect("frame flight");
    check_keys(frame.fade.as_ref().expect("goes fade"), &want["fade"], "goesFade");
    check_keys(&frame.edge_keys, &want["edge"], "goesEdge");
    check_keys(plan.shade.as_ref().unwrap().fade.as_ref().expect("shade comes"), &want["shadeFade"], "shadeFade");
    // The frame's target end falls back to the picture's own box.
    close(frame.flight.rect.x, want["frameRect"]["x"].as_f64().unwrap(), "frame rect x");
    close(frame.flight.rect.width, want["frameRect"]["width"].as_f64().unwrap(), "frame rect width");
}

#[test]
fn carried_titles_match_upstream() {
    let f = fixture();

    // Title only at the source: the landing anchor is carried on the picture,
    // and the leaving title fades out over COMES rather than crossfading.
    let want = &f["carriedTitle"];
    let mut from = bare_from();
    from.title = Some(title(50.0, 190.0, 120.0, 18.0, "OnlyLeaving", 12.0));
    let plan = plan_flight(&from, &framed_to());
    let leaving = plan.leaving_title.as_ref().expect("leaving title");
    check_move_endpoints(&leaving.move_samples, &want["leavingFirst"], &want["leavingLast"], "carriedLeaving");
    check_keys(&leaving.fade, &want["leavingFade"], "carriedLeavingFade");
    assert!(plan.arriving_title.is_none(), "no arriving title without a target title");

    // Title only at the target: the leaving anchor is carried backwards.
    let want = &f["carriedBack"];
    let mut to = framed_to();
    to.title = Some(title(300.0, 350.0, 240.0, 22.0, "OnlyArriving", 15.0));
    let plan = plan_flight(&bare_from(), &to);
    let arriving = plan.arriving_title.as_ref().expect("arriving title");
    check_move_endpoints(&arriving.move_samples, &want["arrivingFirst"], &want["arrivingLast"], "carriedArriving");
    check_keys(&arriving.fade, &want["arrivingFade"], "carriedArrivingFade");
    assert!(plan.leaving_title.is_none(), "no leaving title without a source title");
}

#[test]
fn anchor_math_matches_upstream() {
    let f = fixture();
    let want = &f["titleAnchor"];
    let anchor = title_anchor(10.0, 20.0, 200.0, 250.0, 14.0);
    close(anchor.x, want["x"].as_f64().unwrap(), "anchor x");
    close(anchor.y, want["y"].as_f64().unwrap(), "anchor y");
    close(anchor.size, want["size"].as_f64().unwrap(), "anchor size");

    let want = &f["titleAnchorCarried"];
    let carried = title_anchor_carried(anchor, rect(100.0, 100.0, 160.0, 160.0), rect(400.0, 80.0, 320.0, 320.0));
    close(carried.x, want["x"].as_f64().unwrap(), "carried x");
    close(carried.y, want["y"].as_f64().unwrap(), "carried y");
    close(carried.size, want["size"].as_f64().unwrap(), "carried size");
}
