//! The volatiles of a turn and an action: the redirections, a trap, Ally Switch, Mimic's
//! and Sketch's slots, Me First, Snatch, Magic Coat, Helping Hand, Ingrain, a recharge,
//! a choice lock.

use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::{ItemId, MoveId, PokemonId};
use crate::state::{RandomRequestKind, VolatileConditionKind};

impl BattleContext<'_> {
    /// Follow Me for the rest of the turn: on the user (a volatile), or in Gen 3 on its slot.
    pub fn set_follow_me(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        if self.rules.conditions.follow_me_on_slot {
            let side = self
                .state
                .pokemon(user)
                .map(|p| p.side)
                .ok_or(ConditionApplyError::InvalidTarget)?;
            let slot = self
                .state
                .side(side)
                .active
                .iter()
                .position(|active| *active == Some(user))
                .ok_or(ConditionApplyError::InvalidTarget)?;
            let side_state = self.state.side_mut(side);
            if side_state.follow_me_slots.contains(&slot) {
                return Err(ConditionApplyError::AlreadyActive);
            }
            side_state.follow_me_slots.push(slot);
            // Showdown's `-singleturn|p|move: Follow Me` all the same: seen on the user.
            self.trace.push(TraceEvent::VolatileStarted {
                target: user,
                kind: VolatileConditionKind::FollowMe,
            });
            return Ok(());
        }
        self.start_timed(user, VolatileConditionKind::FollowMe, |v| v.set_follow_me())
    }

    pub fn set_rage_powder(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        self.start_timed(user, VolatileConditionKind::RagePowder, |v| {
            v.set_rage_powder()
        })
    }

    /// Hyper Beam's recharge turn.
    /// Bind / Wrap / Fire Spin … landed: the target is trapped for a `Duration` decision of
    /// turns (Showdown `partiallytrapped` `durationCallback`); a Pokémon already bound stays
    /// as it is.
    pub fn set_partially_trapped(
        &mut self,
        target: PokemonId,
        source: PokemonId,
        move_id: MoveId,
    ) -> Result<(), ConditionApplyError> {
        let rules = self.rules.conditions;
        // Gen 1: two turns, set again by every hit (DESIGN.md §30.9).
        if rules.switching.binding_locks_user {
            self.gen1_partially_trap(target, source, move_id);
            return Ok(());
        }
        // `addVolatile` refuses a fainted or already bound target before rolling the duration.
        let Some(pokemon) = self.state.pokemon(target).filter(|p| !p.is_fainted()) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if pokemon
            .volatiles
            .contains(VolatileConditionKind::PartiallyTrapped)
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        // Grip Claw fixes the turns, no roll; Binding Band's chip is set as the bind starts.
        let trapper_item = crate::engine::held_item_id(self.state, self.rules, source);
        let turns = if trapper_item == Some(ItemId::GRIP_CLAW) {
            rules.grip_claw_bind_turns
        } else {
            self.state.rng.range_inclusive_for(
                RandomRequestKind::Duration,
                u16::from(rules.bind_turns_min),
                u16::from(rules.bind_turns_max),
            ) as u8
        };
        let banded = trapper_item == Some(ItemId::BINDING_BAND);
        self.start_timed(target, VolatileConditionKind::PartiallyTrapped, |v| {
            v.set_partially_trapped_banded(source, move_id, turns, banded)
        })
    }

    /// Ally Switch's counter (Showdown `addVolatile('allyswitch')`, DESIGN.md §42.4): 3 when it
    /// starts, ×3 (at most 729) each consecutive use.
    pub fn bump_ally_switch(&mut self, user: PokemonId) {
        let turns = self.rules.conditions.two_turn_move_turns;
        if let Some(pokemon) = self.state.pokemon_mut(user) {
            let counter = pokemon.volatiles.bump_ally_switch(turns);
            if counter == 3 {
                self.trace.push(TraceEvent::VolatileStarted {
                    target: user,
                    kind: VolatileConditionKind::AllySwitch,
                });
            }
        }
    }

    /// The `allyswitch` counter's failed chance: the volatile goes.
    pub fn drop_ally_switch(&mut self, user: PokemonId) {
        if let Some(pokemon) = self.state.pokemon_mut(user)
            && pokemon.volatiles.remove_ally_switch()
        {
            self.trace.push(TraceEvent::VolatileEnded {
                target: user,
                kind: VolatileConditionKind::AllySwitch,
                seen: true,
            });
        }
    }

    /// A `randomChance(numerator, denominator)` decision of the engine's shared kind.
    pub fn chance_for(
        &mut self,
        kind: crate::state::RandomRequestKind,
        numerator: u16,
        denominator: u16,
    ) -> bool {
        self.state.rng.roll_ratio_for(kind, numerator, denominator)
    }

    /// Ally Switch's swap (Showdown `swapPosition`): the user and its partner trade slots, the
    /// `-swap` line names both. Fails when the partner is gone.
    pub fn swap_with_partner(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        let Some(pokemon) = self.state.pokemon(user) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        let side = pokemon.side;
        if self
            .state
            .active_position(user, &self.rules.topology)
            .is_none()
        {
            return Err(ConditionApplyError::InvalidTarget);
        }
        let other = self
            .state
            .side(side)
            .active
            .iter()
            .flatten()
            .copied()
            .find(|ally| *ally != user)
            .ok_or(ConditionApplyError::NothingToDo)?;
        if !self.state.swap_positions(side, user, other) {
            return Err(ConditionApplyError::NothingToDo);
        }
        self.trace.push(TraceEvent::PositionsSwapped {
            side,
            pokemon: [user, other],
        });
        // Gen 8+ Healing Wish / Lunar Dance (`onSwap`, the partner's `Swap` first): a wish
        // waiting on a slot heals the Pokémon moved into it, if it needs it (DESIGN.md R-M8-86).
        if self.rules.conditions.self_faint.slot_heal == crate::rules::SlotHealRules::WhenNeeded {
            self.apply_slot_heals(other);
            self.apply_slot_heals(user);
        }
        Ok(())
    }

    /// Mimic (Showdown `source.moveSlots[mimicIndex] = …`, DESIGN.md §42.5): the copy goes into
    /// the slots the Pokémon battles with — an overlay over its own, thrown away on switch-out.
    /// `drawn_from`: Gen 1's draw among that Pokémon's moves.
    pub fn write_mimicked_slot(
        &mut self,
        user: PokemonId,
        slot: usize,
        entry: crate::state::MoveSlotState,
        drawn_from: Option<PokemonId>,
    ) {
        let Some(pokemon) = self.state.pokemon_mut(user) else {
            return;
        };
        pokemon.set_move_overlay(slot, entry);
        self.trace.push(TraceEvent::MoveSlotsRewritten {
            pokemon: user,
            slot,
            move_id: entry.move_id,
            by: MoveId::MIMIC,
            drawn_from,
        });
    }

    /// Sketch (Showdown writes `moveSlots` and `baseMoveSlots`, §42.5): learned for good.
    pub fn write_learned_slot(
        &mut self,
        user: PokemonId,
        slot: usize,
        entry: crate::state::MoveSlotState,
    ) {
        let Some(pokemon) = self.state.pokemon_mut(user) else {
            return;
        };
        pokemon.set_learned_move(slot, entry);
        self.trace.push(TraceEvent::MoveSlotsRewritten {
            pokemon: user,
            slot,
            move_id: entry.move_id,
            by: MoveId::SKETCH,
            drawn_from: None,
        });
    }

    /// Showdown `addVolatile('mefirst')` (DESIGN.md §42.8).
    pub fn set_me_first(&mut self, user: PokemonId) -> bool {
        let Some(pokemon) = self.state.pokemon_mut(user) else {
            return false;
        };
        pokemon.volatiles.set_me_first()
    }

    /// Showdown `addVolatile('snatch')` (DESIGN.md §42.8).
    pub fn set_snatch(&mut self, user: PokemonId) -> bool {
        let Some(pokemon) = self.state.pokemon_mut(user) else {
            return false;
        };
        pokemon.volatiles.set_snatch()
    }

    /// Showdown `addVolatile('magiccoat')` (DESIGN.md §42.8): the coat is a single-turn volatile
    /// that announces itself (`-singleturn|user|move: Magic Coat`). A second one is no failure.
    pub fn set_magic_coat(&mut self, user: PokemonId) -> bool {
        let boosted = self
            .state
            .active_move
            .is_some_and(|active| active.prankster_boosted);
        let Some(pokemon) = self.state.pokemon_mut(user) else {
            return false;
        };
        pokemon.volatiles.set_magic_coat(boosted)
    }

    /// The `-singleturn` announcement of a volatile that shows itself in the log.
    pub fn singleturn(&mut self, user: PokemonId, kind: crate::state::VolatileConditionKind) {
        self.trace
            .push(TraceEvent::VolatileStarted { target: user, kind });
    }

    /// Helping Hand on `ally`: fails when it already acted this turn and did not just come in
    /// (Showdown `onTryHit`: `newlySwitched || willMove`); a second one stacks.
    pub fn set_helping_hand(&mut self, ally: PokemonId) -> Result<(), ConditionApplyError> {
        let Some(pokemon) = self.state.pokemon(ally) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if !self.state.will_move(ally) && pokemon.active_turns > 0 {
            return Err(ConditionApplyError::AlreadyActive);
        }
        let fresh = !pokemon
            .volatiles
            .contains(VolatileConditionKind::HelpingHand);
        if let Some(pokemon) = self.state.pokemon_mut(ally) {
            pokemon.volatiles.add_helping_hand();
        }
        if fresh {
            self.trace.push(TraceEvent::VolatileStarted {
                target: ally,
                kind: VolatileConditionKind::HelpingHand,
            });
        }
        Ok(())
    }

    pub fn set_ingrain(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        self.start_timed(target, VolatileConditionKind::Ingrain, |v| v.set_ingrain())
    }

    pub fn set_must_recharge(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        let turns = self.rules.conditions.must_recharge_turns;
        self.start_timed(target, VolatileConditionKind::MustRecharge, |v| {
            v.set_must_recharge(turns)
        })
    }

    /// A Choice item locks the holder into `move_id` (no-op while a lock is live).
    pub fn set_choice_lock(&mut self, holder: PokemonId, move_id: MoveId) -> bool {
        self.start_timed(holder, VolatileConditionKind::ChoiceLock, |v| {
            v.set_choice_lock(move_id)
        })
        .is_ok()
    }

    pub fn clear_choice_lock(&mut self, holder: PokemonId) {
        self.end_volatile(holder, VolatileConditionKind::ChoiceLock);
    }
}
