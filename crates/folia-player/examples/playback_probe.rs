//! Manual diagnostic: play a file in shared mode on the default device and
//! print the status clock once per 500ms. Used for the real-hardware
//! playback-stall investigation (docs/migration/USABILITY.md).

use std::path::Path;
use std::time::{Duration, Instant};

use folia_player::Player;

fn main() {
    tracing_subscriber::fmt::init();
    let path = std::env::args().nth(1).expect("usage: playback_probe <file> [device]");
    let device = std::env::args().nth(2).filter(|a| !a.starts_with("--"));
    let mut player = Player::new_with_device(device.as_deref()).expect("open output");
    println!("device: {}", player.active_output_device());
    player.set_volume(1.0);
    if std::env::args().any(|a| a == "--at30") {
        player.load_input_at(Path::new(&path).to_owned().into(), 30.0);
    } else {
        player.load(Path::new(&path));
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        if !std::env::args().any(|a| a == "--no-maintain") { player.maintain_output().ok(); }
        std::thread::sleep(Duration::from_millis(500));
        let status = player.status();
        println!(
            "{:.1}s state={:?} pos={:.3} dur={:.3}",
            start.elapsed().as_secs_f64(),
            status.state,
            status.position,
            status.duration
        );
    }
}
