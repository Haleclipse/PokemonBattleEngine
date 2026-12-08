//! A Pokémon's non-volatile status and its counters.

use serde::{Deserialize, Serialize};

use crate::ids::SideId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NonVolatileStatus {
    Burn,
    Paralysis,
    Poison,
    Toxic,
    Sleep,
    Freeze,
}

/// Showdown's staleness (DESIGN.md §45.7): the Pokémon may be keeping the battle from ending.
/// Endless Battle Clause reads it at each turn's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Staleness {
    /// Its own doing: it ate a restorative berry that an item change had given it.
    Internal,
    /// A foe's doing: a foe healed it, it ate a Leppa Berry that came from another Pokémon, or a
    /// foe gave it an ability.
    External,
}

/// Runtime metadata for a major status condition.
///
/// Keeping lifecycle state beside the status prevents Toxic/Sleep counters from becoming unrelated
/// fields on `PokemonState`. More generation-specific counters can be added here without changing
/// the public meaning of `PokemonState::status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusState {
    #[serde(with = "crate::snapshot::wire")]
    pub kind: NonVolatileStatus,
    pub turns_active: u8,
    pub toxic_counter: u8,
    pub sleep_turns_remaining: Option<u8>,
    /// The sleep time rolled when the status was applied (Showdown `startTime`).
    pub sleep_turns_rolled: Option<u8>,
    /// Gen 3: the turns asleep spent on Snore / Sleep Talk since sleep last stopped the
    /// Pokémon (Showdown `skippedTime`), given back as it switches in.
    pub sleep_turns_skipped: u8,
    /// The side of the Pokémon whose doing the status is (Showdown `statusState.source`):
    /// Sleep Clause Mod counts a sleep a foe caused, not a Rest (DESIGN.md §45.7).
    #[serde(with = "crate::snapshot::wire")]
    pub inflicted_by: Option<SideId>,
}

impl StatusState {
    pub const fn new(kind: NonVolatileStatus) -> Self {
        Self {
            kind,
            turns_active: 0,
            toxic_counter: 0,
            sleep_turns_remaining: None,
            sleep_turns_rolled: None,
            sleep_turns_skipped: 0,
            inflicted_by: None,
        }
    }

    /// End-of-turn bookkeeping. The sleep counter is *not* touched here: Showdown decrements it
    /// at BeforeMove (`before_move.rs`), and so does the engine; the toxic counter (Showdown
    /// `stage`) advances when the poison damage itself runs, so a status set late in the
    /// residual schedule (Toxic Orb) starts at 1/16 the next turn.
    pub fn advance_turn(&mut self) {
        self.turns_active = self.turns_active.saturating_add(1);
    }
}

impl From<NonVolatileStatus> for StatusState {
    fn from(value: NonVolatileStatus) -> Self {
        Self::new(value)
    }
}
