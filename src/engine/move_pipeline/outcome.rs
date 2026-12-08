//! What a move's run gives back: each target's outcome (`HitOutcome`) and the run's
//! (`MoveExecution`), a Z-Move's (`ZMoveExecution`).

use crate::dex::{ResolvedMove, ZStatusEffect};
use crate::engine::damage::{DamageAmount, HitBlockReason};
use crate::ids::{MoveId, PokemonId};
use crate::state::MoveResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitOutcome {
    Missed {
        target: PokemonId,
    },
    Blocked {
        target: PokemonId,
        reason: HitBlockReason,
    },
    Damaged {
        target: PokemonId,
        amount: DamageAmount,
    },
    /// A status move's effect landed on the target.
    Effect {
        target: PokemonId,
    },
    /// Magic Coat / Magic Bounce took the move over: it runs again with the reflector as its
    /// user (DESIGN.md §42.8).
    Reflected {
        target: PokemonId,
    },
    SubstituteDamaged {
        target: PokemonId,
        amount: DamageAmount,
        broken: bool,
    },
    NoEffect {
        target: PokemonId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveExecution {
    pub actor: PokemonId,
    pub move_id: MoveId,
    pub hits: Vec<HitOutcome>,
    /// BeforeMove stopped the action (sleep, freeze, paralysis, flinch, confusion …), or the
    /// move's own `beforeMoveCallback` did (Focus Punch without its focus, Bide).
    pub stopped: bool,
    /// Showdown's `MoveAborted` ran: a BeforeMove handler refused the action (Bide's release
    /// too), not the move's own `beforeMoveCallback`.
    pub aborted: bool,
    /// How the move went (Showdown `moveThisTurnResult`, DESIGN.md §22.8).
    pub result: MoveResult,
}

/// A Z-Move as the pipeline runs it (DESIGN.md §44.4). Public: the replay driver asks the
/// engine what it will run, exactly as it asks for `modified_move` (TESTING.md §6.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZMoveExecution {
    /// The move to run in place of the slot's: the Z-Move, or the base move for a status one.
    pub move_def: ResolvedMove,
    /// Showdown `isZ` on the move being used: an ability does not retype it, Encore refuses it,
    /// Gorilla Tactics and the Choice items leave it alone, and it breaks Protect.
    pub powered: bool,
    /// The base move the crystal converted (`move.baseMove`): its PP pays, and the slot's.
    pub base: MoveId,
    /// What a status move's Z power does before the move (`runZPower`).
    pub status_effect: Option<ZStatusEffect>,
}
