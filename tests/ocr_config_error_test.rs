//! `OMNIPARSE_OCR_PROTOTYPES` pointing at a missing file must surface as an
//! error, not terminate the process.
//!
//! This is its own test binary with a single test: the OCR engine is built
//! once per process from environment variables, so the environment has to be
//! set before anything touches OCR, and no other test may race to build it.
#![cfg(feature = "ocr")]

use omniparse::core::MetadataValue;
use omniparse::extract_from_path;
use omniparse::ocr::error::OcrError;
use omniparse::ocr::try_shared_engine;

#[test]
fn bad_prototype_path_is_reported_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.json");
    let missing = missing.to_str().unwrap().to_string();
    // SAFETY: this binary contains exactly one test and nothing has spawned a
    // thread or read the environment yet.
    unsafe {
        std::env::set_var("OMNIPARSE_OCR", "classical");
        std::env::set_var("OMNIPARSE_OCR_PROTOTYPES", &missing);
    }

    // R6: the error is returned, with the offending path in it.
    match try_shared_engine() {
        Err(OcrError::Config(msg)) => assert!(msg.contains(&missing), "{msg}"),
        Err(other) => panic!("expected OcrError::Config, got {other:?}"),
        Ok(_) => panic!("engine was built despite a missing prototype file"),
    }

    // R8: extraction still succeeds and reports the OCR failure in metadata.
    let r = extract_from_path("test_data/ocr/hello_world.png")
        .expect("image extraction must succeed when OCR is misconfigured");
    assert_eq!(
        r.metadata.get("ocr_status"),
        Some(&MetadataValue::Text("error".into()))
    );
    assert_eq!(
        r.metadata.get("ocr_applied"),
        Some(&MetadataValue::Boolean(false))
    );
    match r.metadata.get("ocr_error") {
        Some(MetadataValue::Text(e)) => assert!(e.contains(&missing), "{e}"),
        other => panic!("expected ocr_error text, got {other:?}"),
    }

    // R9: the deprecated accessor panics (catchable) instead of exiting.
    #[allow(deprecated)]
    let panicked = std::panic::catch_unwind(|| {
        let _ = omniparse::ocr::shared_engine();
    })
    .is_err();
    assert!(
        panicked,
        "shared_engine() must panic on a configuration error"
    );
}
