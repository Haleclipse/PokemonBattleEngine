//! What a battle has shown its observers (DESIGN.md §47.0 items 9, 11 and 12, M10.4c): kept for
//! the stable API's views alone — no rule of the battle reads it (`tests/architecture.rs`). The
//! engine learns it from its own events as they happen, whatever the trace keeps
//! (`TraceEvent::disclosure`, `BattleTrace::push`), so it is part of the state: a snapshot, a
//! clone and a rewind keep it.
//!
//! Observers know a Pokémon by what they see of it: an Illusion's disguise is the Pokémon they
//! saw come in. While it is on the field they watch it; once it has left, they know it as it was
//! when they last saw it (`Sighting`) — a heal it takes as it goes (Regenerator) they do not see.

mod disclosure;
mod learn;
mod moves;
mod revealed;
mod sightings;
mod volatiles;

pub use disclosure::Disclosure;
pub use learn::Knowledge;
pub use revealed::Revealed;
pub use sightings::Sighting;
pub use volatiles::VolatileVisibility;
