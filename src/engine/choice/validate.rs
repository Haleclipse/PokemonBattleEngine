//! A side's choice checked against the battle (`validate_side_choice`): each action, its
//! move, its target, its mechanic.

use crate::dex::{MoveCategory, PrimaryEffect, ResolvedDex, ResolvedMove};
use crate::ids::{MoveId, MoveSlot, PokemonId, SideId};
use crate::rules::{DeclaredTarget, ResolvedRules, TargetError};
use crate::state::{BattleState, MechanicUsage, PokemonState, VolatileConditionKind};

use super::error::ChoiceError;
use super::legal::LegalActions;
use super::options::Trapped;
use super::side_choice::{ActionChoice, MechanicChoice, SideChoice};
use super::{disabled, trapping};

pub fn validate_side_choice(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    expected_side: SideId,
    choice: &SideChoice,
) -> Result<(), ChoiceError> {
    validate_side_choice_known(state, rules, dex, expected_side, choice, None)
}

/// `validate_side_choice`, the request's legal actions known (`BattleEngine::legal_actions`,
/// DESIGN.md §48.5): an action they list is taken as listed, and only one they do not list — or
/// one they cannot answer for (a gimmick, a switch while maybe trapped) — is checked in full, for
/// its error. They are made of the very checks it would run.
pub(crate) fn validate_side_choice_known(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    expected_side: SideId,
    choice: &SideChoice,
    known: Option<&LegalActions>,
) -> Result<(), ChoiceError> {
    let listed = |actor: PokemonId, action: &ActionChoice| -> bool {
        let Some(actions) = known.and_then(|known| known.actors().find(|a| a.actor == actor))
        else {
            return false;
        };
        let listed = match action {
            ActionChoice::Move {
                slot,
                target,
                mechanic: None,
            } => {
                let bit = match target {
                    None => 1u8,
                    Some(DeclaredTarget(position)) => {
                        1u8.checked_shl(1 + position.index() as u32).unwrap_or(0)
                    }
                };
                actions.move_targets[slot.index()] & bit != 0
            }
            ActionChoice::Switch { pokemon } => {
                actions.trapped != Trapped::Maybe
                    && pokemon.0 < 64
                    && actions.switches & (1 << pokemon.0) != 0
            }
            _ => false,
        };
        debug_assert!(
            !listed
                || match action {
                    ActionChoice::Move {
                        slot,
                        target,
                        mechanic,
                    } => validate_move_action(
                        state,
                        rules,
                        dex,
                        choice.side,
                        actor,
                        *slot,
                        *target,
                        *mechanic,
                    )
                    .is_ok(),
                    ActionChoice::Switch { pokemon } => {
                        validate_switch_action(state, rules, choice.side, actor, *pokemon).is_ok()
                    }
                    ActionChoice::Pass => true,
                },
            "a listed action the full check refuses: {action:?}"
        );
        listed
    };
    if choice.side != expected_side {
        return Err(ChoiceError::WrongSide {
            expected: expected_side,
            actual: choice.side,
        });
    }

    let side = state.side(choice.side);
    let expected_actions = side.active.iter().flatten().count();
    if choice.actions.len() != expected_actions {
        return Err(ChoiceError::WrongActionCount {
            expected: expected_actions,
            actual: choice.actions.len(),
        });
    }

    let mut seen_actors = Vec::new();
    let mut seen_switch_targets = Vec::new();
    let mut seen_mechanics = Vec::new();

    for slot_choice in &choice.actions {
        if !side.is_active(slot_choice.actor) {
            return Err(ChoiceError::ActorIsNotActive(slot_choice.actor));
        }
        if seen_actors.contains(&slot_choice.actor) {
            return Err(ChoiceError::DuplicateActor(slot_choice.actor));
        }
        seen_actors.push(slot_choice.actor);

        match &slot_choice.action {
            ActionChoice::Move {
                slot,
                target,
                mechanic,
            } => {
                if !listed(slot_choice.actor, &slot_choice.action) {
                    validate_move_action(
                        state,
                        rules,
                        dex,
                        choice.side,
                        slot_choice.actor,
                        *slot,
                        *target,
                        *mechanic,
                    )?;
                }
                if let Some(mechanic) = mechanic {
                    if seen_mechanics.contains(mechanic) {
                        return Err(ChoiceError::DuplicateMechanic(*mechanic));
                    }
                    seen_mechanics.push(*mechanic);
                }
            }
            ActionChoice::Switch { pokemon } => {
                if !listed(slot_choice.actor, &slot_choice.action) {
                    validate_switch_action(state, rules, choice.side, slot_choice.actor, *pokemon)?;
                }
                if seen_switch_targets.contains(pokemon) {
                    return Err(ChoiceError::DuplicateSwitchTarget(*pokemon));
                }
                seen_switch_targets.push(*pokemon);
            }
            ActionChoice::Pass => {}
        }
    }

    Ok(())
}

