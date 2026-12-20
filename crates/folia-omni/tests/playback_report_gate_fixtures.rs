use folia_omni::{MAX_REPORTS_PER_HOUR, MIN_REPORT_GAP_MS, PlaybackReportGate};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[tokio::test]
async fn playback_report_gate_matches_upstream_fixture() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/report-gate-fixture.json")).unwrap();
    assert_eq!(json!({"minGap":MIN_REPORT_GAP_MS as u64,"perHour":MAX_REPORTS_PER_HOUR}), fixture["constants"]);
    let gate = PlaybackReportGate::default();
    let calls = Arc::new(AtomicUsize::new(0));
    let send = |gate: PlaybackReportGate, calls: Arc<AtomicUsize>, now: f64, fail: bool| async move {
        let before = calls.load(Ordering::SeqCst);
        let callback_calls = calls.clone();
        let sent = gate
            .send_playback_report(now, move || {
                let calls = callback_calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    if fail { Err(()) } else { Ok(()) }
                }
            })
            .await;
        json!({"sent":sent,"calls":calls.load(Ordering::SeqCst) as i64 - before as i64})
    };
    let mut trace = Vec::new();
    macro_rules! snap {
        ($label:literal, $now:expr, $fail:expr) => {{
            let result = send(gate.clone(), calls.clone(), $now as f64, $fail).await;
            trace.push(json!({"label":$label,"now":$now,"sent":result["sent"],"calls":result["calls"]}));
        }};
    }
    snap!("first", 100_000, false);
    snap!("tooSoon", 100_000 + MIN_REPORT_GAP_MS as i64 - 1, false);
    snap!("exactGap", 100_000 + MIN_REPORT_GAP_MS as i64, false);
    snap!("failureStillCounts", 106_000, true);
    for index in 0..(MAX_REPORTS_PER_HOUR - 3) {
        gate.send_playback_report(200_000.0 + index as f64 * MIN_REPORT_GAP_MS, || async { Ok::<(), ()>(()) }).await;
        calls.fetch_add(1, Ordering::SeqCst);
    }
    snap!("hourlyCeiling", 500_000, false);
    snap!("afterHourFirstExpires", 3_700_000, false);
    gate.reset();

    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let pending_gate = gate.clone();
    let pending_calls = calls.clone();
    let pending = tokio::spawn(async move {
        pending_gate
            .send_playback_report(900_000.0, move || async move {
                pending_calls.fetch_add(1, Ordering::SeqCst);
                rx.await.map_err(|_| ())
            })
            .await
    });
    tokio::task::yield_now().await;
    let blocked = gate.send_playback_report(906_000.0, || async { Ok::<(), ()>(()) }).await;
    tx.send(()).unwrap();
    let first = pending.await.unwrap();
    trace.push(json!({"label":"inFlightBlock","first":first,"blocked":blocked,"calls":calls.load(Ordering::SeqCst)}));
    assert_eq!(json!(trace), fixture["trace"]);
}
