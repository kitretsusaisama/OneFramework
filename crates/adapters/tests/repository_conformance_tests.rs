use adapters::database::{EntityInMemoryRepository, InMemoryRepository};
use kernel::domain::Entity;
use kernel::identity::TenantId;
use platform_services::persistence::Repository;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Customer {
    pub id: String,
    pub name: String,
    pub email: String,
}

impl Entity for Customer {
    type Id = String;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

#[tokio::test]
async fn test_entity_in_memory_repository_persistence() {
    let repo = EntityInMemoryRepository::<Customer>::new();
    let tenant_id = TenantId::new();

    let customer = Customer {
        id: "cust-01".to_string(),
        name: "Alice Smith".to_string(),
        email: "alice@acme.corp".to_string(),
    };

    // Save entity
    let saved = repo.save(tenant_id, customer.clone()).await.unwrap();
    assert_eq!(saved, customer);

    // Retrieve by ID
    let found = repo
        .find_by_id(tenant_id, "cust-01".to_string())
        .await
        .unwrap();
    assert_eq!(found, Some(customer));

    // Non-existent ID returns None
    let missing = repo
        .find_by_id(tenant_id, "cust-99".to_string())
        .await
        .unwrap();
    assert_eq!(missing, None);
}

#[tokio::test]
async fn test_entity_repository_tenant_isolation() {
    let repo = EntityInMemoryRepository::<Customer>::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let customer = Customer {
        id: "shared-id".to_string(),
        name: "Tenant A Customer".to_string(),
        email: "a@corp.com".to_string(),
    };

    repo.save(tenant_a, customer.clone()).await.unwrap();

    // Tenant A can see it
    let found_a = repo
        .find_by_id(tenant_a, "shared-id".to_string())
        .await
        .unwrap();
    assert!(found_a.is_some());

    // Tenant B CANNOT see it (strict tenant boundary)
    let found_b = repo
        .find_by_id(tenant_b, "shared-id".to_string())
        .await
        .unwrap();
    assert_eq!(found_b, None, "Cross-tenant access must return None");
}

#[tokio::test]
async fn test_entity_repository_delete() {
    let repo = EntityInMemoryRepository::<Customer>::new();
    let tenant_id = TenantId::new();

    let customer = Customer {
        id: "cust-to-delete".to_string(),
        name: "Bob Jones".to_string(),
        email: "bob@jones.com".to_string(),
    };

    repo.save(tenant_id, customer).await.unwrap();
    assert!(repo
        .find_by_id(tenant_id, "cust-to-delete".to_string())
        .await
        .unwrap()
        .is_some());

    // Delete
    repo.delete(tenant_id, "cust-to-delete".to_string())
        .await
        .unwrap();
    assert_eq!(
        repo.find_by_id(tenant_id, "cust-to-delete".to_string())
            .await
            .unwrap(),
        None
    );
}

// The generic keyed repository must genuinely persist — the former silent no-op
// save (P2.1) returned Ok(entity) without inserting, losing every write.
#[tokio::test]
async fn test_keyed_in_memory_repository_genuinely_persists() {
    let repo = InMemoryRepository::<Customer, String>::new(|c| c.id.clone());
    let tenant_id = TenantId::new();
    let customer = Customer {
        id: "cust-keyed".to_string(),
        name: "Carol Keyed".to_string(),
        email: "carol@keyed.corp".to_string(),
    };

    repo.save(tenant_id, customer.clone()).await.unwrap();
    let found = repo
        .find_by_id(tenant_id, "cust-keyed".to_string())
        .await
        .unwrap();
    assert_eq!(
        found,
        Some(customer.clone()),
        "save must insert, not silently drop the write"
    );

    // Upsert: saving the same key replaces the stored value.
    let renamed = Customer {
        name: "Carol Renamed".to_string(),
        ..customer
    };
    repo.save(tenant_id, renamed.clone()).await.unwrap();
    assert_eq!(
        repo.find_by_id(tenant_id, "cust-keyed".to_string())
            .await
            .unwrap(),
        Some(renamed)
    );

    repo.delete(tenant_id, "cust-keyed".to_string())
        .await
        .unwrap();
    assert_eq!(
        repo.find_by_id(tenant_id, "cust-keyed".to_string())
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn test_keyed_repository_tenant_isolation() {
    let repo = InMemoryRepository::<Customer, String>::new(|c| c.id.clone());
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let customer = Customer {
        id: "shared".to_string(),
        name: "Tenant A".to_string(),
        email: "a@corp.com".to_string(),
    };

    repo.save(tenant_a, customer).await.unwrap();
    assert!(repo
        .find_by_id(tenant_a, "shared".to_string())
        .await
        .unwrap()
        .is_some());
    assert_eq!(
        repo.find_by_id(tenant_b, "shared".to_string())
            .await
            .unwrap(),
        None,
        "cross-tenant read must return None"
    );
}
