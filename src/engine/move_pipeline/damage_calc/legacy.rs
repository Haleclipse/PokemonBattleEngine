//! Gen 1-2's damage (DESIGN.md §31.2, §31.3).

use crate::dex::{MoveCategory, ResolvedMove};
use crate::effects;
use crate::engine::damage::{DamageAmount, DamageBreakdown};
use crate::engine::environment;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::rules::{DamageAlgorithm, DamageBonusStage, Fraction, TypeItemStage};
use crate::state::NonVolatileStatus;

impl<'a> MovePipeline<'a> {
    /// Gen 1-2's damage (DESIGN.md §31.2, §31.3): the critical hit is decided first, the base
    /// power goes through the same BasePower stage, and `legacy_damage::gen2_damage` /
    /// `gen1_damage` does the rest.
    pub(in crate::engine::move_pipeline) fn resolve_legacy_damage(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        type_effectiveness: Fraction,
    ) -> DamageBreakdown {
        let actor_item = crate::engine::held_item_id(self.state, self.rules, actor);
        let critical = self.roll_critical(actor, target, move_def);
        let power = self.resolve_base_power(actor, target, move_def, actor_item);
        // Showdown `getDamage`: a BasePower event that leaves 0 deals 0 (still a hit).
        if power.0 == 0 {
            return self.fixed_damage_breakdown(actor, target, move_def, 0);
        }
        let weather_modifier =
            environment::weather_damage_modifier(self.state, self.rules, actor, target, move_def);
        let item_boost = actor_item.filter(|item| {
            self.rules.damage.type_item_stage == TypeItemStage::ModifyDamage
                && matches!(
                    crate::engine::item_behavior(self.rules, *item).base_power_boost,
                    Some(effects::items::BasePowerBoost {
                        filter: effects::items::BoostFilter::MoveType(t),
                        ..
                    }) if t == move_def.move_type
                )
        });
        let stab = self.state.pokemon(actor).is_some_and(|pokemon| {
            crate::engine::types_of(self.state, self.rules, pokemon).contains(move_def.move_type)
        });
        let hit = crate::engine::legacy_damage::LegacyHit {
            attacker: actor,
            defender: target,
            base_power: power.0,
            move_type: Some(move_def.move_type),
            pair: if move_def.category == MoveCategory::Special {
                crate::engine::legacy_damage::StatPair::Special
            } else {
                crate::engine::legacy_damage::StatPair::Physical
            },
            critical: critical.0,
            variance: !move_def.no_damage_variance,
            type_effectiveness,
            weather: weather_modifier,
            item_boost,
            minimized: crate::engine::minimize_bonus(self.state, self.rules, target, move_def)
                == Some(DamageBonusStage::AfterRandom),
            type_index_damage: move_def.behavior.type_index_damage,
            beat_up: self.beat_up_stats(target, move_def),
            halves_defense: move_def.behavior.halves_defense
                && self.rules.conditions.self_faint.explosion_halves_defense,
            multiplier: self.gen2_damage_multiplier(actor, move_def),
        };
        let result = if self.rules.damage.algorithm == DamageAlgorithm::Gen1Legacy {
            crate::engine::legacy_damage::gen1_damage(self.state, self.rules, self.trace, &hit)
        } else {
            crate::engine::legacy_damage::gen2_damage(self.state, self.rules, self.trace, &hit)
        };
        self.trace.push(TraceEvent::OffensiveStatResolved {
            actor,
            target,
            move_id: move_def.id,
            base: result.offense,
            after_ability: result.offense,
            after_item: result.offense,
        });
        self.trace.push(TraceEvent::DefensiveStatResolved {
            actor,
            target,
            move_id: move_def.id,
            value: result.defense,
        });
        let stab_modifier = if stab {
            self.rules.damage.stab_modifier
        } else {
            Fraction::ONE
        };
        let random_percent = result.random.map_or(100, |roll| {
            (u32::from(roll) * 100 / u32::from(self.rules.damage.random_denominator)) as u16
        });
        let burn_applied = move_def.category == MoveCategory::Physical
            && self
                .state
                .pokemon(actor)
                .is_some_and(|pokemon| pokemon.has_status(NonVolatileStatus::Burn));
        self.trace.push(TraceEvent::DamageCalculated {
            actor,
            target,
            move_id: move_def.id,
            base_damage: result.base,
            spread_applied: false,
            critical: critical.0,
            weather_modifier,
            stab_modifier,
            type_effectiveness: result.effectiveness,
            burn_applied,
            random_percent,
            final_damage: result.damage,
            shown: !self.quiet_damage,
        });
        DamageBreakdown {
            base_power: power,
            offense: crate::engine::OffensiveStat(result.offense),
            defense: crate::engine::DefensiveStat(result.defense),
            base_damage: result.base,
            spread_applied: false,
            critical,
            weather_modifier,
            stab_modifier,
            type_effectiveness,
            burn_applied,
            random_percent,
            final_damage: DamageAmount(result.damage),
        }
    }
}
