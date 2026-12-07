//! The side conditions moves set: the hazards, Leech Seed's seed, Tailwind.

use crate::dex::PokemonType;
use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::state::{SideConditionKind, VolatileConditionKind};

impl BattleContext<'_> {
    /// Lays a layer of Spikes (up to the generation's maximum); returns the new layer count.
    pub fn add_spikes(
        &mut self,
        side: SideId,
        source: PokemonId,
    ) -> Result<u8, ConditionApplyError> {
        let max = self.rules.conditions.spikes_max_layers;
        let layers = self
            .state
            .side_mut(side)
            .conditions
            .add_spikes(source, max)
            .ok_or(ConditionApplyError::AlreadyActive)?;
        self.side_condition_layered(side, SideConditionKind::Spikes, layers);
        Ok(layers)
    }

    /// Lays a layer of Toxic Spikes (two at most); returns the new layer count.
    pub fn add_toxic_spikes(
        &mut self,
        side: SideId,
        source: PokemonId,
    ) -> Result<u8, ConditionApplyError> {
        let max = self.rules.conditions.toxic_spikes_max_layers;
        let layers = self
            .state
            .side_mut(side)
            .conditions
            .add_toxic_spikes(source, max)
            .ok_or(ConditionApplyError::AlreadyActive)?;
        self.side_condition_layered(side, SideConditionKind::ToxicSpikes, layers);
        Ok(layers)
    }

    fn side_condition_layered(&mut self, side: SideId, kind: SideConditionKind, layers: u8) {
        if layers == 1 {
            self.side_condition_started(side, kind);
        }
        self.trace
            .push(TraceEvent::SideConditionLayered { side, kind, layers });
    }

    pub fn set_sticky_web(
        &mut self,
        side: SideId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        if !self.state.side_mut(side).conditions.set_sticky_web(source) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.side_condition_started(side, SideConditionKind::StickyWeb);
        Ok(())
    }

    pub fn remove_side_condition(&mut self, side: SideId, kind: SideConditionKind) -> bool {
        let removed = self.state.side_mut(side).conditions.remove(kind);
        if removed {
            self.trace
                .push(TraceEvent::SideConditionEnded { side, kind });
        }
        removed
    }

    /// Leech Seed on `target`, draining towards `source`'s current position. Grass types are
    /// immune; a seeded target cannot be seeded again.
    pub fn set_leech_seed(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        if self.has_type(target, PokemonType::Grass) {
            return Err(ConditionApplyError::Immune);
        }
        let position = self
            .state
            .active_position(source, &self.rules.topology)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        let pokemon = self
            .state
            .pokemon_mut(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if !pokemon.volatiles.set_leech_seed(source, position) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.trace.push(TraceEvent::VolatileStarted {
            target,
            kind: VolatileConditionKind::LeechSeed,
        });
        Ok(())
    }

    pub fn set_stealth_rock(
        &mut self,
        side: SideId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        if !self
            .state
            .side_mut(side)
            .conditions
            .set_stealth_rock(source)
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.side_condition_started(side, SideConditionKind::StealthRock);
        Ok(())
    }

    pub fn set_tailwind(
        &mut self,
        side: SideId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let turns = self.rules.conditions.tailwind_turns;
        if !self
            .state
            .side_mut(side)
            .conditions
            .set_tailwind(source, turns)
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.side_condition_started(side, SideConditionKind::Tailwind);
        Ok(())
    }
}
