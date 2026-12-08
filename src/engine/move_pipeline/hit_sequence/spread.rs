//! A spread move's hit over every target that passed its gate (`apply_spread_hit`), stage by
//! stage, and the user's Emergency Exit after it.

use crate::dex::{ResolvedMove, SecondaryTrigger};
use crate::engine;
use crate::engine::context::{BattleContext, EffectSource, PendingFaints};
use crate::engine::damage::{DamageAmount, DamageApplication};
use crate::engine::move_pipeline::rage::RageHit;
use crate::engine::move_pipeline::{HitOutcome, MovePipeline};
use crate::engine::{CureReason, DamageBreakdown, DamageFlags, DamageKind, DamageRequest};
use crate::ids::PokemonId;
use crate::rules::{Fraction, RecoilTiming};
use crate::state::VolatileConditionKind;

use super::damage;

impl MovePipeline<'_> {
    /// The user's Emergency Exit check against its HP before a step that may have hurt it.
    pub(super) fn user_emergency_exit(&mut self, actor: PokemonId, hp_before: u16) {
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.emergency_exit(actor, hp_before);
    }

    /// A spread move's hit on every target that passed the gate, stage by stage as Showdown's
    /// `spreadMoveHit` runs it (DESIGN.md §15.3): Substitutes first (their damage, recoil and
    /// drain), then every other target's damage (critical, roll), then the damage lands target
    /// by target with its drain, then each target's secondaries (behind a Substitute only the
    /// user-directed ones), then each damaged target's thaw and reactions; recoil from the HP
    /// hits comes once at the end (Gen 2+). Outcomes are returned per target, in target order.
    pub(in crate::engine::move_pipeline) fn apply_spread_hit(
        &mut self,
        actor: PokemonId,
        targets: &[(PokemonId, Fraction)],
        move_def: &ResolvedMove,
        target_count: usize,
    ) -> Vec<(PokemonId, HitOutcome)> {
        let hit_rules = self.rules.hits;
        let source = EffectSource::Move {
            pokemon: actor,
            move_id: move_def.id,
        };
        let apply = |pipeline: &mut Self, target: PokemonId, amount: DamageAmount| {
            pipeline.roll_focus_band(target);
            let amount = pipeline.focus_item_holds(target, amount, move_def);
            let mut ctx = BattleContext::new(pipeline.state, pipeline.rules, pipeline.trace);
            ctx.apply_damage(DamageRequest {
                target,
                amount,
                kind: DamageKind::Move,
                source,
                flags: DamageFlags {
                    bypass_substitute: move_def.flags.bypass_substitute,
                    spare_one_hp: move_def.behavior.spares_target,
                    instafaint: false,
                    single_strike: damage::strikes_once(move_def),
                    future_move: move_def.flags.future_move,
                },
            })
        };
        let behind_substitute = |pipeline: &Self, target: PokemonId| {
            !move_def.flags.bypass_substitute
                && pipeline
                    .state
                    .pokemon(target)
                    .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute))
        };
        let mut outcomes: Vec<Option<HitOutcome>> = vec![None; targets.len()];

        // Showdown `tryPrimaryHitEvent`: the user's gem goes at the first target, before any
        // Substitute takes its hit.
        for &(target, _) in targets {
            self.use_gem(actor, target, move_def);
            self.source_try_primary_hit(actor, target, move_def);
            self.arm_focus_item(actor, target);
        }
        // 0. Substitutes (Showdown `tryPrimaryHitEvent`): each takes its hit, recoil and drain.
        for (index, &(target, effectiveness)) in targets.iter().enumerate() {
            if !behind_substitute(self, target) {
                continue;
            }
            let breakdown =
                self.resolve_standard_damage(actor, target, move_def, target_count, effectiveness);
            outcomes[index] = Some(match apply(self, target, breakdown.final_damage) {
                DamageApplication::Substitute { amount, broken, .. } => {
                    self.apply_substitute_recoil(actor, move_def, u32::from(amount.0));
                    self.apply_drain(actor, target, move_def, amount.0, true);
                    self.rage_struck(actor, target, move_def, RageHit::Substitute);
                    self.target_hit_event(actor, target, breakdown.critical.0, true);
                    // The move's `onAfterSubDamage` (Core Enforcer, Flame Burst); the holder's
                    // Air Balloon pops.
                    self.hit_or_sub(actor, target, move_def);
                    self.after_hit(actor, target, move_def, false);
                    self.substitute_pops_balloon(target);
                    HitOutcome::SubstituteDamaged {
                        target,
                        amount,
                        broken,
                    }
                }
                DamageApplication::Hp { amount, .. } => HitOutcome::Damaged { target, amount },
                DamageApplication::Prevented { .. } => HitOutcome::NoEffect { target },
            });
        }

        // 1. Every other target's damage (`getSpreadDamage`), before any of it lands.
        let damages: Vec<Option<DamageBreakdown>> = targets
            .iter()
            .enumerate()
            .map(|(index, &(target, effectiveness))| {
                outcomes[index].is_none().then(|| {
                    self.resolve_standard_damage(
                        actor,
                        target,
                        move_def,
                        target_count,
                        effectiveness,
                    )
                })
            })
            .collect();

        // 2. The damage lands target by target (`spreadDamage`), each with its drain.
        let mut dealt_total: u32 = 0;
        for (index, &(target, _)) in targets.iter().enumerate() {
            let Some(breakdown) = damages[index] else {
                continue;
            };
            outcomes[index] = Some(match apply(self, target, breakdown.final_damage) {
                DamageApplication::Hp { amount, .. } => {
                    if hit_rules.recoil_timing == RecoilTiming::PerHit && amount.0 > 0 {
                        self.apply_recoil(actor, move_def, u32::from(amount.0));
                    } else {
                        dealt_total += u32::from(amount.0);
                    }
                    self.apply_drain(actor, target, move_def, amount.0, false);
                    HitOutcome::Damaged { target, amount }
                }
                DamageApplication::Substitute { amount, broken, .. } => {
                    HitOutcome::SubstituteDamaged {
                        target,
                        amount,
                        broken,
                    }
                }
                DamageApplication::Prevented { .. } => HitOutcome::NoEffect { target },
            });
        }

        // 3. The move's own `onHit` on each body it struck (`runMoveEffects`): Core Enforcer,
        //    Thousand Waves; then the body's (`runEvent('Hit')`: Anger Point).
        for (index, &(target, effectiveness)) in targets.iter().enumerate() {
            if let Some(HitOutcome::Damaged { amount, .. }) = outcomes[index] {
                self.hit_or_sub(actor, target, move_def);
                self.hit_traps(actor, target, move_def);
                self.hit_takes_item(actor, target, move_def);
                self.struck_volatile_reactions(actor, target, move_def);
                let critical = damages[index].is_some_and(|breakdown| breakdown.critical.0);
                self.target_hit_event(actor, target, critical, false);
                self.item_hit_event(actor, target, move_def, amount.0, effectiveness);
            }
        }

        // 4. The move's `self` effects (`selfDrops`) for each target it reached, a Substitute's
        // too (only a `false` target is skipped): its own `self` once, a Max Move's for each.
        for (index, outcome) in outcomes.iter().enumerate() {
            if matches!(
                outcome,
                Some(HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. })
            ) {
                self.move_self(actor, targets[index].0, move_def);
                self.max_move_effect(actor, move_def);
            }
        }

        // 5. Secondaries, target by target.
        let mut picked = vec![None; targets.len()];
        for (index, &(target, _)) in targets.iter().enumerate() {
            let behind = match outcomes[index] {
                Some(HitOutcome::Damaged { .. }) => false,
                Some(HitOutcome::SubstituteDamaged { .. }) => true,
                _ => continue,
            };
            picked[index] = self.apply_secondary_effects(
                actor,
                target,
                Some(target),
                move_def,
                SecondaryTrigger::PerTargetHit,
                behind,
            );
            self.z_move_terrain(actor, move_def);
        }

        // 6b. `forceSwitch`, then 7. `DamagingHit`: a frozen target thaws, then its reactions
        //     (Rough Skin …).
        for (index, &(target, _)) in targets.iter().enumerate() {
            if matches!(outcomes[index], Some(HitOutcome::Damaged { .. })) {
                self.force_switch_step(actor, target, move_def);
            }
        }
        // Gen 3-4 Rage builds on every damaged target first (Showdown's `DamagingHit` runs the
        // whole event left to right, the cartridge's step at its head, §15.19).
        for (index, &(target, _)) in targets.iter().enumerate() {
            if matches!(outcomes[index], Some(HitOutcome::Damaged { .. })) {
                self.rage_stage(actor, target);
            }
        }
        let user_hp = self.state.pokemon(actor).map_or(0, |p| p.hp);
        for (index, &(target, effectiveness)) in targets.iter().enumerate() {
            let Some(HitOutcome::Damaged { amount, .. }) = outcomes[index] else {
                continue;
            };
            if engine::thaws_target_on_hit(self.rules, move_def, picked[index]) {
                self.thaw(target, CureReason::Thawed);
            }
            self.run_damaging_hit_reactions(actor, target, move_def, (amount.0, 0), effectiveness);
        }
        // 8. The move's `onAfterHit` on every damaged target, once all have reacted (no spread
        //    move of Gen 1-4, where it would come first, has one).
        for (index, &(target, _)) in targets.iter().enumerate() {
            if matches!(outcomes[index], Some(HitOutcome::Damaged { .. })) {
                self.after_hit(actor, target, move_def, true);
            }
        }
        self.user_emergency_exit(actor, user_hp);
        // `hitStepMoveHitLoop`'s `mindBlownRecoil`, before the hit's `Update` as for a single
        // target: a berry the spread hit brought into reach is eaten after it (R-M8-112).
        if outcomes.iter().any(|outcome| {
            matches!(
                outcome,
                Some(HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. })
            )
        }) {
            self.after_move_self_damage(actor, move_def.id);
        }
        // The hit's `Update` (`hitStepMoveHitLoop`: a spread move hits once, every target).
        if self.rules.update.in_move.after_hit(false) {
            BattleContext::new(self.state, self.rules, self.trace)
                .run_update(PendingFaints::Pending);
        }
        // `faintMessages` at the hit loop's end: the knocked-out Pokémon's Destiny Bond and
        // Grudge (Gen 4+), then a knocked-out gas holder's gas and strong weather, end here.
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.knocked_out_bonds();
        ctx.knocked_out_gas_ends();
        ctx.knocked_out_strong_weather_ends();

        if dealt_total > 0 && move_def.recoil.is_some() {
            let user_hp = self.state.pokemon(actor).map_or(0, |p| p.hp);
            self.apply_recoil(actor, move_def, dealt_total);
            self.note_recoil_knock_out(actor, user_hp);
            self.user_emergency_exit(actor, user_hp);
        }
        targets
            .iter()
            .zip(outcomes)
            .filter_map(|(&(target, _), outcome)| outcome.map(|outcome| (target, outcome)))
            .collect()
    }
}
