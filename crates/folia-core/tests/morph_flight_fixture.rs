//! Fixture comparison of the morph flight math against the captured upstream
//! truth (morphFlightFixture.json).

use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("morphFlightFixture.json")).expect("fixture parses")
}

fn num(value: &Value) -> f64 {
    value.as_f64().expect("number")
}

fn rect(value: &Value) -> folia_core::morph::MorphRect {
    folia_core::morph::MorphRect {
        x: num(&value["x"]),
        y: num(&value["y"]),
        width: num(&value["width"]),
        height: num(&value["height"]),
    }
}

fn close(a: f64, b: f64, ctx: &str) {
    assert!((a - b).abs() < 1e-9, "{ctx}: {a} vs {b}");
}

#[test]
fn progress_matches() {
    let fixture = fixture();
    for case in fixture["progress"].as_array().unwrap() {
        close(
            folia_core::morph::flight_progress(num(&case["time"])),
            num(&case["value"]),
            "progress",
        );
    }
}

#[test]
fn box_keyframes_match() {
    let fixture = fixture();
    for case in fixture["boxes"].as_array().unwrap() {
        let source = rect(&case["source"]["rect"]);
        let target = rect(&case["target"]["rect"]);
        let (box_keys, corners) = folia_core::morph::flight_box_keyframes(
            source,
            num(&case["source"]["radius"]),
            target,
            num(&case["target"]["radius"]),
        );
        let expected_box = case["result"]["box"].as_array().unwrap();
        assert_eq!(box_keys.len(), expected_box.len());
        for (got, expected) in box_keys.iter().zip(expected_box) {
            close(got.0, num(&expected["offset"]), "box offset");
            assert_eq!(&got.1, expected["transform"].as_str().unwrap(), "box transform");
        }
        let expected_corners = case["result"]["corners"].as_array().unwrap();
        assert_eq!(corners.len(), expected_corners.len());
        for (got, expected) in corners.iter().zip(expected_corners) {
            close(got.0, num(&expected["offset"]), "corner offset");
            assert_eq!(&got.1, expected["borderRadius"].as_str().unwrap(), "corner radius");
        }
    }
}

#[test]
fn picture_keyframes_match() {
    let fixture = fixture();
    for case in fixture["pictures"].as_array().unwrap() {
        let source = rect(&case["source"]);
        let target = rect(&case["target"]);
        let (picture, image) = folia_core::morph::flight_picture_keyframes(source, target, num(&case["proportions"]));
        close(picture.x, num(&case["result"]["picture"]["x"]), "pic x");
        close(picture.y, num(&case["result"]["picture"]["y"]), "pic y");
        close(picture.width, num(&case["result"]["picture"]["width"]), "pic w");
        close(picture.height, num(&case["result"]["picture"]["height"]), "pic h");
        let expected = case["result"]["image"].as_array().unwrap();
        assert_eq!(image.len(), expected.len());
        for (got, expected) in image.iter().zip(expected) {
            close(got.0, num(&expected["offset"]), "image offset");
            assert_eq!(&got.1, expected["transform"].as_str().unwrap(), "image transform");
        }
    }
}

#[test]
fn fades_match() {
    let fixture = fixture();
    for case in fixture["fades"].as_array().unwrap() {
        let args = case["args"].as_array().unwrap();
        let got = folia_core::morph::flight_fade(num(&args[0]), num(&args[1]), num(&args[2]), num(&args[3]));
        let expected = case["result"].as_array().unwrap();
        assert_eq!(got.len(), expected.len(), "fade len");
        for ((offset, opacity), expected) in got.iter().zip(expected) {
            close(*offset, num(&expected["offset"]), "fade offset");
            close(*opacity, num(&expected["opacity"]), "fade opacity");
        }
    }
    let turn = folia_core::morph::flight_turn();
    for (got_keys, expected_keys) in [(turn.0, fixture["turn"]["leaving"].clone()), (turn.1, fixture["turn"]["arriving"].clone())] {
        let expected = expected_keys.as_array().unwrap();
        assert_eq!(got_keys.len(), expected.len());
        for ((offset, opacity), expected) in got_keys.iter().zip(expected) {
            close(*offset, num(&expected["offset"]), "turn offset");
            close(*opacity, num(&expected["opacity"]), "turn opacity");
        }
    }
}

#[test]
fn title_anchors_match() {
    let fixture = fixture();
    for case in fixture["titles"].as_array().unwrap() {
        if let Some(title) = case.get("title") {
            let got = folia_core::morph::title_anchor(
                rect(&title["rect"]),
                num(&title["width"]),
                num(&title["fontSize"]),
            );
            close(got.x, num(&case["result"]["x"]), "anchor x");
            close(got.y, num(&case["result"]["y"]), "anchor y");
            close(got.size, num(&case["result"]["size"]), "anchor size");
        }
        if let Some(carried) = case.get("carried") {
            let anchor = folia_core::morph::MorphTitleAnchor {
                x: num(&carried["anchor"]["x"]),
                y: num(&carried["anchor"]["y"]),
                size: num(&carried["anchor"]["size"]),
            };
            let got = folia_core::morph::title_anchor_carried(anchor, rect(&carried["cover"]), rect(&carried["coverThere"]));
            close(got.x, num(&case["result"]["x"]), "carried x");
            close(got.y, num(&case["result"]["y"]), "carried y");
            close(got.size, num(&case["result"]["size"]), "carried size");
        }
    }
}

#[test]
fn title_keyframes_match() {
    let fixture = fixture();
    for case in fixture["titleKeys"].as_array().unwrap() {
        let from = folia_core::morph::MorphTitleAnchor {
            x: num(&case["from"]["x"]),
            y: num(&case["from"]["y"]),
            size: num(&case["from"]["size"]),
        };
        let to = folia_core::morph::MorphTitleAnchor {
            x: num(&case["to"]["x"]),
            y: num(&case["to"]["y"]),
            size: num(&case["to"]["size"]),
        };
        let got = folia_core::morph::flight_title_keyframes(from, to, num(&case["fontSize"]));
        let expected = case["result"].as_array().unwrap();
        assert_eq!(got.len(), expected.len());
        for ((offset, transform), expected) in got.iter().zip(expected) {
            close(*offset, num(&expected["offset"]), "title keyframe offset");
            assert_eq!(transform, expected["transform"].as_str().unwrap(), "title transform");
        }
    }
}

#[test]
fn constants_match() {
    let fixture = fixture();
    assert_eq!(folia_core::morph::FLIGHT_MS, fixture["flightMs"].as_u64().unwrap());
    assert_eq!(folia_core::morph::HANDOVER_MS, fixture["handoverMs"].as_u64().unwrap());
}
