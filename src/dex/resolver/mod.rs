//! Building a generation's dex from its `@pkmn/data` snapshot (DESIGN.md §27): every move,
//! ability, item and species, with the generation's behavior and support classification.

mod abilities;
mod dex_resolver;
mod items;
mod moves;
mod species;
mod support;

pub use dex_resolver::DexResolver;
