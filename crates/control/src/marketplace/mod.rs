//! Extension marketplace, publisher ecosystem, signing, distribution, and revocation (P10.6, P10.7).

pub mod catalog;
pub mod distribution;
pub mod error;
pub mod publisher;

pub use catalog::{
    ExtensionCapability, ExtensionManifest, ExtensionRelease, MarketplaceCatalog,
};
pub use distribution::{
    DistributionChannel, DistributionPackage, ExtensionRevocationList, FleetExtensionDistributor,
};
pub use error::MarketplaceError;
pub use publisher::{PublisherId, PublisherRecord, PublisherState};
