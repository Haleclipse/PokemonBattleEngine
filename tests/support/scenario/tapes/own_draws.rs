//! The moves with draws of their own — Magnitude, Present, Psywave, Acupressure, Conversion,
//! Moody — and the places a called Z-Move's line may stand for.

use pokemon_battle_engine::dex::{ResolvedDex, ResolvedMove};
use pokemon_battle_engine::ids::{MoveId, PokemonId, SideId};
use pokemon_battle_engine::rules::{ResidualKind, ResolvedRules};
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{ActionOracle, Who};
use crate::support::scenario::plan::{TargetFate, who_to_id};
use crate::support::scenario::tape_template::{is_open_optional_roll, stat_changed, substitute_hp};

/// The value a move drew as it started, as the log shows it: Magnitude's announced magnitude;
/// Present's heal (0) when its target was healed or refused the heal (`-fail|target|heal`, Gen
/// 2's bare `-fail|target`; a Heal Block's refusal fails the move, `-fail|user`: no damage band
/// fails so) or, behind a Substitute before Gen 6, when nothing struck the doll; else the first
/// 40-power value — its 80 and 120 bands (`present_bands`) are tried when that one does not
/// fit.
pub(in crate::support::scenario) fn drawn_value(
    random: pokemon_battle_engine::effects::moves::RandomPower,
    oracle: &ActionOracle,
    behind_substitute: bool,
) -> u16 {
    use pokemon_battle_engine::effects::moves::RandomPower;
    match random {
        RandomPower::Magnitude => oracle.magnitude.unwrap_or(random.table().0[0]),
        RandomPower::Present => {
            // Before Gen 6 a heal fails against a Substitute (Gen 3-5 `-fail|user`, Gen 2 with
            // no word): a doll nothing struck means the heal was drawn.
            let healed = oracle
                .applied
                .iter()
                .any(|(_, kind)| matches!(kind.as_str(), "heal" | "fail:heal" | "fail"))
                || oracle.failed
                || (behind_substitute
                    && oracle.substitute_struck.is_empty()
                    && oracle.missed.is_empty());
            if healed { 0 } else { 2 }
        }
    }
}

/// Whether the move's first target is behind a Substitute as the action starts.
pub(in crate::support::scenario) fn behind_substitute(
    state: &BattleState,
    fates: &[(Option<PokemonId>, TargetFate)],
) -> bool {
    fates
        .first()
        .and_then(|(target, _)| *target)
        .is_some_and(|target| substitute_hp(state, target).is_some())
}

/// Present's other power bands (80, 120), for a plan whose 40-power draw fits no damage roll:
/// the template with its draw replaced. The draw is the last `Sample` before the hit's damage
/// roll: a move that called Present (Sleep Talk, Metronome) drew its pick before it, which may be
/// a 2 as well (R-M8-166), and what the hit sets off draws after it — a Starf Berry's stat
/// (R-M8-173).
pub(in crate::support::scenario) fn present_bands(
    template: &[Option<RandomOverride>],
    move_def: Option<&ResolvedMove>,
) -> Vec<Vec<Option<RandomOverride>>> {
    let present = move_def.is_some_and(|def| {
        def.behavior.random_power
            == Some(pokemon_battle_engine::effects::moves::RandomPower::Present)
    });
    let Some(damage_roll) = template
        .iter()
        .position(|entry| entry.is_none() || is_open_optional_roll(entry))
    else {
        return Vec::new();
    };
    let Some(index) = template[..damage_roll].iter().rposition(|entry| {
        entry.is_some_and(|decision| decision.kind == RandomRequestKind::Sample)
    }) else {
        return Vec::new();
    };
    if !present
        || template[index].is_none_or(|decision| {
            decision.value != pokemon_battle_engine::state::RandomOverrideValue::Range(2)
        })
    {
        return Vec::new();
    }
    [6, 9]
        .into_iter()
        .map(|value| {
            let mut variant = template.to_vec();
            variant[index] = Some(RandomOverride::range(RandomRequestKind::Sample, value));
            variant
        })
        .collect()
}

