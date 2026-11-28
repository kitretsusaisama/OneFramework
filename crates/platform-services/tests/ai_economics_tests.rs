//! Integration Tests for AI Economics, Token Budgets & Atomic Reservations (P13.8, P13-COST-001, P13-COST-002).

use kernel::identity::TenantId;
use platform_services::metering::{AiEconomicsEngine, AiMeteringError, TokenBudget};

#[tokio::test]
async fn test_token_budget_reservation_and_settlement_lifecycle() {
    let engine = AiEconomicsEngine::new();
    let tenant = TenantId::new();

    // 1. Set budget of 10,000 tokens with hard limit
    let budget = TokenBudget::new(tenant, 10_000, true);
    engine.set_budget(budget).await;

    // 2. Pre-execution atomic reservation of 3,000 tokens
    engine
        .reserve_tokens(tenant, 3_000)
        .await
        .expect("Reservation of 3,000 should succeed");

    let b1 = engine.get_budget(tenant).await.unwrap();
    assert_eq!(b1.reserved_tokens, 3_000);
    assert_eq!(b1.consumed_tokens, 0);
    assert_eq!(b1.available_tokens(), 7_000);

    // 3. Post-execution settlement of 2,850 actual tokens
    engine
        .settle_usage(tenant, 3_000, 2_850)
        .await
        .expect("Settlement should succeed");

    let b2 = engine.get_budget(tenant).await.unwrap();
    assert_eq!(b2.reserved_tokens, 0);
    assert_eq!(b2.consumed_tokens, 2_850);
    assert_eq!(b2.available_tokens(), 7_150);

    // 4. Second reservation and cancellation release
    engine
        .reserve_tokens(tenant, 1_500)
        .await
        .expect("Reservation should succeed");
    let b3 = engine.get_budget(tenant).await.unwrap();
    assert_eq!(b3.reserved_tokens, 1_500);

    // Call failed/cancelled -> release reservation
    engine
        .release_reservation(tenant, 1_500)
        .await
        .expect("Release succeeds");
    let b4 = engine.get_budget(tenant).await.unwrap();
    assert_eq!(b4.reserved_tokens, 0);
    assert_eq!(b4.consumed_tokens, 2_850);

    // 5. Excessive reservation exceeding hard limit fails closed
    let err = engine.reserve_tokens(tenant, 8_000).await.unwrap_err(); // 2850 + 8000 = 10850 > 10000
    assert!(matches!(err, AiMeteringError::BudgetExhausted(t, 2850, 8000, 10000) if t == tenant));
}
