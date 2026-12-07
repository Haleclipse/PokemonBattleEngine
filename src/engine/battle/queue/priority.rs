//! An action's ordering: its move, its priority (`ModifyPriority`, fractional priority), Quick
//! Claw and Custap Berry (Showdown `getActionSpeed`).

use crate::dex::MoveCategory;
use crate::effects::PriorityBoost;
use crate::engine::action::ActionOrder;
use crate::engine::battle::engine::BattleEngine;
use crate::engine::battle::ordering::{ActionPriority, PreparedAction};
use crate::engine::battle::{binding, ordering};
use crate::engine::choice::{ActionChoice, MechanicChoice, SlotChoice};
use crate::engine::error::BattleError;
use crate::engine::stats;
use crate::ids::PokemonId;
use crate::state::{RandomRequestKind, SelectedMove, VolatileConditionKind};

impl BattleEngine {
    /// The ordering of one declared action before its priority chances are rolled: action
    /// priority, move priority, the fixed fractional priority and the chances after it
    /// (DESIGN.md §12.4), and the action speed (`quick_claw` overrides the turn's Gen 2-3
    /// Quick Claw roll for a preview).
    /// `struggles`: whether the move action is Struggle — decided as the action is chosen
    /// (`must_struggle`: Showdown's `chooseMove` with no move left), and from then on what the
    /// turn decided (`state.struggling`): a later re-sort keeps the chosen move's priority, a
    /// move sealed since included (R-M10-8).
    pub(super) fn prepare_action(
        &self,
        slot_choice: &SlotChoice,
        quick_claw: Option<bool>,
        struggles: bool,
    ) -> Result<PreparedAction, BattleError> {
        let actor = slot_choice.actor;
        let speed = stats::action_speed(&self.state, &self.rules, actor, quick_claw);
        let ActionPriority {
            action_priority,
            move_priority,
            prankster_boosted,
            category,
        } = self.action_priority(actor, &slot_choice.action, struggles)?;
        let (fractional, chances) = match category {
            Some(category) => {
                ordering::fractional_priority(&self.state, &self.rules, actor, category)
            }
            None => (0, Vec::new()),
        };
        let custap = category.is_some() && self.custap_goes_off(actor);
        Ok(PreparedAction {
            actor,
            choice: slot_choice.action.clone(),
            action_priority,
            move_priority,
            prankster_boosted,
            fractional,
            chances,
            custap,
            speed,
        })
    }

