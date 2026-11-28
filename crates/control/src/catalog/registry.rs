//! Enterprise Data Catalog and Data Product Registry (P17.3).

use kernel::data::{
    DataClassification, DataContractId, DataError, DataProductId, DataSchemaVersion, DataSourceId,
    DatasetId,
};
use kernel::identity::TenantId;
use kernel::infra::Jurisdiction;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Lifecycle state of a dataset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DatasetLifecycle {
    Draft,
    Published,
    Deprecated,
    Retired,
}

/// Metadata record for a governed enterprise dataset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisteredDataset {
    pub dataset_id: DatasetId,
    pub name: String,
    pub description: String,
    pub owner_team: String,
    pub tenant_id: Option<TenantId>,
    pub source_id: DataSourceId,
    pub schema_version: DataSchemaVersion,
    pub classification: DataClassification,
    pub jurisdiction: Option<Jurisdiction>,
    pub lifecycle: DatasetLifecycle,
    pub created_at_epoch_s: u64,
}

impl RegisteredDataset {
    pub fn new(
        dataset_id: DatasetId,
        name: impl Into<String>,
        owner_team: impl Into<String>,
        source_id: DataSourceId,
        schema_version: DataSchemaVersion,
    ) -> Self {
        Self {
            dataset_id,
            name: name.into(),
            description: String::new(),
            owner_team: owner_team.into(),
            tenant_id: None,
            source_id,
            schema_version,
            classification: DataClassification::Internal,
            jurisdiction: None,
            lifecycle: DatasetLifecycle::Draft,
            created_at_epoch_s: 0,
        }
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }

    pub fn with_classification(mut self, classification: DataClassification) -> Self {
        self.classification = classification;
        self
    }

    pub fn with_jurisdiction(mut self, jurisdiction: Jurisdiction) -> Self {
        self.jurisdiction = Some(jurisdiction);
        self
    }

    pub fn with_lifecycle(mut self, lifecycle: DatasetLifecycle) -> Self {
        self.lifecycle = lifecycle;
        self
    }
}

/// An enterprise data product aggregating datasets under contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataProduct {
    pub product_id: DataProductId,
    pub name: String,
    pub description: String,
    pub datasets: Vec<DatasetId>,
    pub owner_team: String,
    pub tenant_id: Option<TenantId>,
    pub contract_id: Option<DataContractId>,
    pub status: String,
}

impl DataProduct {
    pub fn new(
        product_id: DataProductId,
        name: impl Into<String>,
        owner_team: impl Into<String>,
    ) -> Self {
        Self {
            product_id,
            name: name.into(),
            description: String::new(),
            datasets: Vec::new(),
            owner_team: owner_team.into(),
            tenant_id: None,
            contract_id: None,
            status: "ACTIVE".to_string(),
        }
    }

    pub fn with_dataset(mut self, dataset_id: DatasetId) -> Self {
        self.datasets.push(dataset_id);
        self
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }

    pub fn with_contract(mut self, contract_id: DataContractId) -> Self {
        self.contract_id = Some(contract_id);
        self
    }
}

/// Canonical registry managing datasets and data products.
pub struct DataCatalogRegistry {
    datasets: HashMap<DatasetId, RegisteredDataset>,
    products: HashMap<DataProductId, DataProduct>,
}

impl DataCatalogRegistry {
    pub fn new() -> Self {
        Self {
            datasets: HashMap::new(),
            products: HashMap::new(),
        }
    }

    /// Register a new dataset, preventing duplicate IDs.
    pub fn register_dataset(&mut self, dataset: RegisteredDataset) -> Result<(), DataError> {
        if self.datasets.contains_key(&dataset.dataset_id) {
            return Err(DataError::DatasetNotFound(format!(
                "Dataset already registered: {}",
                dataset.dataset_id
            )));
        }
        self.datasets.insert(dataset.dataset_id.clone(), dataset);
        Ok(())
    }

    /// Retrieve a dataset by ID.
    pub fn get_dataset(&self, id: &DatasetId) -> Result<&RegisteredDataset, DataError> {
        self.datasets
            .get(id)
            .ok_or_else(|| DataError::DatasetNotFound(id.to_string()))
    }

    /// Transition a dataset's lifecycle state.
    pub fn transition_lifecycle(
        &mut self,
        id: &DatasetId,
        target: DatasetLifecycle,
    ) -> Result<(), DataError> {
        let dataset = self
            .datasets
            .get_mut(id)
            .ok_or_else(|| DataError::DatasetNotFound(id.to_string()))?;

        // Invariant: Cannot move from Retired to Draft
        if dataset.lifecycle == DatasetLifecycle::Retired && target == DatasetLifecycle::Draft {
            return Err(DataError::ContractViolation(
                "Cannot transition retired dataset back to draft".to_string(),
            ));
        }

        dataset.lifecycle = target;
        Ok(())
    }

    /// Register a data product.
    pub fn register_data_product(&mut self, product: DataProduct) -> Result<(), DataError> {
        if self.products.contains_key(&product.product_id) {
            return Err(DataError::DataProductNotFound(format!(
                "Data product already registered: {}",
                product.product_id
            )));
        }
        self.products.insert(product.product_id.clone(), product);
        Ok(())
    }

    /// Retrieve a data product by ID.
    pub fn get_data_product(&self, id: &DataProductId) -> Result<&DataProduct, DataError> {
        self.products
            .get(id)
            .ok_or_else(|| DataError::DataProductNotFound(id.to_string()))
    }

    /// List datasets isolated by tenant scope.
    pub fn list_datasets_by_tenant(
        &self,
        tenant_id: Option<&TenantId>,
    ) -> Vec<&RegisteredDataset> {
        self.datasets
            .values()
            .filter(|d| match (tenant_id, &d.tenant_id) {
                (Some(req_tenant), Some(ds_tenant)) => req_tenant == ds_tenant,
                (Some(_), None) => true, // Shared / global dataset accessible to tenant
                (None, _) => true,       // System admin view
            })
            .collect()
    }
}

impl Default for DataCatalogRegistry {
    fn default() -> Self {
        Self::new()
    }
}