/// One move action on its own, as `validate_side_choice` checks it — all but the side's own
/// limit of one mechanic of a kind. Shared with `choice_options`.
#[allow(clippy::too_many_arguments)]
pub(super) fn validate_move_action(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    side: SideId,
    actor: PokemonId,
    slot: MoveSlot,
    target: Option<DeclaredTarget>,
    mechanic: Option<MechanicChoice>,
) -> Result<(), ChoiceError> {
    // A recharging Pokémon's request holds "Recharge" alone (Showdown `mustrecharge`'s
    // `onLockMove`): BeforeMove spends the action whatever it declares.
    // With no move left, the request holds Struggle alone (`must_struggle`). A Gen 1
    // Pokémon asleep or frozen is offered "Fight" alone (Showdown gen1
    // `getMoveRequestData`): whatever slot it names — a disabled one too — it acts
    // with its side's last selected move.
    if chooses_its_move(state, rules, dex, actor) {
        validate_move(state, rules, dex, actor, slot, target, mechanic)?;
    }

    if let Some(mechanic) = mechanic {
        // A locked, recharging or struggling Pokémon's request offers no mechanic
        // (Showdown `getMoveRequestData`: none with a `lockedMove`).
        if state
            .pokemon(actor)
            .is_some_and(|p| p.hard_lock().is_some() || p.semi_locked_move().is_some())
            || recharging(state, actor)
            || must_struggle(state, rules, dex, actor)
        {
            return Err(ChoiceError::MechanicUnavailable(mechanic));
        }
        validate_mechanic(state, rules, side, actor, mechanic)?;
        // A Z-Move needs the chosen move to have one: the crystal applies to it and
        // the slot still has PP (Showdown `getZMove`'s checks, DESIGN.md §44.4).
        // Dynamax: the Pokémon must be able to (44.5's conditions) — a forme the
        // dex forbids, a Z-Crystal held or a Mega Evolution available refuse it,
        // and so does one that has Dynamaxed already.
        if mechanic == MechanicChoice::Dynamax && !crate::engine::can_dynamax(state, dex, actor) {
            return Err(ChoiceError::MechanicNotApplicable { actor, mechanic });
        }
        if mechanic == MechanicChoice::ZMove {
            let convertible = state
                .pokemon(actor)
                .and_then(|pokemon| pokemon.move_slot(slot))
                .filter(|slot_state| slot_state.pp > 0)
                .and_then(|slot_state| dex.move_by_id(slot_state.move_id))
                .and_then(|base| crate::engine::z_move_execution(state, rules, dex, actor, base))
                .is_some();
            if !convertible {
                return Err(ChoiceError::MechanicNotApplicable { actor, mechanic });
            }
        }
    }
    Ok(())
}

/// Whether the move a Pokémon declares is its own to choose (`validate_move_action`): not
/// recharging, not left to Struggle, not a Gen 1 Pokémon offered "Fight" alone.
pub(super) fn chooses_its_move(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
) -> bool {
    chooses_its_move_with(state, rules, actor, must_struggle(state, rules, dex, actor))
}

/// `chooses_its_move`, whether the Pokémon must Struggle known.
pub(super) fn chooses_its_move_with(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    struggling: bool,
) -> bool {
    !recharging(state, actor) && !struggling && !gen1_fight_only(state, rules, actor)
}

/// One switch on its own, as `validate_side_choice` checks it — all but the side's own limit
/// of a team member switched in once. Shared with `choice_options`.
pub(super) fn validate_switch_action(
    state: &BattleState,
    rules: &ResolvedRules,
    side: SideId,
    actor: PokemonId,
    pokemon: PokemonId,
) -> Result<(), ChoiceError> {
    if let Some(by) = trapping::trapped_by(state, rules, actor) {
        return Err(ChoiceError::Trapped { actor, by });
    }
    if let Some(by) = trapping::field_traps(state, rules, actor) {
        return Err(ChoiceError::TrappedByField { actor, by });
    }
    if trapping::trapped_by_ability(state, rules, actor).is_some() {
        return Err(ChoiceError::TrappedByAbility { actor });
    }
    switch_target_valid(state, side, pokemon)
}

