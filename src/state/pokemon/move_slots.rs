//! A Pokémon's move slots: each slot's move and PP, Mimic's overlay, a move lock.

use serde::{Deserialize, Serialize};

use crate::ids::{MoveId, PositionId};
use crate::inline_vec::{InlineItem, InlineVec};
use crate::rules::TargetPattern;
use crate::state::conditions::VolatileConditionKind;

/// A Pokémon's move slots at most: four, as `MoveSlot` indexes them (a set naming more is
/// refused, `SetError::TooManyMoves`).
pub const MAX_MOVES: usize = 4;

/// A Pokémon's move slots, inline (DESIGN.md §48.5).
pub type MoveSlots = InlineVec<MoveSlotState, MAX_MOVES>;

/// A hard lock (`PokemonState::hard_lock`): the move, the condition holding the Pokémon to it,
/// and the position the move aims at (a two-turn move's charge, a Rollout chain's first target).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveLock {
    pub move_id: MoveId,
    pub by: VolatileConditionKind,
    pub target: Option<PositionId>,
}

/// Mimic's rewrite of the move slots (Showdown `moveSlots` after `mimic`, DESIGN.md §42.3): the
/// slots the Pokémon battles with. Only the slots in `rewritten` are new in Showdown
/// (`moveSlots[i] = {…}`); the others are the own slots themselves — `clearVolatile`'s
/// `baseMoveSlots.slice()` shares them — so what is spent from them this stint stays when the
/// overlay goes (`PokemonState::drop_move_overlay`, DESIGN.md R-M8-54).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveOverlay {
    pub slots: MoveSlots,
    pub rewritten: InlineVec<usize, MAX_MOVES>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveSlotState {
    #[serde(with = "crate::snapshot::wire")]
    pub move_id: MoveId,
    pub pp: u8,
    pub max_pp: u8,
    /// Showdown `moveSlot.used`: the Pokémon spent PP on this move since it came in (Last
    /// Resort).
    pub used: bool,
    /// Showdown `moveSlot.target` where it is not the move's own: a Mimic's or Sketch's copy
    /// of a use whose `onModifyMove` aimed it elsewhere (a non-Ghost's Curse: its user). The
    /// request reads it — whether a target is chosen —, the move itself does not.
    #[serde(with = "crate::snapshot::wire")]
    pub target: Option<TargetPattern>,
}

impl InlineItem for MoveSlotState {
    const FILLER: Self = MoveSlotState::new(MoveId(0), 0);
}

impl MoveSlotState {
    pub const fn new(move_id: MoveId, pp: u8) -> Self {
        Self {
            move_id,
            pp,
            used: false,
            max_pp: pp,
            target: None,
        }
    }
}
