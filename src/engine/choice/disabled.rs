//! Whether a move is kept from being chosen (`disabled_by`): the field's, an item's, the
//! Pokémon's own conditions.

use crate::dex::{MoveCategory, ResolvedMove};
use crate::engine;
use crate::engine::context;
use crate::ids::{ItemId, MoveId, PokemonId};
use crate::rules::ResolvedRules;
use crate::state::{BattleState, FieldConditionKind, PokemonState, VolatileConditionKind};

use super::validate;

/// The field's `onDisableMove`: Gravity keeps the airborne moves (`gravity` flag) off the
/// request.
pub(super) fn field_disables(
    state: &BattleState,
    move_def: &ResolvedMove,
) -> Option<FieldConditionKind> {
    (move_def.flags.gravity && state.field.contains(FieldConditionKind::Gravity))
        .then_some(FieldConditionKind::Gravity)
}

/// The item's `onDisableMove`: an Assault Vest keeps status moves off the request — all but
/// Me First (`move.id !== 'mefirst'`, R-M8-117).
pub(super) fn item_disables(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: &PokemonState,
    move_def: &ResolvedMove,
) -> Option<ItemId> {
    let (item, behavior) =
        crate::engine::held_item_with(state, rules, pokemon.id(), |b| b.disables_status_moves)?;
    (behavior.disables_status_moves
        && move_def.category == MoveCategory::Status
        && move_def.id != crate::ids::MoveId::ME_FIRST)
        .then_some(item)
}

/// Showdown's `DisableMove` pass (`cantusetwice`): Gigaton Hammer or Blood Moon, just used.
pub(super) fn used_last(pokemon: &PokemonState, move_def: &ResolvedMove) -> bool {
    move_def.flags.cant_use_twice && pokemon.last_move == Some(move_def.id)
}

/// The move's own `onDisableMove` (Belch, Stuff Cheeks): off the request while its `onTry`
/// would refuse it (`MoveBehavior::self_disables`).
pub(super) fn disables_itself(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    move_def: &ResolvedMove,
) -> bool {
    move_def.behavior.self_disables
        && move_def.behavior.try_use.is_some_and(|try_use| {
            !crate::engine::try_use_holds(state, rules, actor, None, try_use)
        })
}

/// Showdown's `onDisableMove` handlers: which condition, if any, keeps `move_def` off the
/// request.
pub(super) fn disabled_by(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: &PokemonState,
    move_def: &ResolvedMove,
    slot: Option<usize>,
) -> Option<VolatileConditionKind> {
    let volatiles = &pokemon.volatiles;
    // A hard lock's move is the only move on the request (Showdown `getLockedMove`).
    if let Some(lock) = pokemon.hard_lock()
        && lock.move_id != move_def.id
    {
        return Some(lock.by);
    }
    // Gen 1-2 Bide (`onSemiLockMove`): the request holds Bide alone.
    if let Some(locked) = pokemon.semi_locked_move()
        && locked != move_def.id
    {
        return Some(VolatileConditionKind::Bide);
    }
    // A Dynamaxed holder's Choice and Gorilla Tactics locks hold nothing at all
    // (`choicelock.onDisableMove` / `gorillatactics.onDisableMove`: `if
    // (pokemon.volatiles['dynamax']) return;`, DESIGN.md §44.5): the request offers every move.
    let dynamaxed = volatiles.contains(VolatileConditionKind::Dynamax);
    // `choicelock.onDisableMove` holds nothing while the Choice item is set aside
    // (`ignoringItem()`), the lock kept (Gen 4 drops it at the turn's end: issues.md I55).
    if !dynamaxed
        && let Some(locked) = volatiles.choice_locked_move()
        && locked != move_def.id
        && pokemon.move_slot_of(locked).is_some()
        && engine::held_item_of(state, rules, pokemon).is_some()
    {
        return Some(VolatileConditionKind::ChoiceLock);
    }
    // Gorilla Tactics' `onDisableMove`: its lock is the ability's, not a volatile — and only
    // while the ability runs (Gastro Acid, Neutralizing Gas set the handler aside).
    if !dynamaxed
        && let Some(locked) = pokemon.ability_state.choice_lock
        && locked != move_def.id
        && engine::ability_handler(state, rules, pokemon, |b| b.choice_lock)
    {
        return Some(VolatileConditionKind::ChoiceLock);
    }
    if let Some(encored) = volatiles.encored_move()
        && encored != move_def.id
        && pokemon.move_slot_of(encored).is_some()
    {
        return Some(VolatileConditionKind::Encore);
    }
    // Gen 1 greys out the slot Disable drew (a copy of its move in another slot stays on the
    // request, to be refused at BeforeMove); later generations every slot holding the move.
    let disabled = match (volatiles.disabled_slot(), slot) {
        (Some(disabled), Some(slot)) => usize::from(disabled) == slot,
        _ => volatiles.disabled_move() == Some(move_def.id),
    };
    if disabled {
        return Some(VolatileConditionKind::Disable);
    }
    if volatiles.contains(VolatileConditionKind::Taunt) && validate::taunt_refuses(rules, move_def)
    {
        return Some(VolatileConditionKind::Taunt);
    }
    // Torment (`onDisableMove`): the last move; Imprison (`onFoeDisableMove`, hidden from the
    // request but refused as it is chosen): a move a foe holding it knows.
    if context::tormented(state, pokemon.id(), move_def.id) {
        return Some(VolatileConditionKind::Torment);
    }
    if context::imprisoned_by(state, pokemon.id(), move_def.id).is_some() {
        return Some(VolatileConditionKind::Imprison);
    }
    if volatiles.contains(VolatileConditionKind::HealBlock) && move_def.flags.heal {
        return Some(VolatileConditionKind::HealBlock);
    }
    if volatiles.contains(VolatileConditionKind::ThroatChop) && move_def.flags.sound {
        return Some(VolatileConditionKind::ThroatChop);
    }
    None
}

/// Whether the Pokémon's own move slots lack `move_id` (a locked move a caller brought in).
pub(super) fn pokemon_has_no_slot(
    state: &BattleState,
    pokemon: PokemonId,
    move_id: MoveId,
) -> bool {
    state.pokemon(pokemon).is_some_and(|pokemon| {
        !pokemon
            .move_slots()
            .iter()
            .any(|slot| slot.move_id == move_id)
    })
}
