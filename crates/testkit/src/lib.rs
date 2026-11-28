//! Kelson testkit: reusable test fixtures, deterministic clocks,
//! fake providers, fault injection, and conformance utilities.

pub mod browser;
pub mod clock;
pub mod conformance;
pub mod fakes;
pub mod faults;
pub mod fixtures;

pub use browser::{BrowserDriver, BrowserError, RenderOptions, RenderedPage};
pub use clock::DeterministicClock;
pub use conformance::{ContractFieldSpec, ContractSpec, ContractValidator, InvariantChecker};
pub use fakes::{FakeBroker, FakeDatabase, FakeStorage, PublishedMessage};
pub use faults::{FaultInjector, LatencySpike, PacketLossSimulator};
pub use fixtures::{AppTestHarness, TenantFixture, TestResponse};
