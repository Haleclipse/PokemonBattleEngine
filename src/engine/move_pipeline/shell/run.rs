//! An action's run of its move (`run`: Showdown `runMove`, BeforeMove, the PP and Encore
//! checks) and the move itself stage by stage (`run_move`, DESIGN.md §48.3).

use std::ops::ControlFlow;

use crate::dex::{PrimaryEffect, ResolvedMove};
use crate::engine::{
    BattleContext, BattleError, MoveExecution, MoveFailReason, MovePipeline, TraceEvent,
};
use crate::ids::{MoveId, MoveSlot, PokemonId};
use crate::rules::DeclaredTarget;
use crate::state::{MoveResult, VolatileConditionKind};

use super::finish::MoveEnd;

/// A stage of `run_move` (DESIGN.md §48.3): on to the next with what it found, or the move's
/// end here — its execution as it stands — or an engine error.
pub(super) type MoveStage<T> = Result<ControlFlow<MoveExecution, T>, BattleError>;

/// What `run_move` is handed: the move, where the action aimed it, how the action came to it.
pub(super) struct MoveRunInput {
    pub(super) actor: PokemonId,
    pub(super) slot: MoveSlot,
    pub(super) move_id: MoveId,
    pub(super) move_def: ResolvedMove,
    pub(super) declared_target: Option<DeclaredTarget>,
    pub(super) action_target: Option<DeclaredTarget>,
    /// An Encore turned the action into this move (`OverrideAction`).
    pub(super) overridden: bool,
    pub(super) resolved: Option<crate::rules::ResolvedTargets>,
    pub(super) struggling: bool,
}

/// A use of a move as it starts (`start_move`): the move as `ModifyType` / `ModifyMove` left
/// it, its targets as they then stand, and what the stages after read of its start.
pub(super) struct MoveRun {
    pub(super) actor: PokemonId,
    pub(super) slot: MoveSlot,
    pub(super) move_id: MoveId,
    pub(super) move_def: ResolvedMove,
    pub(super) declared_target: Option<DeclaredTarget>,
    pub(super) action_target: Option<DeclaredTarget>,
    pub(super) overridden: bool,
    pub(super) resolved: Option<crate::rules::ResolvedTargets>,
    pub(super) struggling: bool,
    /// Gen 1: the binding lock goes on against the Pokémon it caught.
    pub(super) continuing_bind: bool,
    /// Gen 2: a frozen user of a `defrost` move thaws once the move has landed.
    pub(super) defrost_after: bool,
    /// The attacking turn of a two-turn move.
    pub(super) releasing: bool,
}