    /// An action's priorities as Showdown's `getActionSpeed` reads them — `prepare_action`'s, and
    /// all a Gen 8+ re-sort refreshes besides the speed (`refreshed_order`, DESIGN.md §48.5).
    pub(super) fn action_priority(
        &self,
        actor: PokemonId,
        choice: &ActionChoice,
        struggles: bool,
    ) -> Result<ActionPriority, BattleError> {
        // The move the action runs with (its priority and category): `None` for a switch or a
        // pass, Showdown's `recharge` pseudo-move for a recharging Pokémon (priority 0; not a
        // real move, so no category at all: Quick Draw, which only skips Status moves, still
        // rolls), Struggle (priority 0, Physical) for one with no move left.
        let mut prankster_boosted = false;
        let (action_priority, move_priority, category) = match *choice {
            ActionChoice::Move { .. }
                if self.state.pokemon(actor).is_some_and(|pokemon| {
                    pokemon
                        .volatiles
                        .contains(VolatileConditionKind::MustRecharge)
                }) =>
            {
                (self.rules.action_order.move_action_priority, 0, Some(None))
            }
            // Struggle as the action was chosen: an item lost since (an Assault Vest Corrosive
            // Gas took) leaves the action Struggle when the Gen 8+ queue re-sorts, and a move
            // sealed since (a Taunt on a Pokémon of status moves alone) leaves it its move.
            ActionChoice::Move { .. } if struggles => (
                self.rules.action_order.move_action_priority,
                0,
                Some(Some(MoveCategory::Physical)),
            ),
            // Gen 1 binding (§30.9): a bound Pokémon's action is `cannotmove` (priority 0) unless
            // it is held to a move (Bide: that move); one locked into its binding move uses that
            // move.
            ActionChoice::Move { .. }
                if self.rules.conditions.switching.binding_locks_user
                    && self.state.pokemon(actor).is_some_and(|pokemon| {
                        !pokemon.has_status(crate::state::NonVolatileStatus::Freeze)
                            && !pokemon.has_status(crate::state::NonVolatileStatus::Sleep)
                            && ((pokemon
                                .volatiles
                                .contains(VolatileConditionKind::PartiallyTrapped)
                                && !binding::held_to_a_move(pokemon))
                                || pokemon.volatiles.partial_trapping_lock().is_some())
                    }) =>
            {
                let locked = self
                    .state
                    .pokemon(actor)
                    .and_then(|pokemon| pokemon.volatiles.partial_trapping_lock())
                    .and_then(|(_, move_id, ..)| self.dex.move_by_id(move_id));
                (
                    self.rules.action_order.move_action_priority,
                    locked.map_or(0, |move_def| move_def.priority),
                    Some(locked.map(|move_def| move_def.category)),
                )
            }
            // Gen 1: a frozen or sleeping Pokémon acts with its side's last selected move.
            ActionChoice::Move { .. }
                if self
                    .rules
                    .action_order
                    .sleeping_frozen_act_with_last_selected
                    && self.state.pokemon(actor).is_some_and(|pokemon| {
                        pokemon.has_status(crate::state::NonVolatileStatus::Freeze)
                            || pokemon.has_status(crate::state::NonVolatileStatus::Sleep)
                    }) =>
            {
                let selected = self
                    .state
                    .pokemon(actor)
                    .and_then(|pokemon| self.state.side(pokemon.side).last_selected_move)
                    .and_then(SelectedMove::move_id)
                    .and_then(|move_id| self.dex.move_by_id(move_id));
                (
                    self.rules.action_order.move_action_priority,
                    selected.map_or(0, |move_def| move_def.priority),
                    Some(Some(selected.map_or(MoveCategory::Physical, |move_def| {
                        move_def.category
                    }))),
                )
            }
            ActionChoice::Move { slot, mechanic, .. } => {
                let move_id = self
                    .action_move(actor, slot)
                    .ok_or(BattleError::InvalidMoveSlot { actor, slot })?;
                let move_def = self
                    .dex
                    .move_by_id(move_id)
                    .ok_or(BattleError::UnknownMove(move_id))?;
                // A Dynamaxed Pokémon's move is its Max Move, and `getActionSpeed` reads the
                // priority of the move it will use — `dex.moves.get(maxMove.id).priority`, which
                // Max Guard has at +4 (DESIGN.md §44.5).
                let modified = crate::engine::modified_move_cow(
                    &self.state,
                    &self.rules,
                    actor,
                    move_def,
                    false,
                )
                .0;
                // A damaging move's Z-Move orders by its own priority too (`getActionSpeed`:
                // `dex.moves.get(zMove.id).priority`, 0 — Black Hole Eclipse from Sucker Punch
                // goes at 0, though as it runs it keeps the base move's, R-M9-35); a status
                // move's Z version is the move itself.
                let z_ordering = (mechanic == Some(MechanicChoice::ZMove))
                    .then(|| {
                        crate::engine::z_move_execution(
                            &self.state,
                            &self.rules,
                            &self.dex,
                            actor,
                            move_def,
                        )
                    })
                    .flatten()
                    .filter(|z| z.move_def.id != move_def.id)
                    .and_then(|z| self.dex.move_by_id(z.move_def.id));
                let ordering_def = (mechanic == Some(MechanicChoice::Dynamax)
                    || self.state.pokemon(actor).is_some_and(|pokemon| {
                        pokemon.volatiles.contains(VolatileConditionKind::Dynamax)
                    }))
                .then(|| crate::engine::max_move_for(&self.dex, &modified))
                .flatten()
                .and_then(|max| self.dex.move_by_id(max))
                .or(z_ordering)
                .unwrap_or(move_def);
                let (priority, prankster) = self.modified_priority(actor, ordering_def);
                prankster_boosted = prankster;
                (
                    self.rules.action_order.move_action_priority,
                    priority,
                    Some(Some(modified.category)),
                )
            }
            ActionChoice::Switch { .. } => {
                (self.rules.action_order.switch_action_priority, 0, None)
            }
            ActionChoice::Pass => (self.rules.action_order.pass_action_priority, 0, None),
        };
        Ok(ActionPriority {
            action_priority,
            move_priority,
            prankster_boosted,
            category,
        })
    }

    /// The move a move action uses: a locked Pokémon's lock (Showdown's request offers
    /// `getLockedMove` / `getSemiLockedMove` alone, and the action names it — a called Bide or
    /// two-turn move outside the slots too), else the slot's. Its priority orders the action
    /// (R-M8-72) and Me First / Sucker Punch read it (R-M8-66).
    pub(in crate::engine::battle) fn action_move(
        &self,
        actor: PokemonId,
        slot: crate::ids::MoveSlot,
    ) -> Option<crate::ids::MoveId> {
        let pokemon = self.state.pokemon(actor)?;
        match pokemon
            .hard_lock()
            .map(|lock| lock.move_id)
            .or_else(|| pokemon.semi_locked_move())
        {
            Some(locked) => Some(locked),
            None => pokemon.move_slot(slot).map(|slot| slot.move_id),
        }
    }

    /// Custap Berry (Gen 4 `onBeforeTurn`, Gen 5+ `onFractionalPriority`, priority −2: after
    /// Stall and the chances): the holder is at a quarter of its HP (half with Gluttony) and would
    /// eat it — no foe's Unnerve refuses it.
    fn custap_goes_off(&self, actor: PokemonId) -> bool {
        let Some(pokemon) = self.state.pokemon(actor) else {
            return false;
        };
        let gluttony = crate::engine::gluttony(&self.state, &self.rules, pokemon);
        crate::engine::item_handler(&self.state, &self.rules, actor, |b| b.pinch_priority)
            && self.rules.conditions.berries.reached(
                crate::rules::HpShare::Pinch,
                pokemon.hp,
                pokemon.max_hp,
                gluttony,
            )
            && !crate::engine::context::unnerved_by_a_foe(&self.state, &self.rules, actor)
    }

