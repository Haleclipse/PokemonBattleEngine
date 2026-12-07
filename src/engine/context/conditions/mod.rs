//! `BattleContext`'s condition mutations: volatile conditions (Protect, Substitute, flinch,
//! confusion, Leech Seed), side conditions (entry hazards, Tailwind) and field conditions
//! (Trick Room, weather, terrain). Split out of `context/mod.rs`; every method here is still
//! `BattleContext`'s and traces what it changes.

mod confusion;
mod field;
mod move_volatiles;
mod protection;
mod refusals;
mod side;
mod substitute;
mod turn_volatiles;
mod volatile_end;

pub use protection::StallEffect;
