//! `extract_from_path_async` must not block the async runtime while it parses.
#![cfg(feature = "async")]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A CSV large enough that parsing it takes well over 100 ms in a debug build.
fn write_big_csv(dir: &std::path::Path) -> std::path::PathBuf {
    let mut csv = String::from("id,name,value\n");
    for i in 0..200_000 {
        csv.push_str(&format!("{i},name {i},{}\n", i * 7));
    }
    let path = dir.join("big.csv");
    std::fs::write(&path, csv).unwrap();
    path
}

// `#[tokio::test]` runs on a single-threaded runtime: if the parse ran on the
// runtime thread, the ticker below could not run until it finished.
#[tokio::test]
async fn parsing_does_not_block_other_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_big_csv(dir.path());

    let stop = Arc::new(AtomicBool::new(false));
    let ticker = tokio::spawn({
        let stop = stop.clone();
        async move {
            let mut last = Instant::now();
            let mut longest_gap = Duration::ZERO;
            while !stop.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(2)).await;
                let now = Instant::now();
                longest_gap = longest_gap.max(now - last);
                last = now;
            }
            longest_gap
        }
    });
    // Let the ticker start before the extraction does.
    tokio::task::yield_now().await;

    let started = Instant::now();
    let result = omniparse::extract_from_path_async(&path).await.unwrap();
    let extraction_time = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    let longest_gap = ticker.await.unwrap();

    assert_eq!(result.mime_type, "text/csv");
    assert!(
        longest_gap < Duration::from_millis(80),
        "another task was starved for {longest_gap:?} during a {extraction_time:?} extraction"
    );
}

#[tokio::test]
async fn async_result_matches_sync_result() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_big_csv(dir.path());

    let from_async = omniparse::extract_from_path_async(&path).await.unwrap();
    let from_sync = omniparse::extract_from_path(&path).unwrap();

    assert_eq!(
        serde_json::to_value(&from_async).unwrap(),
        serde_json::to_value(&from_sync).unwrap()
    );
}
