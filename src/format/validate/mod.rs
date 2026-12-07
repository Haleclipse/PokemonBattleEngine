//! The team validator (M9.2, DESIGN.md §45.3), Showdown's `TeamValidator` ported a layer at a
//! time. M9.2b: the rulings on one thing — `checkSpecies`, `checkItem`, `checkMove`,
//! `checkAbility`, `checkNature` — each against the format's rule table, with the problem worded
//! as Showdown words it (the differential compares the text) and classified for a caller.

mod problem;
mod species;
mod things;
mod validator;
mod verdict;

pub(in crate::format) use problem::locate;
pub use problem::{Problem, ProblemKind, ProblemLocation, SetField};
pub use species::SpeciesSet;
pub use validator::TeamValidator;
pub use verdict::{SetHas, Verdict};
