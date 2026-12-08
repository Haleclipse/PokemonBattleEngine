//! The accuracy check: the chance, the roll and the miss it says or not.

use crate::dex::ResolvedMove;
use crate::effects::items::hit_items;
use crate::engine;
use crate::engine::context::BattleContext;
use crate::engine::move_pipeline::outcome::HitOutcome;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::ChanceScale;
use crate::state::{RandomRequestKind, VolatileConditionKind};

use super::sequence::MissLine;

impl MovePipeline<'_> {
    /// The hit gate's accuracy check (Showdown `hitStepAccuracy`): a miss on the roll — not a
    /// one-hit KO move's — sets off the user's Blunder Policy (`hit_items::use_blunder_policy`).
    /// A later hit's own check (`multiaccuracy`) calls `accuracy_step` alone.
    pub(super) fn gate_accuracy(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        miss: MissLine,
    ) -> Result<(), HitOutcome> {
        let checked = self.accuracy_step(actor, target, move_def, miss);
        if checked.is_err() && move_def.ohko.is_none() {
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            hit_items::use_blunder_policy(&mut ctx, actor, move_def.id);
        }
        checked
    }

    /// What the `Accuracy` event uses up: Micle Berry's boost, a Lock-On on the target.
    pub(in crate::engine::move_pipeline) fn accuracy_event(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) {
        let spent = engine::spend_accuracy_check(self.state, self.rules, actor, target, move_def);
        if spent.micle_berry {
            self.trace.push(TraceEvent::VolatileEnded {
                target: actor,
                kind: VolatileConditionKind::MicleBerry,
                seen: true,
            });
        }
        if spent.locked_on {
            self.trace.push(TraceEvent::VolatileEnded {
                target,
                kind: VolatileConditionKind::LockedOn,
                seen: true,
            });
        }
    }

    pub(in crate::engine::move_pipeline) fn accuracy_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        miss: MissLine,
    ) -> Result<(), HitOutcome> {
        let move_id = move_def.id;
        let roll = engine::accuracy_roll(self.state, self.rules, actor, target, move_def);
        self.accuracy_event(actor, target, move_def);
        let final_basis_points = roll.map_or(10_000, |(numerator, denominator)| {
            (u32::from(numerator) * 10_000 / u32::from(denominator)) as u16
        });
        self.trace.push(TraceEvent::AccuracyResolved {
            actor,
            target,
            move_id,
            base_percent: move_def.accuracy,
            final_basis_points,
        });
        // Gen 1 Thrash's lock keeps the byte this check used (`lockedmove.accuracy`, §15.12),
        // and so does Rage's (`rage.accuracy`, §15.19).
        if self.rules.hits.chance_scale == ChanceScale::ByteAlwaysRolls
            && let Some((numerator, 256)) = roll
            && let Some(pokemon) = self.state.pokemon_mut(actor)
        {
            let byte = numerator.min(255) as u8;
            if let Some(rampage) = pokemon.volatiles.rampage_mut() {
                rampage.accuracy = byte;
            }
            pokemon.volatiles.set_rage_lock(byte);
        }
        let hit = match roll {
            None => true,
            Some((numerator, denominator)) => {
                self.state
                    .rng
                    .roll_ratio_for(RandomRequestKind::Accuracy, numerator, denominator)
            }
        };
        // A split Dragon Darts' dart misses without a word and ends the split (Showdown sets
        // `move.smartTarget` false instead of the line).
        let shown = miss == MissLine::Shown && !self.smart_quiet;
        if !hit && self.smart_quiet {
            self.smart_quiet = false;
        }
        self.trace.push(TraceEvent::AccuracyChecked {
            actor,
            target,
            move_id,
            chance: (final_basis_points / 100).min(100) as u8,
            hit,
            shown,
        });
        if hit {
            Ok(())
        } else {
            // Gen 1 `tryMoveHit`: a miss leaves no last damage.
            if self.rules.conditions.retaliation.gen1_last_damage {
                self.state.last_damage = 0;
            }
            Err(HitOutcome::Missed { target })
        }
    }
}
