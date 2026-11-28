//! The SDK conformance app (ADR 0032).
//!
//! This crate is a *consumer*: it depends on the facade and the testkit and on
//! nothing else, which is what makes `SDK-003` decidable. There is no library
//! code here on purpose - the behaviour under test belongs to the framework,
//! and the suites in `tests/` exercise it through the two published doors.
//!
//! `cargo xtask sdk-fixture` scans these sources for any name that is not a
//! door, then runs the suites.