/// The plans with a called draw replaced by another place its line may stand for
/// (`called_draw_choices`: a Z-Move line names what several candidates turn into), for a plan the
/// first place fits nothing. The called draws are the template's first `Sample`s, in order
/// (`tape_template`: only BeforeMove's checks come before them) (R-M11-219).
pub(in crate::support::scenario) fn called_z_variants(
    template: &[Option<RandomOverride>],
    choices: &[Vec<u16>],
) -> Vec<Vec<Option<RandomOverride>>> {
    let samples: Vec<usize> = template
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            entry.is_some_and(|decision| decision.kind == RandomRequestKind::Sample)
        })
        .map(|(index, _)| index)
        .take(choices.len())
        .collect();
    let mut variants = Vec::new();
    for (at, places) in samples.iter().zip(choices) {
        for place in places.iter().skip(1) {
            let mut variant = template.to_vec();
            variant[*at] = Some(RandomOverride::range(RandomRequestKind::Sample, *place));
            variants.push(variant);
        }
    }
    variants
}

/// The Psywave roll that deals what Showdown's log shows: the HP the target lost (nothing: a
/// Gen 1 roll of 0), read back through the generation's formula; a knock-out takes the smallest
/// roll that reaches it.
pub(in crate::support::scenario) fn psywave_roll(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    target: PokemonId,
    dealt: u16,
    after: Option<u16>,
    substitutes: &[(PokemonId, Option<u16>)],
) -> u16 {
    let level = state.pokemon(actor).map_or(1, |p| p.level);
    let (min, max) = pokemon_battle_engine::engine::psywave_range(rules, level);
    let damage = |roll: u16| pokemon_battle_engine::engine::psywave_damage(rules, level, roll);
    // A hit on the target's Substitute commits no HP: the boundary frame's Substitute settles
    // it — broken, the smallest roll that breaks it; left standing, the roll it lost.
    if let Some(doll) = substitute_hp(state, target)
        && let Some((_, after)) = substitutes.iter().find(|(id, _)| *id == target)
    {
        return (min..=max)
            .find(|roll| match after {
                None => damage(*roll) >= doll,
                Some(left) => damage(*roll) == doll.saturating_sub(*left),
            })
            .unwrap_or(max);
    }
    // Each hit's own roll, from that hit's HP (a Parental Bond second strike rolls again).
    let Some(after) = after else {
        return min;
    };
    let before = state.pokemon(target).map_or(0, |p| p.hp);
    (min..=max)
        .find(|roll| damage(*roll) == dealt || (after == 0 && damage(*roll) >= before))
        .unwrap_or(max)
}

// ---------------------------------------------------------------------------------------------
// Random stat picks (R166): Acupressure's and Moody's `sample`, read from the stats they named
// ---------------------------------------------------------------------------------------------

/// The stat a `boost:` / `unboost:` label names.
pub(in crate::support::scenario) fn labelled_stat(
    label: &str,
) -> Option<pokemon_battle_engine::state::Stat> {
    pokemon_battle_engine::engine::STAGED_STATS
        .into_iter()
        .find(|stat| stat_changed(label, *stat))
}

/// Acupressure's `sample` over the target's stats below +6 (drawn only with a choice): the
/// index of the stat its boost named.
pub(in crate::support::scenario) fn acupressure_tape(
    state: &BattleState,
    victim: PokemonId,
    oracle: &ActionOracle,
) -> Option<Option<RandomOverride>> {
    let pokemon = state.pokemon(victim)?;
    let candidates: Vec<_> = pokemon_battle_engine::engine::STAGED_STATS
        .into_iter()
        .filter(|stat| pokemon.stages.get(*stat) < 6)
        .collect();
    if candidates.len() < 2 {
        return None;
    }
    let picked = oracle.applied.iter().find_map(|(who, kind)| {
        (who_to_id(state, who) == Some(victim))
            .then(|| labelled_stat(kind))
            .flatten()
    })?;
    let index = candidates.iter().position(|stat| *stat == picked)?;
    Some(Some(RandomOverride::range(
        RandomRequestKind::Sample,
        index as u16,
    )))
}

/// Conversion's (Gen 2-5) or Conversion 2's `sample` over `engine::conversion_candidates` /
/// `conversion2_candidates` (drawn only with a choice): the place of the type the user's
/// `-start|user|typechange|T` names — the first slot with it, which draws the same type.
pub(in crate::support::scenario) fn conversion_tape(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    user: PokemonId,
    target: Option<PokemonId>,
    move_id: MoveId,
    oracle: &ActionOracle,
) -> Option<Option<RandomOverride>> {
    let candidates = if move_id == MoveId::CONVERSION {
        pokemon_battle_engine::engine::conversion_candidates(state, rules, dex, user)
    } else {
        pokemon_battle_engine::engine::conversion2_candidates(state, rules, dex, user, target?)?
    };
    if candidates.len() < 2 {
        return None;
    }
    let shown = oracle
        .typechanges
        .iter()
        .find(|(who, _)| who_to_id(state, who) == Some(user))
        .and_then(|(_, name)| pokemon_battle_engine::dex::PokemonType::from_name(name));
    let index = shown
        .and_then(|type_| candidates.iter().position(|c| *c == type_))
        .unwrap_or(0);
    Some(Some(RandomOverride::range(
        RandomRequestKind::Sample,
        index as u16,
    )))
}

