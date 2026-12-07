//! Whether a Pokémon is kept from switching out: its own conditions, a foe's ability, the
//! field (`trapped_by`, `maybe_trapped`).

use crate::dex::ResolvedDex;
use crate::ids::{AbilityId, PokemonId};
use crate::rules::ResolvedRules;
use crate::state::{BattleState, FieldConditionKind, VolatileConditionKind};

use super::validate;

/// Showdown `TrapPokemon`: what keeps the Pokémon from switching. A hard lock (a two-turn move
/// in progress, a Rollout chain, Gen 3+ Bide: Showdown's `getLockedMove`) or a recharge always
/// does; Bind / Wrap … while the trapper
/// is still on the field, Ingrain and Mean Look's `trapped` do so unless the Pokémon is a Ghost
/// type from Gen 6 (`ghost_escapes_trapping`).
pub fn trapped_by(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon_id: PokemonId,
) -> Option<VolatileConditionKind> {
    let pokemon = state.pokemon(pokemon_id)?;
    if let Some(lock) = pokemon.hard_lock() {
        return Some(lock.by);
    }
    if validate::recharging(state, pokemon_id) {
        return Some(VolatileConditionKind::MustRecharge);
    }
    trapping_condition(state, rules, pokemon_id)
}

/// Showdown `pokemon.trapped` as `endTurn` leaves it (`runEvent('TrapPokemon')`): a condition,
/// Fairy Lock or an ability around holds the Pokémon. A lock into a move or a recharge is not
/// counted: it keeps only the request from switching. Endless Battle Clause reads this
/// (DESIGN.md §45.7).
pub fn trapped_at_turn_end(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon_id: PokemonId,
) -> bool {
    trapping_condition(state, rules, pokemon_id).is_some()
        || field_traps(state, rules, pokemon_id).is_some()
        || trapped_by_ability(state, rules, pokemon_id).is_some()
}

/// The Pokémon's own trapping conditions (`TrapPokemon` from its volatiles), in Showdown's
/// priority order.
fn trapping_condition(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon_id: PokemonId,
) -> Option<VolatileConditionKind> {
    let pokemon = state.pokemon(pokemon_id)?;
    // Sky Drop's carried Pokémon (`onFoeTrapPokemon`, priority −15: after Shed Shell's −10, no
    // Ghost exception).
    if pokemon
        .volatiles
        .contains(VolatileConditionKind::SkyDropped)
    {
        return Some(VolatileConditionKind::SkyDropped);
    }
    // Commander (`onTrapPokemon` priority −11: before Shed Shell's −10): neither the Tatsugiri
    // in its ally's mouth nor the Dondozo holding it can leave (DESIGN.md §43.4).
    if pokemon
        .volatiles
        .contains(VolatileConditionKind::Commanding)
        || pokemon.volatiles.contains(VolatileConditionKind::Commanded)
    {
        return Some(VolatileConditionKind::Commanding);
    }
    if sheds_traps(state, rules, pokemon_id) {
        return None;
    }
    if rules.conditions.ghost_escapes_trapping
        && crate::engine::types_of(state, rules, pokemon).contains(crate::dex::PokemonType::Ghost)
    {
        return None;
    }
    // Gen 1's binding keeps the target from moving, not from switching (§30.9).
    if let Some((trapper, _)) = pokemon.volatiles.partially_trapped_by()
        && !rules.conditions.switching.binding_locks_user
        && state.active_position(trapper, &rules.topology).is_some()
        && state.pokemon(trapper).is_some_and(|t| !t.is_fainted())
    {
        return Some(VolatileConditionKind::PartiallyTrapped);
    }
    if pokemon.volatiles.contains(VolatileConditionKind::Ingrain) {
        return Some(VolatileConditionKind::Ingrain);
    }
    // No Retreat (`onTrapPokemon`).
    if pokemon.volatiles.contains(VolatileConditionKind::NoRetreat) {
        return Some(VolatileConditionKind::NoRetreat);
    }
    // Mean Look, Block, Jaw Lock …: released as soon as the trapper leaves the field.
    if pokemon.volatiles.contains(VolatileConditionKind::Trapped) {
        return Some(VolatileConditionKind::Trapped);
    }
    // Octolock (`onTrapPokemon`: only while its source is on the field).
    if let Some(source) = pokemon.volatiles.octolocked_by()
        && state.active_position(source, &rules.topology).is_some()
        && state.pokemon(source).is_some_and(|s| !s.is_fainted())
    {
        return Some(VolatileConditionKind::Octolock);
    }
    None
}

/// Shed Shell (`onTrapPokemon` / `onMaybeTrapPokemon`, priority −10): whatever trapped the
/// Pokémon — a move's volatile, Ingrain, an ability, the field — it is free again.
fn sheds_traps(state: &BattleState, rules: &ResolvedRules, pokemon_id: PokemonId) -> bool {
    crate::engine::item_handler(state, rules, pokemon_id, |b| b.frees_from_traps)
}

