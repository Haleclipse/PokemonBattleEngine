//! `BattleEngine`'s end-of-turn residual scheduler (ROADMAP §7.3, DESIGN.md §30.1): every
//! residual instance on the field collected with its generation's order key, sorted (order,
//! faster first, sub-order, speed ties drawn), run one by one (`run_residual`); the turn's
//! expiry. The one owner of the order: each condition's own handler is in
//! `residual_effects.rs`, run from here.

mod collect;
mod expiry;
mod order;
mod run;

pub use order::ResidualTies;
pub(in crate::engine::battle) use run::ResidualRun;