impl MovePipeline<'_> {
    pub(super) fn run(
        &mut self,
        actor: PokemonId,
        slot: MoveSlot,
        declared_target: Option<DeclaredTarget>,
    ) -> Result<MoveExecution, BattleError> {
        if self
            .state
            .active_position(actor, &self.rules.topology)
            .is_none()
        {
            return Err(BattleError::ActorNotActive(actor));
        }

        let move_id = self
            .state
            .pokemon(actor)
            .and_then(|pokemon| pokemon.move_slot(slot))
            .map(|move_slot| move_slot.move_id)
            .ok_or(BattleError::InvalidMoveSlot { actor, slot })?;
        // Showdown `runMove`: `activeMoveActions++` before BeforeMove (a fully paralysed turn
        // still counts). A move run through `useMove` alone does not count (§15.11).
        if !self.skips_before_move
            && let Some(pokemon) = self.state.pokemon_mut(actor)
        {
            pokemon.active_move_actions = pokemon.active_move_actions.saturating_add(1);
        }
        // Showdown `OverrideAction` (Encore): an Encore that took hold after the choice was made
        // replaces the chosen move with the encored one this very turn, and the target is
        // chosen anew (`getRandomTarget`: the implicit target of `TargetingRules::resolve`).
        // No move was left to choose (Showdown's request held Struggle alone): the action is
        // Struggle, at a random adjacent foe, whatever slot it names. Not an action Instruct
        // injected: it uses the target's last move (Showdown's `resolveAction` on `lastMove`),
        // which a Taunt still stops, and leaves the Struggle to the target's own (R-M11-108).
        let struggling = !self.instructed
            && self
                .state
                .struggling
                .iter()
                .position(|pokemon| *pokemon == actor)
                .map(|index| self.state.struggling.remove(index))
                .is_some();
        // A move a hard lock holds that the user's slots do not (Outrage, Rollout, a charge …
        // called by Metronome, Copycat or Assist, §42.1) is the action's move whatever slot it
        // named — Showdown's request offers `getLockedMove` alone — and from Gen 4 an Encore
        // overrides it as any action's (`onOverrideAction` at `runAction`; Gen 3 keeps the lock,
        // `CallRules::encore_overrides_a_called_lock`, R-M8-137).
        let locked_elsewhere = self
            .state
            .pokemon(actor)
            .and_then(|p| p.hard_lock())
            .filter(|lock| p_has_no_slot(self.state, actor, lock.move_id))
            .map(|lock| lock.move_id);
        // A Z-Move's or a Max Move's action is never overridden (`runMove` asks `OverrideAction`
        // only when `!zMove && !maxMove`): an Encore that landed earlier in the turn leaves it
        // alone (R-M9-31).
        let encored = if struggling || self.z_move.is_some() || self.max_move.is_some() {
            None
        } else {
            self.encore_override(
                actor,
                locked_elsewhere
                    .filter(|_| self.rules.conditions.calls.encore_overrides_a_called_lock)
                    .unwrap_or(move_id),
            )
        };
        // Showdown keeps the action's `targetLoc` through the override: it becomes the user's
        // `lastMoveTargetLoc`, where a two-turn move's charge aims.
        let action_target = declared_target;
        let overridden = encored.is_some();
        let (slot, move_id, declared_target) = match encored {
            _ if struggling => (slot, MoveId::STRUGGLE, None),
            Some((encored_slot, encored)) => {
                self.trace.push(TraceEvent::MoveOverridden {
                    actor,
                    chosen: move_id,
                    used: encored,
                });
                (encored_slot, encored, None)
            }
            None => (slot, move_id, declared_target),
        };
        // Gen 1: a user locked into its binding move uses it, whatever the action named.
        let (slot, move_id) = self.binding_locked_move(actor, slot, move_id);
        let move_id = match locked_elsewhere {
            Some(locked)
                if encored.is_none()
                    || !self.rules.conditions.calls.encore_overrides_a_called_lock =>
            {
                locked
            }
            _ => move_id,
        };
        // A hard lock aims as it holds: a two-turn move's attack where its charge aimed, a
        // Rollout chain where it started (§15.12), the others anew. Showdown's `chooseMove` gives
        // a locked action the lock's `targetLoc` (`lockedMoveTargetLoc`) and refuses one the
        // choice names, which validation does not ask here (`validate_move_action`): a target
        // submitted with it steers nothing (R-M10-20).
        let declared_target = match self.state.pokemon(actor).and_then(|p| p.hard_lock()) {
            Some(lock) if lock.move_id == move_id => lock.target.map(DeclaredTarget),
            _ => declared_target,
        };

        let move_def = self
            .dex
            .move_by_id(move_id)
            .cloned()
            .ok_or(BattleError::UnknownMove(move_id))?;

        // A Z-Move runs in place of the slot's move (Showdown `runMove`: `move =
        // getActiveZMove(baseMove, pokemon)` before every check, DESIGN.md §44.4): the Z-Move's
        // own data (type, target, flags) with the base move's power, category and priority. Its
        // PP pays from the slot, and it is the move that becomes the last move. A Pokémon left
        // with Struggle drops it; an Encore does not override it (above).
        // Showdown `maxMove.baseMove` (DESIGN.md §44.5): a Max Move remembers the move it was
        // made from; Encore, Spite and Copycat resolve a Max Move's `lastMove` through it.
        let mut max_base = None;
        let (move_id, move_def) = match self.max_move.take() {
            // A Dynamaxed Pokémon's move is its Max Move (DESIGN.md §44.5). Struggle is itself.
            Some(max) if encored.is_none() && !struggling && max.base == move_id => {
                max_base = Some(max.base);
                (max.move_def.id, max.move_def)
            }
            _ => match self.z_move.take() {
                Some(z) if encored.is_none() && !struggling && z.base == move_id => {
                    // Its power waits for the move to be used (`spend_z_power`).
                    let resolved = (z.move_def.id, z.move_def.clone());
                    self.z_power = Some(z);
                    resolved
                }
                _ => (move_id, move_def),
            },
        };
        self.max_base = max_base;

        if move_def.primary_effect == PrimaryEffect::Unsupported {
            // Choice validation refuses these. This is the defensive boundary for callers that
            // bypass validation; the move fails loudly instead of doing nothing.
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id,
                reason: MoveFailReason::Unsupported,
                shown: true,
                named: actor,
            });
            return Ok(MoveExecution {
                actor,
                move_id,
                hits: Vec::new(),
                stopped: false,
                aborted: false,
                result: MoveResult::Failed,
            });
        }

        // Execution-time targeting (ROADMAP §6.3), before BeforeMove as Showdown's `runMove`
        // does it (`getTarget`, then `getRandomTarget` after an Encore override): the declared
        // target may be gone by now, and a random eligible foe is drawn even when the user then
        // turns out to be fully paralysed. A move left with no target at all fails only after
        // BeforeMove (`useMove`'s `-notarget`).
        // Showdown `getTarget`: a move that tracks its target (Snipe Shot; any move of a Stalwart
        // or Propeller Tail user, `hasAbility` before `ModifyMove`) goes at the action's
        // `originalTarget` while it is on the field, wherever an Ally Switch put it (R-M8-106).
        // The outermost move's only: a called move takes its own target.
        let original_target = self.original_target.take();
        let tracks_target = move_def.tracks_target
            || self.state.pokemon(actor).is_some_and(|user| {
                crate::engine::ability_handler(self.state, self.rules, user, |b| b.move_edit)
                    .is_some_and(|edit| edit.tracks_target)
            });
        // A move an Encore put in the chosen one's place tracks nothing: Showdown's
        // `OverrideAction` draws its target with `getRandomTarget` (R-M8-124).
        let declared_target = match original_target {
            Some(original) if tracks_target && encored.is_none() => self
                .state
                .active_position(original, &self.rules.topology)
                .map(DeclaredTarget)
                .or(declared_target),
            _ => declared_target,
        };
        let resolved = match self.rules.targeting.resolve(
            &self.rules.topology,
            self.state,
            actor,
            move_def.target,
            declared_target,
        ) {
            Ok(targets) => Some(targets),
            Err(error) => self.fallback_target(actor, &move_def, declared_target, error),
        };

        // Gen 2 (pokecrystal: the move choice): a move other than Fury Cutter ends its count.
        if move_id != MoveId::FURY_CUTTER
            && matches!(
                self.rules.conditions.fury_cutter.model,
                crate::rules::FuryCutterModel::Count {
                    another_move_ends_it: true,
                    ..
                }
            )
        {
            BattleContext::new(self.state, self.rules, self.trace).end_fury_cutter(actor);
        }
        let can_move = if self.skips_before_move {
            crate::engine::CanMoveResult::Allow
        } else {
            self.before_move(actor, &move_def, self.z_power.is_some())
        };
        self.trace.push(TraceEvent::BeforeMoveResolved {
            actor,
            own_move: self.shown_own_move(move_id),
            result: can_move,
        });
        if let crate::engine::CanMoveResult::Blocked(reason) = can_move {
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id,
                reason: MoveFailReason::BeforeMove(reason),
                shown: true,
                named: actor,
            });
            // Gen 4: a turn lost to anything but sleep or recharging did no work
            // (`MOVE_STATUS_NO_MORE_WORK`) — unless it was a two-turn move's attacking turn.
            let charged = self
                .state
                .pokemon(actor)
                .is_some_and(|p| p.volatiles.charging_move() == Some(move_id));
            if !charged
                && !matches!(
                    reason,
                    crate::engine::BeforeMoveBlockReason::Sleep
                        | crate::engine::BeforeMoveBlockReason::WakingTurn
                        | crate::engine::BeforeMoveBlockReason::Recharge
                )
            {
                self.metronome_takes_back(actor, move_id);
            }
            // Thrash's lock (§15.12): Gen 1's full paralysis and self-hit end it, Gen 3-4 mark
            // the turn failed.
            self.rampage_blocked(actor, reason);
            self.uproar_blocked(actor, reason);
            // Gen 3-4 (the cartridges): some blocks end Fury Cutter's count, whatever the move.
            if self
                .rules
                .conditions
                .fury_cutter
                .ending_blocks
                .contains(&reason)
            {
                BattleContext::new(self.state, self.rules, self.trace).end_fury_cutter(actor);
            }
            // Gen 3-4 on the cartridge (issues.md I67): the attempt leaves no last move
            // (pokeemerald `MOVE_UNAVAILABLE`, pokeplatinum `MOVE_NONE`) — Encore and Disable
            // find nothing to act on. Gen 1: only a turn lost to sleep or a freeze does.
            let clears_last_move = self.rules.conditions.blocked_move_clears_last_move
                || (self.rules.conditions.sleep_or_freeze_clears_last_move
                    && matches!(
                        reason,
                        crate::engine::BeforeMoveBlockReason::Sleep
                            | crate::engine::BeforeMoveBlockReason::WakingTurn
                            | crate::engine::BeforeMoveBlockReason::Freeze
                    ));
            if clears_last_move && let Some(pokemon) = self.state.pokemon_mut(actor) {
                pokemon.last_move = None;
                pokemon.last_move_encore = None;
                pokemon.last_move_base = None;
            }
            self.move_aborted(actor, reason);
            self.recharged = reason == crate::engine::BeforeMoveBlockReason::Recharge;
            // Showdown's BeforeMove handlers return `false` (the move failed, for Stomping
            // Tantrum) — except the recharge turn's `null`: there was nothing to choose.
            let result = if matches!(
                reason,
                crate::engine::BeforeMoveBlockReason::Recharge
                    | crate::engine::BeforeMoveBlockReason::SkyDropped
            ) {
                MoveResult::Neither
            } else {
                MoveResult::Failed
            };
            return Ok(MoveExecution {
                actor,
                move_id,
                hits: Vec::new(),
                stopped: true,
                aborted: true,
                result,
            });
        }
        // Bide's volatile past its first turn (`onBeforeMove`, `beforeMoveCallback`, §15.10).
        if let Some(execution) = self.bide_turn(actor, move_id, overridden) {
            return Ok(execution);
        }
        // Gen 5+ Focus Punch's `beforeMoveCallback` (§15.8): a user that lost its focus does
        // not move — no PP spent, the move failed.
        if move_def.behavior.lost_focus_stops
            && self
                .state
                .pokemon(actor)
                .is_some_and(|p| p.volatiles.lost_focus())
        {
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id,
                reason: MoveFailReason::BeforeMove(crate::engine::BeforeMoveBlockReason::LostFocus),
                shown: true,
                named: actor,
            });
            return Ok(MoveExecution {
                actor,
                move_id,
                hits: Vec::new(),
                stopped: true,
                aborted: false,
                result: MoveResult::Failed,
            });
        }
        // A recharge turn's own action whose recharge already went this turn — a Dancer's dance
        // stopped by BeforeMove's recharge cleared `mustrecharge` before it: the action is still
        // Showdown's `recharge` pseudo-move (`onLockMove`), which has no PP (R-M11-131). Gen 1's
        // recharge turn acts with the last selected move instead.
        let recharge_spent = !self.external
            && !self.instructed
            && !self.rules.action_order.recharge_acts_with_last_selected
            && self
                .state
                .queued_moves
                .iter()
                .any(|queued| queued.actor == actor && queued.recharge)
            && !crate::engine::choice::recharging(self.state, actor);
        // Showdown `runMove`: a move with no PP left as its turn comes (Spite or Eerie Spell took
        // it after it was chosen) does not happen — `cant|user|nopp|move`, a failure for Stomping
        // Tantrum, before anything the move itself does (§15.15). A locked turn spends none.
        if !struggling && (recharge_spent || self.out_of_pp(actor, slot, move_id)) {
            self.trace.push(TraceEvent::MoveFailed {
                actor,
                move_id,
                reason: MoveFailReason::NoPp,
                shown: true,
                named: actor,
            });
            return Ok(MoveExecution {
                actor,
                move_id,
                hits: Vec::new(),
                stopped: true,
                aborted: false,
                result: MoveResult::Failed,
            });
        }
        self.run_move(MoveRunInput {
            actor,
            slot,
            move_id,
            move_def,
            declared_target,
            action_target,
            overridden,
            resolved,
            struggling,
        })
    }

    /// The move itself, stage by stage (DESIGN.md §48.3): as it starts (`start_move`: Showdown
    /// `ModifyType` / `ModifyMove`), its use paid and recorded (`commit_use`: `runMove`'s
    /// `deductPP`, the `move` line, `moveUsed`), then its targets, TryMove, PrepareHit, the hits
    /// and its end. A call comes here without the action around it (BeforeMove, §42.1).
    pub(super) fn run_move(&mut self, input: MoveRunInput) -> Result<MoveExecution, BattleError> {
        let run = self.start_move(input);
        let continuing_lock = match self.commit_use(&run)? {
            ControlFlow::Continue(continuing_lock) => continuing_lock,
            ControlFlow::Break(execution) => return Ok(execution),
        };
        let (targets, smart) = match self.move_targets(&run)? {
            ControlFlow::Continue(found) => found,
            ControlFlow::Break(execution) => return Ok(execution),
        };
        self.pressure_pp(&run, continuing_lock, &targets);
        match self.try_move(&run, &targets)? {
            ControlFlow::Continue(()) => {}
            ControlFlow::Break(execution) => return Ok(execution),
        }
        match self.on_try(&run, &targets)? {
            ControlFlow::Continue(()) => {}
            ControlFlow::Break(execution) => return Ok(execution),
        }
        let MoveRun {
            actor,
            move_id,
            move_def,
            defrost_after,
            releasing,
            ..
        } = run;
        // As `try_move` read them: whether the move faints its user whatever it meets
        // (Explosion and its kin), and how many Pokémon it targets.
        let always = move_def.self_destruct == Some(crate::dex::SelfDestruct::Always);
        let pokemon_target_count = targets.pokemon_count();

        let (move_def, pledge_condition) =
            match self.prepare_hit(actor, move_id, move_def, &targets, pokemon_target_count)? {
                ControlFlow::Continue(prepared) => prepared,
                ControlFlow::Break(execution) => return Ok(execution),
            };

        // Gen 1-2 open with Thrash's lock, ahead of the hit test (§15.12): it starts, or counts a
        // use down.
        self.counted_rampage_use(actor, &move_def);

        self.hp_before_hits = self
            .state
            .all_pokemon()
            .iter()
            .map(|pokemon| (pokemon.id(), pokemon.hp))
            .collect();

        let batch = self.hit_batch(
            actor,
            move_id,
            &move_def,
            &targets,
            smart,
            pokemon_target_count,
        )?;

        self.finish_move(MoveEnd {
            actor,
            move_id,
            move_def,
            targets,
            releasing,
            defrost_after,
            always,
            pledge_condition,
            batch,
        })
    }

    /// Showdown's `MoveAborted` after a BeforeMove check stopped `actor`'s move (an action's or a
    /// dance's full `runMove`): Bide and a two-turn move in progress end.
    pub(super) fn move_aborted(
        &mut self,
        actor: PokemonId,
        reason: crate::engine::BeforeMoveBlockReason,
    ) {
        // Gen 2+ Bide's `onMoveAborted`: stopped, the holder lets it go (§15.10); Gen 1 only
        // after a full paralysis or a confusion self-hit (the gen1 `par` / `confusion`;
        // pokered `MonHurtItselfOrFullyParalysed` clears `STORING_ENERGY`).
        if !self.rules.conditions.retaliation.bide.gen1
            || matches!(
                reason,
                crate::engine::BeforeMoveBlockReason::Paralysis
                    | crate::engine::BeforeMoveBlockReason::Confusion
            )
        {
            // Gen 1's has no `onEnd`: gone with no word; Gen 2+'s `-end … [silent]`.
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            if self.rules.conditions.retaliation.bide.gen1 {
                ctx.end_volatile_unseen(actor, VolatileConditionKind::Bide);
            } else {
                ctx.end_volatile(actor, VolatileConditionKind::Bide);
            }
        }
        // Showdown `MoveAborted`: a two-turn move in progress is dropped (the user comes back
        // within reach, the lock is gone). Gen 1 (`ChargeModel::Gen1`): only full paralysis,
        // Disable and a confusion self-hit drop it, and only the self-hit brings Fly / Dig's
        // user back within reach.
        use crate::engine::BeforeMoveBlockReason as Reason;
        let (drops_charge, drops_hiding) = if self.rules.two_turn.gen1() {
            (
                matches!(
                    reason,
                    Reason::Paralysis | Reason::Disabled | Reason::Confusion
                ),
                reason == Reason::Confusion,
            )
        } else {
            (true, false)
        };
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        if drops_charge {
            // Sky Drop's `twoturnmove` `onEnd` ends the `skydrop` volatile with it.
            if ctx.end_volatile(actor, VolatileConditionKind::TwoTurnMove) {
                ctx.end_sky_drop(actor);
            }
        }
        if drops_hiding {
            ctx.end_volatile(actor, VolatileConditionKind::Invulnerability);
        }
    }

    /// Showdown's `BeforeMove` event for `actor`'s move, an action's or a dance's full `runMove`:
    /// Grudge's, Gen 5+ Rage's and Glaive Rush's `onBeforeMove` (priority 100, ahead of every
    /// check) end them whatever comes (§15.9, §15.19, §15.20); then the checks; then Destiny
    /// Bond's `onBeforeMove` (priority -1) ends it unless the move is Destiny Bond, and its
    /// `onMoveAborted` whatever the move when a check stopped it (a dance too, R-M8-135).
    pub(super) fn before_move(
        &mut self,
        actor: PokemonId,
        move_def: &ResolvedMove,
        is_z: bool,
    ) -> crate::engine::CanMoveResult {
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        ctx.end_volatile(actor, VolatileConditionKind::Grudge);
        ctx.end_volatile(actor, VolatileConditionKind::GlaiveRush);
        self.rage_before_move(actor);
        let can_move = crate::engine::before_move::resolve(
            self.state, self.rules, self.dex, self.trace, actor, move_def, is_z,
        );
        if move_def.id != MoveId::DESTINY_BOND
            || matches!(can_move, crate::engine::CanMoveResult::Blocked(_))
        {
            BattleContext::new(self.state, self.rules, self.trace)
                .end_volatile(actor, VolatileConditionKind::DestinyBond);
        }
        can_move
    }

    /// Whether `move_id` comes with no PP left on a turn that would spend some (not a two-turn
    /// move's attack, a hard lock's later turn or Gen 1's binding lock): in the slot that would
    /// pay (`paying_slot`) — Gen 1's last pick, Gen 2-3's own slot, not the first holding the
    /// move (a mimicked Strength spent, the slot of the Strength a Transform brought pays on,
    /// R-M11-122).
    fn out_of_pp(&self, actor: PokemonId, slot: MoveSlot, move_id: MoveId) -> bool {
        let Some(pokemon) = self.state.pokemon(actor) else {
            return false;
        };
        let locked = pokemon.volatiles.charging_move() == Some(move_id)
            || pokemon
                .hard_lock()
                .is_some_and(|lock| lock.move_id == move_id)
            || pokemon.volatiles.partial_trapping_lock().is_some();
        !locked
            && pokemon
                .move_slot(self.paying_slot(actor, slot))
                .is_some_and(|slot| slot.pp == 0)
    }

    /// The encored move's slot when an Encore now locks the actor onto another move than the
    /// one it chose.
    fn encore_override(&self, actor: PokemonId, chosen: MoveId) -> Option<(MoveSlot, MoveId)> {
        let pokemon = self.state.pokemon(actor)?;
        let encored = pokemon.volatiles.encored_move()?;
        if encored == chosen {
            return None;
        }
        let index = pokemon
            .move_slots()
            .iter()
            .position(|slot| slot.move_id == encored)?;
        Some((MoveSlot::new(index as u8)?, encored))
    }
}

/// Whether a hit reached a body or a Substitute (Showdown: some target's damage is not `false`).
/// Whether the Pokémon's own move slots lack `move_id` (a locked move a caller brought in).
fn p_has_no_slot(
    state: &crate::state::BattleState,
    pokemon: crate::ids::PokemonId,
    move_id: MoveId,
) -> bool {
    state.pokemon(pokemon).is_some_and(|pokemon| {
        !pokemon
            .move_slots()
            .iter()
            .any(|slot| slot.move_id == move_id)
    })
}