    /// A Custap Berry that went off (`PreparedAction::custap`) puts the action first in its
    /// bracket: Gen 5+ the holder eats it now (`-activate … [consumed]`), Gen 4 as its move
    /// begins (`BattleState::custap_ready`). False when the holder could not eat it after all.
    fn custap(&mut self, actor: PokemonId) -> bool {
        if self.rules.action_order.custap_eaten_as_the_move_begins {
            self.state.custap_ready.push(actor);
            return true;
        }
        let mut ctx =
            crate::engine::BattleContext::new(&mut self.state, &self.rules, &mut self.trace);
        match ctx.eat_item(actor) {
            Some(item) => {
                ctx.item_activated(actor, item);
                true
            }
            None => false,
        }
    }

    /// Showdown `ModifyPriority` (DESIGN.md §12.5) on the user's ability: Prankster +1 for a
    /// status move, which is then `pranksterBoosted`; Gale Wings +1 for a Flying move (from
    /// Gen 7 at full HP); Triage +3 for a healing move — after the move's own (Grassy Glide +1
    /// in Grassy Terrain for a grounded user).
    fn modified_priority(
        &self,
        actor: PokemonId,
        move_def: &crate::dex::ResolvedMove,
    ) -> (i8, bool) {
        let mut priority = move_def.priority;
        let Some(pokemon) = self.state.pokemon(actor) else {
            return (priority, false);
        };
        if let Some(terrain) = move_def.behavior.terrain_priority
            && self.state.field.terrain.map(|t| t.kind) == Some(terrain)
            && crate::engine::environment::grounded(&self.state, &self.rules, pokemon)
        {
            priority += 1;
        }
        let mut prankster = false;
        match crate::engine::ability_handler(&self.state, &self.rules, pokemon, |b| {
            b.modify_priority
        }) {
            Some(PriorityBoost::Prankster) if move_def.category == MoveCategory::Status => {
                priority += 1;
                prankster = true;
            }
            Some(PriorityBoost::GaleWings)
                if move_def.move_type == crate::dex::PokemonType::Flying
                    && (!self.rules.action_order.gale_wings_full_hp
                        || pokemon.hp == pokemon.max_hp) =>
            {
                priority += 1;
            }
            Some(PriorityBoost::Triage) if move_def.flags.heal => priority += 3,
            _ => {}
        }
        (priority, prankster)
    }

    /// Showdown `FractionalPriority` for a move action (DESIGN.md §12.4): Lagging Tail / Full
    /// Showdown `FractionalPriority` for a move action `resolveAction` builds (DESIGN.md §12.4):
    /// its chances in handler order, each that goes off announced, then a Custap Berry at a
    /// pinch (eaten now from Gen 5). The fractional priority they leave.
    pub(super) fn roll_fractional(&mut self, action: &PreparedAction) -> i8 {
        let mut fractional = ordering::settle_fractional(action, |chance| {
            let (numerator, denominator) = chance.odds();
            let rolled = self.state.rng.roll_ratio_for(
                RandomRequestKind::PriorityChance,
                numerator,
                denominator,
            );
            if rolled {
                self.trace.push(ordering::activation(action.actor, chance));
                self.state.priority_chance_activated.push(action.actor);
            }
            rolled
        });
        if action.custap && fractional <= 0 && self.custap(action.actor) {
            fractional = 1;
        }
        fractional
    }

    /// The ordering of a prepared action once its chances are settled (Gen 4: a delayed move
    /// orders slowest first).
    pub(super) fn settled_order(&self, action: &PreparedAction, fractional: i8) -> ActionOrder {
        ActionOrder {
            action_priority: action.action_priority,
            move_priority: action.move_priority,
            fractional_priority: fractional,
            speed: action.speed,
            slowest_first: fractional < 0 && self.rules.action_order.delayed_slowest_first,
            fastest_first: fractional > 0 && self.rules.action_order.boosted_fastest_first,
            tie_break: 0,
            prankster_boosted: action.prankster_boosted,
        }
    }

    /// Whether some Pokémon of the battle could use this turn's Gen 2-3 Quick Claw roll: the
    /// roll is only drawn then.
    pub(super) fn quick_claw_turn_holder(&self) -> Option<PokemonId> {
        self.rules.action_order.quick_claw_turn_roll?;
        self.state
            .all_pokemon()
            .iter()
            .find(|pokemon| {
                !pokemon.is_fainted()
                    && crate::engine::held_item_id(&self.state, &self.rules, pokemon.id())
                        == Some(crate::ids::ItemId::QUICK_CLAW)
            })
            .map(|pokemon| pokemon.id())
    }
}
