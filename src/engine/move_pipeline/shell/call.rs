//! The nested runs (DESIGN.md §42.1): a move another move calls, a dance, a reflection run at
//! once — `run_move` without the action around it.

use crate::dex::PrimaryEffect;
use crate::engine::move_pipeline::CallFrame;
use crate::engine::{BattleError, MoveExecution, MoveFailReason, MovePipeline, TraceEvent};
use crate::ids::MoveSlot;
use crate::rules::{DeclaredTarget, ResolvedTarget};
use crate::state::MoveResult;

use super::run::MoveRunInput;

impl MovePipeline<'_> {
    /// The nested run of `call` (DESIGN.md §42.1): like `execute`, without the action layer's
    /// AfterMove events — Showdown's `useMove` runs the move alone and its own end is the
    /// caller's.
    pub(super) fn execute_called(
        &mut self,
        call: crate::state::MoveCall,
    ) -> Result<MoveExecution, BattleError> {
        let move_def = self
            .dex
            .move_by_id(call.move_id)
            .cloned()
            .ok_or(BattleError::UnknownMove(call.move_id))?;
        // Called by a Z status move: a damaging move runs as its Z-Move, Z-powered (R-M9-41).
        let move_def = match self
            .z_call
            .then(|| crate::engine::called_z_move(self.state, self.dex, call.user, &move_def))
            .flatten()
        {
            Some(z_move) => {
                self.z_powered = true;
                z_move
            }
            None => move_def,
        };
        let declared = match call.target {
            crate::state::CallTarget::Random => None,
            crate::state::CallTarget::Pokemon(target) => self
                .state
                .active_position(target, &self.rules.topology)
                .map(DeclaredTarget),
        };
        // Showdown `useMove` without a target (`getRandomTarget`): a caller that names none
        // (Metronome, Assist, Copycat …) has a single-target move drawn among the adjacent foes,
        // as the action layer's fallback does — in a double battle there is no one target to
        // take (DESIGN.md R-M8-55).
        let resolved = match (
            self.rules.targeting.resolve(
                &self.rules.topology,
                self.state,
                call.user,
                move_def.target,
                declared,
            ),
            call.target,
        ) {
            (Ok(targets), _) => Some(targets),
            (Err(error), crate::state::CallTarget::Random) => {
                self.fallback_target(call.user, &move_def, declared, error)
            }
            // A caller that names the target (Me First, a reflection) has the move go there even
            // when the move picks its own target at random (`randomNormal`: Uproar, Thrash) —
            // Showdown's `getMoveTargets` keeps a given target that still stands (R-M8-66).
            (Err(_), crate::state::CallTarget::Pokemon(target)) => self
                .state
                .pokemon(target)
                .filter(|pokemon| !pokemon.is_fainted())
                .filter(|_| {
                    self.state
                        .active_position(target, &self.rules.topology)
                        .is_some()
                })
                .map(|_| crate::rules::ResolvedTargets {
                    targets: [ResolvedTarget::Pokemon(target)].into(),
                }),
        };
        self.execute_called_with(call, move_def, declared, resolved)
    }

    /// The nested run with the move and its targets already in hand (Dancer resolves them
    /// ahead of time for its own announcement).
    pub(super) fn execute_called_with(
        &mut self,
        call: crate::state::MoveCall,
        mut move_def: crate::dex::ResolvedMove,
        declared: Option<DeclaredTarget>,
        resolved: Option<crate::rules::ResolvedTargets>,
    ) -> Result<MoveExecution, BattleError> {
        // Showdown `useMoveInner` (`move.ignoreAbility = sourceEffect.ignoreAbility`): a called
        // move ignores abilities as its caller does, not as its own data says — the calling move
        // of the same user as ModifyMove left it (that user's Mold Breaker, Mycelium Might on a
        // status caller), never a condition or an ability making another Pokémon use the move
        // (Snatch, Magic Coat, Magic Bounce, Dancer). The user's own ModifyMove adds Mold
        // Breaker's again. Sunsteel Strike called by another move does not ignore abilities
        // (Bulbapedia, R-M9-43).
        move_def.ignores_ability = self
            .state
            .active_move
            .as_ref()
            .is_some_and(|active| active.user == call.user && active.ignores_ability);
        if move_def.primary_effect == PrimaryEffect::Unsupported {
            return Ok(MoveExecution {
                actor: call.user,
                move_id: call.move_id,
                hits: Vec::new(),
                stopped: false,
                aborted: false,
                result: MoveResult::Failed,
            });
        }
        // A move another one called meets Heal Block, Throat Chop and Gravity as it is modified
        // (`onModifyMove`): refused before its `move` line, the caller's action going on to its
        // end (R-M8-70). A full `runMove` (Dancer) meets them at BeforeMove, below.
        if self.skips_before_move
            && let Some(reason) = self.state.pokemon(call.user).and_then(|pokemon| {
                crate::engine::before_move::refused_as_the_move_starts(
                    self.state, pokemon, &move_def,
                )
            })
        {
            self.trace.push(TraceEvent::MoveFailed {
                actor: call.user,
                move_id: call.move_id,
                reason: MoveFailReason::BeforeMove(reason),
                shown: true,
                named: call.user,
            });
            return Ok(MoveExecution {
                actor: call.user,
                move_id: call.move_id,
                hits: Vec::new(),
                stopped: false,
                aborted: false,
                result: MoveResult::Failed,
            });
        }
        // A full `runMove` (Dancer): BeforeMove runs, its volatiles' endings included, and a
        // block is the answer.
        if !self.skips_before_move
            && let crate::engine::CanMoveResult::Blocked(reason) =
                self.before_move(call.user, &move_def, false)
        {
            self.trace.push(TraceEvent::MoveFailed {
                actor: call.user,
                move_id: call.move_id,
                reason: MoveFailReason::BeforeMove(reason),
                shown: true,
                named: call.user,
            });
            // Its `runMove`'s `MoveAborted` too: a dancer charging a two-turn move that hurt
            // itself in confusion as it danced starts that move over (R-M11-191).
            self.move_aborted(call.user, reason);
            return Ok(MoveExecution {
                actor: call.user,
                move_id: call.move_id,
                hits: Vec::new(),
                stopped: true,
                aborted: true,
                result: MoveResult::Failed,
            });
        }
        // Bide's `onBeforeMove` runs for a dance as for any `runMove`: a storing dancer's shows.
        if !self.skips_before_move {
            self.bide_shown(call.user);
        }
        self.run_move(MoveRunInput {
            actor: call.user,
            slot: MoveSlot::new(0).unwrap(),
            move_id: call.move_id,
            move_def,
            declared_target: declared,
            action_target: declared,
            overridden: false,
            resolved,
            struggling: false,
        })
    }

    /// The reflection a spread move's target just made (Magic Coat, Magic Bounce), run at once —
    /// Showdown's `useMove` inside `onTryHit` — before the move meets its other targets.
    pub(super) fn run_reflection_now(&mut self) -> Result<(), BattleError> {
        if let Some(call) = self.state.pending_call.take() {
            let action_move = self
                .call
                .and_then(|frame| frame.action_move)
                .or(self.outermost);
            let lent = self
                .lent_priority(true)
                .map(|(priority, boosted)| (priority, boosted || call.reflected_prankster));
            let mut reflection =
                MovePipeline::new(&mut *self.state, self.rules, self.dex, &mut *self.trace)
                    .called(CallFrame {
                        source: call.source,
                        action_move,
                    })
                    .reflected(true)
                    .with_lent_priority(lent);
            reflection.execute_called(call)?;
            // A reflection asks of the queue as any run does (none can yet: a reflected move is a
            // status move, R-M11-18).
            let effects = reflection.take_effects();
            self.effects.absorb(effects);
        }
        Ok(())
    }
}
