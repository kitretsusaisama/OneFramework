//! Conformance and adversarial tests for organization fleet model and application registry (P10.1).

use control::application_registry::{
    ApplicationRegistryError, ApplicationRegistryService, EnvironmentType,
    InMemoryApplicationRegistry,
};
use control::organization::{
    InMemoryOrganizationRepository, OrganizationError, OrganizationRole, OrganizationService,
    OrganizationState,
};
use kernel::identity::{ApplicationId, EnvironmentId, GenerationId, OrganizationId, PrincipalId};

#[tokio::test]
async fn test_organization_creation_and_slug_uniqueness() {
    let repo = InMemoryOrganizationRepository::new();
    let org_id = OrganizationId::new();
    let owner = PrincipalId::new();

    let org = repo
        .create_organization(org_id, "acme-corp".into(), "Acme Corp".into(), owner)
        .await
        .expect("create organization should succeed");

    assert_eq!(org.id, org_id);
    assert_eq!(org.slug, "acme-corp");
    assert!(org.is_active());
    assert!(org.is_owner(&owner));
    assert_eq!(org.owners_count(), 1);

    // Duplicate slug must be rejected
    let second_org = repo
        .create_organization(
            OrganizationId::new(),
            "acme-corp".into(),
            "Acme 2".into(),
            PrincipalId::new(),
        )
        .await;

    assert!(matches!(
        second_org,
        Err(OrganizationError::SlugAlreadyExists(slug)) if slug == "acme-corp"
    ));
}

#[tokio::test]
async fn test_last_owner_removal_refusal() {
    let repo = InMemoryOrganizationRepository::new();
    let org_id = OrganizationId::new();
    let owner = PrincipalId::new();

    repo.create_organization(org_id, "test-corp".into(), "Test Corp".into(), owner)
        .await
        .unwrap();

    // Removing the only owner must fail closed
    let res = repo.remove_member(&org_id, &owner).await;
    assert_eq!(res, Err(OrganizationError::LastOwnerRemovalDenied(org_id)));

    // Demoting the only owner must fail closed
    let res = repo
        .update_member_role(&org_id, owner, OrganizationRole::Admin)
        .await;
    assert_eq!(res, Err(OrganizationError::LastOwnerRemovalDenied(org_id)));

    // Adding a second owner allows the first to be demoted or removed
    let second_owner = PrincipalId::new();
    repo.update_member_role(&org_id, second_owner, OrganizationRole::Owner)
        .await
        .unwrap();

    repo.remove_member(&org_id, &owner)
        .await
        .expect("removal of one owner when another exists succeeds");
    let fetched = repo.get_organization(&org_id).await.unwrap();
    assert_eq!(fetched.owners_count(), 1);
    assert!(fetched.is_owner(&second_owner));
}

#[tokio::test]
async fn test_ownership_transfer_and_actor_authorization() {
    let repo = InMemoryOrganizationRepository::new();
    let org_id = OrganizationId::new();
    let owner = PrincipalId::new();
    let new_owner = PrincipalId::new();
    let unauthorized_actor = PrincipalId::new();

    repo.create_organization(
        org_id,
        "transfer-corp".into(),
        "Transfer Corp".into(),
        owner,
    )
    .await
    .unwrap();

    // Unauthorized actor cannot transfer ownership
    let unauth_res = repo
        .transfer_ownership(&org_id, &unauthorized_actor, new_owner)
        .await;
    assert_eq!(
        unauth_res,
        Err(OrganizationError::UnauthorizedOwnerTransfer(
            unauthorized_actor,
            org_id
        ))
    );

    // Legitimate owner transfers ownership
    repo.transfer_ownership(&org_id, &owner, new_owner)
        .await
        .unwrap();
    let fetched = repo.get_organization(&org_id).await.unwrap();
    assert_eq!(fetched.primary_owner, new_owner);
    assert!(fetched.is_owner(&new_owner));
}

