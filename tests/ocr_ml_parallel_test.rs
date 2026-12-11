//! Regression test: building the shared ML OCR engine from inside rayon tasks
//! must not deadlock.
//!
//! The engine is built lazily inside a `OnceLock`. Loading the models runs
//! rten work on rten's own thread pool, and a rayon worker that waits on
//! another pool runs queued jobs from its own pool in the meantime. If one of
//! those jobs also asks for the engine, it re-enters the same `OnceLock` on
//! the thread that is still initialising it, and every thread then waits
//! forever. `omniparse --parallel` on a batch of images hit exactly this.
//!
//! Needs the ML models already in the cache. The test never downloads them;
//! without them it skips with a message, unless `OMNIPARSE_REQUIRE_ML_MODELS`
//! is set (CI's `ocr-ml` job sets it), in which case it fails. To run it,
//! fetch the models first: `cargo run --release --features ocr-ml -- models
//! download`.

#![cfg(all(feature = "ocr-ml", feature = "parallel"))]

use rayon::prelude::*;
use std::sync::mpsc;
use std::time::Duration;

/// Far longer than loading the models takes, even in a debug build; a
/// deadlock never ends.
const WATCHDOG: Duration = Duration::from_secs(180);

#[test]
fn building_the_ml_engine_inside_rayon_tasks_does_not_deadlock() {
    let models_ready = omniparse::ocr::ml::list_models()
        .map(|models| models.iter().all(|m| m.ok))
        .unwrap_or(false);
    if !models_ready {
        assert!(
            std::env::var_os("OMNIPARSE_REQUIRE_ML_MODELS").is_none(),
            "OMNIPARSE_REQUIRE_ML_MODELS is set but the ML OCR models are not in the cache"
        );
        eprintln!("skipping: ML OCR models are not in the cache (see the module docs)");
        return;
    }

    // Many more tasks than workers, so the worker that builds the engine has
    // queued tasks it could pick up while it waits on rten's pool.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let built = (0..256)
            .into_par_iter()
            .map(|_| omniparse::ocr::ml::shared_ml_engine().is_some())
            .collect::<Vec<_>>();
        let _ = tx.send(built);
    });

    let built = rx
        .recv_timeout(WATCHDOG)
        .expect("the ML engine was never built: its initialisation deadlocked");
    assert!(built.iter().all(|&ok| ok), "the ML engine failed to load");
}
