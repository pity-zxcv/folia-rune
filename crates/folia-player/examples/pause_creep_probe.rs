// pause-creep probe: load, play 2s, pause, sample position for 6s
use std::path::Path;
use std::time::Duration;
use folia_player::Player;
fn main() {
    let path = std::env::args().nth(1).expect("usage: probe <file>");
    let mut player = Player::new().expect("open output");
    player.set_volume(1.0);
    player.load(Path::new(&path));
    std::thread::sleep(Duration::from_millis(500));
    for _ in 0..8 { player.maintain_output().ok(); std::thread::sleep(Duration::from_millis(250)); }
    player.pause();
    std::thread::sleep(Duration::from_millis(300));
    let mut last = 0.0f64;
    for i in 0..24 {
        player.maintain_output().ok();
        std::thread::sleep(Duration::from_millis(250));
        let st = player.status();
        let drift = st.position - last;
        last = st.position;
        println!("{} state={:?} pos={:.4} drift250ms={:+.4}", i, st.state, st.position, drift);
    }
}
