//! The switch-in stage (Showdown `runSwitch`): each entrant's steps, the `SwitchIn` event, the
//! newcomer's ability and item, Gen 1-2's status and Metronome glitch on entry.

use crate::engine::battle::engine::BattleEngine;
use crate::engine::context::{BattleContext, PendingFaints};
use crate::engine::execution::PendingExecution;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::rules::{StatusResidualTiming, SwitchInOrder, ToxicModel};
use crate::state::{NonVolatileStatus, VolatileConditionKind};

impl BattleEngine {
    internal!(
        pub fn run_switch_in(&mut self, source: PokemonId) {
            self.forget_request();
            self.run_switch_ins(&[source]);
        }
    );

    /// Showdown `runSwitch` for Pokémon that came in together, fastest first (DESIGN.md
    /// §30.1): Gen 1-4 each in turn, the faints of one settled before the next; Gen 5+ one
    /// `fieldEvent('SwitchIn')` over all of them (`ConditionRules::switch_in_order`).
    pub(in crate::engine::battle) fn run_switch_ins(&mut self, entrants: &[PokemonId]) {
        match self.rules.conditions.switch_in_order {
            SwitchInOrder::EachInTurn => {
                for (index, &pokemon) in entrants.iter().enumerate() {
                    if index > 0 {
                        self.resolve_faints();
                        if self.state.outcome.is_some() {
                            return;
                        }
                        // Showdown's `runAction` ends each Gen 1-4 `runSwitch` with an `Update`
                        // once its faints are settled: a berry the hazards brought into reach is
                        // eaten before the next entrant comes in (R-M8-172).
                        self.run_update(PendingFaints::Processed);
                    }
                    self.run_switch_in_steps(pokemon);
                }
            }
            SwitchInOrder::ByPriority => self.run_switch_in_event(entrants),
        }
    }

    /// Gen 1-4 (the gen4 mod's `runSwitch`): the entry hazards (`EntryHazard`), the
    /// `SwitchIn` event (Healing Wish / Lunar Dance's slot, `onSwitchInPriority` -1 after the
    /// hazards), Gen 2's status on entry, then the ability's and the item's `Start`.
    fn run_switch_in_steps(&mut self, source: PokemonId) {
        self.apply_entry_hazards(source);
        self.apply_slot_heals(source);
        // The status's `onSwitchIn` (Gen 3's sleep giving back its Snore / Sleep Talk turns).
        self.reset_sleep_on_entry(source);
        // Gen 1-2 `runSwitch`: whoever enters, every active Pokémon forgets its last move
        // (`lastMove`; Gen 2 Encore's `lastMoveEncore` stays).
        if self.rules.conditions.switch_in_clears_last_moves {
            for pokemon in self.active_pokemon() {
                if let Some(pokemon) = self.state.pokemon_mut(pokemon) {
                    pokemon.last_move = None;
                    pokemon.last_move_base = None;
                }
            }
        }
        // Gen 1 `runSwitch`: the entrant's side's last selected slot goes back to the first.
        if self.rules.conditions.pp.switch_in_resets_last_selected_slot
            && let Some(side) = self.state.pokemon(source).map(|pokemon| pokemon.side)
        {
            self.state.side_mut(side).last_selected_move_slot = 0;
        }
        self.metronome_binding_glitch(source);
        if self
            .state
            .pokemon(source)
            .is_none_or(|pokemon| pokemon.is_fainted())
        {
            return;
        }
        self.run_after_switch_in_status(source);
        if self
            .state
            .pokemon(source)
            .is_none_or(|pokemon| pokemon.is_fainted())
        {
            return;
        }
        // The species conditions' `onSwitchIn` (Gen 4's Arceus forme) run with the `SwitchIn`
        // event, before the ability's own handlers (DESIGN.md §43.4).
        BattleContext::new(&mut self.state, &self.rules, &mut self.trace).species_switch_in(source);
        self.run_switch_in_ability(source);
        self.run_switch_in_item(source, false);
        self.run_any_switch_in(&[source], i8::MIN);
        // Gen 4 (Showdown gen4 `runSwitch`): once the newcomer's ability and item have started
        // — so its Intimidate still sees them — its entry clears the `substitutebroken`
        // markers on its foes.
        if self.rules.conditions.substitute_broken_cleared_by_foe_entry
            && let Some(side) = self.state.pokemon(source).map(|p| p.side)
        {
            let foes: Vec<PokemonId> = self
                .state
                .side(side.other())
                .active
                .iter()
                .flatten()
                .copied()
                .collect();
            for foe in foes {
                if let Some(pokemon) = self.state.pokemon_mut(foe) {
                    pokemon
                        .volatiles
                        .remove(VolatileConditionKind::SubstituteBroken);
                }
            }
        }
    }

