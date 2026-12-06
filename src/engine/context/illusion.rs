//! Illusion's disguise (Showdown `pokemon.illusion`, DESIGN.md §41.7).

use super::BattleContext;
use crate::engine::TraceEvent;
use crate::ids::PokemonId;

impl<'a> BattleContext<'a> {
    /// Illusion's `onBeforeSwitchIn` as `pokemon` takes its slot: it appears as the last party
    /// member after it in the party order (`side.pokemon`, past its own index) that has not
    /// fainted — an active partner to its right included. None there, no disguise. The one it
    /// went out in goes first (`pokemon.illusion = null`), the ability at work or not.
    pub fn take_disguise(&mut self, pokemon: PokemonId) {
        let Some(holder) = self.state.pokemon_mut(pokemon) else {
            return;
        };
        holder.illusion = None;
        let Some(holder) = self.state.pokemon(pokemon) else {
            return;
        };
        if !crate::engine::ability_handler(self.state, self.rules, holder, |b| b.illusion) {
            return;
        }
        let order = &self.state.side(holder.side).battle_order;
        let own = order
            .iter()
            .position(|id| *id == pokemon)
            .unwrap_or(order.len());
        let disguise = order[own + 1..]
            .iter()
            .rev()
            .copied()
            .find(|id| self.state.pokemon(*id).is_some_and(|p| !p.is_fainted()));
        if let Some(holder) = self.state.pokemon_mut(pokemon) {
            holder.illusion = disguise;
        }
    }

    /// Illusion's `onEnd` (a damaging hit, Neutralizing Gas, Gastro Acid, a new ability): the
    /// holder is seen as itself (`replace`, `-end|…|Illusion`) — not while it is being called
    /// back (`!pokemon.beingCalledBack`): a Pursuit that strikes it as it switches out leaves the
    /// disguise on. A U-turn user's, an Eject Button holder's … `BeforeSwitchOut` runs before any
    /// `switchIn` sets the flag (Showdown `runAction`, the Pokémon marked to skip it later): the
    /// Pursuit there breaks the disguise (R-M11-174).
    pub fn end_illusion(&mut self, pokemon: PokemonId) {
        if self.is_called_back(pokemon) && !self.state.skip_before_switch_out.contains(&pokemon) {
            return;
        }
        let lifted = self
            .state
            .pokemon_mut(pokemon)
            .and_then(|holder| holder.illusion.take());
        if let Some(disguise) = lifted
            && let Some(sighting) = self.state.pokemon(pokemon).map(crate::engine::sighting_of)
        {
            // The disguise's species, its wearer's HP, status and level; no Tera — the one the
            // details showed was the holder's (Showdown's client has it so at `replace`).
            let shown = crate::state::Sighting {
                species: self
                    .state
                    .pokemon(disguise)
                    .and_then(crate::engine::species_of),
                terastallized: None,
                ..sighting
            };
            self.trace.push(TraceEvent::IllusionEnded {
                holder: pokemon,
                disguise,
                sighting,
                shown,
            });
        }
    }
}
