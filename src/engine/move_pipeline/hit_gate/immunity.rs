//! The hit gate's immunity steps: the move's own (`onTryImmunity`), powder's, Prankster's, the
//! type chart's, a one-hit KO's, Gen 1 Counter's.

use crate::dex::{FixedDamage, ResolvedMove, Retaliation};
use crate::engine;
use crate::engine::damage::HitBlockReason;
use crate::engine::move_pipeline::outcome::HitOutcome;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::Fraction;

use super::effectiveness;

impl MovePipeline<'_> {
    /// Showdown `hitStepTryImmunity`: the move's own immunity check (`onTryImmunity`).
    pub(super) fn move_immunity_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        if crate::engine::move_immune(self.state, self.rules, actor, target, move_def) {
            return Err(self.block(actor, target, move_def.id, HitBlockReason::MoveImmunity));
        }
        Ok(())
    }

    /// Showdown `hitStepTryImmunity`: a Grass-type target (Gen 6+) shrugs a powder move off
    /// (`-immune`, before the accuracy check) — after the abilities, so Sap Sipper and its kin
    /// absorb it first.
    pub(super) fn powder_immunity_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        let grass = move_def.flags.powder
            && target != actor
            && self.rules.conditions.powder_immunity
            && self.state.pokemon(target).is_some_and(|pokemon| {
                crate::engine::types_of(self.state, self.rules, pokemon)
                    .contains(crate::dex::PokemonType::Grass)
            });
        if grass {
            return Err(self.block(actor, target, move_def.id, HitBlockReason::Powder));
        }
        Ok(())
    }

    /// Gen 7+ `hitStepTryImmunity`: a Dark-type foe is immune to a move Prankster boosted, while
    /// its user still has Prankster (`-immune`, before the accuracy check).
    pub(super) fn prankster_immunity_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_id: crate::ids::MoveId,
    ) -> Result<(), HitOutcome> {
        if crate::engine::prankster_immune(
            self.state,
            self.rules,
            actor,
            target,
            self.prankster_boosted,
        ) {
            return Err(self.block(actor, target, move_id, HitBlockReason::TypeImmunity));
        }
        Ok(())
    }

    /// The type chart against the target and whether it makes the target immune
    /// (`type_immunity`), traced.
    pub(super) fn type_immunity(
        &mut self,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> (Fraction, Option<HitBlockReason>) {
        let (type_effectiveness, reason) =
            effectiveness::type_immunity(self.state, self.rules, target, move_def);
        if move_def.flags.type_immunity {
            self.trace.push(TraceEvent::TypeEffectivenessResolved {
                target,
                move_id: move_def.id,
                move_type: move_def.move_type,
                modifier: type_effectiveness,
            });
        }
        (type_effectiveness, reason)
    }

    pub(in crate::engine::move_pipeline) fn type_immunity_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<Fraction, HitOutcome> {
        match self.type_immunity(target, move_def) {
            (_, Some(reason)) => Err(self.block(actor, target, move_def.id, reason)),
            (effectiveness, None) => Ok(effectiveness),
        }
    }

    /// One-hit KO moves fail outright against a target they cannot affect (Showdown
    /// `-immune|target|[ohko]`, at the accuracy step).
    pub(super) fn ohko_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        if crate::engine::ohko_blocked(self.state, self.rules, actor, target, move_def) {
            return Err(self.block(actor, target, move_def.id, HitBlockReason::Ohko));
        }
        Ok(())
    }

    /// Gen 1 Counter with nothing to strike back at — the move its target last selected is not
    /// counterable, or there is no last damage — misses before the accuracy roll (pokered
    /// `HandleCounterMove` returns before `MoveHitTest`): nothing is drawn and the battle's last
    /// damage stays for a Bide to store (R-M11-273). Showdown rolls the accuracy first, and its
    /// miss clears the last damage.
    pub(super) fn gen1_counter_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        let counter = move_def.fixed_damage == Some(FixedDamage::Retaliation(Retaliation::Counter));
        if self.rules.conditions.retaliation.gen1_last_damage
            && counter
            && engine::gen1_counter_damage(self.state, self.dex, target).is_none()
        {
            // `-fail|user` (the gen1 Counter names its user, R-M11-294).
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id: move_def.id,
                reason: crate::engine::MoveFailReason::NoEffect,
                shown: true,
                named: actor,
            });
            return Err(HitOutcome::NoEffect { target });
        }
        Ok(())
    }
}