    /// Gen 5+ `fieldEvent('SwitchIn')` (Showdown `runSwitch`) over `entrants`, fastest first:
    /// every entrant's handlers sorted by priority (the ability's `onSwitchInPriority`), then
    /// the holder's speed (the entrants' order), then the effect type — the status (Gen 5
    /// sleep), the slot (Healing Wish), the side's entry hazards, the ability, the item.
    /// A fainted holder's handlers are skipped; the faints are settled after every handler and
    /// a decided battle stops the event. Showdown then asks Emergency Exit of the action's
    /// Pokémon alone — the first entrant.
    fn run_switch_in_event(&mut self, entrants: &[PokemonId]) {
        #[derive(Clone, Copy)]
        enum Step {
            Status,
            SlotHeal,
            Hazards,
            Ability,
            Item,
            AnySwitchIn(i8),
        }
        let first = entrants.first().copied();
        let hp_before = first
            .and_then(|pokemon| self.state.pokemon(pokemon))
            .map_or(0, |pokemon| pokemon.hp);
        let mut steps: Vec<(i8, usize, u8, Step)> = Vec::new();
        for (index, &pokemon) in entrants.iter().enumerate() {
            let ability_priority = self.state.pokemon(pokemon).map_or(0, |p| {
                crate::engine::ability_handler(&self.state, &self.rules, p, |b| {
                    b.switch_in_priority
                })
            });
            let item_priority =
                crate::engine::item_handler(&self.state, &self.rules, pokemon, |b| {
                    b.switch_in_priority
                });
            steps.extend([
                (0, index, 0, Step::Status),
                (0, index, 3, Step::SlotHeal),
                (0, index, 4, Step::Hazards),
                (ability_priority, index, 7, Step::Ability),
                (item_priority, index, 8, Step::Item),
            ]);
        }
        // The `onAnySwitchIn` handlers of the Pokémon on the field (White Herb −2, Opportunist
        // and Mirror Herb −3, Eject Pack −4; Pastel Veil, no priority), each priority once,
        // after the entrants' handlers of a higher one.
        let mut any: Vec<i8> = self
            .active_pokemon()
            .into_iter()
            .filter_map(|pokemon| {
                crate::engine::item_handler(&self.state, &self.rules, pokemon, |b| b.any_switch_in)
            })
            .map(|(priority, _)| priority)
            .collect();
        any.extend(self.active_pokemon().into_iter().filter_map(|pokemon| {
            let p = self.state.pokemon(pokemon)?;
            crate::engine::ability_handler(&self.state, &self.rules, p, |b| b.any_switch_in)
                .map(|(priority, _)| priority)
        }));
        any.sort_unstable();
        any.dedup();
        for priority in any {
            steps.push((priority, entrants.len(), 9, Step::AnySwitchIn(priority)));
        }
        steps.sort_by_key(|&(priority, index, sub_order, _)| {
            (std::cmp::Reverse(priority), index, sub_order)
        });
        for (_, index, _, step) in steps {
            if let Step::AnySwitchIn(priority) = step {
                self.run_any_switch_in(entrants, priority);
                self.resolve_faints();
                if self.state.outcome.is_some() {
                    return;
                }
                continue;
            }
            let pokemon = entrants[index];
            if self
                .state
                .pokemon(pokemon)
                .is_none_or(|pokemon| pokemon.is_fainted())
            {
                continue;
            }
            match step {
                Step::Status => self.reset_sleep_on_entry(pokemon),
                Step::SlotHeal => self.apply_slot_heals(pokemon),
                Step::Hazards => self.apply_entry_hazards(pokemon),
                Step::Ability => {
                    // The species conditions' `onSwitchIn` (Gen 4's Arceus forme) run in the
                    // same event, before the ability's own handlers (DESIGN.md §43.4).
                    BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                        .species_switch_in(pokemon);
                    self.run_switch_in_ability(pokemon);
                }
                Step::Item => self.run_switch_in_item(pokemon, true),
                Step::AnySwitchIn(_) => {}
            }
            self.resolve_faints();
            if self.state.outcome.is_some() {
                return;
            }
        }
        if let Some(pokemon) = first {
            let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
            ctx.emergency_exit(pokemon, hp_before);
        }
    }

