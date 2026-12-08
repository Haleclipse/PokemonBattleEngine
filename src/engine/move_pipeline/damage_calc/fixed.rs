//! The damage of fixed damage and one-hit KOs, which skip the formula.

use crate::dex::ResolvedMove;
use crate::effects::moves::BasePower;
use crate::engine::damage::{CriticalHit, DamageAmount, DamageBreakdown};
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::engine::{DefensiveStat, OffensiveStat};
use crate::ids::PokemonId;
use crate::rules::Fraction;

impl<'a> MovePipeline<'a> {
    pub(in crate::engine::move_pipeline) fn fixed_damage_breakdown(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
        amount: u16,
    ) -> DamageBreakdown {
        self.trace.push(TraceEvent::DamageCalculated {
            actor,
            target,
            move_id: move_def.id,
            base_damage: amount,
            spread_applied: false,
            critical: false,
            weather_modifier: Fraction::ONE,
            stab_modifier: Fraction::ONE,
            type_effectiveness: Fraction::ONE,
            burn_applied: false,
            random_percent: 100,
            final_damage: amount,
            shown: !self.quiet_damage,
        });
        DamageBreakdown {
            base_power: BasePower(0),
            offense: OffensiveStat(0),
            defense: DefensiveStat(1),
            base_damage: amount,
            spread_applied: false,
            critical: CriticalHit(false),
            weather_modifier: Fraction::ONE,
            stab_modifier: Fraction::ONE,
            type_effectiveness: Fraction::ONE,
            burn_applied: false,
            random_percent: 100,
            final_damage: DamageAmount(amount),
        }
    }
}