/// The team member a switch names: on the team, off the field, standing.
pub(super) fn switch_target_valid(
    state: &BattleState,
    side: SideId,
    pokemon: PokemonId,
) -> Result<(), ChoiceError> {
    let side = state.side(side);
    if !side.team.contains(&pokemon) {
        return Err(ChoiceError::SwitchTargetNotOnTeam(pokemon));
    }
    if side.is_active(pokemon) {
        return Err(ChoiceError::SwitchTargetAlreadyActive(pokemon));
    }
    if state.pokemon(pokemon).is_none_or(|p| p.is_fainted()) {
        return Err(ChoiceError::SwitchTargetFainted(pokemon));
    }
    Ok(())
}

/// Gen 1: an asleep, frozen or bound (`partiallytrapped`) Pokémon's request is the "Fight"
/// button alone; one locked into its binding move uses that move (Showdown `chooseMove`'s
/// `lockedMove`), whatever the action names (DESIGN.md §30.9).
fn gen1_fight_only(state: &BattleState, rules: &ResolvedRules, actor: PokemonId) -> bool {
    let bound = rules.conditions.switching.binding_locks_user
        && state.pokemon(actor).is_some_and(|pokemon| {
            pokemon
                .volatiles
                .contains(VolatileConditionKind::PartiallyTrapped)
                || pokemon.volatiles.partial_trapping_lock().is_some()
        });
    bound
        || (rules.action_order.sleeping_frozen_act_with_last_selected
            && state.pokemon(actor).is_some_and(|pokemon| {
                pokemon.has_status(crate::state::NonVolatileStatus::Sleep)
                    || pokemon.has_status(crate::state::NonVolatileStatus::Freeze)
            }))
}

/// The declared move itself: its slot, PP, support, the locks that keep it off the request and
/// its target position — the Max Move's when the actor is Dynamaxed or Dynamaxes now, the
/// Z-Move's when the choice asks for one (`mechanic`). The move first, whatever the target
/// (`usable_move`), then the target (`target_valid`): `choice_options` asks the one once per
/// slot and the other once per target, the same checks (DESIGN.md §48.5).
fn validate_move(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    slot: MoveSlot,
    target: Option<DeclaredTarget>,
    mechanic: Option<MechanicChoice>,
) -> Result<(), ChoiceError> {
    match usable_move(state, rules, dex, actor, slot, mechanic)? {
        Some(pattern) => target_valid(state, rules, actor, pattern, target),
        None => Ok(()),
    }
}

