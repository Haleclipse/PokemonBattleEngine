//! The hit gate's stages in the generation's order (`resolve_hit_gate`), Dragon Darts' split
//! taken step by step, and the block a stage records.

use crate::dex::{MoveCategory, PrimaryEffect, ResolvedMove, StatusMoveEffect};
use crate::engine::context::BattleContext;
use crate::engine::damage::HitBlockReason;
use crate::engine::move_pipeline::outcome::HitOutcome;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::{Fraction, HitStepOrder};
use crate::state::{NonVolatileStatus, VolatileConditionKind};

use super::effectiveness;

/// Where a target stands once its hit gate passed TryHit (`MovePipeline::hit_gate_through_try_hit`):
/// what the generation's order leaves for the rest of the gate.
#[derive(Debug, Clone, Copy)]
pub(in crate::engine::move_pipeline) enum PastTryHit {
    /// Gen 7+ (TryHit first): type immunity, the move's immunities and accuracy ahead.
    TypeAhead,
    /// Gen 1-2, 5-6 (type immunity first): the type effectiveness known; accuracy ahead.
    AccuracyAhead(Fraction),
    /// Gen 3-4 (TryHit after the accuracy roll): every step taken.
    Done(Fraction),
}

/// Whether an accuracy check's miss shows (Showdown `-miss`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::engine::move_pipeline) enum MissLine {
    /// It shows — but for a split Dragon Darts' dart (`smartTarget`), which misses without a
    /// word.
    Shown,
    /// It does not: a later hit of a `multiaccuracy` move, whose sequence ends quietly; a Gen 3
    /// miss against an immune target, shown as the immunity.
    Quiet,
}

