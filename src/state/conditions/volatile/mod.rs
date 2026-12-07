//! The volatile conditions a Pokémon holds (DESIGN.md §30): `VolatileState` and its core — what
//! is there, what goes, what passes on, the end of the turn's counting down
//! (`volatile_state.rs`) — and its accessors by the conditions' kind: the restrictions
//! (`choices.rs`), the locks (`locks.rs`), the traps (`traps.rs`), the protections
//! (`protection.rs`), the counted and timed ones (`timers.rs`), the markers (`markers.rs`), the
//! boosts (`boosts.rs`). The kinds are in `kinds.rs`, the entries they are kept in in
//! `entries.rs`.

mod boosts;
mod choices;
mod entries;
mod kinds;
mod locks;
mod markers;
mod protection;
mod timers;
mod traps;
mod volatile_state;

pub use kinds::*;
pub use volatile_state::VolatileState;
