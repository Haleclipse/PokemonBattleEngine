//! Shared helpers for the integration test binaries. Each binary (`architecture`,
//! `oracle_framework`, `damage_oracle`) compiles this module separately and uses only part of
//! it, so "never used" here is a per-binary artefact rather than real dead code — and so is an
//! unused re-export, allowed where it stands. An unused `use` of a file is unused in every
//! binary: none is allowed.
#![allow(dead_code)]

pub mod compare;
pub mod fixture;
pub mod fold;
pub mod pool;
pub mod projection;
pub mod scenario;
pub mod views;

pub use compare::*;
pub use fixture::*;
pub use projection::*;
pub use scenario::*;

#[allow(unused_imports)]
pub use pool::*;
