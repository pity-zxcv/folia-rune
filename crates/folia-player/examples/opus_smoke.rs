use std::sync::Arc;
use std::sync::atomic::AtomicBool;

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "C:/tmp/ytm-capture.webm".to_string());
    let input = folia_core::AudioInput::from(std::path::PathBuf::from(path));
    let start = std::time::Instant::now();
    let mut source = folia_player::DecodedSource::open_input(&input, Arc::new(AtomicBool::new(false))).unwrap();
    println!("opened duration={} rate={}", source.duration, source.sample_rate); let mut blocks = 0usize;
    let mut samples = 0usize;
    loop {
        match source.next_packet() {
            Ok(Some(block)) => {
                blocks += 1;
                samples += block.samples.len();
            }
            Ok(None) => break,
            Err(error) => panic!("decode error after {blocks} blocks/{samples} samples: {error:?}"),
        }
    }
    println!("done blocks={blocks} samples={samples} elapsed={:?}", start.elapsed());
}
