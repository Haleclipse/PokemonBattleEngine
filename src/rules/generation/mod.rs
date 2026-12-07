//! Generation profiles (`GenerationRules::for_generation`), one file per rule family: each
//! family's types and tables beside the `resolve(generation)` that builds its rules, and
//! `for_generation` putting them together (DESIGN.md §48.3).

mod action_order;
mod conditions;
mod damage;
mod faint;
mod fraction;
mod hits;
mod residual;
mod rules;
mod stats;
mod status;
mod two_turn;
mod weather;

pub use action_order::*;
pub use conditions::*;
pub use damage::*;
pub use faint::*;
pub use fraction::*;
pub use hits::*;
pub use residual::*;
pub use rules::*;
pub use stats::*;
pub use status::*;
pub use two_turn::*;
pub use weather::*;