#[tokio::test]
async fn test_organization_suspension_freezes_mutations() {
    let repo = InMemoryOrganizationRepository::new();
    let org_id = OrganizationId::new();
    let owner = PrincipalId::new();

    repo.create_organization(org_id, "suspend-corp".into(), "Suspend Corp".into(), owner)
        .await
        .unwrap();

    repo.suspend(&org_id, "Non-payment violation".into())
        .await
        .unwrap();
    let fetched = repo.get_organization(&org_id).await.unwrap();
    assert!(!fetched.is_active());
    assert!(matches!(fetched.state, OrganizationState::Suspended { .. }));

    // Mutations on suspended org are refused
    let member = PrincipalId::new();
    let res = repo
        .update_member_role(&org_id, member, OrganizationRole::Member)
        .await;
    assert!(matches!(res, Err(OrganizationError::Suspended(..))));

    // Reactivation succeeds
    repo.reactivate(&org_id).await.unwrap();
    let fetched = repo.get_organization(&org_id).await.unwrap();
    assert!(fetched.is_active());

    // Now mutation succeeds
    repo.update_member_role(&org_id, member, OrganizationRole::Member)
        .await
        .unwrap();
}

#[tokio::test]
async fn test_application_registration_and_environment_promotion() {
    let app_registry = InMemoryApplicationRegistry::new();
    let org_id = OrganizationId::new();
    let app_id = ApplicationId::new();

    let app = app_registry
        .register_application(
            app_id,
            org_id,
            "billing-service".into(),
            "Billing Service".into(),
        )
        .await
        .unwrap();

    assert_eq!(app.id, app_id);
    assert_eq!(app.organization_id, org_id);

    // Slug collision within same org is rejected
    let dup = app_registry
        .register_application(
            ApplicationId::new(),
            org_id,
            "billing-service".into(),
            "Duplicate".into(),
        )
        .await;
    assert!(matches!(
        dup,
        Err(ApplicationRegistryError::SlugAlreadyExists(..))
    ));

    // Different org can reuse the same slug
    let other_org_id = OrganizationId::new();
    let other_app = app_registry
        .register_application(
            ApplicationId::new(),
            other_org_id,
            "billing-service".into(),
            "Other App".into(),
        )
        .await;
    assert!(other_app.is_ok());

    // Register environments (Staging & Production)
    let env_staging_id = EnvironmentId::new();
    let env_prod_id = EnvironmentId::new();

    let env_staging = app_registry
        .add_environment(
            &app_id,
            env_staging_id,
            "staging".into(),
            EnvironmentType::Staging,
            "us-east-1".into(),
        )
        .await
        .unwrap();
    assert_eq!(env_staging.id, env_staging_id);
    assert_eq!(env_staging.environment_type, EnvironmentType::Staging);

    let env_prod = app_registry
        .add_environment(
            &app_id,
            env_prod_id,
            "production".into(),
            EnvironmentType::Production,
            "us-west-2".into(),
        )
        .await
        .unwrap();
    assert_eq!(env_prod.id, env_prod_id);

    // Duplicate environment name in same app is rejected
    let dup_env = app_registry
        .add_environment(
            &app_id,
            EnvironmentId::new(),
            "production".into(),
            EnvironmentType::Production,
            "eu-west-1".into(),
        )
        .await;
    assert!(matches!(
        dup_env,
        Err(ApplicationRegistryError::EnvironmentAlreadyExists(..))
    ));

    // Promote runtime generation to production environment
    let gen_id = GenerationId::new();
    app_registry
        .promote_generation(&app_id, &env_prod_id, gen_id)
        .await
        .unwrap();

    let updated_app = app_registry.get_application(&app_id).await.unwrap();
    let prod_env = updated_app.environments.get(&env_prod_id).unwrap();
    assert_eq!(prod_env.active_generation, Some(gen_id));
}
