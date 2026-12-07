//! TryHit: the protections and guards, the reflections (Magic Coat, Magic Bounce), Feint's
//! break, and the priority the guards read.

use crate::dex::{MoveCategory, ResolvedMove};
use crate::engine::context::{BattleContext, EffectSource};
use crate::engine::damage::HitBlockReason;
use crate::engine::move_pipeline::outcome::HitOutcome;
use crate::engine::move_pipeline::pipeline::MovePipeline;
use crate::engine::trace::TraceEvent;
use crate::ids::{PokemonId, SideId};
use crate::state::{SideConditionKind, VolatileConditionKind};

use super::effectiveness;

impl MovePipeline<'_> {
    /// TryHit: Protect and its kin, Magic Coat and Magic Bounce, the target's ability and item,
    /// powder immunity.
    pub(super) fn try_hit_step(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Result<(), HitOutcome> {
        // The `TryHit` handlers by priority: the guards first (3-4), then Magic Coat (2) and
        // Magic Bounce (1), which take the move over and use it again with the reflector as its
        // user (DESIGN.md §42.8) — a Magic Bounce holder's Protect stops the move before its
        // ability sees it (R-M8-90) — then the rest.
        let reason = match self.guard_block(actor, target, move_def) {
            Some(reason) => reason,
            None => {
                if self.reflect_move(actor, target, move_def) {
                    return Err(HitOutcome::Reflected { target });
                }
                let Some(reason) = self.try_hit_block(actor, target, move_def) else {
                    return Ok(());
                };
                reason
            }
        };
        // A protection that stops a contact move costs the attacker something (King's Shield,
        // Spiky Shield …), after its `-activate`.
        if reason == HitBlockReason::Protect
            && crate::engine::move_makes_contact(self.state, self.rules, actor, move_def)
        {
            let outcome = self.block(actor, target, move_def.id, reason);
            if let Some(kind) = self
                .state
                .pokemon(target)
                .and_then(|pokemon| pokemon.volatiles.protect_kind())
            {
                let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
                crate::effects::moves::punish_contact(&mut ctx, kind, actor, target);
            }
            return Err(outcome);
        }
        // An absorbing ability's refusal has a side effect (Lightning Rod's +1 SpA); one that
        // took says only that, one that did not is `-immune` (R-M11-293).
        let mut shown = true;
        if let HitBlockReason::Ability(ability) = reason
            && let Some(absorb) =
                crate::engine::ability_behavior(self.rules, ability).absorb_reaction
        {
            let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
            shown = !absorb(&mut ctx, target);
        }
        Err(self.block_shown(actor, target, move_def.id, reason, shown))
    }

    /// Magic Coat and Magic Bounce (`onTryHit`, priorities 2 and 1): a reflectable move aimed at
    /// a Pokémon wearing the coat — or holding the ability — is used again against its user.
    /// Only the target's own: a partner reflects a move aimed at its side alone
    /// (`reflect_side_move`, DESIGN.md R-M8-77). From Gen 5 a hiding target sends nothing back
    /// (`CallRules::hiding_holder_stops_reflection`). True when the move was taken over (the
    /// caller's hit loop ends and the called move runs, §42.8).
    fn reflect_move(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> bool {
        if actor == target || !self.reflectable(move_def) {
            return false;
        }
        if self.rules.conditions.calls.hiding_holder_stops_reflection
            && self
                .state
                .pokemon(target)
                .is_some_and(|holder| crate::engine::two_turn::hiding(holder).is_some())
        {
            return false;
        }
        let Some(coat) = self.reflection_of(target) else {
            return false;
        };
        self.reflect(actor, target, coat, true, move_def);
        true
    }

    /// Magic Coat's and Magic Bounce's `onAllyTryHitSide`: a reflectable move aimed at the foes'
    /// side is used again against its user by the first of that side's Pokémon, fastest first,
    /// wearing the coat or holding the ability. From Gen 6 a hiding Pokémon in the side's first
    /// position — the event's target — stops it (`CallRules::hiding_first_stops_side_reflection`).
    /// The reflector, when the move was taken over.
    pub(in crate::engine::move_pipeline) fn reflect_side_move(
        &mut self,
        actor: PokemonId,
        side: SideId,
        move_def: &ResolvedMove,
    ) -> Option<PokemonId> {
        if !self.reflectable(move_def) || self.state.pokemon(actor)?.side == side {
            return None;
        }
        if self
            .rules
            .conditions
            .calls
            .hiding_first_stops_side_reflection
            && self
                .rules
                .topology
                .position(side, 0)
                .and_then(|first| self.state.pokemon_at_position(first, &self.rules.topology))
                .and_then(|first| self.state.pokemon(first))
                .is_some_and(|first| crate::engine::two_turn::hiding(first).is_some())
        {
            return None;
        }
        let mut holders: Vec<(PokemonId, bool, u32)> = self
            .state
            .all_pokemon()
            .iter()
            .filter(|pokemon| {
                pokemon.side == side
                    && !pokemon.is_fainted()
                    && self
                        .state
                        .active_position(pokemon.id(), &self.rules.topology)
                        .is_some()
            })
            .filter_map(|pokemon| {
                let coat = self.reflection_of(pokemon.id())?;
                Some((
                    pokemon.id(),
                    coat,
                    crate::engine::stats::handler_speed(self.state, pokemon.id()),
                ))
            })
            .collect();
        holders.sort_by_key(|(_, _, speed)| std::cmp::Reverse(*speed));
        let (reflector, coat, _) = holders.first().copied()?;
        self.reflect(actor, reflector, coat, false, move_def);
        Some(reflector)
    }

    /// A move a reflection may take: `reflectable`, and not out of a reflection already
    /// (`move.hasBounced`).
    fn reflectable(&self, move_def: &ResolvedMove) -> bool {
        move_def.flags.reflectable && !self.bounced
    }

    /// How `pokemon` reflects: `Some(true)` wearing Magic Coat, `Some(false)` holding Magic
    /// Bounce (a breakable ability: `ability_handlers` leaves a suppressed or ignored one out).
    fn reflection_of(&self, pokemon: PokemonId) -> Option<bool> {
        let holder = self.state.pokemon(pokemon)?;
        if holder.volatiles.contains(VolatileConditionKind::MagicCoat) {
            Some(true)
        } else {
            crate::engine::ability_handler(self.state, self.rules, holder, |b| b.magic_bounce)
                .then_some(false)
        }
    }

    /// `reflector` takes `actor`'s move over and uses it back at `actor`. A coat reflecting a
    /// move aimed at its holder (`onTryHit`, not `onAllyTryHitSide`) hands its own Prankster
    /// boost on (DESIGN.md R-M8-88).
    fn reflect(
        &mut self,
        actor: PokemonId,
        reflector: PokemonId,
        coat: bool,
        at_holder: bool,
        move_def: &ResolvedMove,
    ) {
        let coat_boost = coat
            && at_holder
            && self
                .state
                .pokemon(reflector)
                .is_some_and(|holder| holder.volatiles.magic_coat_prankster());
        let ability = crate::engine::raw_ability(
            self.state.pokemon(reflector).expect("the reflector stands"),
        );
        // Gen 3-4 (the gen4 mod's `onTryHit`): reflecting ends the coat at once; Gen 5+ leave it
        // until the end of the turn. It ends unannounced (`removeVolatile`, no `-end`): the
        // observers still see the coat on until the turn is over (R-M11-27).
        if coat && self.rules.conditions.calls.magic_coat_ends_on_reflection {
            BattleContext::new(self.state, self.rules, self.trace)
                .end_volatile_unseen(reflector, VolatileConditionKind::MagicCoat);
        }
        if coat {
            crate::engine::context::takes_over_under_pressure(
                self.state,
                self.rules,
                self.trace,
                reflector,
                actor,
                crate::ids::MoveId::MAGIC_COAT,
            );
        }
        self.trace.push(TraceEvent::MoveReflected {
            reflector,
            by: if coat {
                EffectSource::Move {
                    pokemon: reflector,
                    move_id: move_def.id,
                }
            } else {
                EffectSource::Ability {
                    pokemon: reflector,
                    ability,
                }
            },
        });
        let source = if coat {
            crate::state::CallSource::Move(crate::ids::MoveId::MAGIC_COAT)
        } else {
            crate::state::CallSource::Ability(crate::ids::AbilityId::MAGIC_BOUNCE)
        };
        BattleContext::new(self.state, self.rules, self.trace).call_move(
            reflector,
            move_def.id,
            crate::state::CallTarget::Pokemon(actor),
            source,
        );
        if let Some(call) = &mut self.state.pending_call {
            call.reflected_prankster = coat_boost;
        }
    }

    /// Showdown `hitStepBreakProtect`: the target's protection (any `ProtectKind` but Max Guard,
    /// which is not on its list — Feint only goes through it, R-M8-159) and its side's
    /// Crafty Shield / Mat Block / Quick Guard / Wide Guard — a guard on the user's own side only
    /// from Gen 6 — end; from Gen 6
    /// so does the target's stall counter, when something broke.
    pub(super) fn break_protection(
        &mut self,
        actor: PokemonId,
        target: PokemonId,
        move_id: crate::ids::MoveId,
    ) {
        let gen6 = self.rules.conditions.broken_protection_gen6;
        let max_guard = self
            .state
            .pokemon(target)
            .and_then(|pokemon| pokemon.volatiles.protect_kind())
            == Some(crate::state::ProtectKind::MaxGuard);
        let mut ctx = BattleContext::new(self.state, self.rules, self.trace);
        let mut broke = !max_guard && ctx.end_volatile(target, VolatileConditionKind::Protect);
        let target_side = ctx.side_of(target);
        if let Some(side) = target_side
            && (gen6 || ctx.side_of(actor) != target_side)
        {
            for kind in [
                SideConditionKind::CraftyShield,
                SideConditionKind::MatBlock,
                SideConditionKind::QuickGuard,
                SideConditionKind::WideGuard,
            ] {
                broke |= ctx.remove_side_condition(side, kind);
            }
        }
        // Once for the target, whatever came down (`ProtectionLifted`).
        if broke {
            self.trace
                .push(TraceEvent::ProtectionLifted { target, move_id });
        }
        if broke && gen6 {
            BattleContext::new(self.state, self.rules, self.trace)
                .end_volatile(target, VolatileConditionKind::Stall);
        }
    }

    /// The move's priority as its effects see it (Showdown `move.priority`): Gen 6+ the one the
    /// action was ordered with (Prankster, Gale Wings, Triage), before that the move's own.
    pub(in crate::engine::move_pipeline) fn move_priority(&self, move_def: &ResolvedMove) -> i8 {
        if self.rules.action_order.boosted_priority_at_hit {
            self.action_priority.unwrap_or(move_def.priority)
        } else {
            move_def.priority
        }
    }

    /// A move on its user meets its own side's Quick Guard: Showdown runs `TryHit` on the user
    /// too, where of the guards only Quick Guard asks for no other target (Mat Block and Crafty
    /// Shield skip `move.target === 'self'`, Wide Guard wants a spread move). Bide (+1, stopped
    /// by Protect) does not start under its partner's Quick Guard (R-M8-119).
    pub(in crate::engine::move_pipeline) fn own_quick_guard(
        &mut self,
        actor: PokemonId,
        move_def: &ResolvedMove,
    ) -> Option<HitOutcome> {
        let side = self.state.pokemon(actor)?.side;
        (move_def.flags.protectable
            && self.move_priority(move_def) > 0
            && self
                .state
                .side(side)
                .conditions
                .contains(SideConditionKind::QuickGuard))
        .then(|| self.block(actor, actor, move_def.id, HitBlockReason::QuickGuard))
    }

    /// The guards' `TryHit` (`onTryHitPriority` 3-4, ahead of Magic Coat's and Magic Bounce's), in
    /// Showdown's handler order (`comparePriority`): priority 4 first — Wide Guard and Quick Guard
    /// (side conditions, `subOrder` 4), then Psychic Terrain (a field condition, 5) — then
    /// priority 3 — Protect and its variants (the target's volatile, sorted by its Speed ahead of
    /// the speedless side conditions), then Crafty Shield and Mat Block.
    fn guard_block(
        &self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Option<HitBlockReason> {
        // Wide Guard / Quick Guard on the target's side (Showdown `onTryHit` priority 4): spread
        // moves / moves with positive priority, only those Protect would stop.
        if move_def.flags.protectable
            && let Some(side) = self.state.pokemon(target).map(|p| p.side)
        {
            let conditions = &self.state.side(side).conditions;
            let spread = move_def.is_spread
                && (move_def.category != MoveCategory::Status
                    || self.rules.conditions.wide_guard_blocks_status);
            if spread && conditions.contains(SideConditionKind::WideGuard) {
                return Some(HitBlockReason::WideGuard);
            }
            if self.move_priority(move_def) > 0
                && conditions.contains(SideConditionKind::QuickGuard)
            {
                return Some(HitBlockReason::QuickGuard);
            }
        }
        // Psychic Terrain (`onTryHit`, priority 4): a move with raised priority does not reach a
        // grounded foe that is not semi-invulnerable (Gen 6+ priority: the one the action was
        // ordered with).
        if self.state.field.terrain.map(|t| t.kind) == Some(crate::state::TerrainKind::Psychic)
            && let (Some(user), Some(defender)) =
                (self.state.pokemon(actor), self.state.pokemon(target))
            && user.side != defender.side
            && crate::engine::environment::grounded(self.state, self.rules, defender)
            && crate::engine::two_turn::hiding(defender).is_none()
            && self.move_priority(move_def) > 0
        {
            return Some(HitBlockReason::PsychicTerrain);
        }
        // Protect and its variants (`ProtectKind`): King's Shield, Obstruct, Silk Trap and Burning
        // Bulwark let status moves through.
        if let Some(kind) = self
            .state
            .pokemon(target)
            .and_then(|pokemon| pokemon.volatiles.protect_kind())
        {
            // Max Guard (DESIGN.md §44.5): every move but its own list — Z-Moves and Max Moves
            // included, whatever their flags.
            if kind == crate::state::ProtectKind::MaxGuard {
                if !effectiveness::max_guard_bypasses(move_def.id) {
                    return Some(HitBlockReason::Protect);
                }
            } else if move_def.flags.protectable
                && (kind.blocks_status() || move_def.category != MoveCategory::Status)
            {
                return Some(HitBlockReason::Protect);
            }
        }

        // Crafty Shield / Mat Block on the target's side (`onTryHit` priority 3; the moves aimed
        // at the user itself or the whole field never come here): a status move / a damaging
        // move Protect would stop (`checkMoveBypassesProtect(…, blockStatus = false)`). Not a
        // move on the user's whole party (Howl, Jungle Healing, Life Dew: Bulbapedia, issues.md
        // I186), which Showdown's handler stops on every member.
        if let Some(side) = self.state.pokemon(target).map(|p| p.side) {
            let conditions = &self.state.side(side).conditions;
            if move_def.category == MoveCategory::Status
                && move_def.target != crate::rules::TargetPattern::UserAndAllies
                && conditions.contains(SideConditionKind::CraftyShield)
            {
                return Some(HitBlockReason::CraftyShield);
            }
            if move_def.flags.protectable
                && move_def.category != MoveCategory::Status
                && conditions.contains(SideConditionKind::MatBlock)
            {
                return Some(HitBlockReason::MatBlock);
            }
        }
        None
    }

    /// The `TryHit` handlers after Magic Bounce's: the target's ability and item. (The move's own
    /// runs in `spreadMoveHit`, after the accuracy check.)
    fn try_hit_block(
        &self,
        actor: PokemonId,
        target: PokemonId,
        move_def: &ResolvedMove,
    ) -> Option<HitBlockReason> {
        // Sturdy (Showdown `onTryHit`): one-hit KO moves do not affect the holder.
        if move_def.ohko.is_some()
            && let Some(ability) = self.state.pokemon(target).and_then(|p| {
                crate::engine::ability_running_with(self.state, self.rules, p, |b| b.ohko_immune)
            })
        {
            return Some(HitBlockReason::Ability(ability));
        }

        // Overcoat and Safety Goggles (`onTryHit`): no accuracy check follows. Overcoat
        // (`onTryHitPriority` 1) comes before the holder's other handlers; Safety Goggles, an item
        // at the default priority, after every ability's (a Sap Sipper holder takes a Stun Spore
        // in first, R-M11-204). The Grass type's powder immunity is the TryImmunity step's, after
        // the abilities (`powder_immunity_step`).
        let powder = if move_def.flags.powder && target != actor {
            crate::engine::powder_holds(self.state, self.rules, target)
        } else {
            None
        };
        match powder {
            Some(EffectSource::Ability { ability, .. }) => Some(HitBlockReason::Ability(ability)),
            Some(EffectSource::Item { item, .. }) => Some(
                crate::engine::ability_try_hit(self.state, self.rules, actor, target, move_def)
                    .unwrap_or(HitBlockReason::Item(item)),
            ),
            Some(_) => Some(HitBlockReason::Powder),
            None => crate::engine::holders_try_hit(self.state, self.rules, actor, target, move_def),
        }
    }
}
