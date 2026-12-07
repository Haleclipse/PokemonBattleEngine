//! The pending actions taken one by one, and the Gen 8+ re-sort before each: the order it sees,
//! the speed ties it draws.

use crate::engine::action::{ActionOrder, ActionQueue, QueuedAction};
use crate::engine::battle::engine::BattleEngine;
use crate::engine::battle::ordering;
use crate::engine::choice::ActionChoice;
use crate::engine::execution::PendingExecution;
use crate::engine::stats;
use crate::engine::trace::TraceEvent;
use crate::ids::PokemonId;
use crate::state::{FieldConditionKind, RandomRequestKind};

impl BattleEngine {
    /// Whether the queue is re-sorted before the next action (Gen 8+, a move comes next).
    pub(in crate::engine::battle) fn resorts_before_next(&self) -> bool {
        matches!(
            &self.pending,
            PendingExecution::Turn {
                actions,
                strategy: crate::rules::ActionOrderStrategy::RecalculateAfterAction,
                ..
            } if !actions.is_empty() && ordering::next_is_move(actions)
        )
    }

    /// Whether the next queued action of the turn is a switch.
    pub(in crate::engine::battle) fn next_pending_is_switch(&self) -> bool {
        matches!(
            &self.pending,
            PendingExecution::Turn { actions, .. }
                if actions
                    .first()
                    .is_some_and(|action| matches!(action.choice, ActionChoice::Switch { .. }))
        )
    }

    pub(in crate::engine::battle) fn take_next_pending_action(&mut self) -> Option<QueuedAction> {
        let PendingExecution::Turn {
            actions,
            strategy,
            resort_ties,
            ..
        } = &mut self.pending
        else {
            return None;
        };
        if actions.is_empty() {
            return None;
        }
        if *strategy == crate::rules::ActionOrderStrategy::RecalculateAfterAction {
            // `refreshed_order` reads the battle, not the queue: the actions are set aside while
            // the re-sort runs.
            let resort_ties = *resort_ties;
            let mut queued = std::mem::take(actions);
            self.resort_pending(&mut queued, resort_ties);
            if let PendingExecution::Turn { actions, .. } = &mut self.pending {
                *actions = queued;
            }
        }
        let PendingExecution::Turn {
            actions,
            resort_ties,
            ..
        } = &mut self.pending
        else {
            return None;
        };
        *resort_ties = true;
        Some(actions.remove(0))
    }

    /// The Gen 8+ queue before its next action: every pending action's order as the re-sort sees
    /// it, the ties drawn again where a move comes next, sorted.
    fn resort_pending(&mut self, actions: &mut [QueuedAction], resort_ties: bool) {
        for action in actions.iter_mut() {
            action.order = self.refreshed_order(action);
        }
        // Gen 8+ `updateSpeed` after an action followed by a move.
        if resort_ties && ordering::next_is_move(actions) {
            crate::engine::stats::update_handler_speeds(&mut self.state, &self.rules);
        }
        let trick_room = self.state.field.contains(FieldConditionKind::TrickRoom);
        // Showdown re-sorts the queue after every action followed by a move, and its
        // `speedSort` shuffles each group of tied actions anew: one SpeedTie decision per
        // tied action, in queue order (as at the start of the turn). The tie break is no part
        // of the key.
        if resort_ties && ordering::next_is_move(actions) {
            for index in 0..actions.len() {
                let key = actions[index].order.key();
                if actions
                    .iter()
                    .enumerate()
                    .any(|(other, action)| other != index && action.order.key() == key)
                {
                    actions[index].order.tie_break =
                        self.state.rng.next_u64_for(RandomRequestKind::SpeedTie);
                }
            }
        }
        for action in actions.iter() {
            self.trace.push(TraceEvent::ActionOrderResolved {
                actor: action.actor,
                action_priority: action.order.action_priority,
                move_priority: action.order.move_priority,
                fractional_priority: action.order.fractional_priority,
                effective_speed: action.order.speed,
                trick_room,
                tie_break: action.order.tie_break,
            });
        }
        ActionQueue::sort_actions(
            actions,
            crate::engine::action::SpeedOrder::of(trick_room, &self.rules.action_order),
        );
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: crate::engine::QueueReorderReason::DynamicSpeed,
        });
    }

    internal!(
        /// The Pokémon that draw a `SpeedTie` as Neutralizing Gas clears and `holder`'s `End`
        /// starts the others' abilities again (`BattleContext::end_ability`), in draw order: a
        /// replay plans them from the order the abilities announce themselves.
        pub fn neutralizing_gas_restart_ties(&self, holder: PokemonId) -> Vec<PokemonId> {
            let speeds: Vec<(PokemonId, u32)> = self
                .active_pokemon()
                .into_iter()
                .filter(|other| *other != holder)
                .map(|id| {
                    (
                        id,
                        crate::engine::stats::action_speed(&self.state, &self.rules, id, None),
                    )
                })
                .collect();
            crate::engine::context::restart_ties(&self.state, &self.rules, &speeds)
        }
    );

    internal!(
        /// The SpeedTie decisions of the step about to run (Gen 8+ re-sorts the queue before each
        /// first action, when a move comes next): each tied pending action with its group, in the
        /// order the SpeedTie decisions are drawn. Empty when the step draws none. Lets a replay
        /// plan those decisions from the order Showdown reported.
        pub fn pending_speed_ties(&self) -> Vec<(PokemonId, usize)> {
            let PendingExecution::Turn {
                actions,
                strategy,
                resort_ties,
                ..
            } = &self.pending
            else {
                return Vec::new();
            };
            if *strategy != crate::rules::ActionOrderStrategy::RecalculateAfterAction
                || !*resort_ties
                || !ordering::next_is_move(actions)
            {
                return Vec::new();
            }
            let keys: Vec<_> = actions
                .iter()
                .map(|action| self.refreshed_order(action).key())
                .collect();
            let mut groups: Vec<(i16, i8, i8, u32)> = Vec::new();
            let mut tied = Vec::new();
            for (index, action) in actions.iter().enumerate() {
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
                tied.push((action.actor, group));
            }
            tied
        }
    );

    internal!(
        /// The Pokémon the switches still queued this turn will bring in (a turn a mid-turn
        /// request paused: an Eject Pack's). Lets a replay keep its party order for them.
        pub fn pending_switch_ins(&self) -> Vec<PokemonId> {
            let PendingExecution::Turn { actions, .. } = &self.pending else {
                return Vec::new();
            };
            actions
                .iter()
                .filter_map(|action| match action.choice {
                    ActionChoice::Switch { pokemon } => Some(pokemon),
                    _ => None,
                })
                .collect()
        }
    );

    /// A queued action's order as a Gen 8+ re-sort sees it (Showdown `getActionSpeed` again):
    /// its move priority re-run (Gale Wings may have lost its full HP) and its speed updated;
    /// the fractional priority and tie break stay.
    pub(in crate::engine::battle) fn refreshed_order(&self, action: &QueuedAction) -> ActionOrder {
        let mut order = action.order;
        order.speed = stats::action_speed(&self.state, &self.rules, action.actor, None);
        let struggles = self.state.struggling.contains(&action.actor);
        if let Ok(priority) = self.action_priority(action.actor, &action.choice, struggles) {
            order.move_priority = priority.move_priority;
            order.prankster_boosted = priority.prankster_boosted;
        }
        order
    }
}
