//! Actions moved up or back: Round, a Pledge, Shell Trap, Instruct's injected action, Quash.

use crate::engine;
use crate::engine::QueueReorderReason;
use crate::engine::action::{ActionOrder, ActionStep, QueuedAction};
use crate::engine::battle::engine::BattleEngine;
use crate::engine::battle::ordering;
use crate::engine::choice::{ActionChoice, SlotChoice};
use crate::engine::execution::PendingExecution;
use crate::engine::trace::TraceEvent;
use crate::ids::{MoveId, MoveSlot, PokemonId, PositionId};
use crate::rules::{DeclaredTarget, QuashOrder};

impl BattleEngine {
    /// Round's `onTry` (Showdown `queue.prioritizeAction`): the next queued action using
    /// `move_id`, either side's, goes to the front — ahead of everything still queued, the
    /// Gen 8+ re-sort included (its order becomes 3 in Showdown) — and remembers what moved it.
    /// Nothing reads the queue between the `onTry` and the end of the move, so the move reports
    /// it and the queue changes afterwards.
    pub(in crate::engine::battle) fn prioritize_same_move(&mut self, move_id: MoveId) {
        let state = &self.state;
        let PendingExecution::Turn { actions, .. } = &mut self.pending else {
            return;
        };
        // The move the action uses as the turn began (`action.move`): passed over when it is a
        // Max Move or a Z-Move (`action.maxMove || action.zmove`: a Dynamaxed ally's Round is Max
        // Strike, DESIGN.md R-M9-27) or a recharge, the slot's Round a recharging Pokémon names.
        let uses = |action: &QueuedAction| {
            action.step == ActionStep::Act
                && matches!(action.choice, ActionChoice::Move { .. })
                && ordering::walked_move(state, action) == Some(move_id)
        };
        let Some(index) = actions.iter().position(uses) else {
            return;
        };
        let mut action = actions.remove(index);
        action.order.action_priority = self.rules.action_order.prioritized_action_priority;
        action.prioritized_by = Some(move_id);
        actions.insert(0, action);
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: QueueReorderReason::Prioritized,
        });
    }

    /// Instruct's injected action (DESIGN.md §42.9): the target uses the move in `slot` (its
    /// last move) at once — a fresh action at the front of the queue, its own action for the
    /// turn untouched (`queue.resolveAction` + `prioritizeAction`). Its order is the one the move
    /// would have had (its priority and the actor's speed), as Showdown's `resolveAction` builds
    /// it.
    pub(in crate::engine::battle) fn instruct_action(
        &mut self,
        actor: PokemonId,
        slot: usize,
        target_position: Option<PositionId>,
    ) {
        let Some(slot) = MoveSlot::new(slot as u8) else {
            return;
        };
        if self.state.pokemon(actor).is_none()
            || self
                .state
                .active_position(actor, &self.rules.topology)
                .is_none()
        {
            return;
        }
        if !matches!(self.pending, PendingExecution::Turn { .. }) {
            return;
        }
        // Showdown builds the action as any (`resolveAction`): `ModifyPriority` (a Prankster
        // boost stays with the move), and `FractionalPriority`'s chances roll and announce
        // themselves (Quick Draw, Quick Claw; a Custap Berry at a pinch is eaten) — though
        // `prioritizeAction` puts it first whatever they give (R-M9-32).
        let choice = SlotChoice {
            actor,
            action: ActionChoice::Move {
                slot,
                target: target_position.map(DeclaredTarget),
                mechanic: None,
            },
        };
        let Ok(prepared) = self.prepare_action(&choice, None, false) else {
            return;
        };
        let fractional = self.roll_fractional(&prepared);
        let order = ActionOrder {
            action_priority: self.rules.action_order.prioritized_action_priority,
            ..self.settled_order(&prepared, fractional)
        };
        let PendingExecution::Turn { actions, .. } = &mut self.pending else {
            return;
        };
        actions.insert(
            0,
            QueuedAction {
                actor,
                choice: ActionChoice::Move {
                    slot,
                    target: target_position.map(DeclaredTarget),
                    mechanic: None,
                },
                step: engine::ActionStep::Act,
                order,
                prioritized_by: None,
                instructed: true,
                original_target: target_position.and_then(|position| {
                    self.state
                        .pokemon_at_position(position, &self.rules.topology)
                }),
            },
        );
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: QueueReorderReason::Prioritized,
        });
    }

    /// A Pledge's promotion (DESIGN.md §42.9): the first queued action of an *ally* using
    /// `move_id` goes to the front, with `by` (the waiting move) as its `sourceEffect`.
    pub(in crate::engine::battle) fn prioritize_ally_move(
        &mut self,
        by_move: MoveId,
        by: PokemonId,
        move_id: MoveId,
    ) {
        let side = self.state.pokemon(by).map(|pokemon| pokemon.side);
        let state = &self.state;
        let PendingExecution::Turn { actions, .. } = &mut self.pending else {
            return;
        };
        let Some(index) = actions.iter().position(|action| {
            side == state.pokemon(action.actor).map(|pokemon| pokemon.side)
                && action.step == ActionStep::Act
                && matches!(action.choice, ActionChoice::Move { .. })
                && ordering::walked_move(state, action) == Some(move_id)
        }) else {
            return;
        };
        let mut action = actions.remove(index);
        action.order.action_priority = self.rules.action_order.prioritized_action_priority;
        action.prioritized_by = Some(by_move);
        actions.insert(0, action);
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: QueueReorderReason::Prioritized,
        });
    }

    /// Showdown `queue.prioritizeAction` for Shell Trap: `actor`'s pending action goes to the
    /// front of the queue.
    pub(in crate::engine::battle) fn prioritize_actor(&mut self, actor: PokemonId) {
        let PendingExecution::Turn { actions, .. } = &mut self.pending else {
            return;
        };
        let Some(index) = actions.iter().position(|action| action.actor == actor) else {
            return;
        };
        let mut action = actions.remove(index);
        action.order.action_priority = self.rules.action_order.prioritized_action_priority;
        actions.insert(0, action);
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: QueueReorderReason::Prioritized,
        });
    }

    /// Quash's request (DESIGN.md §42.4): `actor`'s pending action goes last — to the end of
    /// the queue (Gen 5-7), or into the bracket after every move the next re-sort orders (Gen
    /// 8+).
    pub(in crate::engine::battle) fn quash_actor(&mut self, actor: PokemonId) {
        let quash = self.rules.action_order.quash;
        let PendingExecution::Turn { actions, .. } = &mut self.pending else {
            return;
        };
        let Some(index) = actions.iter().position(|action| action.actor == actor) else {
            return;
        };
        match quash {
            QuashOrder::End => {
                let action = actions.remove(index);
                actions.push(action);
            }
            QuashOrder::LastBracket(priority) => {
                actions[index].order.action_priority = priority;
            }
        }
        self.trace.push(TraceEvent::ActionQueueReordered {
            reason: QueueReorderReason::Quashed,
        });
    }
}
