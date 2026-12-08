//! A volatile as it ends (said or not) or goes, and a timed one as it starts.

use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::{VolatileConditionKind, VolatileState};

impl BattleContext<'_> {
    /// Removes a volatile condition and traces its end; false when it was not there. Not for
    /// one whose `End` changes the battle: it ends through its own fn (`end_stockpile`,
    /// `end_rampage`, `end_uproar`, `free_trapped`, the engine's `end_dynamax`).
    pub fn end_volatile(&mut self, target: PokemonId, kind: VolatileConditionKind) -> bool {
        debug_assert!(
            !matches!(
                kind,
                VolatileConditionKind::Dynamax
                    | VolatileConditionKind::Stockpile
                    | VolatileConditionKind::Rampage
                    | VolatileConditionKind::Uproar
                    | VolatileConditionKind::Trapped
            ),
            "{kind:?} ends through its own fn"
        );
        self.drop_volatile(target, kind)
    }

    /// `end_volatile` with no question asked: the removal under the fns a volatile with an
    /// `End` of its own ends through (`free_trapped` …).
    pub(in crate::engine::context) fn drop_volatile(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) -> bool {
        self.remove_volatile(target, kind, true)
    }

    /// `end_volatile` where Showdown removes it with no word (`VolatileEnded::seen`, DESIGN.md
    /// R-M10-26): the observers still see it on.
    pub fn end_volatile_unseen(&mut self, target: PokemonId, kind: VolatileConditionKind) -> bool {
        self.remove_volatile(target, kind, false)
    }

    fn remove_volatile(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
        seen: bool,
    ) -> bool {
        let ended = self
            .state
            .pokemon_mut(target)
            .is_some_and(|pokemon| pokemon.volatiles.remove(kind));
        if ended {
            self.trace
                .push(TraceEvent::VolatileEnded { target, kind, seen });
        }
        ended
    }

    pub(in crate::engine::context) fn start_timed(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
        set: impl FnOnce(&mut VolatileState) -> bool,
    ) -> Result<(), ConditionApplyError> {
        let pokemon = self
            .state
            .pokemon_mut(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if !set(&mut pokemon.volatiles) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.trace
            .push(TraceEvent::VolatileStarted { target, kind });
        Ok(())
    }
}
