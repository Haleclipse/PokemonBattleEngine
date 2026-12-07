//! The reasons and verdicts a line names: a move's failure, a `cant`, a block, the effectiveness.

use std::cmp::Ordering;

use crate::engine::{BeforeMoveBlockReason, HitBlockReason, MoveFailReason};
use crate::events::battle_event::{
    BattleEvent, BlockReason, CantReason, Effectiveness, FailReason,
};
use crate::ids::{MoveId, PokemonId};
use crate::rules::Fraction;
use crate::state::VolatileConditionKind;
use crate::view::Eye;

use super::renderer::Renderer;

/// The `cant` a BeforeMove verdict prints; `None` for the silent ones (Sky Drop's carried
/// Pokémon, Commander's Tatsugiri, a confused Pokémon's self-hit, the turn it wakes).
pub(super) fn cant_reason(reason: BeforeMoveBlockReason) -> Option<CantReason> {
    Some(match reason {
        BeforeMoveBlockReason::Sleep => CantReason::Sleep,
        BeforeMoveBlockReason::Freeze => CantReason::Freeze,
        BeforeMoveBlockReason::Paralysis => CantReason::Paralysis,
        BeforeMoveBlockReason::Flinch => CantReason::Flinch,
        BeforeMoveBlockReason::Recharge => CantReason::Recharge,
        BeforeMoveBlockReason::Disabled => CantReason::Disabled,
        BeforeMoveBlockReason::Gravity => CantReason::Gravity,
        BeforeMoveBlockReason::Taunt => CantReason::Taunt,
        BeforeMoveBlockReason::Imprison => CantReason::Imprison,
        BeforeMoveBlockReason::HealBlock => CantReason::HealBlock,
        BeforeMoveBlockReason::ThroatChop => CantReason::ThroatChop,
        BeforeMoveBlockReason::Attract => CantReason::Attract,
        BeforeMoveBlockReason::PartiallyTrapped => CantReason::PartiallyTrapped,
        BeforeMoveBlockReason::LostFocus => CantReason::LostFocus,
        BeforeMoveBlockReason::Truant => CantReason::Truant,
        BeforeMoveBlockReason::VolatileRule => CantReason::Other,
        BeforeMoveBlockReason::ChoiceLock
        | BeforeMoveBlockReason::WakingTurn
        | BeforeMoveBlockReason::Confusion
        | BeforeMoveBlockReason::SkyDropped
        | BeforeMoveBlockReason::Commanding => return None,
    })
}

pub(super) fn block_reason(reason: HitBlockReason) -> BlockReason {
    match reason {
        HitBlockReason::TypeImmunity | HitBlockReason::Airborne => BlockReason::Immune,
        HitBlockReason::Protect => BlockReason::Protected,
        HitBlockReason::Ability(ability) => BlockReason::Ability(ability),
        HitBlockReason::Item(item) => BlockReason::Item(item),
        HitBlockReason::Substitute | HitBlockReason::MissesSubstitute => BlockReason::Substitute,
        HitBlockReason::WideGuard => BlockReason::WideGuard,
        HitBlockReason::QuickGuard => BlockReason::QuickGuard,
        HitBlockReason::CraftyShield => BlockReason::CraftyShield,
        HitBlockReason::MatBlock => BlockReason::MatBlock,
        HitBlockReason::Powder => BlockReason::Powder,
        HitBlockReason::Ohko => BlockReason::Ohko,
        HitBlockReason::HealBlock => BlockReason::HealBlock,
        HitBlockReason::PsychicTerrain => BlockReason::PsychicTerrain,
        HitBlockReason::MoveImmunity => BlockReason::Immune,
        HitBlockReason::MoveRule => BlockReason::Other,
        HitBlockReason::MissesMaxedAttack => BlockReason::Other,
    }
}

/// What a hit's type effectiveness says (Showdown `-supereffective` / `-resisted`).
pub(super) fn effectiveness(modifier: Fraction) -> Effectiveness {
    match modifier.numerator.cmp(&modifier.denominator) {
        Ordering::Greater => Effectiveness::Super,
        Ordering::Less => Effectiveness::Resisted,
        Ordering::Equal => Effectiveness::Neutral,
    }
}

impl Renderer<'_> {
    pub(super) fn move_failed(
        &self,
        eye: Eye,
        actor: PokemonId,
        move_id: MoveId,
        reason: MoveFailReason,
        named: PokemonId,
    ) -> Option<BattleEvent> {
        let user = self.id(eye, actor);
        let on = self.id(eye, named);
        let failed = |reason| BattleEvent::MoveFailed {
            user,
            move_id,
            reason,
            on,
        };
        Some(match reason {
            // The `-fail` after a Choice lock's `move` line.
            MoveFailReason::BeforeMove(BeforeMoveBlockReason::ChoiceLock) => {
                failed(FailReason::Failed)
            }
            // A `cant` past BeforeMove (Focus Punch's lost focus), or one that stopped a dance
            // (the log drops the one a BeforeMove verdict already rendered).
            MoveFailReason::BeforeMove(reason) => BattleEvent::CantMove {
                pokemon: user,
                reason: cant_reason(reason)?,
                move_id: (reason == BeforeMoveBlockReason::LostFocus).then_some(move_id),
            },
            MoveFailReason::NoPp => BattleEvent::CantMove {
                pokemon: user,
                reason: CantReason::NoPp,
                move_id: Some(move_id),
            },
            MoveFailReason::NoLegalTarget => failed(FailReason::NoTarget),
            MoveFailReason::NoEffect | MoveFailReason::Condition(_) => failed(FailReason::Failed),
            MoveFailReason::FullHp => failed(FailReason::FullHp),
            MoveFailReason::Ability { holder, ability } => failed(FailReason::Ability {
                holder: self.id(eye, holder),
                ability,
            }),
            MoveFailReason::Weather(weather) => failed(FailReason::Weather(weather)),
            MoveFailReason::Powder => failed(FailReason::Powder),
            // Bide storing (`-activate|p|move: Bide`, E5d); its release is the volatile's end.
            MoveFailReason::Bide { released: false } => BattleEvent::VolatileActivated {
                pokemon: user,
                kind: VolatileConditionKind::Bide,
            },
            // Gen 1's zero-damage miss is the accuracy's (E5a).
            MoveFailReason::Bide { released: true }
            | MoveFailReason::ZeroDamage
            | MoveFailReason::Desync
            | MoveFailReason::Unsupported => return None,
        })
    }
}
