//! The turn's queue built from the choices: the declared actions prepared in canonical order,
//! ordered with their chances settled, the moves picked from the menu recorded.

use crate::engine::action::{ActionOrder, ActionQueue, ActionStep, PriorityChance, QueuedAction};
use crate::engine::battle::engine::BattleEngine;
use crate::engine::battle::ordering::{ActionOrderPreview, PreparedAction};
use crate::engine::battle::{binding, ordering};
use crate::engine::choice::{ActionChoice, SideChoice};
use crate::engine::error::BattleError;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::{FieldConditionKind, RandomRequestKind, SelectedMove, VolatileConditionKind};

impl BattleEngine {
    /// Declared actions in canonical order (P1 then P2, by position), as Showdown's
    /// `resolveAction` meets them (and rolls their priority chances).
    fn prepared_actions(
        &self,
        choices: &[SideChoice; 2],
        quick_claw: Option<bool>,
    ) -> Result<Vec<PreparedAction>, BattleError> {
        let mut prepared = Vec::new();
        for side_choice in choices {
            let mut canonical_actions = side_choice.actions.iter().collect::<Vec<_>>();
            canonical_actions.sort_by_key(|slot_choice| {
                self.state
                    .active_position(slot_choice.actor, &self.rules.topology)
                    .map(|position| position.index())
                    .unwrap_or(usize::MAX)
            });
            for slot_choice in canonical_actions {
                // As the request found it: nothing an earlier action's preparation does (its
                // Custap Berry, its Quick Claw) touches another's moves.
                let struggles = self.known_struggling(slot_choice.actor).unwrap_or_else(|| {
                    crate::engine::choice::must_struggle(
                        &self.state,
                        &self.rules,
                        &self.dex,
                        slot_choice.actor,
                    )
                });
                debug_assert_eq!(
                    struggles,
                    crate::engine::choice::must_struggle(
                        &self.state,
                        &self.rules,
                        &self.dex,
                        slot_choice.actor
                    ),
                    "the request's Struggle kept past a change"
                );
                prepared.push(self.prepare_action(slot_choice, quick_claw, struggles)?);
            }
        }
        Ok(prepared)
    }

    /// Showdown `side.commitChoices` (`lastSelectedMove`): a move picked from the menu becomes
    /// the side's last selected move, Struggle too; a partially trapped Pokémon's turn clears
    /// it (`cannotmove`); a frozen, sleeping, recharging or otherwise locked Pokémon leaves it.
    pub(in crate::engine::battle) fn record_selected_moves(&mut self, choices: &[SideChoice; 2]) {
        for side_choice in choices {
            for slot_choice in &side_choice.actions {
                let ActionChoice::Move { slot, .. } = slot_choice.action else {
                    continue;
                };
                let actor = slot_choice.actor;
                let Some(pokemon) = self.state.pokemon(actor) else {
                    continue;
                };
                let mut selected_slot = None;
                let selected = if pokemon.has_status(crate::state::NonVolatileStatus::Freeze)
                    || pokemon.has_status(crate::state::NonVolatileStatus::Sleep)
                    || binding::held_to_a_move(pokemon)
                    // The recharge turn's `recharge` choice has no slot (R-M8-107).
                    || crate::engine::choice::recharging(&self.state, actor)
                {
                    continue;
                } else if pokemon
                    .volatiles
                    .contains(VolatileConditionKind::PartiallyTrapped)
                {
                    Some(SelectedMove::CannotMove)
                } else if crate::engine::choice::must_struggle(
                    &self.state,
                    &self.rules,
                    &self.dex,
                    actor,
                ) {
                    Some(SelectedMove::Move(crate::ids::MoveId::STRUGGLE))
                } else {
                    selected_slot = Some(slot);
                    pokemon
                        .move_slot(slot)
                        .map(|slot| SelectedMove::Move(slot.move_id))
                };
                let side = pokemon.side;
                self.state.side_mut(side).last_selected_move = selected;
                // Gen 1 Mimic reads this back (`side.lastSelectedMoveSlot`): only a pick from the
                // menu sets it; frozen, sleeping and locked Pokémon leave it as it was.
                if let Some(slot) = selected_slot {
                    self.state.side_mut(side).last_selected_move_slot = slot.index();
                }
            }
        }
    }

