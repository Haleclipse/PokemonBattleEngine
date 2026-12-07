//! Reading Showdown's log (`LogReading`, `extract_decisions_with`): who chose what, and what each
//! action did — its hits, misses, statuses, called moves, the frames' attributions.

mod actions;
mod announcements;
mod cures;
mod decisions;
mod effects;
mod future;
mod items;
mod last_damage;
mod outcomes;
mod reader;
mod reading;
mod residual;

pub(in crate::support::scenario) use decisions::{attribute_frame_flinches, current};
pub use decisions::{extract_decisions, extract_decisions_with, extract_entries};
pub(in crate::support::scenario) use future::{
    ForeseenDamage, FutureStrikeOracle, extract_future_strikes, future_damage_hint,
};
pub(in crate::support::scenario) use last_damage::{
    broke_a_doll, last_damage_read_later, other_last_damages,
};
pub(in crate::support::scenario) use reader::who_from_text;
pub use reading::LogReading;
pub(in crate::support::scenario) use residual::neutralizing_gas_tape;
pub use residual::{extract_residual_cures, extract_residual_faints};
