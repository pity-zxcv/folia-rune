use folia_visualizer::styles::hanabi::burst_plan::{BurstEnv, plan_burst};
use folia_visualizer::styles::hanabi::color::HanabiPalette;
use folia_visualizer::styles::hanabi::types::{BurstEvent, BurstKind, BurstSpec, next_burst_instance};

fn num(v: f64) -> String {
    if v == 0.0 {
        return "0".to_owned();
    }
    let s = format!("{v:.15}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn main() {
    let kinds = [
        BurstKind::Kiku,
        BurstKind::Botan,
        BurstKind::Yanagi,
        BurstKind::Kamuro,
        BurstKind::Senrin,
        BurstKind::Ring,
        BurstKind::Heart,
        BurstKind::Star,
        BurstKind::Palm,
        BurstKind::Crossette,
        BurstKind::Strobe,
        BurstKind::Hachi,
        BurstKind::WillowRing,
        BurstKind::Mine,
    ];
    let palette = HanabiPalette {
        ink: 0,
        paper: 0,
        blocks: vec![],
        sparks: vec![0xff5555, 0xffd166, 0x7bdff2, 0xffffff, 0xff9a3c],
        accent: 0,
        glow: 0,
    };
    for test in
        [("normal", 80, 1.0, "hanabi-golden", 0.82, 0.17), ("small", 7, 0.5, "seed:with:unicode-花火", 1.0, 0.0)]
    {
        for kind in kinds {
            let event = BurstEvent {
                x: 100.0,
                y: 200.0,
                at: 5.0,
                spec: BurstSpec {
                    kind,
                    count: test.1,
                    radius: 0.3,
                    duration: 2.4,
                    colors: vec![0, 1, 2],
                    trail: 0.6,
                    twinkle: 0.5,
                },
                seed: test.3.to_owned(),
                instance: next_burst_instance(),
                scale: 1.0,
                squash: test.4,
                rotation: test.5,
            };
            let plan = plan_burst(&event, &palette, BurstEnv { unit: 720.0, amount: test.2 });
            let stars = plan.stars.iter().map(|s| format!(
                "{{\"x0\":{},\"y0\":{},\"vx\":{},\"vy\":{},\"drag\":{},\"fall\":{},\"start\":{},\"life\":{},\"size\":{},\"color\":{},\"endColor\":{},\"shift\":{},\"trailColor\":{},\"trail\":{},\"segments\":{},\"fadeTail\":{},\"strobe\":{},\"strobeFrom\":{},\"twinkle\":{},\"glitter\":{},\"spiral\":{},\"spin\":{},\"phase\":{},\"depth\":{},\"rank\":{},\"tex\":{}}}",
                num(s.x0), num(s.y0), num(s.vx), num(s.vy), num(s.drag), num(s.fall), num(s.start), num(s.life), num(s.size), s.color, s.end_color, num(s.shift), s.trail_color, num(s.trail), s.segments, num(s.fade_tail), num(s.strobe), num(s.strobe_from), num(s.twinkle), num(s.glitter), num(s.spiral), num(s.spin), num(s.phase), num(s.depth), num(s.rank), s.tex
            )).collect::<Vec<_>>().join(",");
            let flashes = plan
                .flashes
                .iter()
                .map(|f| {
                    format!(
                        "{{\"x\":{},\"y\":{},\"at\":{},\"size\":{},\"color\":{},\"life\":{}}}",
                        num(f.x),
                        num(f.y),
                        num(f.at),
                        num(f.size),
                        f.color,
                        num(f.life)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            println!(
                "{{\"case\":\"{}\",\"kind\":\"{}\",\"at\":{},\"end\":{},\"stars\":[{}],\"flashes\":[{}]}}",
                test.0,
                kind.as_str(),
                num(plan.at),
                num(plan.end),
                stars,
                flashes
            );
        }
    }
}