    /// Showdown `onAnySwitchIn` of the abilities and held items on the field,
    /// fastest first, a holder's ability before its item: those of `priority` (`i8::MIN`: every
    /// priority, the Gen 1-4 `runSwitch` that runs them after the newcomer's own handlers).
    /// Gen 3 (`AnySwitchInReach::EntrantAndFirstSlot`) lets only the newcomers' and P1's first
    /// slot's items look.
    pub(in crate::engine::battle) fn run_any_switch_in(
        &mut self,
        entrants: &[PokemonId],
        priority: i8,
    ) {
        let first_slot = self
            .rules
            .topology
            .position(SideId::P1, 0)
            .and_then(|position| {
                self.state
                    .pokemon_at_position(position, &self.rules.topology)
            });
        let mut holders: Vec<(PokemonId, u32, u8, crate::effects::SwitchHandler)> = Vec::new();
        for pokemon in self.active_pokemon() {
            let speed = crate::engine::stats::handler_speed(&self.state, pokemon);
            if let Some((own, handler)) = self.state.pokemon(pokemon).and_then(|p| {
                crate::engine::ability_handler(&self.state, &self.rules, p, |b| b.any_switch_in)
            }) && (priority == i8::MIN || own == priority)
            {
                holders.push((pokemon, speed, 0, handler));
            }
            if !(self.rules.conditions.any_switch_in_reach
                == crate::rules::AnySwitchInReach::Everyone
                || entrants.contains(&pokemon)
                || Some(pokemon) == first_slot)
            {
                continue;
            }
            if let Some((own, handler)) =
                crate::engine::item_handler(&self.state, &self.rules, pokemon, |b| b.any_switch_in)
                && (priority == i8::MIN || own == priority)
            {
                holders.push((pokemon, speed, 1, handler));
            }
        }
        holders.sort_by_key(|(_, speed, sub, _)| (std::cmp::Reverse(*speed), *sub));
        for (pokemon, _, _, handler) in holders {
            let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
            handler(&mut ctx, pokemon);
        }
    }

    /// The sleep counter as the sleeper comes in: Gen 5 (Showdown gen5 `slp.onSwitchIn`) starts it
    /// over; Gen 3 (gen3 `slp.onSwitchIn`) gives back the turns spent on Snore / Sleep Talk.
    fn reset_sleep_on_entry(&mut self, pokemon: PokemonId) {
        let lifecycle = self.rules.status.lifecycle;
        let Some(status) = self
            .state
            .pokemon_mut(pokemon)
            .and_then(|pokemon| pokemon.status.as_mut())
        else {
            return;
        };
        if lifecycle.sleep_resets_on_switch_in
            && let Some(rolled) = status.sleep_turns_rolled
        {
            status.sleep_turns_remaining = Some(rolled);
        }
        if lifecycle.sleep_usable_turns_come_back
            && let Some(remaining) = status.sleep_turns_remaining
        {
            status.sleep_turns_remaining =
                Some(remaining.saturating_add(status.sleep_turns_skipped));
            status.sleep_turns_skipped = 0;
        }
    }

    internal!(
        pub fn run_switch_in_ability(&mut self, source: PokemonId) {
            self.forget_request();
            BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                .switch_in_ability(source);
        }
    );

    /// The newcomer's item starts after its ability: Metronome's condition, the Choice items'
    /// lock cleared. Gen 1-4 `runSwitch` runs the item's `Start` (`singleEvent('Start')` on the
    /// ability, then on the item), which a suppressed item runs too (`singleEvent` skips
    /// `ignoringItem` for it), so this reads the held item itself. The Gen 5+ `SwitchIn` event
    /// (`as_switch_in`) runs the item's `onStart` as its `SwitchIn` handler (`getCallback`),
    /// which an item Klutz, Embargo or Magic Room suppresses misses (`engine::held_item`).
    fn run_switch_in_item(&mut self, source: PokemonId, as_switch_in: bool) {
        let behavior = if as_switch_in {
            crate::engine::held_item(&self.state, &self.rules, source).map(|(_, behavior)| behavior)
        } else {
            self.state
                .pokemon(source)
                .and_then(|pokemon| pokemon.held_item)
                .map(|item| crate::engine::item_behavior(&self.rules, item))
        };
        let Some(handler) = behavior.and_then(|behavior| behavior.switch_in) else {
            return;
        };
        let mut ctx = BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        handler(&mut ctx, source);
    }