/// Moody and Pickup in the end-of-turn residual (both order 28.2, after every other residual
/// that draws), in the log's order. Moody: each holder that showed `-ability|p|Moody|boost`,
/// fastest first, draws the stat it raised among those below +6, then the one it lowered among
/// those above -6 but that one — read from the two stat changes that follow, in order
/// (Contrary turns them around, the stats stay). Pickup: a holder that showed `-item|p|X|[from]
/// ability: Pickup` drew, among the adjacent Pokémon that used an item up this turn (in
/// `getAllActive` order), the first whose last item is X — when there were several; the one it
/// took no longer counts for a later Pickup.
/// Moody's and Pickup's draws in the log's order, each with its holder and its residual handler:
/// `residual_tape` puts them among the other residual decisions by the handlers' order and
/// speed (a faster Moody holder draws before a slower Harvest holder's roll, DESIGN.md R-M8-92).
pub(in crate::support::scenario) fn moody_tape(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &pokemon_battle_engine::dex::ResolvedDex,
    oracle_frame: &Value,
) -> Vec<(PokemonId, ResidualKind, RandomOverride)> {
    let events = oracle_frame["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // Each holder's stat changes in the log's order, with whether each was a rise (`boost`);
    // a Pickup holder's with the item it picked up instead. Moody's candidate lists are built
    // from the holder's stages **as its handler runs** (§20.2), so the walk below keeps the
    // residual's own `boost`/`unboost` events applied on top of the frame's state.
    type MoodyPick = (
        PokemonId,
        Vec<(bool, pokemon_battle_engine::state::Stat)>,
        pokemon_battle_engine::state::StatStages,
    );
    let mut live: Vec<(PokemonId, pokemon_battle_engine::state::StatStages)> = state
        .all_pokemon()
        .iter()
        .map(|pokemon| (pokemon.id(), pokemon.stages))
        .collect();
    let mut picks: Vec<MoodyPick> = Vec::new();
    let mut pickups: Vec<(usize, PokemonId, String)> = Vec::new();
    let mut in_residual = false;
    let mut reading: Option<usize> = None;
    for event in &events {
        if event["kind"] == "residual" {
            in_residual = true;
            continue;
        }
        if !in_residual {
            continue;
        }
        // The residual's own stat changes, in the order they happened, for every Pokémon (not
        // only the one being read): Moody's filters see them.
        let kind = event["kind"].as_str().unwrap_or("");
        if (kind == "boost" || kind == "unboost")
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
            && let Some(id) = who_to_id(state, &who)
            && let Some(stat) =
                labelled_stat(&format!("{kind}:{}", event["stat"].as_str().unwrap_or("")))
            && let Some(amount) = event["amount"].as_i64()
            && let Some(entry) = live.iter_mut().find(|(who, _)| *who == id)
        {
            let delta = amount as i8 * if kind == "boost" { 1 } else { -1 };
            entry.1.set(stat, (entry.1.get(stat) + delta).clamp(-6, 6));
        }
        if event["kind"] == "item"
            && let Some(args) = event["args"].as_array()
            && args.get(2).and_then(Value::as_str) == Some("[from] ability: Pickup")
            && let (Some(id), Some(item)) = (
                args.first()
                    .and_then(who_from_text)
                    .and_then(|who| who_to_id(state, &who)),
                args.get(1).and_then(Value::as_str),
            )
        {
            pickups.push((picks.len(), id, item.to_string()));
            reading = None;
            continue;
        }
        if event["kind"] == "ability"
            && let Some(args) = event["args"].as_array()
            && args.get(1).and_then(Value::as_str) == Some("Moody")
            && let Some(id) = args
                .first()
                .and_then(who_from_text)
                .and_then(|who| who_to_id(state, &who))
        {
            let stages = live
                .iter()
                .find(|(who, _)| *who == id)
                .map(|(_, stages)| *stages)
                .unwrap_or_default();
            picks.push((id, Vec::new(), stages));
            reading = Some(picks.len() - 1);
            continue;
        }
        let Some(current) = reading else {
            continue;
        };
        let kind = event["kind"].as_str().unwrap_or("");
        if (kind == "boost" || kind == "unboost")
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
            && who_to_id(state, &who) == Some(picks[current].0)
            && let Some(stat) =
                labelled_stat(&format!("{kind}:{}", event["stat"].as_str().unwrap_or("")))
        {
            picks[current].1.push((kind == "boost", stat));
        } else {
            reading = None;
        }
    }
    // Pickup's draws, each placed before the Moody pick that followed it in the log.
    let mut taken: Vec<PokemonId> = Vec::new();
    let mut pickup_draws: Vec<(usize, PokemonId, RandomOverride)> = Vec::new();
    for (before_pick, holder, item) in pickups {
        let Some(position) = state.active_position(holder, rules.topology()) else {
            continue;
        };
        let topology = rules.topology();
        let adjacent: Vec<PokemonId> = topology
            .adjacent_allies(position)
            .into_iter()
            .chain(topology.adjacent_foes(position))
            .filter_map(|position| state.pokemon_at_position(position, topology))
            .collect();
        let candidates: Vec<PokemonId> = [SideId::P1, SideId::P2]
            .into_iter()
            .flat_map(|side| state.side(side).active.iter().copied().flatten())
            .filter(|id| {
                adjacent.contains(id)
                    && !taken.contains(id)
                    && state.pokemon(*id).is_some_and(|p| {
                        !p.is_fainted()
                            && p.history.last_item.is_some()
                            && p.history.used_item_this_turn
                    })
            })
            .collect();
        let Some(index) = candidates.iter().position(|id| {
            state
                .pokemon(*id)
                .and_then(|p| p.history.last_item)
                .and_then(|last| dex.item_by_id(last))
                .is_some_and(|last| last.name == item)
        }) else {
            continue;
        };
        taken.push(candidates[index]);
        if candidates.len() > 1 {
            pickup_draws.push((
                before_pick,
                holder,
                RandomOverride::range(RandomRequestKind::Sample, index as u16),
            ));
        }
    }
    let accuracy_evasion = rules.conditions().moody_draws_accuracy_evasion;
    let stats = pokemon_battle_engine::effects::abilities::moody_stats(accuracy_evasion);
    // The picks in the log's order: the order the holders' residuals ran in (by their speed at
    // the time, ties already planned by `residual_tie_tape`).
    let mut tape = Vec::new();
    let pick_count = picks.len();
    for (pick, (id, named, stages)) in picks.into_iter().enumerate() {
        tape.extend(
            pickup_draws
                .iter()
                .filter(|(before_pick, _, _)| *before_pick == pick)
                .map(|(_, holder, draw)| (*holder, ResidualKind::Pickup, *draw)),
        );
        let Some(pokemon) = state.pokemon(id) else {
            continue;
        };
        let _ = stats;
        let raisable = pokemon_battle_engine::effects::abilities::raisable(
            |stat| stages.get(stat),
            accuracy_evasion,
        );
        // The rise and the drop, told apart by their direction (Contrary turns both around):
        // with nothing left to raise, the only change shown is the drop.
        let contrary = pokemon_battle_engine::engine::ability_active(state, rules, pokemon)
            == Some(pokemon_battle_engine::ids::AbilityId::CONTRARY);
        let raised = named
            .iter()
            .find(|(up, _)| *up != contrary)
            .map(|(_, stat)| *stat);
        let lowered = named
            .iter()
            .find(|(up, _)| *up == contrary)
            .map(|(_, stat)| *stat);
        if raisable.len() > 1
            && let Some(index) = raised.and_then(|r| raisable.iter().position(|s| *s == r))
        {
            tape.push((
                id,
                ResidualKind::Moody,
                RandomOverride::range(RandomRequestKind::Sample, index as u16),
            ));
        }
        let lowerable = pokemon_battle_engine::effects::abilities::lowerable(
            |stat| stages.get(stat),
            accuracy_evasion,
            raised,
        );
        if lowerable.len() > 1
            && let Some(index) = lowered.and_then(|l| lowerable.iter().position(|s| *s == l))
        {
            tape.push((
                id,
                ResidualKind::Moody,
                RandomOverride::range(RandomRequestKind::Sample, index as u16),
            ));
        }
    }
    // The Pickups after the last Moody pick.
    tape.extend(
        pickup_draws
            .iter()
            .filter(|(before_pick, _, _)| *before_pick == pick_count)
            .map(|(_, holder, draw)| (*holder, ResidualKind::Pickup, *draw)),
    );
    tape
}
