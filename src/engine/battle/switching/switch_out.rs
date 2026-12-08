//! The switch out (`SwitchOut`, the ability's `End`) and the cleanup of what leaves with the
//! Pokémon.

use crate::engine::AbilityEndCause;
use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::BattleContext;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::{NonVolatileStatus, Sighting, StatStages};
use crate::{effects, engine};

impl BattleEngine {
    /// The Pokémon observers see in `pokemon`: itself, or the disguise its Illusion shows.
    pub(super) fn seen_as(&self, pokemon: PokemonId) -> PokemonId {
        self.state
            .pokemon(pokemon)
            .and_then(|holder| holder.illusion)
            .unwrap_or(pokemon)
    }

    /// The Pokémon leaves by a switch, drag or replacement, not by fainting: Showdown
    /// `runEvent('SwitchOut')` (Natural Cure, Regenerator), then its ability's `End`.
    pub(in crate::engine::battle) fn run_switch_out(&mut self, source: PokemonId) {
        let Some(pokemon) = self.state.pokemon(source) else {
            return;
        };
        // A Dynamax ends with the switch (Showdown's `BeforeSwitchOut`, before the ability's
        // `SwitchOut`).
        if pokemon.volatiles.dynamax_base_max_hp().is_some() {
            self.end_dynamax(source);
        }
        let Some(pokemon) = self.state.pokemon(source) else {
            return;
        };
        // What observers last see of it, before its `SwitchOut` (Regenerator heals unseen).
        let seen_as = self.seen_as(source);
        let shown = self.state.pokemon(seen_as).unwrap_or(pokemon);
        let sighting = Sighting {
            hp: pokemon.hp,
            max_hp: pokemon.max_hp,
            status: pokemon.status.as_ref().map(|status| status.kind),
            // Its own species, as its details show it: the forme it took for the battle (a
            // temporary one goes as it leaves).
            species: shown.species,
            level: pokemon.level,
            terastallized: pokemon.terastallized,
        };
        self.trace.push(TraceEvent::LeftTheField {
            pokemon: source,
            seen_as,
            sighting,
        });
        let Some(pokemon) = self.state.pokemon(source) else {
            return;
        };
        let behavior = engine::ability_handlers(&self.state, &self.rules, pokemon);
        let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        effects::abilities::switch_out(&mut ctx, behavior, source);
        ctx.end_ability(source, AbilityEndCause::Leaving);
    }

    pub(in crate::engine::battle) fn clear_on_switch(&mut self, pokemon_id: PokemonId) {
        // Mean Look's links (`removeLinkedVolatiles`), before the volatiles go; Sky Drop lets go
        // of the Pokémon it carries as its user leaves (its condition ends with it).
        let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        ctx.release_trap_links(pokemon_id);
        ctx.end_sky_drop(pokemon_id);
        let expired = self
            .state
            .pokemon_mut(pokemon_id)
            .map(|pokemon| {
                pokemon.stages = StatStages::default();
                if let Some(status) = &mut pokemon.status
                    && status.kind == NonVolatileStatus::Toxic
                {
                    status.toxic_counter = 0;
                }
                pokemon.last_move = None;
                pokemon.last_move_encore = None;
                pokemon.last_move_base = None;
                pokemon.last_move_z = false;
                pokemon.last_move_used = None;
                pokemon.last_move_target = None;
                pokemon.active_turns = 0;
                pokemon.active_move_actions = 0;
                pokemon.history.leave_field();
                // `clearVolatile`: Transform's copy goes (DESIGN.md §41.7), before the stats,
                // types and ability fall back to the Pokémon's own — and with it Mimic's
                // overlay of the move slots (§42.3; Sketch's is permanent).
                pokemon.transform = None;
                // `setSpecies(baseSpecies)`: a forme it changed into for the stint goes
                // (DESIGN.md §43.1).
                pokemon.forme = None;
                pokemon.drop_move_overlay();
                // Gen 1: the modified stats go back to the stored ones (status cuts re-applied).
                pokemon.restore_stored_stats();
                pokemon.reset_modified_stats();
                // Showdown `setSpecies(baseSpecies)`: a Forecast forme or Mimicry's type goes;
                // `clearVolatile`: the ability it came in with comes back (its `End` ran first).
                pokemon.restore_types();
                pokemon.restore_ability();
                // `volatileStaleness = undefined` (DESIGN.md §45.7).
                pokemon.volatile_staleness = None;
                pokemon.volatiles.clear_on_switch()
            })
            .unwrap_or_default();
        // `setSpecies` (from `clearVolatile`) sets `pokemon.speed` back to the stored Speed: a
        // Pokémon that comes back mid-turn orders its handlers there (a Lightning Rod or Storm
        // Drain it traces) until the next `updateSpeed`, not at its last stint's (R-M11-228).
        if let Some(speed) = self
            .state
            .pokemon(pokemon_id)
            .map(|pokemon| u32::from(pokemon.own_stats().speed))
        {
            self.state.set_handler_speed(pokemon_id, speed);
        }
        for kind in expired {
            self.trace.push(TraceEvent::VolatileEnded {
                target: pokemon_id,
                kind,
                seen: true,
            });
        }
    }
}
