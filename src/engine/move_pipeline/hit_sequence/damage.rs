//! A damaging move's hits on one target (`apply_damage_sequence`, DESIGN.md §15.3): the hit
//! count, each hit's damage and Substitute routing, and what the sequence alone runs.

use crate::dex::{MultiHit, Recoil, ResolvedMove, SecondaryTrigger};
use crate::engine::context::{BattleContext, EffectSource, PendingFaints};
use crate::engine::damage::{DamageAmount, DamageApplication};
use crate::engine::move_pipeline::hit_gate::MissLine;
use crate::engine::move_pipeline::rage::RageHit;
use crate::engine::move_pipeline::{HitOutcome, MovePipeline};
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::{Fraction, RecoilTiming, ShellBellCount};
use crate::state::RandomRequestKind;

/// The move strikes once (Showdown `move.multihit` unset: not a multi-hit move, Beat Up or
/// Parental Bond's) and keeps its `AfterMoveSecondary` events (no Sheer Force boost):
/// `DamageFlags::single_strike`.
pub(super) fn strikes_once(move_def: &ResolvedMove) -> bool {
    !move_def.multi_strike() && !move_def.flags.sheer_force
}

impl MovePipeline<'_> {
    /// The move's own `self` (Close Combat's drops, Diamond Storm's boost) as a hit goes
    /// through, on a body or a Substitute (Showdown `selfDrops`): before the hit's secondaries
    /// and the target's `DamagingHit` reactions — a Mummy that takes the user's Simple comes
    /// after the drops it doubled (R-M11-102). A multi-hit move's (Parental Bond's Close
    /// Combat) lands on every hit, each with its own roll; a single-hit move's once
    /// (`selfDropped`), at its first such hit — a spread move's before any target's
    /// secondaries.
    pub(super) fn move_self(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        if !move_def.multi_strike() && std::mem::replace(&mut self.self_dropped, true) {
            return;
        }
        self.apply_secondary_effects(
            actor,
            actor,
            Some(target),
            move_def,
            SecondaryTrigger::OnceAfterMove,
            false,
        );
    }

    /// Damage primary for one target that passed the hit gate, as a hit sequence (ROADMAP §6.4):
    /// the hit count is decided once, every hit resolves its own damage (critical, roll), goes
    /// through DamageApplication (Substitute routing), fires its per-hit secondaries and drain,
    /// and the sequence stops as soon as either side faints. Recoil follows the generation's
    /// timing (§6.5). No move gets to re-implement any part of this.
    pub(in crate::engine::move_pipeline) fn apply_damage_sequence(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        target_count: usize,
        type_effectiveness: Fraction,
    ) -> Vec<HitOutcome> {
        // A power of `null` (Gen 2-4 Beat Up with no member, Gen 2 Return / Frustration at 0):
        // nothing, not even a roll. Gen 3-4 say `-fail|user`; Gen 2's `moveHit` nothing
        // (R-M11-294).
        if crate::engine::zero_power_does_nothing(
            self.state, self.rules, self.dex, actor, target, move_def,
        ) {
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id: move_def.id,
                reason: crate::engine::MoveFailReason::NoEffect,
                shown: self.rules.generation() >= crate::spec::Generation::Gen3,
                named: actor,
            });
            return vec![HitOutcome::NoEffect { target }];
        }
        // Showdown `TryPrimaryHit`: the user's gem goes before the hit is resolved — Present's
        // heal, Pollen Puff on an ally and a Substitute's hit included.
        self.use_gem(actor, target, move_def);
        self.source_try_primary_hit(actor, target, move_def);
        // Present's heal, Pollen Puff on an ally: no power, the target is healed instead — once
        // per hit: Parental Bond's two hits heal twice (Showdown's hit loop runs `moveData.heal`
        // each time), and a hit that did nothing (a full-HP target) ends the loop (R-M8-161).
        if let Some(heal) = crate::engine::heals_instead(
            self.state, self.rules, actor, target, move_def, self.drawn,
        ) {
            let count = match move_def.multi_hit {
                MultiHit::Fixed(count) if move_def.flags.parental_bond => count,
                _ => 1,
            };
            if count > 1 {
                self.trace.push(TraceEvent::MultiHitResolved {
                    actor,
                    target,
                    move_id: move_def.id,
                    count,
                });
            }
            let mut outcomes = Vec::new();
            for _ in 0..count {
                let outcome = self.heal_instead(actor, target, move_def, heal);
                let nothing = matches!(outcome, HitOutcome::NoEffect { .. });
                outcomes.push(outcome);
                if nothing {
                    break;
                }
            }
            // Showdown `-hitcount`: the hits that healed.
            let healed = outcomes
                .iter()
                .filter(|outcome| !matches!(outcome, HitOutcome::NoEffect { .. }))
                .count();
            if count > 1 && healed > 0 {
                self.trace.push(TraceEvent::HitsCounted {
                    actor,
                    target,
                    move_id: move_def.id,
                    hits: u8::try_from(healed).unwrap_or(u8::MAX),
                });
            }
            return outcomes;
        }
        let hit_rules = self.rules.hits;
        self.arm_focus_item(actor, target);
        let count = match move_def.multi_hit {
            _ if move_def.behavior.beat_up => self.beat_up_members.len() as u8,
            _ if self.smart_hit => 1,
            MultiHit::Single => 1,
            MultiHit::Fixed(count) => count,
            MultiHit::Range { min: 2, max: 5 } => self.state.rng.sample_weighted_for(
                RandomRequestKind::MultiHitCount,
                &[2, 3, 4, 5],
                &hit_rules.multi_hit_weights,
            ) as u8,
            MultiHit::Range { min, max } => self.state.rng.range_inclusive_for(
                RandomRequestKind::MultiHitCount,
                u16::from(min),
                u16::from(max),
            ) as u8,
        };
        if move_def.multi_strike() {
            self.trace.push(TraceEvent::MultiHitResolved {
                actor,
                target,
                move_id: move_def.id,
                count,
            });
        }
        let source = EffectSource::Move {
            pokemon: actor,
            move_id: move_def.id,
        };

        let multi_hit = move_def.multi_strike();
        let mut outcomes = Vec::with_capacity(usize::from(count));
        let mut first_damage: Option<DamageAmount> = None;
        let mut recoil_total: u32 = 0;
        self.hit_count = count;
        for hit in 1..=count {
            // A user put to sleep during the sequence (Effect Spore) stops (Showdown
            // `hitStepMoveHitLoop`'s `pokemon.status === 'slp'`, the gen2 / gen3 loops alike;
            // DESIGN.md R263) — unless Sleep Talk called the move (R-M8-81).
            if hit > 1
                && self
                    .state
                    .pokemon(actor)
                    .is_some_and(|p| p.has_status(crate::state::NonVolatileStatus::Sleep))
                && !(self.rules.hits.sleep_callers_hit_on && self.called_by_sleep_usable())
            {
                break;
            }
            // Showdown `multiaccuracy` (Triple Kick): every hit after the first checks accuracy
            // again; a miss ends the sequence quietly.
            if hit > 1
                && move_def.multi_accuracy
                && self
                    .accuracy_step(actor, target, move_def, MissLine::Quiet)
                    .is_err()
            {
                break;
            }
            self.hit = hit;
            // Brick Break's `onTryHit` (Showdown `spreadMoveHit`, every hit): the screens come
            // down as the hit lands, before a Substitute can take it and before the damage.
            if move_def.behavior.breaks_screens {
                BattleContext::new(self.state, self.rules, self.trace).break_screens(actor, target);
            }
            // Gen 1 deals the first hit's damage on every hit; later generations roll each hit.
            // A Gen 1 binding lock repeats its first hit's damage (§30.9).
            let binding =
                crate::engine::binding_damage(self.state, self.rules, actor, target, move_def);
            // Whether this hit was a critical hit (Showdown `getMoveHitData(move).crit`): a
            // repeated damage (Gen 1) rolls none.
            let mut critical = false;
            // The hit's own type effectiveness (Showdown `modifyDamage` writes
            // `getMoveHitData(move).typeMod` on each hit it computes): what Enigma Berry and
            // Weakness Policy read — a hit after Ice Face broke is super effective again.
            let mut hit_effectiveness = type_effectiveness;
            let final_damage = match (binding, first_damage) {
                (Some(amount), _) => amount,
                (None, Some(amount)) if hit_rules.same_damage_each_hit => amount,
                _ => {
                    // A hit after the first asks the target's types again: Color Change (a Gen 3
                    // hit that rewrote them) leaves the later hits of a multi-hit move resisted
                    // (Showdown recomputes `getDamage` per hit, DESIGN.md R-M8-47). The question
                    // is the gate's own (`type_immunity`: Foresight's and Scrappy's negation, a
                    // Ring Target, the Ground special cases), not the bare chart — the first hit
                    // keeps the value the gate already gave it.
                    let effectiveness = if hit > 1 {
                        crate::engine::type_immunity(self.state, self.rules, target, move_def).0
                    } else {
                        type_effectiveness
                    };
                    hit_effectiveness = effectiveness;
                    let breakdown = self.resolve_standard_damage(
                        actor,
                        target,
                        move_def,
                        target_count,
                        effectiveness,
                    );
                    first_damage.get_or_insert(breakdown.final_damage);
                    critical = breakdown.critical.0;
                    breakdown.final_damage
                }
            };

            // Gen 1 (pokered `AdjustDamageForMoveType` sets `wMoveMissed`): a damage the type chart
            // took to 0 misses — nothing after it, a crash move's crash aside (issues.md I221).
            if hit_rules.zero_damage_misses
                && final_damage.0 == 0
                && binding.is_none()
                && move_def.fixed_damage.is_none()
            {
                if self.rules.conditions.retaliation.gen1_last_damage {
                    self.state.last_damage = 0;
                }
                self.trace.push(TraceEvent::MoveFailed {
                    actor,
                    move_id: move_def.id,
                    reason: crate::engine::MoveFailReason::ZeroDamage,
                    shown: true,
                    named: actor,
                });
                outcomes.push(HitOutcome::Missed { target });
                break;
            }
            // Gen 1 Psywave rolling 0 fails (the Desync Clause Mod: `damageCallback` → `false`);
            // so does a Gen 2 Counter with nothing to strike back at (its `damageCallback`).
            if final_damage.0 == 0
                && matches!(
                    move_def.fixed_damage,
                    Some(
                        crate::dex::FixedDamage::Psywave | crate::dex::FixedDamage::Retaliation(_)
                    )
                )
            {
                // Gen 2's `moveHit`: `-fail|target` — not behind a Substitute, whose
                // `onTryPrimaryHit` returns `null` for no damage. Gen 1's says nothing (Psywave's
                // `-hint`, Counter's own `-fail|user`, `MovePipeline::gen1_counter_step`)
                // (R-M11-294).
                let behind_substitute = self
                    .state
                    .pokemon(target)
                    .is_some_and(|p| p.volatiles.substitute_hp().is_some());
                self.trace.push(TraceEvent::MoveFailed {
                    actor,
                    move_id: move_def.id,
                    reason: crate::engine::MoveFailReason::NoEffect,
                    shown: self.rules.generation() == crate::spec::Generation::Gen2
                        && !behind_substitute,
                    named: target,
                });
                outcomes.push(HitOutcome::NoEffect { target });
                break;
            }
            self.roll_focus_band(target);
            let final_damage = self.focus_item_holds(target, final_damage, move_def);
            let application = {
                let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
                ctx.apply_damage(crate::engine::DamageRequest {
                    target,
                    amount: final_damage,
                    kind: crate::engine::DamageKind::Move,
                    source,
                    flags: crate::engine::DamageFlags {
                        bypass_substitute: move_def.flags.bypass_substitute,
                        spare_one_hp: move_def.behavior.spares_target,
                        instafaint: false,
                        single_strike: strikes_once(move_def),
                        future_move: move_def.flags.future_move,
                    },
                })
            };

            let (outcome, dealt, hit_substitute) = match application {
                DamageApplication::Hp { amount, .. } => {
                    // Showdown's `spreadDamage`: Gen 1's recoil and the drain follow the
                    // damage at once, before the move's effects and the target's reactions.
                    if hit_rules.recoil_timing == RecoilTiming::PerHit && amount.0 > 0 {
                        self.apply_recoil(actor, move_def, u32::from(amount.0));
                    }
                    self.apply_drain(actor, target, move_def, amount.0, false);
                    // The move's own `onHit` (`runMoveEffects`, before the secondaries): Wake-Up
                    // Slap wakes, Smelling Salts cures paralysis.
                    if let Some(status) = move_def.behavior.cures_target_status
                        && self
                            .state
                            .pokemon(target)
                            .is_some_and(|p| !p.is_fainted() && p.has_status(status))
                    {
                        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
                        ctx.cure_status(target, crate::engine::CureReason::Move(move_def.id));
                    }
                    // A flung herb's `fling.effect`, Fling's `onHit` (DESIGN.md R-M8-86).
                    if let Some(effect) = move_def.behavior.flung_on_hit {
                        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
                        match effect {
                            crate::effects::items::FlingEffect::ClearLoweredStages => {
                                ctx.clear_lowered_stages(target, source);
                            }
                            crate::effects::items::FlingEffect::CureMentalHerbVolatiles => {
                                ctx.cure_mental_herb_volatiles(target);
                            }
                            crate::effects::items::FlingEffect::Status(_)
                            | crate::effects::items::FlingEffect::Flinch => {}
                        }
                    }
                    // Clear Smog: the target's stages back to 0.
                    if move_def.behavior.clears_target_stages {
                        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
                        ctx.clear_stages(target, source);
                    }
                    // Plasma Fists' `pseudoWeather`, Steel Roller's `onHit` (`runMoveEffects`).
                    if move_def.behavior.starts_ion_deluge {
                        BattleContext::new(self.state, self.rules, self.trace).start_ion_deluge();
                    }
                    self.hit_or_sub(actor, target, move_def);
                    self.hit_traps(actor, target, move_def);
                    self.hit_takes_item(actor, target, move_def);
                    self.struck_volatile_reactions(actor, target, move_def);
                    self.target_hit_event(actor, target, critical, false);
                    self.item_hit_event(actor, target, move_def, amount.0, hit_effectiveness);
                    self.self_clears_hazards(actor, move_def);
                    self.self_loses_type(actor, move_def);
                    self.move_self(actor, target, move_def);
                    self.rampage_self_drop(actor, move_def);
                    self.uproar_self_drop(actor, move_def);
                    self.rage_self_drop(actor, move_def, false);
                    self.glaive_rush_self_drop(actor, move_def);
                    self.max_move_effect(actor, move_def);
                    let picked = self.apply_secondary_effects(
                        actor,
                        target,
                        Some(target),
                        move_def,
                        SecondaryTrigger::PerTargetHit,
                        false,
                    );
                    self.z_move_terrain(actor, move_def);
                    self.force_switch_step(actor, target, move_def);
                    // The user's Emergency Exit once the hit's `DamagingHit` reactions (Rough
                    // Skin, Rocky Helmet) and the move's `onAfterHit` are over.
                    let user_hp = self.state.pokemon(actor).map_or(0, |p| p.hp);
                    // Gen 1-4 the move's `onAfterHit` comes before the `DamagingHit` reactions
                    // — and before the thaw among them: none of its moves that has one is a
                    // Fire move. Gen 3-4 Rage builds between the two (§15.19).
                    let after_hit_first = self.rules.hits.after_hit_before_reactions;
                    if after_hit_first {
                        self.after_hit(actor, target, move_def, true);
                    }
                    self.rage_stage(actor, target);
                    // A frozen target thaws after the secondaries (DESIGN.md §22.6): a damaging
                    // Fire hit in `frz`'s `onDamagingHit` (Gen 3+), a `thawsTarget` move or Gen
                    // 1-2's burn secondary in `onAfterMoveSecondary`. A Fire move's burn therefore
                    // never lands on the frozen target it thaws.
                    if crate::engine::thaws_target_on_hit(self.rules, move_def, picked) {
                        self.thaw(target, crate::engine::CureReason::Thawed);
                    }
                    let earlier = outcomes
                        .iter()
                        .map(|outcome| match outcome {
                            HitOutcome::Damaged { amount, .. } => amount.0,
                            _ => 0,
                        })
                        .fold(0u16, u16::saturating_add);
                    self.run_damaging_hit_reactions(
                        actor,
                        target,
                        move_def,
                        (amount.0, earlier),
                        hit_effectiveness,
                    );
                    if !after_hit_first {
                        self.after_hit(actor, target, move_def, true);
                    }
                    self.user_emergency_exit(actor, user_hp);
                    (HitOutcome::Damaged { target, amount }, amount.0, false)
                }
                // Target-directed secondaries do not reach a body behind a Substitute; the
                // user-directed ones do, and so do the move's own `self` effects.
                // Showdown's Substitute condition recoils and drains off the doll at once.
                DamageApplication::Substitute { amount, broken, .. } => {
                    // Gen 1: a hit that breaks the doll neither recoils nor drains.
                    if !(broken && self.rules.conditions.substitute_gen1) {
                        self.apply_substitute_recoil(actor, move_def, u32::from(amount.0));
                        self.apply_drain(actor, target, move_def, amount.0, true);
                    }
                    // `AfterSubDamage`: the holder's Rage (Gen 2), then its ability.
                    self.rage_struck(actor, target, move_def, RageHit::Substitute);
                    self.target_hit_event(actor, target, critical, true);
                    // The move's `onAfterSubDamage` (none needs its user standing), then its self
                    // effects' (Gen 2-4 Rapid Spin); the holder's Air Balloon pops.
                    self.hit_or_sub(actor, target, move_def);
                    self.after_hit(actor, target, move_def, false);
                    self.substitute_pops_balloon(target);
                    self.self_clears_hazards(actor, move_def);
                    self.self_loses_type(actor, move_def);
                    // Gen 1 (`moveHit`'s `doSelf`; pokered's `.nullifyEffect` zeroes the move's
                    // effect as the doll breaks): a hit that breaks it leaves the move's `self`
                    // undone — Hyper Beam owes no recharge — and its user no rage (R-M8-106).
                    let does_self = !(broken && self.rules.conditions.substitute_gen1);
                    if does_self {
                        self.move_self(actor, target, move_def);
                    }
                    self.rampage_self_drop(actor, move_def);
                    self.uproar_self_drop(actor, move_def);
                    if does_self {
                        self.rage_self_drop(actor, move_def, true);
                    }
                    self.glaive_rush_self_drop(actor, move_def);
                    // A Max Move's `self.onHit` too: `selfDrops` skips only a `false` target, not
                    // the `null` a Substitute's hit leaves (DESIGN.md R-M9-20).
                    self.max_move_effect(actor, move_def);
                    self.apply_secondary_effects(
                        actor,
                        target,
                        Some(target),
                        move_def,
                        SecondaryTrigger::PerTargetHit,
                        true,
                    );
                    self.z_move_terrain(actor, move_def);
                    (
                        HitOutcome::SubstituteDamaged {
                            target,
                            amount,
                            broken,
                        },
                        amount.0,
                        true,
                    )
                }
                // Move damage is never refused by the resolution behavior (Magic Guard lets moves
                // through); kept exhaustive so a new handler cannot fall through silently.
                DamageApplication::Prevented { .. } => (HitOutcome::NoEffect { target }, 0, false),
            };
            // A one-hit KO move's word (`HitRules::ohko_line`).
            if move_def.ohko.is_some()
                && matches!(
                    outcome,
                    HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. }
                )
                && (self.rules.hits.ohko_line == crate::rules::OhkoLine::EveryHit
                    || matches!(outcome, HitOutcome::SubstituteDamaged { broken: true, .. })
                    || self.state.pokemon(target).is_none_or(|p| p.is_fainted()))
            {
                self.trace
                    .push(TraceEvent::OneHitKnockOut { actor, target });
            }
            outcomes.push(outcome);
            // Showdown `hitStepMoveHitLoop`'s `mindBlownRecoil`: after the first hit that struck,
            // before the hit's `Update` (a user it knocks out ends the loop below).
            if matches!(
                outcomes.last(),
                Some(HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. })
            ) {
                self.after_move_self_damage(actor, move_def.id);
            }
            // The hit's `Update` (Gen 4+ `hitStepMoveHitLoop` after every hit; Gen 2-3 inside
            // a multi-hit move's loop), its faints still pending.
            if self.rules.update.in_move.after_hit(multi_hit) {
                BattleContext::new(self.state, self.rules, self.trace)
                    .run_update(PendingFaints::Pending);
            }
            // Gen 3 Shell Bell: a multi-hit move's hit heals at its own move end (I47).
            if multi_hit && self.rules.conditions.shell_bell == ShellBellCount::EachHit {
                self.shell_bell(actor, &[dealt]);
            }

            // Hits on HP recoil once the sequence is over (Gen 2+); the rest recoiled above.
            // Struggle's own recoil does not come from the damage (below).
            if dealt > 0
                && !hit_substitute
                && move_def
                    .recoil
                    .is_some_and(|recoil| recoil != Recoil::Struggle)
                && hit_rules.recoil_timing != RecoilTiming::PerHit
            {
                recoil_total += u32::from(dealt);
            }

            let target_down = self.state.pokemon(target).is_none_or(|p| p.is_fainted());
            let actor_down = self.state.pokemon(actor).is_none_or(|p| p.is_fainted());
            // Gen 1 (`subFainted`): breaking the Substitute ends a multi-hit move.
            let broke_gen1_substitute = self.rules.conditions.substitute_gen1
                && matches!(
                    outcomes.last(),
                    Some(HitOutcome::SubstituteDamaged { broken: true, .. })
                );
            if target_down || actor_down || broke_gen1_substitute {
                break;
            }
        }
        self.hit = 1;
        self.hit_count = 1;
        // `faintMessages` at the hit loop's end: the knocked-out Pokémon's Destiny Bond and
        // Grudge (Gen 4+), then a knocked-out gas holder's gas and strong weather, end here.
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.knocked_out_bonds();
        ctx.knocked_out_gas_ends();
        ctx.knocked_out_strong_weather_ends();
        // Showdown `-hitcount` (after `faintMessages`, before the recoil): the hits landed.
        let landed = outcomes
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome,
                    HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. }
                )
            })
            .count();
        if multi_hit && !move_def.smart_target && landed > 0 {
            self.trace.push(TraceEvent::HitsCounted {
                actor,
                target,
                move_id: move_def.id,
                hits: u8::try_from(landed).unwrap_or(u8::MAX),
            });
        }
        // Struggle from Gen 4 (`struggleRecoil`, after the hit loop): a quarter of the user's max
        // HP once a hit landed — on the body or a Substitute, whatever it dealt (an Endure at 1
        // HP takes nothing).
        let struggle_landed = move_def.recoil == Some(Recoil::Struggle)
            && outcomes.iter().any(|outcome| {
                matches!(
                    outcome,
                    HitOutcome::Damaged { .. } | HitOutcome::SubstituteDamaged { .. }
                )
            });
        if recoil_total > 0 || struggle_landed {
            let user_hp = self.state.pokemon(actor).map_or(0, |p| p.hp);
            self.apply_recoil(actor, move_def, recoil_total);
            self.note_recoil_knock_out(actor, user_hp);
            self.user_emergency_exit(actor, user_hp);
        }
        // Gen 3 (the gen3 mod's `tryMoveHit`): the target's hit, recoil included, ends with an
        // `Update` — its faints still pending — when the hit returned damage: a single hit on
        // HP, or any hit of a multi-hit move (a single hit on a Substitute returns none).
        if self.rules.update.in_move.after_target()
            && outcomes.iter().any(|outcome| match outcome {
                HitOutcome::Damaged { .. } => true,
                HitOutcome::SubstituteDamaged { .. } => multi_hit,
                _ => false,
            })
        {
            BattleContext::new(self.state, self.rules, self.trace)
                .run_update(PendingFaints::Pending);
        }
        outcomes
    }

    /// The move came from a sleep-usable caller (Showdown `move.sourceEffect`'s `sleepUsable`:
    /// Sleep Talk) — Gen 2-3: the action's own move, at the head of the chain (Sleep Talk's
    /// Metronome's Bone Rush, `HitRules::sleep_check_reads_the_chosen_move`, issues.md I203).
    fn called_by_sleep_usable(&self) -> bool {
        let sleep_usable = |caller: crate::ids::MoveId| {
            self.dex
                .move_by_id(caller)
                .is_some_and(|caller| caller.flags.sleep_usable)
        };
        self.call.is_some_and(|call| {
            if self.rules.hits.sleep_check_reads_the_chosen_move
                && let Some(action_move) = call.action_move
            {
                return sleep_usable(action_move);
            }
            match call.source {
                crate::state::CallSource::Move(caller) => sleep_usable(caller),
                crate::state::CallSource::Ability(_) => false,
            }
        })
    }

    /// Showdown `onSourceTryPrimaryHit` of the user's ability (Gulp Missile's Surf, priority 0:
    /// before the gem's 1): a Cramorant that surfs comes up with its catch.
    pub(super) fn source_try_primary_hit(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        let Some(handler) = self.state.pokemon(actor).and_then(|pokemon| {
            crate::engine::ability_handler(self.state, self.rules, pokemon, |b| {
                b.source_try_primary_hit
            })
        }) else {
            return;
        };
        handler(
            &mut BattleContext::new(self.state, self.rules, self.trace),
            actor,
            target,
            move_def,
        );
    }

    /// Showdown's gem (`onSourceTryPrimaryHit`, `useItem`): a damaging move of the gem's type
    /// about to strike another Pokémon uses the user's gem up (`-enditem … [from] gem`); the
    /// move keeps its boost (`gem`). A gem may go even at 0 HP (`useItem`), but the user must be
    /// on the field. The Pledges never use one (`move.flags['pledgecombo']`, DESIGN.md R-M8-62),
    /// nor does Bide's release: Bide used its gem as it started (`BattleContext::start_bide`,
    /// R-M11-217).
    pub(super) fn use_gem(&mut self, actor: PokemonId, target: PokemonId, move_def: &ResolvedMove) {
        let Some(item) = crate::engine::held_item_id(self.state, self.rules, actor) else {
            return;
        };
        if target == actor
            || move_def.category == crate::dex::MoveCategory::Status
            || move_def.flags.pledge_combo
            || move_def.fixed_damage == Some(crate::dex::FixedDamage::Bide)
            || crate::engine::item_behavior(self.rules, item).gem != Some(move_def.move_type)
            || self
                .state
                .active_position(actor, &self.rules.topology)
                .is_none()
        {
            return;
        }
        if BattleContext::new(self.state, self.rules, self.trace)
            .consume_item(actor)
            .is_some()
        {
            self.gem = Some(item);
        }
    }
}
