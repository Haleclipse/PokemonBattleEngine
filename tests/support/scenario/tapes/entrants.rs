//! The entrants' and the leads' ability draws: Frisk, Forewarn, Trace.

use pokemon_battle_engine::dex::{ResolvedDex, ResolvedMove};
use pokemon_battle_engine::engine::TraceEvent;
use pokemon_battle_engine::ids::{MoveId, PokemonId, SideId};
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{ActionOracle, Compiled, label_to_id};
use crate::support::scenario::plan::{TargetFate, who_to_id};
use crate::support::scenario::tapes::ties::lead_order;

/// The Pokémon a step brought in, in order.
pub(in crate::support::scenario) fn entrants(events: &[TraceEvent]) -> Vec<PokemonId> {
    events
        .iter()
        .filter_map(|event| match event {
            TraceEvent::Switched { incoming, .. } => Some(*incoming),
            _ => None,
        })
        .collect()
}

/// The leads in the order their Frisk lines come (Showdown runs the leads' switch-ins fastest
/// first); the ones without a line last.
pub(in crate::support::scenario) fn frisk_order(
    compiled: &Compiled,
    state: &BattleState,
    initial: &Value,
) -> Vec<PokemonId> {
    let named: Vec<PokemonId> = frisk_reveals(compiled, state, initial)
        .into_iter()
        .filter_map(|(holder, _)| holder)
        .collect();
    let mut leads: Vec<PokemonId> = [SideId::P1, SideId::P2]
        .into_iter()
        .flat_map(|side| state.side(side).active.iter().flatten().copied())
        .collect();
    leads.sort_by_key(|lead| named.iter().position(|n| n == lead).unwrap_or(usize::MAX));
    leads
}

/// The oracle's Frisk lines in a frame: who frisked (`[of]`) and the item named.
pub(in crate::support::scenario) fn frisk_reveals(
    compiled: &Compiled,
    state: &BattleState,
    oracle_frame: &Value,
) -> Vec<(
    Option<PokemonId>,
    Option<pokemon_battle_engine::ids::ItemId>,
)> {
    oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "item")
        .filter_map(|event| {
            let args: Vec<&str> = event["args"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            if !args.contains(&"[from] ability: Frisk") {
                return None;
            }
            let holder = args
                .iter()
                .find_map(|arg| arg.strip_prefix("[of] "))
                .and_then(|text| who_from_text(&Value::from(text)))
                .and_then(|who| label_to_id(compiled, &who).or_else(|| who_to_id(state, &who)));
            let item = args
                .get(1)
                .and_then(|name| compiled.dex.item_by_name(name))
                .map(|item| item.id);
            Some((holder, item))
        })
        .collect()
}

