//! Conditions (DESIGN.md §30): a Pokémon's volatile conditions (`volatile/`), a side's
//! (`side.rs`), the field's (`field.rs`).

mod field;
mod side;
mod volatile;

pub use field::*;
pub use side::*;
pub use volatile::*;
