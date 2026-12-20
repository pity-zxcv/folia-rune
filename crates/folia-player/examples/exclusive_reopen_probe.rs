use std::time::{Duration, Instant};

fn main() {
    let mut successes = 0;
    let mut failures = 0;
    for iteration in 0..12 {
        let first_started = Instant::now();
        let first = folia_wasapi::open_exclusive(None, Some(44_100), |out, _, _| out.fill(0), |_| {});
        let first_open_ms = first_started.elapsed().as_millis();
        let Ok(first) = first else {
            println!("first open failed iteration={iteration}");
            failures += 1;
            continue;
        };
        let _ = first.stream.play();
        std::thread::sleep(Duration::from_millis(20));
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(first);
        });
        let started = Instant::now();
        let second = folia_wasapi::open_exclusive(None, Some(44_100), |out, _, _| out.fill(0), |_| {});
        release.join().ok();
        match second {
            Ok(second) => {
                successes += 1;
                println!(
                    "handoff success iteration={iteration} free_open_ms={first_open_ms} wait_ms={}",
                    started.elapsed().as_millis()
                );
                drop(second);
            }
            Err(error) => {
                failures += 1;
                println!("handoff failure iteration={iteration} error={error}");
            }
        }
    }
    println!("exclusive release handoff successes={successes} failures={failures}/12");
}
