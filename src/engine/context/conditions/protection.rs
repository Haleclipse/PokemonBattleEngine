//! Protect and its kin as they start (`set_protect`, the side guards) and the stall counter
//! they share (`stall_move`): its roll, its growth, its end.

use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::state::{RandomRequestKind, SideConditionKind, VolatileConditionKind};

/// What a stalling move sets (`BattleContext::stall_move`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallEffect {
    Protect(crate::state::ProtectKind),
    Endure,
}

impl BattleContext<'_> {
    pub fn set_protect(
        &mut self,
        target: PokemonId,
        source: PokemonId,
        kind: crate::state::ProtectKind,
    ) -> Result<(), ConditionApplyError> {
        let turn = self.state.turn;
        let pokemon = self
            .state
            .pokemon_mut(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        pokemon.volatiles.set_protect(source, turn, kind);
        self.trace.push(TraceEvent::VolatileStarted {
            target,
            kind: VolatileConditionKind::Protect,
        });
        Ok(())
    }

    /// Showdown `queue.willAct()`: somebody still acts this turn.
    pub fn anyone_will_act(&self) -> bool {
        !self.state.pending_movers.is_empty()
    }

    /// Wide Guard / Quick Guard's `onTry` (`effects::moves::CustomPrimary::tries`): nobody else
    /// still acts this turn (`willAct`), or — Gen 5 (`ConditionRules::guards_roll_stall`, the
    /// gen5 mod's `StallMove`) — the Protect counter's roll fails it.
    pub fn guard_try(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        if !self.anyone_will_act()
            || (self.rules.conditions.guards_roll_stall && !self.stall_roll(user))
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        Ok(())
    }

    /// Wide Guard / Quick Guard, past their `onTry` (`guard_try`): the side is guarded for the
    /// turn (unless it already is) and the user's Protect counter advances
    /// (`addVolatile('stall')`) without a roll.
    pub fn set_guard(
        &mut self,
        side: SideId,
        kind: SideConditionKind,
        user: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        if self.state.side_mut(side).conditions.set_guard(kind, user) {
            self.side_condition_started(side, kind);
        }
        // Showdown `onHitSide` adds the stall volatile whether or not the guard was already up
        // (a partner's second Wide Guard still advances its own counter) — and its `true` is
        // what the move did: `runMoveEffects` combines the side condition's `false` with it,
        // so a guard already up is no failure (no `-fail`; Stomping Tantrum and Temper Flare
        // after it are not boosted, R-M8-146).
        self.advance_stall(user);
        Ok(())
    }

    /// Crafty Shield / Mat Block, past their `onTry` (`willAct`): the side guarded for the
    /// turn; fails when it already is.
    pub fn set_single_turn_guard(
        &mut self,
        side: SideId,
        kind: SideConditionKind,
        user: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        if !self.state.side_mut(side).conditions.set_guard(kind, user) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        self.side_condition_started(side, kind);
        Ok(())
    }

    /// Whether this is `pokemon`'s first move action since it came in (Showdown
    /// `activeMoveActions`, counted as the move starts).
    pub fn first_move_action(&self, pokemon: PokemonId) -> bool {
        self.state
            .pokemon(pokemon)
            .is_some_and(|p| p.active_move_actions <= 1)
    }

    /// Showdown `addVolatile('stall')` after a successful Protect / guard: a fresh counter or
    /// the next one, its duration reset.
    fn advance_stall(&mut self, user: PokemonId) {
        let stall = self.rules.conditions.protect_stall;
        let turns = self.rules.conditions.two_turn_move_turns;
        let fresh = self
            .state
            .pokemon(user)
            .is_some_and(|p| p.volatiles.stall_counter().is_none());
        if let Some(pokemon) = self.state.pokemon_mut(user) {
            pokemon
                .volatiles
                .bump_stall(stall.start(), |counter| stall.next(counter), turns);
        }
        if fresh {
            self.trace.push(TraceEvent::VolatileStarted {
                target: user,
                kind: VolatileConditionKind::Stall,
            });
        }
    }

    /// A stalling move (Showdown `stallingMove`): Protect and its variants, Endure, past their
    /// `onPrepareHit` (`stall_try`: somebody still to act, the counter's roll): it sets its
    /// volatile and advances the counter.
    pub fn stall_move(
        &mut self,
        user: PokemonId,
        effect: StallEffect,
    ) -> Result<(), ConditionApplyError> {
        // Gen 2: the user's own Substitute fails the stalling move (its `onTryPrimaryHit`),
        // after the roll and before the counter moves.
        if self.rules.conditions.substitute_gen2_quirks
            && self
                .state
                .pokemon(user)
                .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Substitute))
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        match effect {
            StallEffect::Protect(kind) => self.set_protect(user, user, kind)?,
            StallEffect::Endure => {
                let turn = self.state.turn;
                self.state
                    .pokemon_mut(user)
                    .ok_or(ConditionApplyError::InvalidTarget)?
                    .volatiles
                    .set_endure(turn);
                self.trace.push(TraceEvent::VolatileStarted {
                    target: user,
                    kind: VolatileConditionKind::Endure,
                });
            }
        }
        self.advance_stall(user);
        Ok(())
    }

    /// A stalling move's `onPrepareHit` (`effects::moves::CustomPrimary::tries`, before
    /// Protean's): somebody else still acts this turn (`willAct`) and the counter's roll
    /// (`StallMove`) succeeds.
    pub fn stall_try(&mut self, user: PokemonId) -> Result<(), ConditionApplyError> {
        if !self.anyone_will_act() || !self.stall_roll(user) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        Ok(())
    }

    /// Showdown `StallMove` (`stall` `onStallMove`): with a counter from a recent Protect or
    /// guard, 1 / counter to succeed; a failure ends the counter where the generation says.
    fn stall_roll(&mut self, user: PokemonId) -> bool {
        let stall = self.rules.conditions.protect_stall;
        let Some(counter) = self
            .state
            .pokemon(user)
            .and_then(|p| p.volatiles.stall_counter())
        else {
            return true;
        };
        let (numerator, denominator) = stall.chance(counter);
        let success = self.state.rng.roll_ratio_for(
            RandomRequestKind::ProtectSuccess,
            numerator,
            denominator,
        );
        self.trace.push(TraceEvent::ProtectChecked {
            actor: user,
            counter,
            success,
        });
        if !success
            && stall.failure_ends_stall()
            && let Some(pokemon) = self.state.pokemon_mut(user)
            && pokemon.volatiles.remove(VolatileConditionKind::Stall)
        {
            self.trace.push(TraceEvent::VolatileEnded {
                target: user,
                kind: VolatileConditionKind::Stall,
                seen: true,
            });
        }
        success
    }

    /// Showdown `removeVolatile('Protect')`: the `protect` volatile (Protect, Detect), not King's
    /// Shield's or the other protections'.
    pub fn end_plain_protect(&mut self, target: PokemonId) -> bool {
        let plain = self.state.pokemon(target).is_some_and(|pokemon| {
            pokemon.volatiles.protect_kind() == Some(crate::state::ProtectKind::Protect)
        });
        plain && self.end_volatile(target, VolatileConditionKind::Protect)
    }
}
