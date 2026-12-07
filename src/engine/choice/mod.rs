//! A side's choices: what it chooses, what it may choose and is listed as legal, and the checks
//! a choice passes before the turn runs.

mod disabled;
mod error;
mod legal;
mod mechanic;
mod options;
mod side_choice;
mod trapping;
mod validate;

pub use error::*;
pub use legal::*;
pub use mechanic::*;
pub use options::*;
pub use side_choice::*;
pub use trapping::*;
pub use validate::*;