/// `validate_move`'s checks of the move whatever the target: the target pattern a choice of it
/// answers to, or `None` for a locked move, whose target is not asked.
pub(super) fn usable_move(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    slot: MoveSlot,
    mechanic: Option<MechanicChoice>,
) -> Result<Option<crate::rules::TargetPattern>, ChoiceError> {
    let dynamax = mechanic == Some(MechanicChoice::Dynamax);
    let move_slot = state
        .pokemon(actor)
        .and_then(|pokemon| pokemon.move_slot(slot))
        .ok_or(ChoiceError::InvalidMoveSlot { actor, slot })?;

    // A lock onto a move the slots do not hold (Outrage, Rollout … called by Metronome, DESIGN.md
    // §42.1; Gen 1-2 Bide a Mirror Move called, `getSemiLockedMove`, R-M8-60): Showdown's request
    // offers that move alone, so the named slot means it, whatever it holds — and it is offered
    // whatever its PP (its own move has none to spend).
    let locked_outside = state
        .pokemon(actor)
        .and_then(|pokemon| {
            pokemon
                .hard_lock()
                .map(|lock| lock.move_id)
                .or_else(|| pokemon.semi_locked_move())
        })
        .filter(|locked| disabled::pokemon_has_no_slot(state, actor, *locked));
    let move_id = locked_outside.unwrap_or(move_slot.move_id);
    let locked = locked_outside.is_some()
        || state
            .pokemon(actor)
            .and_then(|p| p.locked_move().or_else(|| p.semi_locked_move()))
            == Some(move_id);
    if move_slot.pp == 0 && !locked {
        return Err(ChoiceError::NoPp { actor, move_id });
    }

    let move_def = dex
        .move_by_id(move_id)
        .ok_or(ChoiceError::UnknownMove(move_id))?;

    // A move the engine has not implemented must never reach the pipeline and silently do
    // nothing; the dex marks it and validation refuses it here.
    if move_def.primary_effect == PrimaryEffect::Unsupported {
        return Err(ChoiceError::UnsupportedMove(move_slot.move_id));
    }
    // A Max Move — the actor Dynamaxed, or Dynamaxing with this choice — answers to
    // `maxMoveDisabled` alone (Showdown `chooseMove`): its base move's PP, and a status move
    // under an Assault Vest or Taunt. Disable, Encore, Torment, Imprison, Heal Block, Throat
    // Chop, Gravity, a Choice lock leave it be (R-M10-5).
    let max_move = dynamax
        || state
            .pokemon(actor)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Dynamax));
    if max_move {
        if !locked
            && let Some(pokemon) = state.pokemon(actor)
            && max_move_disabled(state, rules, pokemon, move_def, move_slot.pp)
        {
            return Err(ChoiceError::MaxMoveDisabled { actor, move_id });
        }
    } else {
        // The locked move is offered whatever seals it (Showdown `getMoves(lockedMove)`); BeforeMove
        // then refuses it (a Disable on Solar Beam mid-charge: `cant … Disable`).
        if !locked
            && let Some(pokemon) = state.pokemon(actor)
            && let Some(by) = disabled::disabled_by(
                state,
                rules,
                pokemon,
                move_def,
                locked_outside.is_none().then(|| slot.index()),
            )
        {
            return Err(ChoiceError::MoveDisabled { actor, move_id, by });
        }
        if !locked
            && let Some(pokemon) = state.pokemon(actor)
            && let Some(item) = disabled::item_disables(state, rules, pokemon, move_def)
        {
            return Err(ChoiceError::MoveDisabledByItem {
                actor,
                move_id,
                item,
            });
        }
        if !locked && let Some(by) = disabled::field_disables(state, move_def) {
            return Err(ChoiceError::MoveDisabledByField { actor, move_id, by });
        }
        if !locked
            && let Some(pokemon) = state.pokemon(actor)
            && disabled::used_last(pokemon, move_def)
        {
            return Err(ChoiceError::MoveUsedTwice { actor, move_id });
        }
        if !locked && disabled::disables_itself(state, rules, actor, move_def) {
            return Err(ChoiceError::MoveDisabledByItself { actor, move_id });
        }
    }

    // A locked two-turn move aims where its charge aimed (Showdown fills the locked action's
    // `targetLoc` itself); the submitted target is not asked.
    if locked {
        return Ok(None);
    }
    let pattern = choice_target(
        state,
        rules,
        dex,
        actor,
        move_def,
        locked_outside
            .is_none()
            .then_some(move_slot.target)
            .flatten(),
        mechanic,
    );
    Ok(Some(pattern))
}

/// The target type a move's choice answers to (Showdown `chooseMove`'s `targetType`): its
/// request entry's (`request_target`), but a Pokémon Dynamaxed, or Dynamaxing with this choice,
/// aims its Max Move (`getMaxMove`: Max Guard for a status move, the type's Max Move otherwise),
/// and a Z-Move its own (`dex.moves.get(zMove).target`: a damaging move's Z-Move takes a target
/// where the base move had none, Mirror Coat's Shattered Psyche, R-M9-34; a status move's is the
/// move itself). Shared with the replay driver, which names a target only where it is chosen.
pub fn choice_target(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    move_def: &ResolvedMove,
    slot_target: Option<crate::rules::TargetPattern>,
    mechanic: Option<MechanicChoice>,
) -> crate::rules::TargetPattern {
    let dynamaxed = mechanic == Some(MechanicChoice::Dynamax)
        || state
            .pokemon(actor)
            .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::Dynamax));
    let max_target = dynamaxed
        .then(|| crate::dex::max_move_for(dex, move_def))
        .flatten()
        .and_then(|max_move| dex.move_by_id(max_move))
        .map(|max_move| max_move.target);
    let z_target = (mechanic == Some(MechanicChoice::ZMove))
        .then(|| crate::engine::z_move_execution(state, rules, dex, actor, move_def))
        .flatten()
        .map(|z| z.move_def.target);
    match max_target.or(z_target) {
        Some(pattern) => pattern,
        None => match state.pokemon(actor) {
            Some(pokemon) => request_target(state, rules, pokemon, move_def, slot_target),
            None => move_def.target,
        },
    }
}

