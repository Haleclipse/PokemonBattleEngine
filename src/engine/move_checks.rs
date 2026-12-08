//! Whether a move may be used and may touch its target (DESIGN.md §15.5): the move's own
//! conditions (`try_use_holds`), immunities, powder, Prankster, the holders' TryHit.

use crate::dex::{MoveCategory, PokemonType, ResolvedMove};
use crate::effects::moves::{TryImmunity, TryUse};
use crate::effects::{abilities, items};
use crate::engine;
use crate::ids::{AbilityId, MoveId, PokemonId};
use crate::rules::ResolvedRules;
use crate::state::{BattleState, NonVolatileStatus, VolatileConditionKind};

use super::context::{EffectSource, TryHitContext};
use super::damage::{HitBlockReason, TryHitResult};
use super::special_damage;

/// Whether a move's `onTry` lets it go ahead (Fake Out: only the user's first move action since
/// it came in, Showdown `activeMoveActions`; Dark Void: only Darkrai; Poltergeist: only against
/// a held item; Aurora Veil: only in hail / snow; Sucker Punch: only against a target about to
/// attack; Last Resort: only once every other move was used).
pub fn try_use_holds(
    state: &BattleState,
    rules: &ResolvedRules,
    user: PokemonId,
    target: Option<PokemonId>,
    try_use: TryUse,
) -> bool {
    match try_use {
        TryUse::FirstAction => state
            .pokemon(user)
            .is_some_and(|pokemon| pokemon.active_move_actions <= 1),
        TryUse::UserHpBelowTarget => user_hp_below(state, user, target),
        TryUse::UserSpecies(species) => state
            .pokemon(user)
            .is_some_and(|pokemon| engine::species_of(pokemon) == Some(species)),
        TryUse::UserSpeciesFamily(species) => state.pokemon(user).is_some_and(|pokemon| {
            engine::species_of(pokemon).is_some_and(|battling| battling.same_species(species))
        }),
        TryUse::TargetHoldsItem => target
            .and_then(|target| state.pokemon(target))
            .is_some_and(|target| target.held_item.is_some()),
        TryUse::InWeather(kind) => engine::field_weather(state, rules) == Some(kind),
        TryUse::TargetProtected => target
            .and_then(|target| state.pokemon(target))
            .is_some_and(|target| target.volatiles.contains(VolatileConditionKind::Protect)),
        TryUse::InTerrain => state.field.terrain.is_some(),
        TryUse::TargetAttacksNext => target.is_some_and(|target| {
            let recharging = state.pokemon(target).is_some_and(|pokemon| {
                pokemon
                    .volatiles
                    .contains(VolatileConditionKind::MustRecharge)
            });
            !recharging
                && state.will_move_with(target).is_some_and(|queued| {
                    queued.category != MoveCategory::Status
                        || (rules.conditions.calls.me_first_counts_as_an_attack
                            && queued.move_id == MoveId::ME_FIRST)
                })
        }),
        TryUse::TargetUsesPriorityMove => target
            .and_then(|target| state.will_move_with(target))
            .is_some_and(|queued| queued.priority > 0 && queued.category != MoveCategory::Status),
        TryUse::StrikesBack(kind) => {
            special_damage::retaliation_record(state, rules, user, kind).is_some()
        }
        TryUse::OtherMovesUsed => state.pokemon(user).is_some_and(|pokemon| {
            pokemon.move_slots().len() >= 2
                && pokemon
                    .move_slots()
                    .iter()
                    .any(|slot| slot.move_id == MoveId::LAST_RESORT)
                && pokemon
                    .move_slots()
                    .iter()
                    .all(|slot| slot.move_id == MoveId::LAST_RESORT || slot.used)
        }),
        TryUse::Stockpiled => state
            .pokemon(user)
            .is_some_and(|pokemon| pokemon.volatiles.stockpile_layers() > 0),
        TryUse::UserHoldsBerry => state
            .pokemon(user)
            .and_then(|pokemon| pokemon.held_item)
            .is_some_and(|item| engine::item_behavior(rules, item).is_berry),
        TryUse::UserAteBerry => state
            .pokemon(user)
            .is_some_and(|pokemon| pokemon.history.ate_berry),
        TryUse::UserAsleep => state.pokemon(user).is_some_and(|pokemon| {
            pokemon.has_status(NonVolatileStatus::Sleep)
                || engine::has_ability(state, rules, pokemon, AbilityId::COMATOSE)
        }),
    }
}