/// Showdown `TrapPokemon` from the abilities around (`onFoeTrapPokemon`, Gen 3 Magnet Pull's
/// `onAnyTrapPokemon`): the first active Pokémon adjacent to `pokemon_id` whose ability's filter
/// takes it (Shadow Tag: anyone, from Gen 4 no other Shadow Tag; Arena Trap: a grounded
/// Pokémon; Magnet Pull: a Steel type). A Ghost type escapes from Gen 6 (`tryTrap` asks
/// `runStatusImmunity('trapped')`).
pub fn trapped_by_ability(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon_id: PokemonId,
) -> Option<(PokemonId, AbilityId)> {
    let pokemon = state.pokemon(pokemon_id)?;
    if sheds_traps(state, rules, pokemon_id)
        || (rules.conditions.ghost_escapes_trapping
            && crate::engine::types_of(state, rules, pokemon)
                .contains(crate::dex::PokemonType::Ghost))
    {
        return None;
    }
    let position = state.active_position(pokemon_id, &rules.topology)?;
    let around = rules.topology.all_adjacent(position);
    around.into_iter().find_map(|other| {
        let holder_id = state.pokemon_at_position(other, &rules.topology)?;
        let holder = state.pokemon(holder_id).filter(|p| !p.is_fainted())?;
        let filter = crate::engine::ability_handler(state, rules, holder, |b| {
            if holder.side == pokemon.side {
                b.traps_any
            } else {
                b.traps_foes.or(b.traps_any)
            }
        })?;
        let trapped = match filter {
            crate::effects::abilities::TrapFilter::Anyone => {
                !rules.conditions.switching.shadow_tag_spares_its_like
                    || crate::engine::ability_active(state, rules, pokemon)
                        != crate::engine::ability_active(state, rules, holder)
            }
            crate::effects::abilities::TrapFilter::Grounded => {
                crate::engine::environment::grounded(state, rules, pokemon)
            }
            crate::effects::abilities::TrapFilter::SteelType => {
                crate::engine::types_of(state, rules, pokemon)
                    .contains(crate::dex::PokemonType::Steel)
            }
        };
        trapped.then_some((holder_id, crate::engine::raw_ability(holder)))
    })
}

/// Showdown's `maybeTrapped` (`Battle`'s turn start): a foe's trapping ability may keep the
/// Pokémon in — the one it has (`trapped_by_ability`), or, from Gen 3 and where the format says
/// a species tells what it may have (`MaybeTrappedBy::SpeciesAbilities`), one of those of the
/// species it shows (an Illusion's disguise's) that the format does not ban and that would trap
/// this Pokémon (Shadow Tag but a Shadow Tag holder, Arena Trap a grounded one, Magnet Pull a
/// Steel type). A Gen 6+ Ghost type is never trapped.
pub(super) fn maybe_trapped(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
) -> bool {
    if trapped_by_ability(state, rules, actor).is_some() {
        return true;
    }
    let crate::rules::MaybeTrappedBy::SpeciesAbilities { banned } = &rules.maybe_trapped_by else {
        return false;
    };
    let Some(pokemon) = state.pokemon(actor) else {
        return false;
    };
    if rules.generation < crate::spec::Generation::Gen3
        || sheds_traps(state, rules, actor)
        || (rules.conditions.ghost_escapes_trapping
            && crate::engine::types_of(state, rules, pokemon)
                .contains(crate::dex::PokemonType::Ghost))
    {
        return false;
    }
    let Some(position) = state.active_position(actor, &rules.topology) else {
        return false;
    };
    rules
        .topology
        .all_adjacent(position)
        .into_iter()
        .filter_map(|other| state.pokemon_at_position(other, &rules.topology))
        .filter_map(|foe| state.pokemon(foe))
        .filter(|foe| foe.side != pokemon.side && !foe.is_fainted())
        .any(|foe| {
            let shown = foe
                .illusion
                .and_then(|disguise| state.pokemon(disguise))
                .unwrap_or(foe);
            let Some(species) =
                crate::engine::species_of(shown).and_then(|species| dex.species_by_id(species))
            else {
                return false;
            };
            species.abilities.iter().any(|ability| {
                let behavior = crate::engine::ability_behavior(rules, *ability);
                !banned.contains(ability)
                    && match behavior.traps_foes.or(behavior.traps_any) {
                        Some(crate::effects::abilities::TrapFilter::Anyone) => {
                            !rules.conditions.switching.shadow_tag_spares_its_like
                                || crate::engine::ability_active(state, rules, pokemon)
                                    != Some(*ability)
                        }
                        Some(crate::effects::abilities::TrapFilter::Grounded) => {
                            crate::engine::environment::grounded(state, rules, pokemon)
                        }
                        Some(crate::effects::abilities::TrapFilter::SteelType) => {
                            crate::engine::types_of(state, rules, pokemon)
                                .contains(crate::dex::PokemonType::Steel)
                        }
                        None => false,
                    }
            })
        })
}

/// The field's `onTrapPokemon`: under Fairy Lock no Pokémon switches — but a Ghost type from
/// Gen 6 (`tryTrap` asks `runStatusImmunity('trapped')`: `ghost_escapes_trapping`).
pub(super) fn field_traps(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon_id: PokemonId,
) -> Option<FieldConditionKind> {
    let pokemon = state.pokemon(pokemon_id)?;
    if !state.field.contains(FieldConditionKind::FairyLock)
        || sheds_traps(state, rules, pokemon_id)
        || (rules.conditions.ghost_escapes_trapping
            && crate::engine::types_of(state, rules, pokemon)
                .contains(crate::dex::PokemonType::Ghost))
    {
        return None;
    }
    Some(FieldConditionKind::FairyLock)
}
