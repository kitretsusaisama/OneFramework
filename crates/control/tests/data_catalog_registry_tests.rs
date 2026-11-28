//! Tests for KELSON Enterprise Data Catalog & Registry (P17.3).

use control::catalog::{
    DataCatalogRegistry, DataProduct, DatasetLifecycle, RegisteredDataset,
};
use kernel::data::{
    DataClassification, DataProductId, DataSchemaVersion, DataSourceId, DatasetId,
};
use kernel::identity::TenantId;

#[test]
fn test_dataset_registration_lifecycle_and_tenant_isolation() {
    let mut registry = DataCatalogRegistry::new();

    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let ds1_id = DatasetId::new("alpha.customers").unwrap();
    let source_id = DataSourceId::new("pg-alpha").unwrap();
    let ds1 = RegisteredDataset::new(
        ds1_id.clone(),
        "Alpha Customers",
        "CRM Team",
        source_id.clone(),
        DataSchemaVersion::new(1, 0, 0),
    )
    .with_tenant(tenant_a.clone())
    .with_classification(DataClassification::Confidential);

    let ds2_id = DatasetId::new("beta.orders").unwrap();
    let ds2 = RegisteredDataset::new(
        ds2_id.clone(),
        "Beta Orders",
        "E-Commerce Team",
        source_id,
        DataSchemaVersion::new(1, 0, 0),
    )
    .with_tenant(tenant_b.clone())
    .with_classification(DataClassification::Internal);

    // Register datasets
    assert!(registry.register_dataset(ds1).is_ok());
    assert!(registry.register_dataset(ds2).is_ok());

    // Duplicate registration is rejected
    let ds1_dup = RegisteredDataset::new(
        ds1_id.clone(),
        "Alpha Customers Dup",
        "CRM Team",
        DataSourceId::new("pg-alpha").unwrap(),
        DataSchemaVersion::new(1, 0, 0),
    );
    assert!(registry.register_dataset(ds1_dup).is_err());

    // Lifecycle state transitions
    assert_eq!(
        registry.get_dataset(&ds1_id).unwrap().lifecycle,
        DatasetLifecycle::Draft
    );
    assert!(registry
        .transition_lifecycle(&ds1_id, DatasetLifecycle::Published)
        .is_ok());
    assert_eq!(
        registry.get_dataset(&ds1_id).unwrap().lifecycle,
        DatasetLifecycle::Published
    );

    // Cannot transition from Retired back to Draft
    assert!(registry
        .transition_lifecycle(&ds1_id, DatasetLifecycle::Retired)
        .is_ok());
    assert!(registry
        .transition_lifecycle(&ds1_id, DatasetLifecycle::Draft)
        .is_err());

    // Tenant isolation filtering
    let alpha_datasets = registry.list_datasets_by_tenant(Some(&tenant_a));
    assert_eq!(alpha_datasets.len(), 1);
    assert_eq!(alpha_datasets[0].dataset_id, ds1_id);

    let beta_datasets = registry.list_datasets_by_tenant(Some(&tenant_b));
    assert_eq!(beta_datasets.len(), 1);
    assert_eq!(beta_datasets[0].dataset_id, ds2_id);
}

#[test]
fn test_data_product_registration() {
    let mut registry = DataCatalogRegistry::new();

    let product_id = DataProductId::new("product.customer_360").unwrap();
    let ds_id = DatasetId::new("customers.unified").unwrap();

    let product = DataProduct::new(product_id.clone(), "Customer 360", "Data Platform")
        .with_dataset(ds_id);

    assert!(registry.register_data_product(product).is_ok());

    let fetched = registry.get_data_product(&product_id).unwrap();
    assert_eq!(fetched.name, "Customer 360");
    assert_eq!(fetched.datasets.len(), 1);
}