    internal!(
        /// The turn order these choices would produce, with every priority chance decided by
        /// `activated` instead of drawn (DESIGN.md §12.4): a replay that knows the outcomes (from
        /// an oracle's log or action order) can pre-fill the semantic tape. The Gen 2-3 turn roll
        /// is asked of the first Quick Claw holder.
        pub fn preview_action_order(
            &self,
            choices: &[SideChoice; 2],
            activated: &dyn Fn(PokemonId, PriorityChance) -> bool,
        ) -> Result<ActionOrderPreview, BattleError> {
            let mut chances = Vec::new();
            let quick_claw = self.quick_claw_turn_holder().map(|holder| {
                let rolled = activated(holder, PriorityChance::QuickClawTurn);
                chances.push((holder, PriorityChance::QuickClawTurn, rolled));
                rolled
            });
            let prepared = self.prepared_actions(choices, Some(quick_claw.unwrap_or(false)))?;
            let mut orders = Vec::new();
            for action in &prepared {
                let mut fractional = ordering::settle_fractional(action, |chance| {
                    let rolled = activated(action.actor, chance);
                    chances.push((action.actor, chance, rolled));
                    rolled
                });
                if action.custap && fractional <= 0 {
                    fractional = 1;
                }
                orders.push((action.actor, self.settled_order(action, fractional)));
            }
            let keys: Vec<_> = orders.iter().map(|(_, order)| order.key()).collect();
            let mut groups: Vec<(i16, i8, i8, u32)> = Vec::new();
            let mut ties = Vec::new();
            for (index, (actor, _)) in orders.iter().enumerate() {
                if !ordering::tied_at(&keys, index) {
                    continue;
                }
                let group = groups
                    .iter()
                    .position(|g| *g == keys[index])
                    .unwrap_or_else(|| {
                        groups.push(keys[index]);
                        groups.len() - 1
                    });
                ties.push((*actor, group));
            }
            let trick_room = self.state.field.contains(FieldConditionKind::TrickRoom);
            let mut queued: Vec<QueuedAction> = prepared
                .iter()
                .zip(&orders)
                .map(|(action, (actor, order))| QueuedAction {
                    actor: *actor,
                    choice: action.choice.clone(),
                    step: ActionStep::of(&action.choice),
                    order: *order,
                    prioritized_by: None,
                    instructed: false,
                    original_target: crate::engine::action::original_target(
                        &self.state,
                        &self.rules.topology,
                        &action.choice,
                    ),
                })
                .collect();
            ActionQueue::sort_actions(
                &mut queued,
                crate::engine::action::SpeedOrder::of(trick_room, &self.rules.action_order),
            );
            let mut order: Vec<Vec<PokemonId>> = Vec::new();
            let mut last_key = None;
            for action in &queued {
                let key = action.order.key();
                match order.last_mut() {
                    Some(bracket) if last_key == Some(key) => bracket.push(action.actor),
                    _ => order.push(vec![action.actor]),
                }
                last_key = Some(key);
            }
            Ok(ActionOrderPreview {
                chances,
                order,
                ties,
            })
        }
    );

    pub(in crate::engine::battle) fn build_action_queue(
        &mut self,
        choices: &[SideChoice; 2],
    ) -> Result<ActionQueue, BattleError> {
        // Gen 2-3: the turn's one Quick Claw roll (Showdown draws it as the turn starts).
        self.state.quick_claw_roll = false;
        if let (Some(odds), Some(_)) = (
            self.rules.action_order.quick_claw_turn_roll,
            self.quick_claw_turn_holder(),
        ) {
            self.state.quick_claw_roll = self.state.rng.roll_ratio_for(
                RandomRequestKind::PriorityChance,
                odds.numerator,
                odds.denominator,
            );
        }
        // Showdown `commitChoices`: `updateSpeed` before the queue is sorted.
        crate::engine::stats::update_handler_speeds(&mut self.state, &self.rules);
        let prepared = self.prepared_actions(choices, None)?;

        // Showdown `resolveAction`: every move action rolls its priority chances, in canonical
        // order, before the queue is sorted; a chance that goes off announces itself.
        self.state.priority_chance_activated.clear();
        let mut orders = Vec::new();
        self.state.custap_ready.clear();
        for action in &prepared {
            let fractional = self.roll_fractional(action);
            orders.push(self.settled_order(action, fractional));
        }

        // A move choice with a gimmick becomes two queue entries (DESIGN.md §44.2): the gimmick's
        // step (order 106, its own action priority, the move's speed) and the move itself.
        let trick_room = self.state.field.contains(FieldConditionKind::TrickRoom);
        let mut entries: Vec<(ActionStep, ActionOrder, ActionChoice, PokemonId)> = Vec::new();
        for (action, order) in prepared.into_iter().zip(orders) {
            let step = ActionStep::of(&action.choice);
            if step != ActionStep::Act {
                entries.push((
                    step,
                    ActionOrder {
                        action_priority: step.action_priority(&self.rules.action_order, 0),
                        move_priority: 0,
                        fractional_priority: 0,
                        speed: order.speed,
                        slowest_first: false,
                        fastest_first: false,
                        tie_break: 0,
                        prankster_boosted: false,
                    },
                    action.choice.clone(),
                    action.actor,
                ));
                // The move action keeps no mechanic: the gimmick is its own step (a Dynamaxed
                // Pokémon's later moves convert on their own, Q2's answer).
                entries.push((
                    ActionStep::Act,
                    order,
                    ordering::without_mechanic(action.choice),
                    action.actor,
                ));
                continue;
            }
            entries.push((ActionStep::Act, order, action.choice, action.actor));
        }
        // A SpeedTie decision is drawn only for actions that genuinely tie (same priorities and
        // speed), one per tied action in canonical order; Showdown draws nothing otherwise.
        let keys: Vec<_> = entries.iter().map(|(_, order, _, _)| order.key()).collect();
        let mut queue = ActionQueue::default();
        for (index, (step, mut order, choice, actor)) in entries.into_iter().enumerate() {
            if ordering::tied_at(&keys, index) {
                order.tie_break = self.state.rng.next_u64_for(RandomRequestKind::SpeedTie);
            }
            self.trace.push(TraceEvent::ActionOrderResolved {
                actor,
                action_priority: order.action_priority,
                move_priority: order.move_priority,
                fractional_priority: order.fractional_priority,
                effective_speed: order.speed,
                trick_room,
                tie_break: order.tie_break,
            });
            let original_target =
                crate::engine::action::original_target(&self.state, &self.rules.topology, &choice);
            queue.push(QueuedAction {
                actor,
                choice,
                step,
                order,
                prioritized_by: None,
                instructed: false,
                original_target,
            });
        }

        queue.sort_by_speed(crate::engine::action::SpeedOrder::of(
            trick_room,
            &self.rules.action_order,
        ));
        Ok(queue)
    }
}
