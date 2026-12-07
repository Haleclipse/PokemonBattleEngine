//! A Pokémon's battle state (`PokemonState`) and the parts it is made of: its stats and stages,
//! status, move slots, gender, ability, item and formes.

mod ability;
mod forme;
mod gender;
mod item;
mod move_slots;
mod pokemon_state;
mod stats;
mod status;

pub use ability::AbilityState;
pub use forme::{Forme, TransformState};
pub use gender::Gender;
pub use item::ItemState;
pub use move_slots::{MAX_MOVES, MoveLock, MoveOverlay, MoveSlotState, MoveSlots};
pub use pokemon_state::PokemonState;
pub use stats::{BattleStats, KeptRaises, Stat, StatStages};
pub use status::{NonVolatileStatus, Staleness, StatusState};