/// The target type a move's request entry shows, and its choice answers to (Showdown
/// `getMoves`): the slot's own — a copy keeps where the use it copied went
/// (`MoveSlotState::target`) — else the move's; but Curse as its user's type has it
/// (`nonGhostTarget`), Pollen Puff at a foe alone while its user is under Heal Block, and a
/// Terapagos-Stellar's Tera Starstorm at all adjacent foes.
pub fn request_target(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: &PokemonState,
    move_def: &ResolvedMove,
    slot_target: Option<crate::rules::TargetPattern>,
) -> crate::rules::TargetPattern {
    if move_def.behavior.ally_heal.is_some()
        && pokemon.volatiles.contains(VolatileConditionKind::HealBlock)
    {
        return crate::rules::TargetPattern::SelectedAdjacentFoe;
    }
    if let Some(pattern) = move_def.non_ghost_target
        && !crate::engine::has_type(state, rules, pokemon, crate::dex::PokemonType::Ghost)
    {
        return pattern;
    }
    if move_def.behavior.tera_starstorm
        && crate::engine::species_of(pokemon) == Some(crate::ids::SpeciesId::TERAPAGOS_STELLAR)
    {
        return crate::rules::TargetPattern::AllAdjacentFoes;
    }
    slot_target.unwrap_or(move_def.target)
}

/// The declared target of a move aimed by `pattern`. Showdown validates the target *position*
/// at choice time; a slot emptied by a faint is a legal choice, settled at execution (retarget
/// or fail).
pub(super) fn target_valid(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    pattern: crate::rules::TargetPattern,
    target: Option<DeclaredTarget>,
) -> Result<(), ChoiceError> {
    // Showdown `chooseMove`: a move whose target is not chosen (`targetTypeChoices`) refuses
    // one named ("You can't choose a target for …").
    if let Some(DeclaredTarget(position)) = target
        && !pattern.is_chosen()
    {
        return Err(ChoiceError::InvalidTarget(TargetError::TargetNotTaken(
            position,
        )));
    }
    match rules
        .targeting
        .accepts(&rules.topology, state, actor, pattern, target)
    {
        Ok(()) => Ok(()),
        // Showdown `randomNormal` / `scripted` (Counter, Metal Burst): no target is chosen;
        // the Shell draws a random adjacent foe as the move starts.
        Err(TargetError::TargetRequired)
            if pattern == crate::rules::TargetPattern::RandomAdjacentFoe && target.is_none() =>
        {
            Ok(())
        }
        Err(TargetError::TargetUnavailable(_)) => rules
            .targeting
            .validate_position(&rules.topology, state, actor, pattern, target)
            .map_err(ChoiceError::InvalidTarget),
        Err(error) => Err(ChoiceError::InvalidTarget(error)),
    }
}

/// Showdown `getMoves`: when no move is left to choose (each out of PP, or kept off the request
/// by a Choice lock, Encore, Disable, Taunt, `cantusetwice`, an Assault Vest or the move's own
/// `onDisableMove`), the request
/// holds Struggle alone. A recharge or a two-turn move in progress is a lock of its own. Shared
/// with the replay driver.
pub fn must_struggle(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
) -> bool {
    let Some(pokemon) = state.pokemon(actor) else {
        return false;
    };
    if pokemon.locked_move().is_some()
        || pokemon.semi_locked_move().is_some()
        || pokemon
            .volatiles
            .contains(VolatileConditionKind::MustRecharge)
    {
        return false;
    }
    // Dynamaxed (Showdown `getMoves`): a slot is off when its Max Move is (`maxMoveDisabled`),
    // or when one of the effects that can leave a Dynamax Pokémon to Struggle keeps its base move
    // off (`canCauseStruggle`: Encore, Disable, Taunt, Assault Vest, Belch, Stuff Cheeks) —
    // Torment, Imprison, Heal Block, Throat Chop, Gravity never do (R-M10-5).
    if pokemon.volatiles.contains(VolatileConditionKind::Dynamax) {
        return !pokemon.move_slots().is_empty()
            && pokemon
                .move_slots()
                .iter()
                .enumerate()
                .all(|(index, slot)| {
                    dex.move_by_id(slot.move_id).is_none_or(|move_def| {
                        max_move_disabled(state, rules, pokemon, move_def, slot.pp)
                            || matches!(
                                disabled::disabled_by(state, rules, pokemon, move_def, Some(index)),
                                Some(
                                    VolatileConditionKind::Encore
                                        | VolatileConditionKind::Disable
                                        | VolatileConditionKind::Taunt
                                )
                            )
                            || disabled::item_disables(state, rules, pokemon, move_def).is_some()
                            || disabled::disables_itself(state, rules, actor, move_def)
                    })
                });
    }
    !pokemon.move_slots().is_empty()
        && pokemon
            .move_slots()
            .iter()
            .enumerate()
            .all(|(index, slot)| {
                slot.pp == 0
                    || dex.move_by_id(slot.move_id).is_none_or(|move_def| {
                        disabled::disabled_by(state, rules, pokemon, move_def, Some(index))
                            .is_some()
                            || disabled::item_disables(state, rules, pokemon, move_def).is_some()
                            || disabled::field_disables(state, move_def).is_some()
                            || disabled::used_last(pokemon, move_def)
                            || disabled::disables_itself(state, rules, actor, move_def)
                    })
            })
}

