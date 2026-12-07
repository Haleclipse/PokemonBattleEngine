//! A heal instead of the damage (Present, Pollen Puff), drain, recoil and a crash.

use crate::dex::{Recoil, ResolvedMove};
use crate::engine::context::{BattleContext, EffectSource};
use crate::engine::damage::DamageAmount;
use crate::engine::move_pipeline::rage::RageHit;
use crate::engine::move_pipeline::{HitOutcome, MovePipeline};
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::{Fraction, Rounding};

impl MovePipeline<'_> {
    /// A hit that heals its target instead (`HealInstead`): Showdown `moveData.heal` for
    /// Present — a full-HP target fails the move (`-fail|target|heal`) — and Pollen Puff's
    /// `onHit` heal of an ally.
    pub(super) fn heal_instead(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        heal: crate::engine::HealInstead,
    ) -> HitOutcome {
        // Before Gen 6 a Substitute takes no heal: it asks for damage, and there is none.
        let behind_substitute = self
            .state
            .pokemon(target)
            .is_some_and(|p| p.volatiles.substitute_hp().is_some());
        if behind_substitute && !self.rules.conditions.substitute_honors_infiltrates {
            // The doll's damage check finds none: Gen 3-5's `-fail|user` (its
            // `onTryPrimaryHit`), Gen 2's `null` with no line (R-M11-294).
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id: move_def.id,
                reason: crate::engine::MoveFailReason::NoEffect,
                shown: self.rules.generation() >= crate::spec::Generation::Gen3,
                named: actor,
            });
            return HitOutcome::NoEffect { target };
        }
        // Showdown `moveData.heal` / Pollen Puff: a share of the target's `baseMaxhp`.
        let max_hp = self.state.pokemon(target).map_or(0, |p| p.base_max_hp());
        let (fraction, round_half_up) = match heal {
            crate::engine::HealInstead::Drawn(fraction) => {
                (fraction, self.rules.conditions.heal_rounds_half_up)
            }
            crate::engine::HealInstead::Ally(fraction) => (fraction, false),
        };
        let numerator = u32::from(max_hp) * u32::from(fraction.numerator);
        let denominator = u32::from(fraction.denominator.max(1));
        let amount = if round_half_up {
            (numerator + denominator / 2) / denominator
        } else {
            numerator / denominator
        };
        let result = {
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            ctx.apply_heal(crate::engine::HealRequest {
                target,
                amount: amount.clamp(1, u32::from(u16::MAX)) as u16,
                source: EffectSource::Move {
                    pokemon: actor,
                    move_id: move_def.id,
                },
                direct: false,
            })
        };
        if matches!(result, crate::engine::HealResult::Applied { .. }) {
            // The heal is the hit's: the `Hit` event follows (Gen 5+ Rage).
            self.rage_struck(actor, target, move_def, RageHit::Heal);
            return HitOutcome::Effect { target };
        }
        // Heal Block's `onTryHeal` on Pollen Puff's heal of an ally below its max HP says so —
        // as `cant|user|move: Heal Block|Pollen Puff`, Showdown's own FIXME (R-M11-291).
        if result == crate::engine::HealResult::Blocked(crate::engine::HealBlockReason::HealBlock)
            && matches!(heal, crate::engine::HealInstead::Ally(_))
            && self
                .state
                .pokemon(target)
                .is_some_and(|pokemon| pokemon.hp < pokemon.max_hp)
        {
            self.trace.push(TraceEvent::HitBlocked {
                actor,
                target,
                move_id: move_def.id,
                reason: crate::engine::HitBlockReason::HealBlock,
                shown: true,
            });
        }
        let fails = match heal {
            crate::engine::HealInstead::Drawn(_) => true,
            crate::engine::HealInstead::Ally(_) => self.rules.hits.ally_heal_fails_at_full_hp,
        };
        if fails {
            // Gen 7 Pollen Puff's own `onHit`: an ally it cannot heal is `-immune` (`null`, no
            // `-fail`); Present's full-HP target fails the move (R-M11-293).
            if matches!(heal, crate::engine::HealInstead::Ally(_)) {
                self.trace.push(TraceEvent::HitBlocked {
                    actor,
                    target,
                    move_id: move_def.id,
                    reason: crate::engine::HitBlockReason::MoveImmunity,
                    shown: true,
                });
            } else {
                // Present's heal at full HP: `-fail|target|heal`; one refused (Heal Block's
                // `onTryHeal`), `-fail|user`. Gen 1-2's `moveHit`: a bare `-fail|target`.
                let early = self.rules.generation() <= crate::spec::Generation::Gen2;
                let (reason, named) = if early {
                    (crate::engine::MoveFailReason::NoEffect, target)
                } else if result
                    == crate::engine::HealResult::Blocked(crate::engine::HealBlockReason::FullHp)
                {
                    (crate::engine::MoveFailReason::FullHp, target)
                } else {
                    (crate::engine::MoveFailReason::NoEffect, actor)
                };
                self.trace.push(TraceEvent::MoveFailed {
                    actor,
                    move_id: move_def.id,
                    reason,
                    shown: true,
                    named,
                });
            }
            HitOutcome::NoEffect { target }
        } else {
            HitOutcome::Effect { target }
        }
    }

    /// The drain heal off `dealt` damage: Showdown heals off a Substitute with ceil, off HP with
    /// the generation's rounding.
    pub(super) fn apply_drain(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        dealt: u16,
        off_substitute: bool,
    ) {
        let Some(drain) = move_def.drain else {
            return;
        };
        if dealt == 0 {
            return;
        }
        let hit_rules = self.rules.hits;
        // Showdown's `substitute` drains `ceil(damage × drain)` off the doll; Gen 1's rounds
        // like any drain (floor, at least 1).
        let amount = if off_substitute && !self.rules.conditions.substitute_gen1 {
            (u32::from(dealt) * u32::from(drain.numerator))
                .div_ceil(u32::from(drain.denominator.max(1)))
        } else {
            hit_rules
                .drain_rounding
                .apply(u32::from(dealt), drain)
                .max(u32::from(hit_rules.drain_minimum))
        };
        if amount > 0 {
            // Gen 1: a drain can be countered (`battle.lastDamage = amount`).
            if self.rules.conditions.retaliation.gen1_last_damage {
                self.state.last_damage = amount.min(u32::from(u16::MAX)) as u16;
            }
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            ctx.drain_heal(
                crate::engine::HealRequest {
                    target: actor,
                    amount: amount.min(u32::from(u16::MAX)) as u16,
                    source: EffectSource::Move {
                        pokemon: actor,
                        move_id: move_def.id,
                    },
                    direct: false,
                },
                target,
                crate::engine::HealDrain::Move(move_def.id),
            );
        }
    }

    /// The recoil after the hits took the user from `hp_before` to 0 (`recoil_knocked_out`).
    pub(super) fn note_recoil_knock_out(&mut self, actor: PokemonId, hp_before: u16) {
        if hp_before > 0 && self.state.pokemon(actor).is_some_and(|p| p.is_fainted()) {
            self.recoil_knocked_out = true;
        }
    }

    /// Recoil from `dealt` damage (the generation's rounding, never below the minimum) or from
    /// the user's max HP (Chloroblast), straight to the user's HP (never through its own
    /// Substitute), skipped once the user is down.
    pub(super) fn apply_recoil(&mut self, actor: PokemonId, move_def: &ResolvedMove, dealt: u32) {
        let Some(recoil) = move_def.recoil else {
            return;
        };
        if self.state.pokemon(actor).is_none_or(|p| p.is_fainted()) {
            return;
        }
        let hit_rules = self.rules.hits;
        let max_hp = self.state.pokemon(actor).map_or(0, |p| p.max_hp);
        let amount = match recoil {
            Recoil::Dealt(fraction) => hit_rules
                .recoil_rounding
                .apply(dealt, fraction)
                .max(u32::from(hit_rules.recoil_minimum)),
            Recoil::UserMaxHp(fraction) => Rounding::HalfUp.apply(u32::from(max_hp), fraction),
            // Gen 5+ `round(baseMaxhp / 4)` (before Gen 5 no Dynamax: the same HP).
            Recoil::Struggle => hit_rules
                .struggle_recoil_rounding
                .apply(
                    u32::from(self.state.pokemon(actor).map_or(0, |p| p.base_max_hp())),
                    Fraction::new(1, 4),
                )
                .max(1),
        }
        .min(u32::from(u16::MAX)) as u16;
        self.recoil_hp(actor, move_def, recoil, amount);
    }

    /// Recoil off a Substitute (Showdown's `substitute` condition recoils at once): from the
    /// damage the doll took — or, in Gen 2, exactly 1 HP.
    pub(super) fn apply_substitute_recoil(
        &mut self,
        actor: PokemonId,
        move_def: &ResolvedMove,
        dealt: u32,
    ) {
        match move_def.recoil {
            // Struggle's recoil is its own, once the hits are over.
            Some(Recoil::Struggle) => {}
            Some(recoil) if self.rules.conditions.substitute_recoil_one => {
                if self.state.pokemon(actor).is_some_and(|p| !p.is_fainted()) {
                    self.recoil_hp(actor, move_def, recoil, 1);
                }
            }
            _ => self.apply_recoil(actor, move_def, dealt),
        }
    }

    fn recoil_hp(
        &mut self,
        actor: PokemonId,
        move_def: &ResolvedMove,
        recoil: Recoil,
        amount: u16,
    ) {
        // Struggle's recoil is Showdown `directDamage`: an HP cost no ability or item refuses.
        let kind = if recoil == Recoil::Struggle {
            crate::engine::DamageKind::Direct
        } else {
            crate::engine::DamageKind::Recoil
        };
        // Rock Head (`onDamage`): no recoil from the holder's move — but Struggle's (Gen 3's
        // `recoil: [1, 4]`; pokeemerald `BattleScript_MoveEffectRecoil` checks Struggle first).
        if kind == crate::engine::DamageKind::Recoil
            && move_def.id != crate::ids::MoveId::STRUGGLE
            && self.state.pokemon(actor).is_some_and(|p| {
                crate::engine::ability_handler(self.state, self.rules, p, |b| b.blocks_recoil)
            })
        {
            return;
        }
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.apply_damage(crate::engine::DamageRequest {
            target: actor,
            amount: DamageAmount(amount),
            kind,
            source: EffectSource::Move {
                pokemon: actor,
                move_id: move_def.id,
            },
            flags: crate::engine::DamageFlags {
                bypass_substitute: true,
                spare_one_hp: false,
                instafaint: false,
                single_strike: false,
                future_move: false,
            },
        });
    }

    /// The crash of a move with crash damage that hit no target (Showdown `onMoveFail`), as the
    /// generation's `HitRules::crash` says. Gen 2-4 compute what the move would have dealt the
    /// target (a fresh critical-hit check and damage roll) and hurt the user by a share of it.
    pub(in crate::engine::move_pipeline) fn crash(
        &mut self,
        actor: PokemonId,
        target: Option<PokemonId>,
        move_def: &ResolvedMove,
    ) {
        if self.state.pokemon(actor).is_none_or(|p| p.is_fainted()) {
            return;
        }
        let max_hp = self.state.pokemon(actor).map_or(0, |p| p.base_max_hp());
        let (amount, kind) = match self.rules.hits.crash {
            crate::rules::CrashDamage::OneHp => (1, crate::engine::DamageKind::Direct),
            crate::rules::CrashDamage::ShareOfDamage {
                divisor,
                immune_spared,
                capped_at_half_target_max_hp,
            } => {
                let Some(target) = target else {
                    return;
                };
                let target_max_hp = self.state.pokemon(target).map_or(0, |p| p.max_hp);
                // The target's immunity as the move meets it (Showdown `runImmunity('Fighting')`,
                // `getDamage`): a Ghost Foresight identified is no longer immune (R-M11-126).
                let (effectiveness, _) =
                    crate::engine::type_immunity(self.state, self.rules, target, move_def);
                let damage = if effectiveness.is_zero() {
                    if immune_spared {
                        return;
                    }
                    target_max_hp
                } else {
                    // Reckoned without a word (Showdown `getDamage(…, true)`).
                    self.quiet_damage = true;
                    let reckoned = self
                        .resolve_standard_damage(actor, target, move_def, 1, effectiveness)
                        .final_damage
                        .0;
                    self.quiet_damage = false;
                    match reckoned {
                        0 => target_max_hp,
                        damage => damage,
                    }
                };
                let mut amount = (damage / divisor.max(1)).max(1);
                if capped_at_half_target_max_hp {
                    amount = amount.min(target_max_hp / 2);
                }
                (amount, crate::engine::DamageKind::SelfHit)
            }
            // Showdown `baseMaxhp / 2`.
            crate::rules::CrashDamage::HalfUserMaxHp => {
                (max_hp / 2, crate::engine::DamageKind::Other)
            }
        };
        // Gen 1: behind the user's own Substitute the crash strikes the foe's, or nothing.
        let (recipient, kind, bypass_substitute) =
            match crate::engine::self_damage_recipient(self.state, self.rules, actor) {
                crate::engine::SelfDamageRecipient::Own => (actor, kind, true),
                crate::engine::SelfDamageRecipient::FoeSubstitute(foe) => {
                    (foe, crate::engine::DamageKind::Move, false)
                }
                crate::engine::SelfDamageRecipient::Nothing => {
                    // The crash strikes nothing but is the last damage all the same, as the
                    // confusion self-hit is (pokered sets `wDamage` to 1 before applying it;
                    // `directDamage` sets `lastDamage` before it looks at the Substitutes): a Bide
                    // stores it, a Counter answers it (R-M11-224).
                    if self.rules.conditions.retaliation.gen1_last_damage {
                        self.state.last_damage = amount;
                    }
                    return;
                }
            };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.apply_damage(crate::engine::DamageRequest {
            target: recipient,
            amount: DamageAmount(amount),
            kind,
            source: EffectSource::Move {
                pokemon: actor,
                move_id: move_def.id,
            },
            flags: crate::engine::DamageFlags {
                bypass_substitute,
                spare_one_hp: false,
                instafaint: false,
                single_strike: false,
                future_move: false,
            },
        });
    }
}
