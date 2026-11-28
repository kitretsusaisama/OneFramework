//! Infrastructure adapters for Kubernetes, AWS, Bare-Metal, and Linux Edge (P16.2).

pub mod adapter;
pub mod aws;
pub mod bare_metal;
pub mod edge;
pub mod kubernetes;

pub use adapter::{
    InfrastructureAdapter, InfrastructureResourceSpec, ObservedInfrastructureResource,
    ProvisioningReceipt,
};
pub use aws::AwsCloudAdapter;
pub use bare_metal::BareMetalPrivateAdapter;
pub use edge::LinuxEdgeAdapter;
pub use kubernetes::KubernetesAdapter;