    /// Gen 2 on switch-in (Showdown `tox` `onSwitchIn`, then `onAfterSwitchInSelf` unless the
    /// side already lost a Pokémon this turn): bad poison becomes poison, and poison / burn
    /// take their HP at once — the status's handler first (no priority), so a `residualdmg`
    /// counter handed on by Baton Pass scales this damage before it advances.
    fn run_after_switch_in_status(&mut self, pokemon_id: PokemonId) {
        if self.rules.status.residual_timing != StatusResidualTiming::AfterOwnAction {
            return;
        }
        if self.rules.status.toxic_model == ToxicModel::ResidualVolatile
            && let Some(pokemon) = self.state.pokemon_mut(pokemon_id)
            && let Some(status) = &mut pokemon.status
            && status.kind == NonVolatileStatus::Toxic
        {
            status.kind = NonVolatileStatus::Poison;
            // No line says so: the status the observers saw on the switch-in turns (DESIGN.md
            // §48.4.5).
            self.trace.push(TraceEvent::StatusApplied {
                target: pokemon_id,
                status: NonVolatileStatus::Poison,
                source: crate::engine::EffectSource::Rule,
            });
        }
        let Some(side) = self.state.pokemon(pokemon_id).map(|p| p.side) else {
            return;
        };
        // Gen 2: not for a Pokémon a drag brought in (`draggedIn === turn`).
        let dragged = self.state.dragged_in.contains(&pokemon_id);
        self.state
            .dragged_in
            .retain(|pokemon| *pokemon != pokemon_id);
        if self.state.side(side).fainted_this_turn || dragged {
            return;
        }
        self.run_status_residual(pokemon_id);
        self.advance_residual_damage(pokemon_id);
    }

    /// Gen 1 `runSwitch`'s Metronome glitch: a foe of the entrant locked into a binding move
    /// while its side's last selected slot holds Metronome (the bind Metronome called) goes back
    /// to Metronome — the side's last selected move, and its action this turn if it still has
    /// one. The lock's `onBeforeMove` would end it there (its target is gone); it ends here, so
    /// the action runs Metronome rather than the lock's move (R-M8-115).
    fn metronome_binding_glitch(&mut self, entrant: PokemonId) {
        if !self.rules.conditions.switching.binding_locks_user {
            return;
        }
        let Some(side) = self.state.pokemon(entrant).map(|p| p.side.other()) else {
            return;
        };
        let foes: Vec<PokemonId> = self
            .state
            .side(side)
            .active
            .iter()
            .flatten()
            .copied()
            .collect();
        let slot = self.state.side(side).last_selected_move_slot;
        for foe in foes {
            let glitched = self.state.pokemon(foe).is_some_and(|pokemon| {
                pokemon.volatiles.partial_trapping_lock().is_some()
                    && pokemon
                        .move_slots()
                        .get(slot)
                        .is_some_and(|m| m.move_id == crate::ids::MoveId::METRONOME)
            });
            if !glitched {
                continue;
            }
            self.state.side_mut(side).last_selected_move = Some(crate::state::SelectedMove::Move(
                crate::ids::MoveId::METRONOME,
            ));
            let PendingExecution::Turn { actions, .. } = &mut self.pending else {
                continue;
            };
            let Some(action) = actions.iter_mut().find(|action| {
                action.actor == foe
                    && matches!(action.choice, crate::engine::ActionChoice::Move { .. })
            }) else {
                continue;
            };
            if let crate::engine::ActionChoice::Move { slot: queued, .. } = &mut action.choice
                && let Some(metronome) = crate::ids::MoveSlot::new(slot as u8)
            {
                *queued = metronome;
            }
            BattleContext::new(&mut self.state, &self.rules, &mut self.trace)
                .end_volatile(foe, VolatileConditionKind::PartialTrappingLock);
        }
    }
}