/// The ability draws the initial frame's leads make, in the order the engine asks them: the
/// frame's Trace copies, Forewarn warnings (R-M8-103) and Frisk reveals in their log order — a
/// lead whose Trace copied a Frisk draws twice, the copy's `Start` running at once (Gen 4-5,
/// DESIGN.md R251). All are `Sample`s, so planning them in the wrong order would silently pick
/// another candidate. A Gen 4-5 Frisk that found nothing shows no line but still draws
/// (`side.randomFoe()`): a foe holding nothing, in its holder's turn among the leads (DESIGN.md
/// R-M8-84).
pub(in crate::support::scenario) fn lead_ability_tape(
    compiled: &Compiled,
    state: &BattleState,
    leads: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<RandomOverride> {
    let id = |text: &str| {
        who_from_text(&Value::from(text))
            .and_then(|who| label_to_id(compiled, &who).or_else(|| who_to_id(state, &who)))
    };
    let frisk_draws = compiled.rules.conditions().frisk_one_random_foe;
    let foes_of = |seen: &BattleState, holder: PokemonId| -> Vec<PokemonId> {
        let Some(side) = seen.pokemon(holder).map(|pokemon| pokemon.side) else {
            return Vec::new();
        };
        seen.side(side.other())
            .active
            .iter()
            .flatten()
            .copied()
            .filter(|foe| seen.pokemon(*foe).is_some_and(|p| !p.is_fainted()))
            .collect()
    };
    let mut seen = state.clone();
    // Each draw with the lead that makes it, in log order.
    let mut draws: Vec<(PokemonId, RandomOverride)> = Vec::new();
    let mut frisked: Vec<PokemonId> = Vec::new();
    let mut traced_frisk: Vec<PokemonId> = Vec::new();
    for event in oracle_frame["events"].as_array().into_iter().flatten() {
        let kind = event["kind"].as_str().unwrap_or("");
        let args: Vec<&str> = event["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let trace = args.contains(&"[from] ability: Trace");
        let frisk = args.contains(&"[from] ability: Frisk");
        if kind == "ability" && trace {
            let (Some(holder), Some(foe)) = (
                args.first().and_then(|text| id(text)),
                args.iter()
                    .find_map(|arg| arg.strip_prefix("[of] "))
                    .and_then(id),
            ) else {
                continue;
            };
            if leads.contains(&holder) {
                let candidates =
                    pokemon_battle_engine::engine::trace_candidates(&seen, &compiled.rules, holder);
                if candidates.len() >= 2
                    && let Some(index) = candidates.iter().position(|c| *c == foe)
                {
                    draws.push((
                        holder,
                        RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
                    ));
                }
                if args.get(1) == Some(&"Frisk") {
                    traced_frisk.push(holder);
                }
            }
            // The copy is made however the draw went: a foe the next lead's Trace may copy.
            if let Some(copied) = args
                .get(1)
                .and_then(|name| compiled.dex.ability_by_name(name))
                && let Some(pokemon) = seen.pokemon_mut(holder)
            {
                pokemon.change_ability(copied.id);
            }
        } else if kind == "transform" {
            // Imposter's copy as the leads come in (`-transform|USER|TARGET`): a lead whose
            // Trace looks after it sees the ability the user took (DESIGN.md R-M9-23), and one
            // whose Forewarn looks after it the moves it took (R-M11-163).
            if let (Some(user), Some(target)) = (
                args.first().and_then(|text| id(text)),
                args.get(1).and_then(|text| id(text)),
            ) && let Some((ability, moves)) = seen.pokemon(target).map(|target| {
                (
                    pokemon_battle_engine::engine::raw_ability(target),
                    target.move_slots().to_vec(),
                )
            }) && let Some(pokemon) = seen.pokemon_mut(user)
            {
                pokemon.change_ability(ability);
                pokemon.moves = moves.into();
                pokemon.move_overlay = None;
            }
        } else if kind == "activate"
            && let Some((holder, draw)) = forewarn_draw(compiled, &seen, &args)
            && leads.contains(&holder)
        {
            draws.push((holder, draw));
        } else if kind == "item" && frisk && frisk_draws {
            let Some(holder) = args
                .iter()
                .find_map(|arg| arg.strip_prefix("[of] "))
                .and_then(id)
            else {
                continue;
            };
            if !leads.contains(&holder) {
                continue;
            }
            frisked.push(holder);
            let foes = foes_of(&seen, holder);
            if foes.len() < 2 {
                continue;
            }
            let named = args
                .get(1)
                .and_then(|name| compiled.dex.item_by_name(name))
                .map(|item| item.id);
            let index = foes
                .iter()
                .position(|foe| seen.pokemon(*foe).and_then(|p| p.held_item) == named)
                .unwrap_or(0);
            draws.push((
                holder,
                RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
            ));
        }
    }
    if frisk_draws {
        for &holder in leads {
            let native = state.pokemon(holder).is_some_and(|pokemon| {
                pokemon_battle_engine::engine::ability_active(state, &compiled.rules, pokemon)
                    == Some(pokemon_battle_engine::ids::AbilityId::FRISK)
            });
            if !(native || traced_frisk.contains(&holder)) || frisked.contains(&holder) {
                continue;
            }
            let foes = foes_of(&seen, holder);
            if foes.len() < 2 {
                continue;
            }
            let index = foes
                .iter()
                .position(|foe| seen.pokemon(*foe).is_some_and(|p| p.held_item.is_none()))
                .unwrap_or(0);
            draws.push((
                holder,
                RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
            ));
        }
    }
    // The leads start fastest first, the ties as Showdown reported them (`lead_tie_tape`); a
    // lead's own draws keep their order.
    let order = lead_order(compiled, Some(oracle_frame));
    draws.sort_by_key(|(holder, _)| order.iter().position(|lead| lead == holder));
    draws.into_iter().map(|(_, draw)| draw).collect()
}

/// Forewarn's draw (`sample` among the foes' strongest moves, two or more) that the frame's
/// `-activate|holder|ability: Forewarn|<move>|[of] <foe>` (`args`) shows: the holder and the
/// candidate it names, optional like Trace's (R-M8-103). The gen4 mod names no foe: the first
/// candidate with that move stands for it — they warn alike (R-M8-138).
pub(in crate::support::scenario) fn forewarn_draw(
    compiled: &Compiled,
    state: &BattleState,
    args: &[&str],
) -> Option<(PokemonId, RandomOverride)> {
    let id = |text: &str| {
        who_from_text(&Value::from(text))
            .and_then(|who| label_to_id(compiled, &who).or_else(|| who_to_id(state, &who)))
    };
    forewarn_pick(&compiled.rules, &compiled.dex, state, args, id)
}

/// `forewarn_draw`'s reading, the line's Pokémon named through `id`.
pub(in crate::support::scenario) fn forewarn_pick(
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    state: &BattleState,
    args: &[&str],
    id: impl Fn(&str) -> Option<PokemonId>,
) -> Option<(PokemonId, RandomOverride)> {
    if args.get(1) != Some(&"ability: Forewarn") {
        return None;
    }
    let holder = args.first().and_then(|text| id(text))?;
    let foe = args
        .iter()
        .find_map(|arg| arg.strip_prefix("[of] "))
        .and_then(&id);
    let named = dex.move_by_name(args.get(2)?)?.id;
    let candidates = pokemon_battle_engine::engine::forewarn_candidates(state, rules, holder);
    if candidates.len() < 2 {
        return None;
    }
    let index = candidates
        .iter()
        .position(|c| c.0 == named && foe.is_none_or(|foe| c.1 == foe))?;
    Some((
        holder,
        RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
    ))
}

/// Forewarn's draws for the holders among `entrants` (`forewarn_draw`), `state` the engine's
/// once they are in.
pub(in crate::support::scenario) fn forewarn_draws(
    compiled: &Compiled,
    state: &BattleState,
    entrants: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<(PokemonId, RandomOverride)> {
    oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "activate")
        .filter_map(|event| {
            let args: Vec<&str> = event["args"]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .collect();
            forewarn_draw(compiled, state, &args)
        })
        .filter(|(holder, _)| entrants.contains(holder))
        .collect()
}

/// Gen 4-5 Frisk's foe (`side.randomFoe()`: a `Sample` among two foes or more) for each Frisk
/// holder among `entrants`: the first foe holding the item the oracle's `-item||<item>|[from]
/// ability: Frisk|[of] <holder>` names — or, without that line, one holding nothing. `state`
/// is the engine's once they are in. Optional, and put before the entry berries: a berry eaten
/// on the hazards comes before the ability, one eaten at the item's turn after it.
pub(in crate::support::scenario) fn frisk_draws(
    compiled: &Compiled,
    state: &BattleState,
    entrants: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<(PokemonId, RandomOverride)> {
    if !compiled.rules.conditions().frisk_one_random_foe {
        return Vec::new();
    }
    let revealed = frisk_reveals(compiled, state, oracle_frame);
    entrants
        .iter()
        .filter_map(|&holder| {
            let pokemon = state.pokemon(holder)?;
            if pokemon_battle_engine::engine::ability_active(state, &compiled.rules, pokemon)
                != Some(pokemon_battle_engine::ids::AbilityId::FRISK)
            {
                return None;
            }
            let foes: Vec<PokemonId> = state
                .side(pokemon.side.other())
                .active
                .iter()
                .flatten()
                .copied()
                .filter(|foe| state.pokemon(*foe).is_some_and(|p| !p.is_fainted()))
                .collect();
            if foes.len() < 2 {
                return None;
            }
            let named = revealed
                .iter()
                .find(|(by, _)| *by == Some(holder))
                .and_then(|(_, item)| *item);
            let index = foes
                .iter()
                .position(|foe| state.pokemon(*foe).and_then(|p| p.held_item) == named)
                .unwrap_or(0);
            Some((
                holder,
                RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
            ))
        })
        .collect()
}

/// Gen 4-5 Frisk starting as the action's move hands it over (R-M11-123): its foe drawn among
/// two or more (`side.randomFoe()`, a `Sample`) — the one holding the item the action's
/// `-item||<item>|[from] ability: Frisk|[of] <holder>` line names (`ActionOracle::frisked`), or,
/// with no line after a Transform that copied Frisk, one holding nothing (optional: the copy
/// may not have started).
pub(in crate::support::scenario) fn handed_over_frisk_draws(
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    state: &BattleState,
    actor: PokemonId,
    move_def: Option<&ResolvedMove>,
    fates: &[(Option<PokemonId>, TargetFate)],
    oracle: &ActionOracle,
) -> Vec<RandomOverride> {
    if !rules.conditions().frisk_one_random_foe {
        return Vec::new();
    }
    let foes_of = |holder: PokemonId| -> Vec<PokemonId> {
        let Some(side) = state.pokemon(holder).map(|p| p.side.other()) else {
            return Vec::new();
        };
        state
            .side(side)
            .active
            .iter()
            .flatten()
            .copied()
            .filter(|foe| state.pokemon(*foe).is_some_and(|p| !p.is_fainted()))
            .collect()
    };
    let mut draws = Vec::new();
    let mut named = Vec::new();
    for (who, item) in &oracle.frisked {
        let Some(holder) = who_to_id(state, who) else {
            continue;
        };
        named.push(holder);
        let foes = foes_of(holder);
        if foes.len() < 2 {
            continue;
        }
        let item = dex.item_by_name(item).map(|item| item.id);
        let index = foes
            .iter()
            .position(|foe| state.pokemon(*foe).and_then(|p| p.held_item) == item)
            .unwrap_or(0);
        draws.push(RandomOverride::range(
            RandomRequestKind::Sample,
            index as u16,
        ));
    }
    let frisk = pokemon_battle_engine::ids::AbilityId::FRISK;
    let copied_frisk = move_def.is_some_and(|m| m.id == MoveId::TRANSFORM)
        && !named.contains(&actor)
        && state
            .pokemon(actor)
            .is_some_and(|user| pokemon_battle_engine::engine::raw_ability(user) != frisk)
        && fates
            .iter()
            .find_map(|(target, fate)| (*fate == TargetFate::Hit).then_some(*target).flatten())
            .and_then(|target| state.pokemon(target))
            .is_some_and(|target| pokemon_battle_engine::engine::raw_ability(target) == frisk);
    if copied_frisk {
        let foes = foes_of(actor);
        if foes.len() >= 2
            && let Some(index) = foes
                .iter()
                .position(|foe| state.pokemon(*foe).is_some_and(|p| p.held_item.is_none()))
        {
            draws.push(RandomOverride::range(RandomRequestKind::Sample, index as u16).optional());
        }
    }
    draws
}

/// The entrants' switch-in ability draws (Trace's foe, Frisk's), in the order the engine runs
/// their switch-ins: fastest first (`engine::entry_speed`), one entrant's own draws in their
/// order (a Trace that copied Frisk draws for the copy after its own). Both are `Sample`s, so
/// a fixed Frisk-then-Trace order picked the other's foe whenever the Trace holder was the
/// faster (DESIGN.md R-M8-92). A Trace already on the field that seeks as a foe comes in looks
/// after the switch-ins, in the log's order.
pub(in crate::support::scenario) fn entrant_ability_tape(
    compiled: &Compiled,
    before: &BattleState,
    state: &BattleState,
    entrants: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<RandomOverride> {
    let (mut entering, seeking): (Vec<_>, Vec<_>) =
        trace_draws(compiled, before, state, entrants, oracle_frame)
            .into_iter()
            .partition(|(holder, _)| entrants.contains(holder));
    entering.extend(frisk_draws(compiled, state, entrants, oracle_frame));
    entering.extend(forewarn_draws(compiled, state, entrants, oracle_frame));
    // The engine orders them as they come in, before any switch-in runs: an Imposter the step
    // left transformed had its own Speed then, not its target's (R-M11-199).
    let mut at_entry = state.clone();
    for entrant in entrants {
        if let Some(pokemon) = at_entry.pokemon_mut(*entrant) {
            pokemon.transform = None;
        }
    }
    entering.sort_by_key(|(holder, _)| {
        std::cmp::Reverse(pokemon_battle_engine::engine::entry_speed(
            &at_entry,
            &compiled.rules,
            *holder,
        ))
    });
    entering
        .into_iter()
        .chain(seeking)
        .map(|(_, draw)| draw)
        .collect()
}

/// Whether the frame shows Forewarn naming a move.
pub(in crate::support::scenario) fn forewarns(oracle_frame: &Value) -> bool {
    oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|event| event["kind"] == "activate" && event["args"][1] == "ability: Forewarn")
}

/// Whether the frame shows Trace copying an ability.
pub(in crate::support::scenario) fn traces(oracle_frame: &Value) -> bool {
    oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|event| {
            event["kind"] == "ability"
                && event["args"]
                    .as_array()
                    .is_some_and(|args| args.iter().any(|arg| arg == "[from] ability: Trace"))
        })
}

/// Trace's foe (`this.sample(possibleTargets)`: a `Sample` among two foes or more, R237) for
/// each of the frame's `-ability|<holder>|<ability>|…|[from] ability: Trace|[of] <foe>` lines,
/// in order, whose holder looks in this step — one of its `entrants`, or a holder still seeking
/// in `before` (a foe came in): the foe's place among `engine::trace_candidates` on the field
/// as that Trace saw it — `state` (the engine's once the step's entrants are in) with the
/// earlier lines' copies made, since a Trace that copied an ability is a foe the next Trace may
/// copy (DESIGN.md R251). A line an earlier step already settled draws nothing here.
/// Optional: the step may not be the one Trace looks in.
pub(in crate::support::scenario) fn trace_tape(
    compiled: &Compiled,
    before: &BattleState,
    state: &BattleState,
    entrants: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<RandomOverride> {
    trace_draws(compiled, before, state, entrants, oracle_frame)
        .into_iter()
        .map(|(_, draw)| draw)
        .collect()
}

/// `trace_tape`'s draws, each with its Trace holder.
pub(in crate::support::scenario) fn trace_draws(
    compiled: &Compiled,
    before: &BattleState,
    state: &BattleState,
    entrants: &[PokemonId],
    oracle_frame: &Value,
) -> Vec<(PokemonId, RandomOverride)> {
    let id = |text: &str| {
        who_from_text(&Value::from(text))
            .and_then(|who| label_to_id(compiled, &who).or_else(|| who_to_id(state, &who)))
    };
    let lines: Vec<Vec<&str>> = oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "ability")
        .map(|event| {
            event["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
        })
        .filter(|args| args.contains(&"[from] ability: Trace"))
        .collect();
    let mut seen = state.clone();
    // A holder whose line comes later still holds Trace as the earlier ones look — no foe to
    // copy (`notrace`) — whatever it copied by the end of the step (R-M11-218).
    for holder in lines
        .iter()
        .filter_map(|args| args.first().and_then(|text| id(text)))
    {
        if let Some(pokemon) = seen.pokemon_mut(holder) {
            pokemon.change_ability(pokemon_battle_engine::ids::AbilityId::TRACE);
        }
    }
    let mut tape = Vec::new();
    for args in lines {
        let (Some(holder), Some(foe)) = (
            args.first().and_then(|text| id(text)),
            args.iter()
                .find_map(|arg| arg.strip_prefix("[of] "))
                .and_then(id),
        ) else {
            continue;
        };
        let looks = entrants.contains(&holder)
            || before
                .pokemon(holder)
                .is_some_and(|pokemon| pokemon.ability_state.trace_seek);
        let candidates =
            pokemon_battle_engine::engine::trace_candidates(&seen, &compiled.rules, holder);
        // The field as an entrant's Trace first looked at it: a foe that comes in later in the
        // step is not there yet, the Pokémon it replaces still is.
        let mut at_entry = seen.clone();
        if let Some(at) = entrants.iter().position(|entrant| *entrant == holder) {
            for later in &entrants[at + 1..] {
                let Some(side) = at_entry.pokemon(*later).map(|pokemon| pokemon.side) else {
                    continue;
                };
                let Some(slot) = at_entry
                    .side(side)
                    .active
                    .iter()
                    .position(|occupant| *occupant == Some(*later))
                else {
                    continue;
                };
                let previous = before.side(side).active.get(slot).copied().flatten();
                at_entry.side_mut(side).active[slot] = previous;
            }
        }
        let first_look =
            pokemon_battle_engine::engine::trace_candidates(&at_entry, &compiled.rules, holder);
        // The line names a foe not there at that first look: Trace drew a foe whose ability
        // `setAbility` refuses (Gen 9 Gulp Missile: `cantsuppress` without `notrace`) and kept
        // looking, to copy the named foe at an `Update` once it had come in. It looked twice
        // before: as it started, and at the `Update` that closes its switch — the same foe
        // each time.
        if looks && entrants.contains(&holder) && !first_look.contains(&foe) {
            if first_look.len() >= 2
                && let Some(index) = first_look.iter().position(|candidate| {
                    at_entry.pokemon(*candidate).is_some_and(|pokemon| {
                        compiled
                            .rules
                            .conditions()
                            .cant_suppress
                            .contains(&pokemon_battle_engine::engine::raw_ability(pokemon))
                    })
                })
            {
                for _ in 0..2 {
                    tape.push((
                        holder,
                        RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
                    ));
                }
            }
            // The foe came in later in the step: the copy is this step's too, from the field
            // the step leaves (otherwise a later step's, where the holder still seeks).
            if !candidates.contains(&foe) {
                continue;
            }
        }
        if looks
            && candidates.len() >= 2
            && let Some(index) = candidates.iter().position(|c| *c == foe)
        {
            tape.push((
                holder,
                RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
            ));
        }
        if let Some(copied) = args
            .get(1)
            .and_then(|name| compiled.dex.ability_by_name(name))
            && let Some(pokemon) = seen.pokemon_mut(holder)
        {
            pokemon.change_ability(copied.id);
        }
    }
    tape
}
