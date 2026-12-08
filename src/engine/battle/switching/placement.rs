//! A chosen switch carried out, a Pokémon put on its position, the drags (phazing).

use crate::engine;
use crate::engine::CureReason;
use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::{BattleContext, PendingFaints};
use crate::engine::error::BattleError;
use crate::engine::execution::PendingExecution;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, PositionId};
use crate::state::{ItemState, RandomRequestKind, VolatileConditionKind};

impl BattleEngine {
    /// A chosen switch: cleanup, placement, then the newcomer's switch-in (DESIGN.md §30.1).
    pub(in crate::engine::battle) fn execute_switch(
        &mut self,
        outgoing: PokemonId,
        incoming: PokemonId,
    ) -> Result<(), BattleError> {
        let position = self
            .state
            .active_position(outgoing, &self.rules.topology)
            .ok_or(BattleError::ActorNotActive(outgoing))?;
        // Showdown `switchIn`: the Pokémon chosen is already in — an Eject Pack's, an Eject
        // Button's or a self-switch's replacement earlier in the turn — and the switch fails
        // before anything of it (no `BeforeSwitchOut`): the Pokémon stays (R-M11-4).
        if self
            .state
            .active_position(incoming, &self.rules.topology)
            .is_some()
        {
            return Ok(());
        }
        // Showdown `switchIn` → `BeforeSwitchOut` (Pursuit, §15.11), then Gen 5+ an `Update`. A
        // Pokémon it knocked out does not leave by its switch: Gen 5+ the switch is cancelled;
        // Gen 2-4 it faints and the Pokémon it chose comes in at once (`pursuitfaint`).
        if self
            .state
            .pokemon(outgoing)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Pursuit))
        {
            let pursuit = self.rules.conditions.switching.pursuit;
            self.before_switch_out(outgoing)?;
            // The Pursuit's knock-out is not processed yet (it is, after the action).
            if pursuit.update_after {
                self.run_update(PendingFaints::Pending);
            }
            if self.state.pokemon(outgoing).is_some_and(|p| p.is_fainted()) {
                if !pursuit.switch_survives_faint {
                    return Ok(());
                }
                self.resolve_faints();
                if self.state.outcome.is_some() {
                    return Ok(());
                }
                self.place(position, None, incoming)?;
                self.run_update(PendingFaints::Processed);
                self.run_switch_in(incoming);
                return Ok(());
            }
        }
        self.run_switch_out(outgoing);
        self.clear_on_switch(outgoing);
        self.place(position, Some(outgoing), incoming)?;
        // The `switch` action's `Update`; the switch-in is the queued `runSwitch` action.
        self.run_update(PendingFaints::Processed);
        self.run_switch_in(incoming);
        Ok(())
    }

    /// Puts `incoming` on `position` and traces it. The outgoing Pokémon, if any, must already
    /// be cleaned up; the switch-in stage is the caller's, so several entrants can be ordered.
    pub(in crate::engine::battle) fn place(
        &mut self,
        position: PositionId,
        outgoing: Option<PokemonId>,
        incoming: PokemonId,
    ) -> Result<(), BattleError> {
        let spec = self
            .rules
            .topology
            .spec(position)
            .ok_or(BattleError::InvalidReplacementPosition(position))?;
        // Showdown `switchIn`: the entrant's ability starts over, and none of its moves counts
        // as used (`moveSlot.used`, Last Resort).
        self.state.restart_ability_state(incoming);
        if let Some(pokemon) = self.state.pokemon_mut(incoming) {
            pokemon.item_state = ItemState::default();
            for slot in pokemon.move_slots_mut() {
                slot.used = false;
            }
        }
        // Truant's bit as the Pokémon comes in (Gen 3-4, §15.21).
        BattleContext::new(&mut self.state, &self.rules, &mut self.trace).enter_truant(incoming);
        // Gen 3-4 (pokeemerald `Cmd_switchindataupdate`, pokeplatinum `BattleSystem_InitBattleMon`):
        // a Pokémon a Knock Off marked enters holding nothing (issues.md I54).
        if self.rules.conditions.items.knocked_off_enters_empty
            && let Some(pokemon) = self.state.pokemon_mut(incoming)
            && pokemon.history.item_knocked_off
        {
            pokemon.held_item = None;
        }
        let slot = spec.slot as usize;
        // Gen 1-4 `switchIn`: the Pokémon that held the position (switched out or fallen, still
        // at its index in the party order) hands its last item to the entrant.
        if self.rules.conditions.last_item_passes_to_entrant
            && let Some(previous) = self
                .state
                .side(spec.side)
                .battle_order
                .get(slot)
                .copied()
                .filter(|previous| *previous != incoming)
        {
            let last_item = self
                .state
                .pokemon_mut(previous)
                .and_then(|pokemon| pokemon.history.last_item.take());
            if let Some(pokemon) = self.state.pokemon_mut(incoming) {
                pokemon.history.last_item = last_item;
            }
        }
        // Showdown `switchIn`: a fallen Pokémon the entrant replaces gives its status up to the
        // faint (`oldActive.status = ''`) — a replacement in the middle of the turn (Gen 4 Healing
        // Wish) comes before `check_fainted` does it.
        if let Some(previous) = self
            .state
            .side(spec.side)
            .battle_order
            .get(slot)
            .copied()
            .filter(|previous| *previous != incoming)
            && let Some(pokemon) = self.state.pokemon_mut(previous)
            && pokemon.is_fainted()
            && let Some(status) = pokemon.status.take()
        {
            self.trace.push(TraceEvent::StatusCured {
                target: previous,
                seen_as: previous,
                status: status.kind,
                reason: CureReason::Fainted,
            });
        }
        let side = self.state.side_mut(spec.side);
        side.active[slot] = Some(incoming);
        // Showdown `switchIn`: the entrant takes its slot's index in the party order, the
        // Pokémon there takes the entrant's.
        if let Some(from) = side.battle_order.iter().position(|p| *p == incoming)
            && slot < side.battle_order.len()
        {
            side.battle_order.swap(from, slot);
        }
        // Showdown `runEvent('BeforeSwitchIn')`, its slot and party index taken: Illusion, and
        // Gen 4 Arceus's entry type (the species conditions' `onBeforeSwitchIn`).
        let mut context = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        context.take_disguise(incoming);
        context.species_before_switch_in(incoming);
        let seen_as = self.seen_as(incoming);
        let Some(sighting) = self.state.pokemon(incoming).map(engine::sighting_of) else {
            return Ok(());
        };
        self.trace.push(TraceEvent::Switched {
            side: spec.side,
            position,
            outgoing,
            incoming,
            seen_as,
            sighting,
        });
        Ok(())
    }

    /// Phazing (Showdown: after every action, before fainting): every Pokémon in the drag
    /// queue that is still standing is replaced by a random healthy bench Pokémon
    /// (`RandomTarget` decision over the bench in team order); its pending action this turn
    /// is cancelled and any chosen-switch order on it is dropped. The entrants then run their
    /// switch-in fastest first — in Gen 3-4 as the queued `runSwitch` action, after the dragging
    /// action's `Update` (`UpdateRules::drag_switch_in_deferred`).
    pub(in crate::engine::battle) fn process_drag_queue(&mut self) {
        let queue = std::mem::take(&mut self.state.drag_queue);
        let mut entrants = Vec::new();
        for target in queue {
            let Some(position) = self.state.active_position(target, &self.rules.topology) else {
                continue;
            };
            let Some(side) = self.state.pokemon(target).map(|p| p.side) else {
                continue;
            };
            if self.state.pokemon(target).is_some_and(|p| p.is_fainted()) {
                continue;
            }
            let bench = self.state.healthy_bench(side);
            if bench.is_empty() {
                continue;
            }
            let index = self.state.rng.range_inclusive_for(
                RandomRequestKind::RandomTarget,
                0,
                (bench.len() - 1) as u16,
            );
            let incoming = bench[usize::from(index)];
            self.trace.push(TraceEvent::DraggedOut { target, incoming });
            if self.state.side(side).switch_out == Some(target) {
                self.state.side_mut(side).switch_out = None;
            }
            if let PendingExecution::Turn { actions, .. } = &mut self.pending {
                actions.retain(|action| action.actor != target);
            }
            self.run_switch_out(target);
            self.clear_on_switch(target);
            if self.place(position, Some(target), incoming).is_err() {
                continue;
            }
            if self
                .rules
                .conditions
                .switching
                .dragged_skips_switch_in_status
            {
                self.state.dragged_in.push(incoming);
            }
            entrants.push(incoming);
        }
        if !entrants.is_empty() && self.rules.update.drag_switch_in_deferred {
            // Showdown `runAction`: the dragging action's `clearActiveMove` comes before the
            // queued `runSwitch` action, so the move's Mold Breaker no longer reaches the entrants
            // (a Flower Gift Cherrim dragged into the sun changes forme, R-M11-109).
            self.state.clear_active_move();
            self.run_update(PendingFaints::Processed);
        }
        for pokemon in self.speed_ordered(entrants) {
            self.run_switch_in(pokemon);
        }
        self.state.dragged_in.clear();
    }
}
