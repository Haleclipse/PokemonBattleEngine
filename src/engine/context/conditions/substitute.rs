//! A Substitute as it is made: by the move, or by Shed Tail for the one coming in.

use crate::engine::DamageRequest;
use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::effect_source::EffectSource;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::{MoveId, PokemonId};
use crate::state::VolatileConditionKind;

impl BattleContext<'_> {
    pub fn create_substitute(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let divisor = self.rules.conditions.substitute_hp_divisor.max(1);
        let cost = {
            let pokemon = self
                .state
                .pokemon_mut(target)
                .ok_or(ConditionApplyError::InvalidTarget)?;
            if pokemon
                .volatiles
                .contains(VolatileConditionKind::Substitute)
            {
                return Err(ConditionApplyError::AlreadyActive);
            }
            let cost = (pokemon.max_hp / divisor).max(1);
            let gen1 = self.rules.conditions.substitute_gen1;
            // Gen 1 fails only below a quarter (`hp < maxhp / 4`), later at or below it.
            let too_weak = if gen1 {
                u32::from(pokemon.hp) * u32::from(divisor) < u32::from(pokemon.max_hp)
            } else {
                pokemon.hp <= cost
            };
            if too_weak {
                return Err(ConditionApplyError::NotEnoughHp);
            }
            pokemon
                .volatiles
                .set_substitute(source, if gen1 { cost + 1 } else { cost });
            cost
        };
        self.substitute_started(target);
        // The price (`onHit`'s `directDamage`), once the Substitute is up.
        self.apply_damage(DamageRequest::cost(
            target,
            cost,
            EffectSource::Move {
                pokemon: source,
                move_id: MoveId::SUBSTITUTE,
            },
        ));
        Ok(())
    }

    /// Shed Tail (`onTryHit`, `volatileStatus: 'substitute'`, `onHit`): with someone to come in,
    /// no Substitute up and more than half its max HP (rounded up) left, the user puts up a
    /// Substitute of a quarter of its max HP, then pays half of it (rounded up). The switch is
    /// the move's `selfSwitch` (DESIGN.md §30.7).
    pub fn shed_tail(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        let side = self
            .side_of(user)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if !self.can_switch(side) {
            return Err(ConditionApplyError::NothingToDo);
        }
        let divisor = self.rules.conditions.substitute_hp_divisor.max(1);
        let pokemon = self
            .state
            .pokemon_mut(user)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon
            .volatiles
            .contains(VolatileConditionKind::Substitute)
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        let cost = pokemon.max_hp.div_ceil(2);
        if pokemon.hp <= cost {
            return Err(ConditionApplyError::NotEnoughHp);
        }
        pokemon
            .volatiles
            .set_substitute(user, pokemon.max_hp / divisor);
        self.substitute_started(user);
        self.apply_damage(DamageRequest::cost(
            user,
            cost,
            EffectSource::Move {
                pokemon: user,
                move_id: MoveId::SHED_TAIL,
            },
        ));
        Ok(())
    }

    /// A Substitute went up. Showdown `substitute`'s `onStart` (every generation): a bind on its
    /// holder ends.
    fn substitute_started(&mut self, target: PokemonId) {
        self.trace.push(TraceEvent::VolatileStarted {
            target,
            kind: VolatileConditionKind::Substitute,
        });
        if self.state.pokemon_mut(target).is_some_and(|pokemon| {
            pokemon
                .volatiles
                .remove(VolatileConditionKind::PartiallyTrapped)
        }) {
            self.trace.push(TraceEvent::VolatileEnded {
                target,
                kind: VolatileConditionKind::PartiallyTrapped,
                seen: true,
            });
        }
    }
}
