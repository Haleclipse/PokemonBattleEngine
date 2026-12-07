//! The hit gate every foreign target passes (DESIGN.md §15.1): semi-invulnerability; type
//! immunity, TryHit (Protect, abilities, items, powder), one-hit KO immunity and accuracy in the
//! generation's order; a Substitute against a status move.

mod accuracy;
mod effectiveness;
mod immunity;
mod sequence;
mod try_hit;

pub(in crate::engine::move_pipeline) use effectiveness::type_factors;
pub use effectiveness::type_immunity;
pub(crate) use effectiveness::{chart_effectiveness, tera_shell_holds, tera_shell_resists};
pub(in crate::engine::move_pipeline) use sequence::MissLine;
