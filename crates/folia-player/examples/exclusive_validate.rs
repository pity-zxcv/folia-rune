use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use folia_player::{ActiveOutputMode, OutputMode, Player};

fn main() {
    tracing_subscriber::fmt::init();
    let mut report = String::new();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/player/fixtures/seek.flac");
    let fixture = fixture.as_path();

    let exclusive = Player::new_with_device_and_mode(None, OutputMode::Exclusive);
    match exclusive {
        Ok(mut player) => {
            let initial = player.output_status();
            writeln!(
                report,
                "exclusive initial mode={:?} rate={} device={}",
                initial.active_mode,
                initial.rate,
                player.active_output_device()
            )
            .ok();
            player.set_volume(1.0);
            player.load(fixture);
            let start = Instant::now();
            let mut first_position = None;
            let mut last_position = 0.0;
            let mut reopened = false;
            let mut errors = 0usize;
            let mut last_error = String::new();
            while start.elapsed() < Duration::from_secs(4) {
                match player.maintain_output() {
                    Ok(did_reopen) => reopened |= did_reopen,
                    Err(error) => {
                        errors += 1;
                        last_error = error.to_string();
                    }
                }
                std::thread::sleep(Duration::from_millis(100));
                let position = player.status().position;
                if first_position.is_none() && position > 0.05 {
                    first_position = Some(position);
                }
                last_position = position;
            }
            let status = player.output_status();
            writeln!(
                report,
                "exclusive final mode={:?} rate={} source={} bitperfect={} dsp={} first={:?} last={last_position:.3} errors={errors} last_error={last_error}",
                status.active_mode, status.rate, status.source_rate, status.bitperfect, status.dsp_active, first_position
            )
            .ok();
            writeln!(report, "exclusive position_progressed={} reopened={}", last_position > 0.5, reopened).ok();

            let second = Player::new_with_device_and_mode(None, OutputMode::Exclusive);
            match second {
                Ok(second) => {
                    writeln!(report, "busy second active mode={:?}", second.active_output_mode()).ok();
                    writeln!(report, "busy shared={}", second.active_output_mode() == ActiveOutputMode::Shared).ok();
                }
                Err(error) => {
                    writeln!(report, "busy exclusive rejected error={error}").ok();
                }
            }

            match player.set_output_mode(OutputMode::Shared) {
                Ok(()) => {
                    player.load(fixture);
                    std::thread::sleep(Duration::from_secs(1));
                    writeln!(
                        report,
                        "switch shared mode={:?} position={:.3}",
                        player.active_output_mode(),
                        player.status().position
                    )
                    .ok();
                }
                Err(error) => {
                    writeln!(report, "switch shared error={error}").ok();
                }
            }
            match player.set_output_mode(OutputMode::Exclusive) {
                Ok(()) => {
                    player.load(fixture);
                    let switch_start = Instant::now();
                    while switch_start.elapsed() < Duration::from_secs(1) {
                        let _ = player.maintain_output();
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    writeln!(
                        report,
                        "switch exclusive mode={:?} position={:.3}",
                        player.active_output_mode(),
                        player.status().position
                    )
                    .ok();
                }
                Err(error) => {
                    writeln!(report, "switch exclusive error={error}").ok();
                }
            }
        }
        Err(error) => {
            writeln!(report, "exclusive creation error={error}").ok();
        }
    }

    match Player::new_with_device_and_mode(None, OutputMode::Shared) {
        Ok(player) => {
            player.set_volume(1.0);
            player.load(fixture);
            std::thread::sleep(Duration::from_secs(1));
            let position = player.status().position;
            writeln!(report, "shared mode={:?} position={position:.3}", player.active_output_mode()).ok();
        }
        Err(error) => {
            writeln!(report, "shared creation error={error}").ok();
        }
    }

    #[cfg(windows)]
    {
        let callbacks = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let render_callbacks = callbacks.clone();
        let direct = folia_wasapi::open_exclusive(
            None,
            Some(44_100),
            move |out, _, _| {
                out.fill(0);
                render_callbacks.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            },
            |_| {},
        );
        match direct {
            Ok(opened) => {
                let rate = opened.format.rate;
                let period_ms = opened.period_hns as f64 / 10_000.0;
                if opened.stream.play().is_ok() {
                    std::thread::sleep(Duration::from_secs(2));
                }
                let _ = opened.stream.pause();
                writeln!(
                    report,
                    "direct event rate={rate} period_ms={period_ms:.3} callbacks={} timeouts={}",
                    callbacks.load(std::sync::atomic::Ordering::Acquire),
                    opened.stream.event_timeouts()
                )
                .ok();
            }
            Err(error) => {
                writeln!(report, "direct event error={error}").ok();
            }
        }
    }

    std::fs::write("exclusive-validation.txt", report).ok();
}
