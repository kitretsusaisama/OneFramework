//! Verification test for KDEF Wave 10 Control Plane Epoch Fencing & Stale Writer Rejection.

use control::fencing::{FencingError, FencingToken, StaleWriterGuard};

#[test]
fn test_fencing_token_monotonic_advancement() {
    let token_100 = FencingToken::new(100);
    let token_101 = token_100.next();

    assert_eq!(token_101.epoch, 101);
    assert!(token_101.is_newer_than(&token_100));
    assert!(!token_100.is_newer_than(&token_101));
}

#[test]
fn test_stale_writer_rejection_prevents_split_brain() {
    let mut guard = StaleWriterGuard::new(FencingToken::new(500));

    // 1. Advance to epoch 501 (valid primary coordinator)
    assert!(guard.validate_and_advance(FencingToken::new(501)).is_ok());
    assert_eq!(guard.current_token().epoch, 501);

    // 2. Stale coordinator attempts write with old epoch 500
    let stale_attempt = guard.validate_and_advance(FencingToken::new(500));
    assert_eq!(
        stale_attempt,
        Err(FencingError::StaleWriter {
            token_epoch: 500,
            current_epoch: 501,
        })
    );

    // 3. Stale coordinator attempts write with current epoch 501 without incrementing
    let duplicate_attempt = guard.validate_and_advance(FencingToken::new(501));
    assert_eq!(
        duplicate_attempt,
        Err(FencingError::StaleWriter {
            token_epoch: 501,
            current_epoch: 501,
        })
    );

    // Guard state remains pinned at epoch 501
    assert_eq!(guard.current_token().epoch, 501);
}
