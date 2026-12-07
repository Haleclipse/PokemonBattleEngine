//! An action's move from end to end (`execute`, Showdown `runAction`'s `move`): the run, then
//! the AfterMove handlers, the after-move self damage, and Dancer's dance-along.

use crate::engine::move_pipeline::{CallFrame, MAX_CALL_DEPTH, metronome};
use crate::engine::{
    BattleContext, BattleError, HitOutcome, MoveExecution, MovePipeline, TraceEvent,
};
use crate::ids::{MoveId, MoveSlot, PokemonId};
use crate::rules::DeclaredTarget;
use crate::state::{MoveResult, VolatileConditionKind};

use super::finish;

impl MovePipeline<'_> {
    /// Showdown `runEvent('AfterMove')`'s `onAnyAfterMove` handlers of the Pokémon on the field,
    /// fastest first, a holder's ability (Opportunist) before its item (White Herb, Mirror
    /// Herb, Eject Pack).
    fn any_after_move(&mut self) {
        let active: Vec<PokemonId> = self
            .state
            .sides
            .iter()
            .flat_map(|side| side.active.iter().flatten().copied())
            .collect();
        let mut holders: Vec<(PokemonId, u32, u8, crate::effects::SwitchHandler)> = Vec::new();
        for pokemon in active {
            let speed = crate::engine::stats::handler_speed(self.state, pokemon);
            if let Some(handler) = self.state.pokemon(pokemon).and_then(|p| {
                crate::engine::ability_handler(self.state, self.rules, p, |b| b.any_after_move)
            }) {
                holders.push((pokemon, speed, 0, handler));
            }
            if let Some(handler) =
                crate::engine::item_handler(self.state, self.rules, pokemon, |b| b.any_after_move)
            {
                holders.push((pokemon, speed, 1, handler));
            }
        }
        holders.sort_by_key(|(_, speed, sub, _)| (std::cmp::Reverse(*speed), *sub));
        for (pokemon, _, _, handler) in holders {
            handler(
                &mut BattleContext::new(self.state, self.rules, self.trace),
                pokemon,
            );
        }
    }

    pub(crate) fn execute(
        &mut self,
        actor: PokemonId,
        slot: MoveSlot,
        declared_target: Option<DeclaredTarget>,
    ) -> Result<MoveExecution, BattleError> {
        // A move this one called (Metronome, Sleep Talk, Copycat …): Showdown runs it inside
        // the same `useMove`, before the action's AfterMove events (DESIGN.md §42.1). The
        // called move — and anything it in turn calls, up to a bound nothing real reaches — is
        // what the action reports.
        let mut depth = 0;
        self.state.acting_slot = Some((actor, slot.index()));
        self.state.items_received_in_action.clear();
        let mut execution = self.run(actor, slot, declared_target)?;
        // The actor's own `moveThisTurnResult`: a call another Pokémon runs (a reflection) is its
        // user's `useMove`, which leaves the actor's result as its move had it — a move bounced
        // back failed (`hitStepTryHitEvent` turns TryHit's `null` into `false`).
        let mut own_result = None;
        // A call may be for another Pokémon than the actor: Magic Coat and Magic Bounce make the
        // Pokémon they hit use the move back (§42.8).
        while let Some(call) = self.state.pending_call.take() {
            depth += 1;
            if depth > MAX_CALL_DEPTH {
                break;
            }
            if call.user != actor {
                own_result.get_or_insert(execution.result);
            }
            let reflected = matches!(
                call.source,
                crate::state::CallSource::Move(crate::ids::MoveId::MAGIC_COAT)
                    | crate::state::CallSource::Ability(crate::ids::AbilityId::MAGIC_BOUNCE)
            );
            let lent = self
                .lent_priority(reflected)
                .map(|(priority, boosted)| (priority, boosted || call.reflected_prankster));
            // The action's own Z status move calling a move for its user (`sourceEffect.isZ`):
            // the first call of the chain; a move that called is not a Z-Move itself.
            let z_call = depth == 1
                && self.z_powered
                && self.max_base.is_none()
                && call.user == actor
                && matches!(call.source, crate::state::CallSource::Move(source) if Some(source) == self.outermost);
            let mut called =
                MovePipeline::new(&mut *self.state, self.rules, self.dex, &mut *self.trace)
                    .called(CallFrame {
                        source: call.source,
                        action_move: self.outermost,
                    })
                    .reflected(reflected)
                    .with_lent_priority(lent)
                    .with_z_caller(z_call);
            execution = called.execute_called(call)?;
            // The move the action reports is the called one (Showdown `runMove`'s `AfterMove`
            // runs on `battle.activeMove`): whether its TryMove waived its after-move self damage
            // is its own — a Copycat's Mind Blown that Damp stopped owes none (R-M11-125).
            self.self_damage_cancelled = called.self_damage_cancelled;
            // What the called move asks of the queue is the action's, as the action's own move's
            // would be: a called Pledge that waited for its ally's (Assist's Water Pledge,
            // R-M8-65), a called Round (Me First's, Metronome's, R-M8-86), a Shell Trap a called
            // move's physical hit armed (Copycat's Avalanche, R-M8-143).
            let effects = called.take_effects();
            self.effects.absorb(effects);
        }
        self.state.acting_slot = None;
        // Gen 3-4 Choice items' `onAfterMove`: the item held now locks its holder onto the move —
        // the one the action chose (the gen4 `choicelock` condition reads `pokemon.lastMove`,
        // which a called move leaves alone), not one the action called (DESIGN.md §42.2).
        // Gen 3: not by an item its own move handed it (issues.md I184).
        let received_in_the_move = self
            .rules
            .conditions
            .items
            .choice_lock_skips_an_item_received_in_the_move
            && self.state.items_received_in_action.contains(&actor);
        self.state.items_received_in_action.clear();
        if !execution.stopped
            && self.rules.conditions.items.choice_locks_after_the_move
            && !received_in_the_move
            && let Some(handler) =
                crate::engine::item_handler(self.state, self.rules, actor, |b| b.move_decided)
        {
            let chosen = self.outermost.unwrap_or(execution.move_id);
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            handler(&mut ctx, actor, chosen);
        }
        // The `AfterMove` events are `runMove`'s: a Gen 3-4 Pursuit striking a Pokémon as it
        // switches out runs `useMove` alone (`skips_before_move`) and fires none of them — a
        // Charge it follows stays (R-M8-168).
        let after_move_events = !self.skips_before_move;
        // Gen 4 (pokeplatinum `BattleControllerPlayer_AfterMoveEffects`): the switch-in check
        // (`AFTER_MOVE_EFFECT_TRIGGER_SWITCH_IN_EFFECTS`) comes before the held items' — an
        // Intimidate a Role Play gained lowers a White Herb holder's Attack before the herb looks
        // (`AFTER_MOVE_EFFECT_HELD_ITEM_STATUS`), not after the next move (R-M11-237).
        if after_move_events
            && !execution.stopped
            && self.rules.conditions.ability_change.start_new
                == crate::rules::StartNewAbility::Unannounced
        {
            BattleContext::new(self.state, self.rules, self.trace).announce_unannounced();
        }
        // Showdown `runEvent('AfterMove')` (`runMove`, once the move is over, its faints still
        // pending): the `onAnyAfterMove` of the abilities and held items on the field.
        if after_move_events && !execution.stopped {
            self.any_after_move();
        }
        // Beak Blast's `onAfterMove`: its volatile ends once the move is over, with no word (seen
        // on until the turn ends).
        if after_move_events
            && !execution.stopped
            && self
                .dex
                .move_by_id(execution.move_id)
                .is_some_and(|m| m.behavior.ends_turn_start_volatile)
        {
            BattleContext::new(self.state, self.rules, self.trace)
                .end_volatile_unseen(actor, VolatileConditionKind::BeakBlast);
        }
        if after_move_events
            && !execution.stopped
            && !self.releasing
            && metronome::did_nothing(&execution)
        {
            self.metronome_takes_back(actor, execution.move_id);
        }
        // Showdown `onAfterMove`: a move that struck nothing still pays its self damage once
        // it is over (one that struck something paid it after the hit, in `run`).
        if after_move_events
            && !execution.stopped
            && !self.self_damage_cancelled
            && !finish::struck_something(&execution.hits)
        {
            self.after_move_self_damage(actor, execution.move_id);
        }
        // Charge's `onAfterMove` / `onMoveAborted`: it ends after a move other than Charge — from
        // Gen 9 only an Electric one (its type as used; an aborted move's own: the recharge
        // turn's is `recharge`, Normal, R-M10-57). A move its own `beforeMoveCallback` stopped
        // (Focus Punch without its focus, Bide storing) runs neither event, and Charge stays.
        if after_move_events
            && actor_has_charge(self.state, actor)
            && execution.move_id != MoveId::CHARGE
            && (!execution.stopped || execution.aborted)
        {
            let electric = !self.recharged
                && self
                    .dex
                    .move_by_id(execution.move_id)
                    .is_some_and(|move_def| {
                        // The type as used: what `ModifyType` made it as the move started
                        // (`lastMoveUsed`), not what it would be now — a Doodle that took the
                        // user's Galvanize away was Electric all the same (R-M11-63).
                        let as_used = self
                            .state
                            .pokemon(actor)
                            .and_then(|pokemon| pokemon.last_move_used)
                            .filter(|(id, _)| *id == execution.move_id)
                            .map(|(_, move_type)| move_type);
                        let move_type = if execution.stopped {
                            move_def.move_type
                        } else if let Some(move_type) = as_used {
                            move_type
                        } else {
                            crate::engine::modified_move_cow(
                                self.state, self.rules, actor, move_def, false,
                            )
                            .0
                            .move_type
                        };
                        move_type == crate::dex::PokemonType::Electric
                    });
            if self.rules.conditions.charge_ends_after_any_move || electric {
                BattleContext::new(self.state, self.rules, self.trace)
                    .end_volatile(actor, VolatileConditionKind::Charge);
            }
        }
        // Spit Up's `onAfterMove`: the Stockpile ends.
        if after_move_events
            && !execution.stopped
            && self
                .dex
                .move_by_id(execution.move_id)
                .is_some_and(|move_def| move_def.behavior.ends_stockpile)
        {
            BattleContext::new(self.state, self.rules, self.trace).end_stockpile(actor);
        }
        // Thrash's lock and Uproar as the move is over (`onAfterMove`, §15.12).
        self.rampage_after_move(actor, &execution);
        self.uproar_after_move(actor, &execution);
        self.locked_miss_spends_pp(actor, &execution);
        self.fury_cutter_after_move(actor, &execution);
        self.rage_after_move(actor, &execution);
        self.rolling_after_move(actor, &execution);
        // Showdown `moveThisTurnResult`, and `lastSuccessfulMoveThisTurn` — which a Pokémon
        // that could not act (BeforeMove) leaves alone, as Showdown returns before setting it.
        // Both read the move executed — a called one's own result, not its caller's (Showdown's
        // `moveDidSomething` for the latter is the caller's `useMove`: a Fusion Bolt Sleep Talk
        // called into an immunity still powered Fusion Flare; issues.md I213, patched).
        let result = own_result.unwrap_or(execution.result);
        if let Some(pokemon) = self.state.pokemon_mut(actor) {
            pokemon.history.move_this_turn = Some(result);
        }
        if !execution.stopped {
            self.state.last_successful_move =
                (result == MoveResult::Succeeded).then_some(execution.move_id);
        }
        // Dancer (Showdown's `runMove` tail, after the move's and its user's `AfterMove` — a
        // lock's end and its fatigue, R-M8-78 — and the faints it caused): another Pokémon with
        // the ability dances along — slowest first (the stored speeds), a fainted one skips,
        // each using the same move at the original target when it is a foe of the dancer's and
        // the original user its ally, else at the original user (DESIGN.md §42.9). The original
        // target is Showdown's `activeTarget`: the last Pokémon the move's hit steps went through
        // — where a random draw (Petal Dance) or a redirection sent it, not what the action
        // named (R-M8-122). Only where the move the actor executed did something: one another
        // Pokémon took over (Snatch) or sent back failed for its user, and what that one used is
        // no dance of the action's (R-M10-69); a dance the action's move called counts by its
        // own result — Swords Dance at +6 that Assist called is not followed, a Feather Dance
        // Mirror Move called that landed is (issues.md I213: Showdown reads the caller's
        // `useMove`, `moveDidSomething`; the oracle is patched).
        if !execution.stopped
            && self.call.is_none()
            && self
                .dex
                .move_by_id(execution.move_id)
                .is_some_and(|move_def| move_def.flags.dance)
            && !matches!(result, MoveResult::Failed | MoveResult::Neither)
        {
            let active_target = execution.hits.last().map(|hit| match *hit {
                HitOutcome::Missed { target }
                | HitOutcome::Blocked { target, .. }
                | HitOutcome::Damaged { target, .. }
                | HitOutcome::Effect { target }
                | HitOutcome::Reflected { target }
                | HitOutcome::SubstituteDamaged { target, .. }
                | HitOutcome::NoEffect { target } => target,
            });
            self.dancers_dance(actor, execution.move_id, active_target);
        }
        // Gen 4 (pokeplatinum `BattleControllerPlayer_MoveEnd` → `BattleSystem_TriggerEffectOnSwitch`,
        // its second check after the after-move effects' one): an ability gained during the move
        // starts now, unless its kind of switch-in effect was announced this stint already.
        if self.rules.conditions.ability_change.start_new
            == crate::rules::StartNewAbility::Unannounced
        {
            BattleContext::new(self.state, self.rules, self.trace).announce_unannounced();
        }
        Ok(execution)
    }

    /// Dancer's dance-along (DESIGN.md §42.9): every other standing Pokémon with Dancer uses
    /// the move the actor just used, slowest first, each with the full `runMove` (BeforeMove
    /// included) but without PP. One in a semi-invulnerable charge (Fly, Dig …) or carried up
    /// by Sky Drop does not dance (`!isSemiInvulnerable()`, R-M9-30).
    fn dancers_dance(&mut self, actor: PokemonId, move_id: MoveId, original: Option<PokemonId>) {
        let mut dancers: Vec<(PokemonId, u32, u32)> = self
            .state
            .all_pokemon()
            .iter()
            .filter(|pokemon| pokemon.id() != actor && !pokemon.is_fainted())
            .filter(|pokemon| {
                self.state
                    .active_position(pokemon.id(), &self.rules.topology)
                    .is_some()
                    && crate::engine::ability_handler(self.state, self.rules, pokemon, |b| b.dancer)
                    && crate::engine::two_turn::hiding(pokemon).is_none()
            })
            .map(|pokemon| {
                (
                    pokemon.id(),
                    u32::from(pokemon.battle_stats().speed),
                    pokemon.ability_state.effect_order,
                )
            })
            .collect();
        if dancers.is_empty() {
            return;
        }
        // Lowest stored Speed first; ties to the Pokémon that has had the ability the shortest
        // time (Showdown sorts by `storedStats.spe`, then `abilityState.effectOrder` descending:
        // the later-started first, R-M8-182).
        dancers.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.2.cmp(&a.2)));
        for (dancer, _, _) in dancers {
            // Showdown's `faintMessages()` between the dances: one that fell skips its turn, and
            // a strong weather whose holder a recoil knocked out is gone (R-M11-234).
            BattleContext::new(self.state, self.rules, self.trace)
                .knocked_out_strong_weather_ends();
            if self
                .state
                .pokemon(dancer)
                .is_none_or(|pokemon| pokemon.is_fainted())
            {
                continue;
            }
            let target = Some(crate::engine::dancer_target(
                self.state, actor, dancer, original,
            ));
            self.trace
                .push(TraceEvent::DancerActivated { dancer, move_id });
            let call = crate::state::MoveCall {
                user: dancer,
                move_id,
                target: target.map_or(
                    crate::state::CallTarget::Random,
                    crate::state::CallTarget::Pokemon,
                ),
                source: crate::state::CallSource::Ability(crate::ids::AbilityId::DANCER),
                reflected_prankster: false,
            };
            let Some(move_def) = self.dex.move_by_id(move_id).cloned() else {
                continue;
            };
            let declared = target
                .and_then(|target| self.state.active_position(target, &self.rules.topology))
                .map(crate::rules::DeclaredTarget);
            // Showdown's `getTarget` draws a `randomNormal` dance's target (Petal Dance) among
            // the dancer's adjacent foes whatever location it is given (`getRandomTarget`,
            // DESIGN.md R-M8-78).
            let resolved = match self.rules.targeting.resolve(
                &self.rules.topology,
                self.state,
                dancer,
                move_def.target,
                declared,
            ) {
                Ok(targets) => Some(targets),
                Err(error) => self.fallback_target(dancer, &move_def, declared, error),
            };
            // Showdown's `noLock` (the "Dancer Petal Dance hack" in `runMove`): an external move
            // deletes the `lockedmove` the dance just set, unless the dancer already carried one
            // (its own rampage goes on). Deleted outright, with no `-end` line and no confusion.
            let had_rampage = self
                .state
                .pokemon(dancer)
                .is_some_and(|pokemon| pokemon.volatiles.contains(VolatileConditionKind::Rampage));
            let lent = self.lent_priority(false);
            let mut dance =
                MovePipeline::new(&mut *self.state, self.rules, self.dex, &mut *self.trace)
                    .called(CallFrame {
                        source: call.source,
                        action_move: None,
                    })
                    .with_before_move(true)
                    .with_lent_priority(lent)
                    .with_external();
            let danced = dance.execute_called_with(call, move_def, declared, resolved);
            // A dance asks of the queue as any run does (none can yet: no physical dance meets
            // a Shell Trap, R-M11-18).
            let effects = dance.take_effects();
            self.effects.absorb(effects);
            // The dance's `runMove` ends with its own `AfterMove` (one BeforeMove stopped returns
            // first): the `onAnyAfterMove` of the field — an Eject Pack its Feather Dance marked
            // is used at once, before the turn's next action (R-M11-80).
            if danced.is_ok_and(|execution| !execution.stopped) {
                self.any_after_move();
            }
            if !had_rampage && let Some(pokemon) = self.state.pokemon_mut(dancer) {
                pokemon.volatiles.remove(VolatileConditionKind::Rampage);
            }
        }
    }

    /// Showdown `useMoveInner`: a move used inside another takes the active move's priority
    /// (`activeMove.priority`: from Gen 6 the action's, which Psychic Terrain, Quick Guard and
    /// Dazzling read at the hit) and, unless it bounced back, its Prankster boost (DESIGN.md
    /// R-M8-81).
    pub(super) fn lent_priority(&self, bounced: bool) -> Option<(i8, bool)> {
        self.action_priority
            .map(|priority| (priority, self.prankster_boosted && !bounced))
    }
}

fn actor_has_charge(state: &crate::state::BattleState, actor: PokemonId) -> bool {
    state
        .pokemon(actor)
        .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Charge))
}
