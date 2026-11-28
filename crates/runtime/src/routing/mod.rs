//! Lock-free high-performance radix routing engine.

pub mod radix_router;

pub use radix_router::{Param, RadixRouter, RouteGroup, RouteMatch, RouteSnapshot};