/// Showdown `maxMoveDisabled` (it reads the base move): out of PP, or a status move while the
/// Pokémon holds an Assault Vest (`hasItem`: not one set aside) or is taunted — Me First too.
fn max_move_disabled(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: &PokemonState,
    move_def: &ResolvedMove,
    pp: u8,
) -> bool {
    pp == 0
        || (move_def.category == MoveCategory::Status
            && (crate::engine::item_handler(state, rules, pokemon.id(), |b| {
                b.disables_status_moves
            }) || pokemon.volatiles.contains(VolatileConditionKind::Taunt)))
}

/// Taunt's refusal (`onDisableMove`, `onBeforeMove`): a status move, but Me First from Gen 5.
pub(crate) fn taunt_refuses(rules: &ResolvedRules, move_def: &ResolvedMove) -> bool {
    move_def.category == MoveCategory::Status
        && !(rules.conditions.taunt_spares_me_first && move_def.id == MoveId::ME_FIRST)
}

/// Showdown `mustrecharge`: the turn after Hyper Beam holds nothing but the recharge.
pub(crate) fn recharging(state: &BattleState, actor: PokemonId) -> bool {
    state
        .pokemon(actor)
        .is_some_and(|p| p.volatiles.contains(VolatileConditionKind::MustRecharge))
}

fn validate_mechanic(
    state: &BattleState,
    rules: &ResolvedRules,
    side: SideId,
    actor: PokemonId,
    mechanic: MechanicChoice,
) -> Result<(), ChoiceError> {
    let enabled = match mechanic {
        MechanicChoice::MegaEvolve | MechanicChoice::UltraBurst => rules.special.mega,
        MechanicChoice::ZMove => rules.special.z_move,
        MechanicChoice::Dynamax => rules.special.dynamax,
        MechanicChoice::Terastallize => rules.special.tera,
    };

    let usage = match mechanic {
        MechanicChoice::MegaEvolve => state.side(side).mechanics.mega,
        MechanicChoice::UltraBurst => state.side(side).mechanics.ultra_burst,
        MechanicChoice::ZMove => state.side(side).mechanics.z_move,
        MechanicChoice::Dynamax => state.side(side).mechanics.dynamax,
        MechanicChoice::Terastallize => state.side(side).mechanics.tera,
    };

    if !enabled || usage != MechanicUsage::Available {
        return Err(ChoiceError::MechanicUnavailable(mechanic));
    }
    // Showdown `chooseMove`'s `canMegaEvo` / `canUltraBurst`: the Pokémon must have a forme to
    // change into (`runMegaEvo` returns false else).
    if matches!(
        mechanic,
        MechanicChoice::MegaEvolve | MechanicChoice::UltraBurst
    ) {
        let able = state.pokemon(actor).is_some_and(|pokemon| {
            if mechanic == MechanicChoice::MegaEvolve {
                pokemon.mega_evolves_into.is_some()
            } else {
                pokemon.ultra_bursts_into.is_some()
            }
        });
        if !able {
            return Err(ChoiceError::MechanicNotApplicable { actor, mechanic });
        }
    }
    // Showdown `canTerastallize`: one that has Terastallized already cannot again (its side's
    // use is spent, and the Pokémon itself would change nothing).
    if mechanic == MechanicChoice::Terastallize
        && state
            .pokemon(actor)
            .is_some_and(|pokemon| pokemon.terastallized.is_some())
    {
        return Err(ChoiceError::MechanicNotApplicable { actor, mechanic });
    }
    Ok(())
}