/// Whether `target` is immune to `user`'s move by the move's own `onTryImmunity`
/// (`MoveBehavior::try_immunity`: Endeavor, Dream Eater, Synchronoise, Octolock). Shared by the hit gate
/// and the replay driver.
pub fn move_immune(
    state: &BattleState,
    rules: &ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> bool {
    let Some(rule) = move_def.behavior.try_immunity else {
        return false;
    };
    let (Some(attacker), Some(foe)) = (state.pokemon(user), state.pokemon(target)) else {
        return false;
    };
    let holds = match rule {
        TryImmunity::UserHpBelowTarget => user_hp_below(state, user, Some(target)),
        TryImmunity::TargetAsleep => {
            let asleep = engine::counts_as_asleep(state, rules, foe);
            let behind_substitute = rules.hits.dream_eater_substitute_immune
                && foe.volatiles.contains(VolatileConditionKind::Substitute);
            asleep && !behind_substitute
        }
        TryImmunity::SharesUserType => engine::types_of(state, rules, attacker)
            .iter()
            .any(|t| engine::types_of(state, rules, foe).contains(t)),
        TryImmunity::OppositeGender => foe.gender.opposite(attacker.gender),
        TryImmunity::Trappable => {
            !(rules.conditions.ghost_escapes_trapping
                && engine::types_of(state, rules, foe).contains(PokemonType::Ghost))
        }
        TryImmunity::NoStickyHold => {
            !engine::has_ability(state, rules, foe, AbilityId::STICKY_HOLD)
        }
        TryImmunity::NotTruantOrInsomnia => !matches!(
            engine::raw_ability(foe),
            AbilityId::TRUANT | AbilityId::INSOMNIA
        ),
        TryImmunity::NotGrass => !engine::types_of(state, rules, foe).contains(PokemonType::Grass),
    };
    !holds
}

/// Whether `pokemon` shrugs off powder moves (Spore, Rage Powder's redirection) and, for the
/// ability / item, weather chip: a Grass type from Gen 6, Overcoat from Gen 6, Safety Goggles.
/// Returns the source of the immunity.
pub fn powder_immunity(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: PokemonId,
) -> Option<EffectSource> {
    if let Some(by) = powder_holds(state, rules, pokemon) {
        return Some(by);
    }
    let p = state.pokemon(pokemon)?;
    if !rules.conditions.powder_immunity {
        return None;
    }
    engine::types_of(state, rules, p)
        .contains(PokemonType::Grass)
        .then_some(EffectSource::Rule)
}

/// Whether `pokemon`'s ability or item shrugs powder moves off at the TryHit step (Overcoat,
/// Safety Goggles; Showdown's `onTryHit` handlers, DESIGN.md R279). The Grass type's powder
/// immunity is the TryImmunity step's, after the abilities: Sap Sipper absorbs a Sleep Powder
/// before the powder is even looked at.
pub fn powder_holds(
    state: &BattleState,
    rules: &ResolvedRules,
    pokemon: PokemonId,
) -> Option<EffectSource> {
    // Showdown's handlers ask `getImmunity('powder', …)`, which only exists from Gen 6; before
    // it Overcoat and Safety Goggles let every powder move through (their weather half stays).
    if !rules.conditions.powder_immunity {
        return None;
    }
    let p = state.pokemon(pokemon)?;
    // The same question passes a Grass type over (`getImmunity` is the type's own immunity):
    // the TryImmunity step turns the powder away, its `-immune` naming nothing (R-M10-39).
    if engine::types_of(state, rules, p).contains(PokemonType::Grass) {
        return None;
    }
    // Overcoat (`onTryHitPriority` 1) before Safety Goggles (default priority): a holder of both
    // shows its ability (R-M11-210).
    if engine::ability_handler(state, rules, p, |b| b.weather_and_powder_immune) {
        return Some(EffectSource::Ability {
            pokemon,
            ability: engine::raw_ability(p),
        });
    }
    if let Some((item, _)) =
        engine::held_item_with(state, rules, pokemon, |b| b.weather_and_powder_immune)
    {
        return Some(EffectSource::Item { pokemon, item });
    }
    None
}

/// Gen 7+ `hitStepTryImmunity`: a Dark-type foe is immune to a move Prankster boosted
/// (`boosted`, Showdown `pranksterBoosted`) while its user still has Prankster.
pub fn prankster_immune(
    state: &BattleState,
    rules: &ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    boosted: bool,
) -> bool {
    let (Some(user), Some(foe)) = (state.pokemon(user), state.pokemon(target)) else {
        return false;
    };
    rules.action_order.prankster_dark_immunity
        && boosted
        && engine::has_ability(state, rules, user, AbilityId::PRANKSTER)
        && user.side != foe.side
        && engine::types_of(state, rules, foe).contains(PokemonType::Dark)
}

/// The TryHit event of the target's own ability and item (Good as Gold, Lightning Rod …):
/// the reason one of them refuses `move_def` from `user`, if one does. The hit gate runs it
/// after the side's protections; a field move that runs TryHit per Pokémon (Perish Song's
/// `onHitField`) runs it alone. Shared with the replay driver.
pub fn holders_try_hit(
    state: &BattleState,
    rules: &ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> Option<HitBlockReason> {
    if let Some(reason) = ability_try_hit(state, rules, user, target, move_def) {
        return Some(reason);
    }
    let (_, item) = engine::held_item_with(state, rules, target, |b| b.try_hit.is_some())?;
    let mut ctx = TryHitContext::new(state, rules, user, target, move_def);
    match items::try_hit(item, &mut ctx) {
        TryHitResult::Blocked(reason) => Some(reason),
        _ => None,
    }
}

/// The TryHit event of the target's ability alone (`holders_try_hit`'s first half): Showdown
/// sorts an ability's handler before an item's of the same priority.
pub(crate) fn ability_try_hit(
    state: &BattleState,
    rules: &ResolvedRules,
    user: PokemonId,
    target: PokemonId,
    move_def: &ResolvedMove,
) -> Option<HitBlockReason> {
    let pokemon = state.pokemon(target)?;
    let mut ctx = TryHitContext::new(state, rules, user, target, move_def);
    match abilities::try_hit(engine::ability_handlers(state, rules, pokemon), &mut ctx) {
        TryHitResult::Blocked(reason) => Some(reason),
        _ => None,
    }
}

pub(super) fn user_hp_below(
    state: &BattleState,
    user: PokemonId,
    target: Option<PokemonId>,
) -> bool {
    match (state.pokemon(user), target.and_then(|t| state.pokemon(t))) {
        (Some(user), Some(foe)) => user.hp < foe.hp,
        _ => true,
    }
}
