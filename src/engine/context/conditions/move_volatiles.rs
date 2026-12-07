//! The volatiles moves set: flinch, Yawn, Nightmare, Heal Block, Embargo, Gastro Acid,
//! Attract, Taunt, Encore, Disable, Syrup Bomb, Throat Chop, the markers.

use crate::engine::context::ability_end::AbilityEndCause;
use crate::engine::context::battle_context::BattleContext;
use crate::engine::context::effect_source::EffectSource;
use crate::engine::context::error::ConditionApplyError;
use crate::engine::trace::TraceEvent;
use crate::ids::{MoveId, PokemonId};
use crate::state::{RandomRequestKind, TerrainKind, VolatileConditionKind};

/// Yawn's `duration`: the sleep comes at the end of the turn after the one it landed.
const YAWN_TURNS: u8 = 2;

/// Syrup Bomb's `duration`: the countdown ends on the fourth residual, after three drops.
const SYRUP_BOMB_TURNS: u8 = 4;

/// Throat Chop's `duration`: the rest of the turn it landed and the next one.
const THROAT_CHOP_TURNS: u8 = 2;

impl BattleContext<'_> {
    pub fn set_flinch(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        // A Dynamaxed Pokémon cannot flinch (`dynamax.onTryAddVolatile`, DESIGN.md §44.5).
        if self
            .state
            .pokemon(target)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Dynamax))
        {
            return Err(ConditionApplyError::Immune);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Flinch) {
            return Err(ConditionApplyError::Immune);
        }
        // Focus Punch's volatile (`onTryAddVolatile`: `null` for a flinch).
        if self
            .state
            .pokemon(target)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::FocusPunch))
        {
            return Err(ConditionApplyError::Immune);
        }
        let pokemon = self
            .state
            .pokemon_mut(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        pokemon.volatiles.set_flinch(source);
        let recharge_cleared = self.rules.conditions.flinch_clears_recharge
            && pokemon
                .volatiles
                .remove(VolatileConditionKind::MustRecharge);
        self.trace.push(TraceEvent::VolatileStarted {
            target,
            kind: VolatileConditionKind::Flinch,
        });
        if recharge_cleared {
            self.trace.push(TraceEvent::VolatileEnded {
                target,
                kind: VolatileConditionKind::MustRecharge,
                seen: true,
            });
        }
        Ok(())
    }

    /// Yawn (Showdown `addVolatile('yawn')`, `duration: 2`): refused when the target already
    /// yawns, by Electric Terrain for a grounded target not semi-invulnerable, and by Safeguard
    /// against someone else's move (`onTryAddVolatile`, the terrain's first, R-M11-304); the
    /// sleep comes when the residual counts it out.
    pub fn set_yawn(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let Some(pokemon) = self.state.pokemon(target).filter(|p| !p.is_fainted()) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if pokemon.volatiles.contains(VolatileConditionKind::Yawn) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Yawn) {
            return Err(ConditionApplyError::Immune);
        }
        let culprit =
            crate::engine::protections::Culprit::by_move(self.state, self.rules, source, target);
        if self.state.field.terrain.map(|t| t.kind) == Some(TerrainKind::Electric)
            && self.terrain_covers(target)
        {
            // `-activate|p|move: Electric Terrain` (R-M11-286).
            self.trace.push(TraceEvent::TerrainActivated {
                pokemon: target,
                terrain: TerrainKind::Electric,
            });
            return Err(ConditionApplyError::Immune);
        }
        // Yawn's own: Safeguard says so (`-activate|p|move: Safeguard`, R-M11-284).
        if crate::engine::protections::safeguard_refuses(self.state, target, culprit) {
            self.trace.push(TraceEvent::SideConditionActivated {
                pokemon: target,
                kind: crate::state::SideConditionKind::Safeguard,
            });
            return Err(ConditionApplyError::Immune);
        }
        let source_side = self.state.pokemon(source).map(|pokemon| pokemon.side);
        self.start_timed(target, VolatileConditionKind::Yawn, |v| {
            v.set_yawn(YAWN_TURNS, source_side)
        })
    }

    /// Nightmare (Showdown `onStart`): only on a sleeping target (or one with Comatose).
    pub fn set_nightmare(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        let asleep = self
            .state
            .pokemon(target)
            .is_some_and(|p| crate::engine::counts_as_asleep(self.state, self.rules, p));
        if !asleep {
            return Err(ConditionApplyError::InvalidTarget);
        }
        self.start_timed(target, VolatileConditionKind::Nightmare, |v| {
            v.set_nightmare()
        })
    }

    /// Heal Block (Showdown `addVolatile('healblock')`) for `turns` (its `durationCallback`,
    /// `effects::moves::heal_block_turns`); refused when the target already has one
    /// (`onRestart`: no renewal).
    pub fn set_heal_block(
        &mut self,
        target: PokemonId,
        turns: u8,
    ) -> Result<(), ConditionApplyError> {
        if self
            .state
            .pokemon(target)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::HealBlock))
        {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::HealBlock) {
            return Err(ConditionApplyError::Immune);
        }
        self.start_timed(target, VolatileConditionKind::HealBlock, |v| {
            v.set_heal_block(turns)
        })
    }

    /// Embargo (Showdown `addVolatile('embargo')`, `duration: 5`): the target's item has no
    /// effect while it lasts (`engine::held_item`); refused when already there. Its `onStart`
    /// sends `End` to the item, which no implemented item answers (a Choice item's lock stays,
    /// set aside while the item is).
    ///
    /// Gen 4 also fails it on a target whose Quick Claw or Custap Berry went off this turn and
    /// that has not moved yet (`ConditionRules::embargo_fails_after_priority_item`,
    /// `BattleState::priority_item_pending`, issues.md I52).
    pub fn set_embargo(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        if self.rules.conditions.embargo_fails_after_priority_item
            && self.state.priority_item_pending(target)
        {
            return Err(ConditionApplyError::Immune);
        }
        let turns = self.rules.conditions.embargo_turns;
        self.start_timed(target, VolatileConditionKind::Embargo, |v| {
            v.set_embargo(turns)
        })
    }

    /// Salt Cure, Tar Shot (Showdown `addVolatile`, no duration): refused when already there.
    /// Tar Shot's and Roost's `onStart` refuse a Terastallized Pokémon (`return false`): Tar
    /// Shot's Speed drop stands alone, Roost's user keeps its Flying type. Not for a volatile
    /// with guards of its own (`set_torment`, `set_gastro_acid`).
    pub fn set_marker_volatile(
        &mut self,
        target: PokemonId,
        kind: VolatileConditionKind,
    ) -> Result<(), ConditionApplyError> {
        debug_assert!(
            !matches!(
                kind,
                VolatileConditionKind::Torment | VolatileConditionKind::GastroAcid
            ),
            "{kind:?} starts through its own fn"
        );
        if matches!(
            kind,
            VolatileConditionKind::TarShot | VolatileConditionKind::Roost
        ) && self
            .state
            .pokemon(target)
            .is_some_and(|pokemon| pokemon.terastallized.is_some())
        {
            return Err(ConditionApplyError::Immune);
        }
        self.start_timed(target, kind, |v| v.set_marker(kind))
    }

    /// Gastro Acid (Showdown `addVolatile('gastroacid')`, no duration): refused when already
    /// there; its `onStart` announces it (`-endability`) and ends the ability (`End`, §41.2).
    /// From then on `engine::ignoring_ability` sets the ability aside.
    pub fn set_gastro_acid(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        // Its `onStart` refuses a holder of Ability Shield: Gastro Acid's own TryHit has blocked
        // it already, Core Enforcer's hit gets here.
        if self.state.pokemon(target).is_some_and(|pokemon| {
            crate::engine::has_item(
                self.state,
                self.rules,
                pokemon,
                crate::ids::ItemId::ABILITY_SHIELD,
            )
        }) {
            return Err(ConditionApplyError::Immune);
        }
        self.start_timed(target, VolatileConditionKind::GastroAcid, |v| {
            v.set_marker(VolatileConditionKind::GastroAcid)
        })?;
        self.end_ability(target, AbilityEndCause::Suppressed);
        Ok(())
    }

    /// Core Enforcer's `onHit` / `onAfterSubDamage`: a target that has already moved this turn —
    /// it neither just came in (`newlySwitched`: no turn boundary on the field since; a lead
    /// is past one by turn 1) nor still has to move (`queue.willMove`) — has its ability
    /// suppressed (`gastroacid`), unless it cannot be suppressed.
    pub fn core_enforcer(&mut self, target: PokemonId) {
        if crate::engine::core_enforcer_suppresses(self.state, self.rules, target) {
            let _ = self.set_gastro_acid(target);
        }
    }

    /// Flame Burst's `onHit` / `onAfterSubDamage`: each adjacent ally of the target still
    /// standing loses 1/16 of its max HP (`baseMaxhp / 16`, at least 1). The damage is the
    /// move's condition's, not the move's: Magic Guard stops it, Sturdy and Focus Sash do not
    /// hold, a Substitute does not take it.
    pub fn flame_burst(&mut self, user: PokemonId, target: PokemonId) {
        let Some(position) = self.state.active_position(target, &self.rules.topology) else {
            return;
        };
        let allies: Vec<PokemonId> = self
            .rules
            .topology
            .adjacent_allies(position)
            .into_iter()
            .filter_map(|position| {
                self.state
                    .pokemon_at_position(position, &self.rules.topology)
            })
            .filter(|ally| self.state.pokemon(*ally).is_some_and(|p| !p.is_fainted()))
            .collect();
        for ally in allies {
            let Some(max_hp) = self.base_max_hp(ally) else {
                continue;
            };
            self.apply_damage(crate::engine::DamageRequest {
                target: ally,
                amount: crate::engine::DamageAmount((max_hp / 16).max(1)),
                kind: crate::engine::DamageKind::Other,
                source: EffectSource::Move {
                    pokemon: user,
                    move_id: crate::ids::MoveId::FLAME_BURST,
                },
                flags: crate::engine::DamageFlags {
                    bypass_substitute: true,
                    ..crate::engine::DamageFlags::default()
                },
            });
        }
    }

    /// Syrup Bomb (Showdown `addVolatile('syrupbomb', source)`, `duration: 4`): refused when
    /// already there.
    pub fn set_syrup_bomb(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        self.start_timed(target, VolatileConditionKind::SyrupBomb, |v| {
            v.set_syrup_bomb(source, SYRUP_BOMB_TURNS)
        })
    }

    /// Throat Chop (Showdown `addVolatile('throatchop')`, `duration: 2`): refused when already
    /// there.
    pub fn set_throat_chop(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        self.start_timed(target, VolatileConditionKind::ThroatChop, |v| {
            v.set_throat_chop(THROAT_CHOP_TURNS)
        })
    }

    /// Attract, Cute Charm (Showdown `addVolatile('attract', source)`): the target becomes
    /// infatuated with `source`. Refused when it already is, and by the condition's `onStart`
    /// unless the two are one male and one female.
    pub fn set_attract(
        &mut self,
        target: PokemonId,
        source: PokemonId,
    ) -> Result<(), ConditionApplyError> {
        let (Some(pokemon), Some(by)) = (
            self.state.pokemon(target).filter(|p| !p.is_fainted()),
            self.state.pokemon(source),
        ) else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if pokemon.volatiles.contains(VolatileConditionKind::Attract) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Attract) {
            return Err(ConditionApplyError::Immune);
        }
        if !pokemon.gender.opposite(by.gender) {
            return Err(ConditionApplyError::Immune);
        }
        // Destiny Knot (`onAttract`, last in the `Attract` event, before the holder's own
        // infatuation starts): whoever caused it is infatuated with the holder in turn.
        if crate::engine::item_handler(self.state, self.rules, target, |b| {
            b.reciprocates_infatuation
        }) && self.state.pokemon(source).is_some_and(|p| {
            !p.volatiles.contains(VolatileConditionKind::Attract) && source != target
        }) {
            let _ = self.set_attract(source, target);
        }
        self.start_timed(target, VolatileConditionKind::Attract, |v| {
            v.set_attract(source)
        })
    }

    /// Taunt (Showdown `onStart`): 3 turns, one more when the target has been on the field
    /// for a turn and already moved this turn.
    pub fn set_taunt(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        let pokemon = self
            .state
            .pokemon(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        // Already on: `addVolatile` fails before its `durationCallback` rolls anything.
        if pokemon.volatiles.contains(VolatileConditionKind::Taunt) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Taunt) {
            return Err(ConditionApplyError::Immune);
        }
        let turns = self.timed_turns(self.rules.conditions.taunt, target);
        self.start_timed(target, VolatileConditionKind::Taunt, |v| v.set_taunt(turns))
    }

    /// Encore (Showdown `addVolatile('encore')`): locks the target into its last move for 3
    /// turns (one more when it already moved this turn). An encored target refuses it at once;
    /// otherwise the duration is drawn first (`durationCallback`, Gen 2-4) and `onStart` then
    /// refuses a target with no last move, with that move out of PP, or whose last move cannot
    /// be encored (`last_move_fails_encore`: its `failencore` flag, which the caller reads).
    pub fn set_encore(
        &mut self,
        target: PokemonId,
        last_move_fails_encore: bool,
    ) -> Result<(), ConditionApplyError> {
        let pokemon = self
            .state
            .pokemon(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if pokemon.volatiles.contains(VolatileConditionKind::Encore) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Encore) {
            return Err(ConditionApplyError::Immune);
        }
        let turns = self.timed_turns(self.rules.conditions.encore, target);
        let pokemon = self
            .state
            .pokemon(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        // `encore`'s onStart: a Dynamaxed target is not encored (DESIGN.md §44.5).
        if pokemon.volatiles.contains(VolatileConditionKind::Dynamax) {
            return Err(ConditionApplyError::Immune);
        }
        // A Max Move reads as the move it was made from (`move.isMax && move.baseMove`).
        let Some(last) = pokemon.last_move_encore_resolved() else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        if last_move_fails_encore || pokemon.move_slot_of(last).is_none_or(|slot| slot.pp == 0) {
            return Err(ConditionApplyError::InvalidTarget);
        }
        self.start_timed(target, VolatileConditionKind::Encore, |v| {
            v.set_encore(last, turns)
        })
    }

    /// Disable (Showdown `onStart`): the target's last move is unusable for 5 turns (one
    /// fewer when the target still moves this turn); fails without a last move or with that
    /// move out of PP.
    pub fn set_disable(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        self.disable(target, false)
    }

    /// Cursed Body's Disable on the Pokémon whose move just hit the holder: Disable's `onStart`
    /// counts the Pokémon moving a move of its own now (`pokemon === this.activePokemon &&
    /// !this.activeMove.isExternal`: not a dance Dancer copied) as one that still acts this turn,
    /// so a Gen 5+ duration is one short — once, an instructed target that still moves this turn
    /// included (DESIGN.md R-M8-93).
    pub fn set_disable_on_mover(
        &mut self,
        target: PokemonId,
        own_move: bool,
    ) -> Result<(), ConditionApplyError> {
        self.disable(target, own_move)
    }

    fn disable(&mut self, target: PokemonId, moving: bool) -> Result<(), ConditionApplyError> {
        let pokemon = self
            .state
            .pokemon(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        if pokemon.is_fainted() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if self.rules.conditions.disable_gen1 {
            return self.set_disable_gen1(target);
        }
        let Some(last) = pokemon.last_move else {
            return Err(ConditionApplyError::InvalidTarget);
        };
        // Struggle, a Z-Move or a Max Move fails it, held or not (Disable's `onTryHit`: a Max
        // Move a Pokémon knows outright in a custom game, R-M8-123); then the last move's slot
        // out of PP; no slot holding it at all fails it in Gen 2-4
        // (`ConditionRules::disable_needs_the_move_held`) — a Gen 5+ Sketch that became the move
        // it copied still gets sealed (R-M8-115, R-M8-117).
        let unsealable = last == MoveId::STRUGGLE
            // `lastMove.isZOrMaxPowered`: a status move used as a Z-Move (R-M9-36).
            || pokemon.last_move_z
            || self
                .dex
                .and_then(|dex| dex.move_by_id(last))
                .is_some_and(|m| m.z_crystal.is_some() || m.is_max);
        let refused = unsealable
            || match pokemon.move_slot_of(last) {
                Some(slot) => slot.pp == 0,
                None => {
                    self.rules.conditions.disable_needs_the_move_held
                        || self.dex.is_none_or(|dex| dex.move_by_id(last).is_none())
                }
            };
        if refused {
            return Err(ConditionApplyError::InvalidTarget);
        }
        // Already on: `addVolatile` fails before its `durationCallback` rolls anything.
        if pokemon.volatiles.contains(VolatileConditionKind::Disable) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        if self.ability_blocks_volatile(target, VolatileConditionKind::Disable) {
            return Err(ConditionApplyError::Immune);
        }
        let rule = self.rules.conditions.disable;
        let mut turns = self.timed_turns(rule, target);
        // `willMove || (moving its own move)`: one turn off, which `timed_turns` already took
        // for a target that still moves (an instructed one does).
        if moving
            && rule.adjust == crate::rules::DurationAdjust::MinusIfWillMove
            && !self.state.will_move(target)
        {
            turns = turns.saturating_sub(1).max(1);
        }
        self.start_timed(target, VolatileConditionKind::Disable, |v| {
            v.set_disable(last, turns)
        })
    }

    /// Gen 1 Disable (Showdown gen1 `disable`): `onTryHit` wants a move with PP; the
    /// condition's `onStart` picks one of those moves (`DisableSlot`, drawn only when there is a
    /// choice) and a `time` of 1-8 (`Duration`) counted down at the holder's BeforeMove.
    fn set_disable_gen1(&mut self, target: PokemonId) -> Result<(), ConditionApplyError> {
        let pokemon = self
            .state
            .pokemon(target)
            .ok_or(ConditionApplyError::InvalidTarget)?;
        let candidates: Vec<(usize, MoveId)> = pokemon
            .move_slots()
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.pp > 0)
            .map(|(index, slot)| (index, slot.move_id))
            .collect();
        if candidates.is_empty() {
            return Err(ConditionApplyError::InvalidTarget);
        }
        if pokemon.volatiles.contains(VolatileConditionKind::Disable) {
            return Err(ConditionApplyError::AlreadyActive);
        }
        let index = if candidates.len() > 1 {
            usize::from(self.state.rng.range_inclusive_for(
                RandomRequestKind::DisableSlot,
                0,
                (candidates.len() - 1) as u16,
            ))
        } else {
            0
        };
        let time = self
            .state
            .rng
            .range_inclusive_for(RandomRequestKind::Duration, 1, 8) as u8;
        let (slot, move_id) = candidates[index];
        self.start_timed(target, VolatileConditionKind::Disable, |v| {
            v.set_disable_in(move_id, time, u8::try_from(slot).ok())
        })
    }

    /// A timed volatile's duration: fixed or a `Duration` decision, then the `onStart`
    /// adjustment (DESIGN.md §31.1).
    fn timed_turns(&mut self, rule: crate::rules::TimedVolatileRules, target: PokemonId) -> u8 {
        let base = match rule.duration {
            crate::rules::TimedDuration::Fixed(turns) => i16::from(turns),
            crate::rules::TimedDuration::Rolled { min, max } => self.state.rng.range_inclusive_for(
                RandomRequestKind::Duration,
                u16::from(min),
                u16::from(max),
            ) as i16,
        };
        let adjusted = base + crate::engine::duration_adjustment(self.state, rule.adjust, target);
        adjusted.clamp(1, i16::from(u8::MAX)) as u8
    }
}