impl MovePipeline<'_> {
    /// The shared per-target hit gate: semi-invulnerability, then type immunity (damaging
    /// primaries only, because a custom primary's own pipeline such as status application owns
    /// its immunity rules), TryHit (Protect / ability / item / powder), one-hit KO immunity and
    /// accuracy in the generation's order (`HitRules::step_order`), and last a Substitute
    /// against a status move. On success the resolved type effectiveness is returned so the
    /// damage primary does not recompute it.
    pub(in crate::engine::move_pipeline) fn resolve_hit_gate(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<Fraction, HitOutcome> {
        let past = self.hit_gate_through_try_hit(actor, target, move_def)?;
        self.hit_gate_after_try_hit(actor, target, move_def, past)
    }

    /// Semi-invulnerability (Showdown `hitStepInvulnerabilityEvent`): a target in the air /
    /// underground is missed outright unless something reaches it — the user itself too, from
    /// Gen 2 (`TwoTurnRules::hides_from_itself`).
    pub(in crate::engine::move_pipeline) fn invulnerability_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        let Some(kind) =
            crate::engine::two_turn::dodged_by(self.state, self.rules, actor, target, move_def)
        else {
            return Ok(());
        };
        // Gen 2 on the cartridge: the flag is read (and cleared) before the target's flight
        // makes Earthquake, Fissure or Magnitude miss.
        if crate::engine::context::locked_on(self.state, self.rules, actor, target) {
            BattleContext::new(self.state, self.rules, self.trace).consume_locked_on(target);
        }
        // A split Dragon Darts' first failure says nothing and ends the split (`smartTarget`).
        let shown = !self.smart_quiet;
        self.smart_quiet = false;
        self.trace.push(TraceEvent::SemiInvulnerableDodged {
            actor,
            target,
            move_id: move_def.id,
            kind,
            shown,
        });
        // Gen 4 checks the type chart all the same: an immune target makes the move a failure
        // (`noEffect`) — Thrash's and Uproar's turn (R-M11-194).
        if self.rules.hits.type_chart_past_semi_invulnerable
            && effectiveness::type_immunity(self.state, self.rules, target, move_def).1
                == Some(HitBlockReason::TypeImmunity)
        {
            self.semi_invulnerable_immune = true;
        }
        Err(HitOutcome::Missed { target })
    }

    /// The hit gate up to TryHit, Magic Coat's and Magic Bounce's reflection included: where a
    /// move with several targets has every target pass this stage before any goes on (Gen 4+,
    /// Showdown's `trySpreadMoveHit` running each step over all targets, `HitRules::
    /// staged_spread_hits`, DESIGN.md R-M8-77).
    pub(in crate::engine::move_pipeline) fn hit_gate_through_try_hit(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<PastTryHit, HitOutcome> {
        // 0. Semi-invulnerability.
        self.invulnerability_step(actor, target, move_def)?;
        self.hit_gate_to_try_hit(actor, target, move_def)
    }

    /// `hit_gate_through_try_hit` past the semi-invulnerability: the steps up to TryHit in the
    /// generation's order, TryHit's included.
    fn hit_gate_to_try_hit(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<PastTryHit, HitOutcome> {
        let move_id = move_def.id;
        match self.rules.hits.step_order {
            HitStepOrder::ImmunityFirst => {
                let effectiveness = self.type_immunity_step(actor, target, move_def)?;
                if !self.rules.hits.move_immunity_after_try_hit {
                    self.move_immunity_step(actor, target, move_def)?;
                }
                self.try_hit_step(actor, target, move_def)?;
                Ok(PastTryHit::AccuracyAhead(effectiveness))
            }
            HitStepOrder::TryHitFirst => {
                self.try_hit_step(actor, target, move_def)?;
                Ok(PastTryHit::TypeAhead)
            }
            HitStepOrder::AccuracyBeforeTryHit => {
                let effectiveness = self.type_immunity_step(actor, target, move_def)?;
                self.ohko_step(actor, target, move_def)?;
                self.gate_accuracy(actor, target, move_def, MissLine::Shown)?;
                self.move_immunity_step(actor, target, move_def)?;
                self.try_hit_step(actor, target, move_def)?;
                Ok(PastTryHit::Done(effectiveness))
            }
            // Gen 3 `tryMoveHit`: the immunity is known first but only reported after the
            // accuracy roll (a miss against an immune target is `-immune` too) and TryHit.
            HitStepOrder::AccuracyFirst => {
                let (effectiveness, immunity) = self.type_immunity(target, move_def);
                // Gen 3's `tryMoveHit` treats the move's own immunity like the type's.
                let immunity = immunity.or_else(|| {
                    crate::engine::move_immune(self.state, self.rules, actor, target, move_def)
                        .then_some(HitBlockReason::MoveImmunity)
                });
                self.ohko_step(actor, target, move_def)?;
                let miss = if immunity.is_some() {
                    MissLine::Quiet
                } else {
                    MissLine::Shown
                };
                let accuracy = self.gate_accuracy(actor, target, move_def, miss);
                if let Some(reason) = immunity
                    && accuracy.is_err()
                {
                    self.immune_target_missed = true;
                    return Err(self.block(actor, target, move_id, reason));
                }
                accuracy?;
                if let Err(outcome) = self.try_hit_step(actor, target, move_def) {
                    if immunity == Some(HitBlockReason::TypeImmunity)
                        && matches!(
                            outcome,
                            HitOutcome::Blocked {
                                reason: HitBlockReason::Ability(
                                    crate::ids::AbilityId::WONDER_GUARD
                                ),
                                ..
                            }
                        )
                    {
                        self.type_immune_target_guarded = true;
                    }
                    return Err(outcome);
                }
                if let Some(reason) = immunity {
                    return Err(self.block(actor, target, move_id, reason));
                }
                Ok(PastTryHit::Done(effectiveness))
            }
        }
    }

    /// The rest of the hit gate once TryHit passed: the steps the generation's order puts after
    /// it, then the protection-breaking, boost-stealing and move-specific `TryHit`s and a
    /// Substitute against a status move.
    pub(in crate::engine::move_pipeline) fn hit_gate_after_try_hit(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        past: PastTryHit,
    ) -> Result<Fraction, HitOutcome> {
        let (type_effectiveness, accuracy_ahead) =
            self.hit_gate_to_accuracy(actor, target, move_def, past)?;
        if accuracy_ahead {
            self.gate_accuracy(actor, target, move_def, MissLine::Shown)?;
        }
        self.hit_gate_after_accuracy(actor, target, move_def)?;
        Ok(type_effectiveness)
    }

    /// The steps the generation's order puts between TryHit and the accuracy check: the type
    /// effectiveness, and whether the accuracy check is still to come (not where TryHit came
    /// after it).
    fn hit_gate_to_accuracy(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        past: PastTryHit,
    ) -> Result<(Fraction, bool), HitOutcome> {
        match past {
            PastTryHit::AccuracyAhead(effectiveness) => {
                if self.rules.hits.move_immunity_after_try_hit {
                    self.move_immunity_step(actor, target, move_def)?;
                }
                self.powder_immunity_step(actor, target, move_def)?;
                self.ohko_step(actor, target, move_def)?;
                self.gen1_counter_step(actor, target, move_def)?;
                Ok((effectiveness, true))
            }
            PastTryHit::TypeAhead => {
                let effectiveness = self.type_immunity_step(actor, target, move_def)?;
                self.move_immunity_step(actor, target, move_def)?;
                self.powder_immunity_step(actor, target, move_def)?;
                self.prankster_immunity_step(actor, target, move_def.id)?;
                self.ohko_step(actor, target, move_def)?;
                Ok((effectiveness, true))
            }
            PastTryHit::Done(effectiveness) => Ok((effectiveness, false)),
        }
    }

    /// Dragon Darts' split (`smartTarget`): Showdown's `trySpreadMoveHit` takes each hit step
    /// over both targets before the next, and the split's first failure in that order — a
    /// target out of reach, a protection, Wonder Guard, the type chart, a miss — says nothing and
    /// ends the split (`smart_quiet`; R-M11-121, R-M11-293). The targets that passed, with their
    /// type effectiveness; the others' outcomes go to `blocked`.
    pub(in crate::engine::move_pipeline) fn smart_hit_gates(
        &mut self,
        actor: PokemonId,
        targets: &[PokemonId],
        move_def: &ResolvedMove,
        blocked: &mut Vec<HitOutcome>,
    ) -> Vec<(PokemonId, Fraction)> {
        self.smart_quiet = true;
        let mut reached = Vec::new();
        for &target in targets {
            match self.invulnerability_step(actor, target, move_def) {
                Ok(()) => reached.push(target),
                Err(outcome) => blocked.push(outcome),
            }
        }
        let mut past_try_hit = Vec::new();
        for target in reached {
            match self.hit_gate_to_try_hit(actor, target, move_def) {
                Ok(past) => past_try_hit.push((target, past)),
                Err(outcome) => blocked.push(outcome),
            }
        }
        let mut to_accuracy = Vec::new();
        for (target, past) in past_try_hit {
            match self.hit_gate_to_accuracy(actor, target, move_def, past) {
                Ok((effectiveness, ahead)) => to_accuracy.push((target, effectiveness, ahead)),
                Err(outcome) => blocked.push(outcome),
            }
        }
        let mut accurate = Vec::new();
        for (target, effectiveness, ahead) in to_accuracy {
            let accuracy = if ahead {
                self.gate_accuracy(actor, target, move_def, MissLine::Shown)
            } else {
                Ok(())
            };
            match accuracy {
                Ok(()) => accurate.push((target, effectiveness)),
                Err(outcome) => blocked.push(outcome),
            }
        }
        self.smart_quiet = false;
        let mut passed = Vec::new();
        for (target, effectiveness) in accurate {
            match self.hit_gate_after_accuracy(actor, target, move_def) {
                Ok(()) => passed.push((target, effectiveness)),
                Err(outcome) => blocked.push(outcome),
            }
        }
        passed
    }

    /// The hit gate past the accuracy check: the protection-breaking, boost-stealing and
    /// move-specific `TryHit`s and a Substitute against a status move.
    fn hit_gate_after_accuracy(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        let move_id = move_def.id;
        // Showdown `hitStepBreakProtect`, once the hit steps passed (Feint is not protectable
        // itself): the target's protection and its side's guards come down.
        if move_def.breaks_protect {
            self.break_protection(actor, target, move_def.id);
        }
        // Showdown `hitStepStealBoosts` (Spectral Thief), before any hit.
        if move_def.steals_boosts {
            BattleContext::new(self.state, self.rules, self.trace).steal_boosts(
                actor,
                target,
                move_def.id,
            );
        }

        // Sky Drop's `onTryHit` (§15.23, after the accuracy check): the carrying up, or the drop.
        if move_def.behavior.sky_drop {
            self.sky_drop_try_hit(actor, target)?;
        }

        // Gen 2 Swagger's `onTryHit` (in `moveHit`, after the accuracy roll): a target whose
        // Attack is maxed out — stage +6, or 999 with its stages — makes it miss (`-miss|user`).
        if move_def.behavior.misses_maxed_attack
            && self.state.pokemon(target).is_some_and(|p| {
                p.stages.attack >= 6
                    || crate::engine::stats::apply_stage(
                        self.rules,
                        p.battle_stats().attack,
                        p.stages.attack,
                    ) >= 999
            })
        {
            return Err(self.block(actor, target, move_id, HitBlockReason::MissesMaxedAttack));
        }

        // Low Kick, Grass Knot, Heavy Slam, Heat Crash (their own `onTryHit`, in `spreadMoveHit`
        // after the accuracy check): the move fails against a Dynamaxed target — its weight
        // cannot be read (DESIGN.md §44.5) — once its accuracy was drawn (R-M9-33).
        if move_def.behavior.dynamax_only_try_hit
            && self
                .state
                .pokemon(target)
                .is_some_and(|pokemon| pokemon.volatiles.contains(VolatileConditionKind::Dynamax))
        {
            return Err(self.block(actor, target, move_id, HitBlockReason::MoveRule));
        }

        // The move's own `onTryHit` (`spreadMoveHit`, after the accuracy check): Yawn needs a
        // target without a status (`-fail|user`); Gen 4 Embargo one neither Multitype nor
        // holding a Griseous Orb — the ability and the item as they are, suppressed or not;
        // Gastro Acid an ability that can be suppressed.
        if let Some(rule) = move_def.behavior.target_rule
            && self.state.pokemon(target).is_some_and(|p| match rule {
                // Gen 3-4 (the cartridge, issues.md I63): not while an uproar keeps the target
                // awake.
                crate::effects::moves::TargetRule::TargetUnstatused => {
                    p.status.is_some()
                        || (self.rules.conditions.uproar.yawn_fails
                            && crate::engine::context::kept_awake(self.state, self.rules, target))
                }
                crate::effects::moves::TargetRule::ItemBoundTarget => {
                    crate::engine::raw_ability(p) == crate::ids::AbilityId::MULTITYPE
                        || p.held_item == Some(crate::ids::ItemId::GRISEOUS_ORB)
                }
                crate::effects::moves::TargetRule::SuppressibleAbility => self
                    .rules
                    .conditions
                    .cant_suppress
                    .contains(&crate::engine::raw_ability(p)),
                crate::effects::moves::TargetRule::UserMovesLast => self
                    .state
                    .pending_movers
                    .iter()
                    .any(|mover| *mover != actor),
            })
        {
            return Err(self.block(actor, target, move_id, HitBlockReason::MoveRule));
        }
        // Gastro Acid's `onTryHit`, then: Ability Shield (`hasItem`: its effects must apply)
        // blocks it (`-block`, no `-fail`).
        if move_def.behavior.target_rule
            == Some(crate::effects::moves::TargetRule::SuppressibleAbility)
            && crate::engine::held_item_id(self.state, self.rules, target)
                == Some(crate::ids::ItemId::ABILITY_SHIELD)
        {
            return Err(self.block(
                actor,
                target,
                move_id,
                HitBlockReason::Item(crate::ids::ItemId::ABILITY_SHIELD),
            ));
        }
        // Poltergeist's `onTryHit`: `-activate|target|move: Poltergeist|<item>` names the
        // target's item (R-M10-40).
        if move_def.behavior.announcement == Some(crate::effects::moves::Announcement::TargetItem)
            && let Some(item) = self.state.pokemon(target).and_then(|p| p.held_item)
        {
            BattleContext::new(self.state, self.rules, self.trace).announce_item(
                target,
                item,
                Some(crate::engine::EffectSource::Move {
                    pokemon: actor,
                    move_id: move_def.id,
                }),
            );
        }
        // Gen 5+ Uproar's `onTryHit`: the sleepers wake.
        self.uproar_wakes_on_hit(target, move_def);

        // A Substitute absorbs damaging moves (DamageApplication) but makes status moves fail,
        // once they have passed the other steps (Showdown `onTryPrimaryHit`, in the hit loop):
        // declarative ones and, from Gen 2, custom ones aimed at a foe (Leech Seed) alike. Gen
        // 1's only stops poison, stat drops and confusion (gen1 `substitute` `onTryHit`): sleep
        // and paralysis go through.
        let status_move = match &move_def.primary_effect {
            PrimaryEffect::Status(effect) if self.rules.conditions.substitute_gen1 => matches!(
                effect,
                StatusMoveEffect::SetStatus(NonVolatileStatus::Poison | NonVolatileStatus::Toxic)
                    | StatusMoveEffect::StatStages(_)
                    | StatusMoveEffect::Volatile(VolatileConditionKind::Confusion)
            ),
            // Gen 2: Swagger's stat stages go through (its confusion is dropped, `primary`).
            PrimaryEffect::Status(_)
                if self.rules.conditions.substitute_gen2_quirks
                    && move_def.behavior.boosts_through_gen2_substitute =>
            {
                false
            }
            PrimaryEffect::Status(_) => true,
            // A move that calls another from its `onTryHit` (Nature Power, Mirror Move, Me First:
            // `callsMove`, aimed at a foe) is over by then: the move it calls meets the Substitute
            // itself (DESIGN.md R-M8-81).
            // Gen 2's Mean Look and Spider Web go through (`MoveBehavior::through_gen2_substitute`).
            PrimaryEffect::Custom => {
                move_def.category == MoveCategory::Status
                    && !self.rules.conditions.substitute_gen1
                    && !move_def.calls_move
                    && !(self.rules.conditions.substitute_gen2_quirks
                        && move_def.behavior.through_gen2_substitute)
            }
            _ => false,
        };
        let behind_substitute = target != actor
            && self
                .state
                .pokemon(target)
                .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute));
        if status_move && !move_def.flags.bypass_substitute && behind_substitute {
            return Err(self.block(actor, target, move_id, HitBlockReason::Substitute));
        }
        // Gen 2: a draining move misses a Pokémon behind a Substitute (`-miss`, after the
        // accuracy roll).
        if self.rules.conditions.substitute_gen2_quirks
            && move_def.drain.is_some()
            && behind_substitute
        {
            return Err(self.block(actor, target, move_id, HitBlockReason::MissesSubstitute));
        }

        Ok(())
    }

    /// Sky Drop's `onTryHit` (§15.23). The drop (the user carries someone): it lets go of them
    /// first (`removeVolatile('skydrop')`); a target other than the one carried fails, a Flying
    /// type is immune (`-immune`, `null`). The carrying up: a target behind a Substitute or on the
    /// user's side fails; Gen 6+ one of 200 kg or more is too heavy (`-fail … [heavy]`, `null`);
    /// otherwise the user carries it up (`BattleContext::lift`) and the move stops (`null`).
    fn sky_drop_try_hit(&mut self, actor: PokemonId, target: PokemonId) -> Result<(), HitOutcome> {
        let move_id = crate::ids::MoveId::SKY_DROP;
        let carried = self
            .state
            .pokemon(actor)
            .and_then(|pokemon| pokemon.volatiles.sky_drop_target());
        if let Some(carried) = carried {
            BattleContext::new(self.state, self.rules, self.trace).end_sky_drop(actor);
            if target != carried {
                return Err(self.block(actor, target, move_id, HitBlockReason::MoveRule));
            }
            if BattleContext::new(self.state, self.rules, self.trace)
                .has_type(target, crate::dex::PokemonType::Flying)
            {
                return Err(self.block(actor, target, move_id, HitBlockReason::TypeImmunity));
            }
            return Ok(());
        }
        let same_side =
            self.state.pokemon(actor).map(|p| p.side) == self.state.pokemon(target).map(|p| p.side);
        let behind_substitute = self
            .state
            .pokemon(target)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute));
        if behind_substitute || same_side {
            return Err(self.block(actor, target, move_id, HitBlockReason::MoveRule));
        }
        if self.rules.conditions.sky_drop_heavy_fails
            && crate::engine::weight_hg(self.state, self.rules, self.dex, target) >= 2000
        {
            // `-fail|target|move: Sky Drop|[heavy]`.
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id,
                reason: crate::engine::MoveFailReason::NoEffect,
                shown: true,
                named: target,
            });
            return Err(HitOutcome::NoEffect { target });
        }
        let aimed = self.state.active_position(target, &self.rules.topology);
        BattleContext::new(self.state, self.rules, self.trace).lift(actor, target, aimed);
        Err(HitOutcome::NoEffect { target })
    }

    /// Records a block and returns its outcome. While Dragon Darts still splits (`smart_quiet`),
    /// a protection, Wonder Guard or the type chart turns the target away without a word and
    /// ends the split (Showdown: their `onTryHit` sets `move.smartTarget` false instead of the
    /// line, R-M11-121; `runImmunity(move, !move.smartTarget)`, R-M11-293).
    pub(super) fn block(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_id: crate::ids::MoveId,
        reason: HitBlockReason,
    ) -> HitOutcome {
        self.block_shown(actor, target, move_id, reason, true)
    }

    /// `block`, said only where `shown` (an absorbing ability that took says only its own line).
    pub(super) fn block_shown(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_id: crate::ids::MoveId,
        reason: HitBlockReason,
        shown: bool,
    ) -> HitOutcome {
        let quiet = self.smart_quiet
            && matches!(
                reason,
                HitBlockReason::Protect
                    | HitBlockReason::Ability(crate::ids::AbilityId::WONDER_GUARD)
                    // `runImmunity(move, !move.smartTarget)`: the type's says nothing either.
                    | HitBlockReason::TypeImmunity
                    | HitBlockReason::Airborne
            );
        if quiet {
            self.smart_quiet = false;
        }
        self.trace.push(TraceEvent::HitBlocked {
            actor,
            target,
            move_id,
            reason,
            shown: shown && !quiet,
        });
        HitOutcome::Blocked { target, reason }
    }
}
