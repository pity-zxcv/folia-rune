// How a little doing moves the figure: the mood's pose with the doing's hands,
// eyes, mouth, feet and hops laid over it.

use super::mood::{Arms, Eyes, Pose, REST};
use super::pet::{Doing, EDGE, TrickId};

fn cycle(c: f64, per: f64, count: i32) -> i32 {
    (c / per).floor() as i32 % count
}

fn patch(mut pose: Pose, d: Doing, hands: bool) -> Pose {
    let c = d.clock;
    match d.id {
        TrickId::Stretch => {
            pose.arms = Arms::Up;
            pose.eyes = Eyes::Closed;
            pose.mouth = d.age > d.length * 0.35 && d.age < d.length * 0.7;
        }
        TrickId::Yawn => {
            pose.arms = if hands { Arms::Mouth } else { Arms::Down };
            pose.eyes = Eyes::Closed;
            pose.mouth = c % 2.2 < 1.6;
        }
        TrickId::SwingLegs => {
            pose.low = 2;
            pose.kick = if cycle(c, 0.4, 2) != 0 { 1 } else { -1 };
            pose.gaze = Some([0.0, 1.0, 0.0, -1.0][cycle(c, 1.6, 4) as usize]);
        }
        TrickId::LookAround => {
            pose.gaze = Some([-1.0, -1.0, 0.0, 1.0, 1.0, 0.0][cycle(c, 0.6, 6) as usize]);
            pose.up = cycle(c, 1.8, 3) == 2;
        }
        TrickId::Scratch => {
            pose.arms = Arms::Head;
            pose.side = cycle(c, 0.15, 2);
            pose.eyes = if cycle(c, 1.0, 3) == 1 { Eyes::Closed } else { Eyes::Auto };
        }
        TrickId::RubEyes => {
            pose.arms = Arms::Eyes;
            pose.side = cycle(c, 0.2, 2);
            pose.eyes = Eyes::Closed;
        }
        TrickId::Doze => {
            pose.eyes = Eyes::Closed;
            pose.dip = if (c * 1.4).sin() > 0.2 { 1 } else { 0 };
            pose.arms = if hands { Arms::Hold } else { Arms::Down };
        }
        TrickId::Read => {
            pose.arms = if hands { Arms::Hold } else { Arms::Down };
            pose.eyes = Eyes::Down;
        }
        TrickId::Drink => {
            let sip = hands && c % 2.6 > 1.5;
            pose.arms = if hands { if sip { Arms::Mouth } else { Arms::Hold } } else { Arms::Down };
            pose.eyes = if sip { Eyes::Closed } else { Eyes::Auto };
        }
        TrickId::Hum => {
            pose.eyes = if cycle(c, 1.2, 3) != 0 { Eyes::Closed } else { Eyes::Auto };
            pose.mouth = cycle(c, 0.5, 2) == 1;
            pose.gaze = Some(if cycle(c, 0.8, 2) != 0 { 1.0 } else { -1.0 });
        }
        TrickId::Bubbles => {
            pose.mouth = c % 1.4 < 0.4;
            pose.up = true;
        }
        TrickId::Yoyo => {
            pose.arms = Arms::Out;
            pose.eyes = Eyes::Down;
            pose.side = cycle(c, 0.45, 2);
        }
        TrickId::Juggle => {
            pose.arms = Arms::Hold;
            pose.up = true;
        }
        TrickId::PaperPlane => {
            if c < 0.9 {
                pose.arms = Arms::Hold;
                pose.eyes = Eyes::Down;
            } else if c < 1.4 {
                pose.arms = Arms::Out;
                pose.gaze = Some(1.0);
            } else {
                pose.gaze = Some(1.0);
                pose.up = true;
            }
        }
        TrickId::Butterfly => {
            let hop = c % 1.8 > 1.3;
            pose.gaze = Some(if (c * 2.0 + d.variant * 6.0).sin() > 0.0 { 1.0 } else { -1.0 });
            pose.up = true;
            pose.air = if hop { 1 } else { 0 };
            pose.arms = if hop { Arms::Up } else { Arms::Down };
        }
        TrickId::KickStone => {
            if c > 0.8 && c < 1.15 {
                pose.kick = 1;
                pose.step = 3;
                pose.gaze = Some(1.0);
            } else {
                pose.eyes = if c < 0.8 { Eyes::Down } else { Eyes::Auto };
                pose.gaze = Some(1.0);
            }
        }
        TrickId::Tinker => {
            pose.arms = if c % 1.2 < 0.7 { Arms::Out } else { Arms::Down };
            pose.gaze = Some(1.0);
        }
        TrickId::Spin => {
            pose.flip = cycle(c, 0.2, 2) == 1;
            pose.air = cycle(c, 0.4, 2);
        }
        TrickId::Umbrella => {
            pose.arms = if hands { Arms::Head } else { Arms::Down };
            pose.side = 0;
            pose.up = true;
        }
        TrickId::Stargaze => pose.up = true,
        TrickId::SmellFlower => {
            pose.arms = Arms::Mouth;
            pose.eyes = if c > 0.6 { Eyes::Closed } else { Eyes::Auto };
        }
        TrickId::PetCat => {
            pose.arms = if c % 1.0 < 0.6 { Arms::Low } else { Arms::Out };
            pose.eyes = Eyes::Down;
            pose.gaze = Some(1.0);
        }
        TrickId::CatchSnow => {
            pose.arms = Arms::Out;
            pose.up = c % 2.0 < 1.2;
            pose.eyes = if c % 2.0 < 1.2 { Eyes::Auto } else { Eyes::Down };
        }
        TrickId::MoonGaze => pose.up = true,
        TrickId::Kite => {
            pose.arms = Arms::Up;
            pose.up = true;
            pose.gaze = Some(1.0);
            pose.side = cycle(c, 0.7, 2);
        }
        TrickId::HeartHands => {
            pose.arms = Arms::Chest;
            pose.eyes = Eyes::Closed;
        }
        TrickId::Sunglasses => {
            pose.gaze = Some(0.0);
            pose.up = false;
        }
        TrickId::BirdOnHead => {
            pose.up = true;
            pose.gaze = Some(if cycle(c, 1.5, 2) != 0 { 1.0 } else { 0.0 });
        }
        TrickId::Fireflies => {
            pose.gaze = Some((c * 1.3 + d.variant * 6.0).sin().round());
            pose.up = (c * 1.3).cos() > 0.0;
        }
        TrickId::Fish => {
            pose.arms = Arms::Hold;
            pose.eyes = if c % 1.6 < 0.8 { Eyes::Down } else { Eyes::Auto };
        }
        TrickId::WaveBye => {
            pose.arms = Arms::Wave;
            pose.side = cycle(c, 0.3, 2);
        }
    }
    pose
}

/// A doing in its in or out stretch, or none: the hands down, a crouch, no hop.
pub fn edge_of(d: Doing) -> bool {
    d.age < EDGE || d.length - d.age < EDGE
}

/// The pose to draw: the mood's, with the doing laid over it.
pub fn perform(pose: Pose, d: Option<Doing>, hands: bool) -> Pose {
    let Some(d) = d else { return pose };
    let base = Pose { dip: 0, step: 0, ..pose };
    if edge_of(d) {
        let low = if d.id == TrickId::SwingLegs && pose.low < 2 { 1 } else { pose.low };
        return Pose { low, air: if low > 0 { 0 } else { pose.air }, ..base };
    }
    let before_air = patch(REST, d, hands).air;
    let mut merged = patch(base, d, hands);
    merged.air = pose.air.max(before_air);
    if !hands {
        merged.arms = pose.arms;
    }
    if d.id != TrickId::SwingLegs {
        merged.low = pose.low;
    }
    if merged.low > 0 {
        merged.air = 0;
        merged.dip = 0;
    }
    merged
}
