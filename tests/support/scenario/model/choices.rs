//! A script's choices read against the battle as it stands: the targets, the switches, the
//! position swaps and the drags.

use pokemon_battle_engine::engine::{
    ActionChoice, MechanicChoice, SideChoice, SlotChoice, TraceEvent,
};
use pokemon_battle_engine::ids::{MoveSlot, PokemonId, SideId};
use pokemon_battle_engine::rules::{DeclaredTarget, TargetPattern};
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::flush_trace;
use crate::support::{Compiled, Who};

/// The engine id of the Pokémon Showdown calls `who` (by side and the name it gives it).
pub(in crate::support::scenario) fn label_to_id(
    compiled: &Compiled,
    who: &Who,
) -> Option<PokemonId> {
    let side = who.side.min(1);
    compiled.names[side]
        .iter()
        .position(|label| *label == who.name)
        .map(|index| compiled.teams[side][index])
}

/// A `move` choice's move (an index or a name) and its target: Showdown reads a trailing
/// `[-+]1..3` as the target location (except in Conversion 2's name).
pub(in crate::support::scenario) fn split_move_choice(text: &str) -> (String, Option<i32>) {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    if pokemon_battle_engine::data::to_id(text) == "conversion2" {
        return (text.to_owned(), None);
    }
    let target = match words.as_slice() {
        [_, .., last] => last.parse::<i32>().ok().filter(|t| {
            (1..=3).contains(&t.abs()) && last.trim_start_matches(['-', '+']).len() == 1
        }),
        _ => None,
    };
    if target.is_some() {
        words.pop();
    }
    (words.join(" "), target)
}

/// The 1-based party index a `switch` names: a number in Showdown's current party order, or a
/// Pokémon's label (Showdown `chooseSwitch` matches the name, case-insensitive), which stays
/// valid whatever the party order — the form `tools/minimize.py` rewrites scripts into.
pub(in crate::support::scenario) fn switch_index(
    compiled: &Compiled,
    side: SideId,
    text: &str,
) -> usize {
    if let Ok(n) = text.parse::<usize>() {
        return n;
    }
    let index = side.index();
    let id = compiled.labels[index]
        .iter()
        .position(|label| label.eq_ignore_ascii_case(text))
        .map(|at| compiled.teams[index][at])
        .unwrap_or_else(|| panic!("switch to an unknown Pokémon: {text}"));
    compiled.party[index]
        .iter()
        .position(|p| *p == id)
        .expect("labelled Pokémon in the party")
        + 1
}

/// Resolves `switch N` the way Showdown does and records the swap it will cause: the newcomer
/// takes the party index of the Pokémon in `slot`. Showdown's party starts with the Pokémon of
/// each slot, a fainted one too until it is replaced (`switchIn` swaps them), so index `slot`
/// is the one it leaves — the engine's slot is already empty after a faint.
pub(in crate::support::scenario) fn take_switch_target(
    compiled: &mut Compiled,
    side: SideId,
    slot: usize,
    n: usize,
) -> PokemonId {
    let party = &mut compiled.party[side.index()];
    let target = party[n - 1];
    party.swap(slot, n - 1);
    compiled
        .pending_swaps
        .push((side.index(), slot, n - 1, target, true));
    target
}

/// Ally Switch traded the two active Pokémon's places (`TraceEvent::PositionsSwapped`): Showdown's
/// `swapPosition` swaps them in `side.pokemon` too, whose order `switch N` counts in (DESIGN.md
/// R-M8-56).
pub(in crate::support::scenario) fn follow_position_swaps(compiled: &mut Compiled, from: usize) {
    let sides: Vec<SideId> = compiled.engine.trace().events()[from..]
        .iter()
        .filter_map(|event| match event {
            TraceEvent::PositionsSwapped { side, .. } => Some(*side),
            _ => None,
        })
        .collect();
    for side in sides {
        compiled.party[side.index()].swap(0, 1);
    }
}

/// A drag outside an action (the residual's, R-M8-141) swaps the Showdown party order like any
/// switch — an action's drag swaps as its decision is planned.
pub(in crate::support::scenario) fn follow_drags(compiled: &mut Compiled, from: usize) {
    let drags: Vec<(PokemonId, PokemonId)> = compiled.engine.trace().events()[from..]
        .iter()
        .filter_map(|event| match event {
            TraceEvent::DraggedOut { target, incoming } => Some((*target, *incoming)),
            _ => None,
        })
        .collect();
    for (outgoing, incoming) in drags {
        let Some(side) = compiled.engine.state().pokemon(incoming).map(|p| p.side) else {
            continue;
        };
        let party = &mut compiled.party[side.index()];
        if let (Some(from), Some(to)) = (
            party.iter().position(|p| *p == outgoing),
            party.iter().position(|p| *p == incoming),
        ) {
            party.swap(from, to);
        }
    }
}

/// The residual's drags (a Red Card a foreseen attack's hit set off, R-M8-141): after the
/// residual the engine drags in with a RandomTarget decision among the healthy bench in team
/// order (none when the bench has one Pokémon); the frame's `drag` after the residual names who
/// came in.
pub(in crate::support::scenario) fn residual_drag_tape(
    compiled: &Compiled,
    state: &BattleState,
    oracle_frame: &Value,
) -> Vec<RandomOverride> {
    oracle_frame["events"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .skip_while(|event| event["kind"] != "residual")
        .filter(|event| event["kind"] == "drag")
        .filter_map(|event| {
            let who = serde_json::from_value::<Who>(event["pokemon"].clone()).ok()?;
            let entrant = label_to_id(compiled, &who)?;
            let side = if who.side == 0 {
                SideId::P1
            } else {
                SideId::P2
            };
            let bench = state.healthy_bench(side);
            let index = bench.iter().position(|id| *id == entrant)?;
            (bench.len() > 1)
                .then(|| RandomOverride::range(RandomRequestKind::RandomTarget, index as u16))
        })
        .collect()
}

/// Undoes the party swaps of switches that did not happen by the boundary (the engine's trace
/// since `from` has no `Switched` bringing that Pokémon in). One still queued, the turn paused
/// for a mid-turn request (an Eject Pack's replacement), stays pending unmade: Showdown's party
/// has not swapped yet, and the replacement's `switch N` counts in the order before it. It is
/// made once the switch happens, into its slot (R-M8-124, R-M11-142).
pub(in crate::support::scenario) fn settle_party_swaps(compiled: &mut Compiled, from: usize) {
    // `from` counts in the battle's log (`Compiled::log`): the boundary's events, every engine's.
    flush_trace(compiled);
    let swaps = std::mem::take(&mut compiled.pending_swaps);
    let queued = compiled.engine.pending_switch_ins();
    for (side, a, b, incoming, made) in swaps.into_iter().rev() {
        if queued.contains(&incoming) {
            if made {
                compiled.party[side].swap(a, b);
            }
            compiled
                .pending_swaps
                .insert(0, (side, a, b, incoming, false));
            continue;
        }
        let side_id = if side == 0 { SideId::P1 } else { SideId::P2 };
        let slot = compiled.rules.topology().position(side_id, a as u8);
        let switched_in = compiled.log[from.min(compiled.log.len())..]
            .iter()
            .any(|event| match event {
                TraceEvent::Switched {
                    incoming: pokemon,
                    position,
                    ..
                } => *pokemon == incoming && (made || Some(*position) == slot),
                _ => false,
            });
        match (made, switched_in) {
            (true, false) => compiled.party[side].swap(a, b),
            // Showdown `switchIn`: the newcomer trades places with the slot's Pokémon.
            (false, true) => {
                let party = &mut compiled.party[side];
                if let Some(at) = party.iter().position(|pokemon| *pokemon == incoming) {
                    party.swap(a, at);
                }
            }
            _ => {}
        }
    }
}

/// Showdown's target number for `move N T`: positive counts the foe's positions from the
/// left, negative the user's own side; absent means the move needs none (or picks by default).
pub(in crate::support::scenario) fn declared_target(
    compiled: &Compiled,
    side: SideId,
    target: Option<i32>,
    pattern: TargetPattern,
) -> Option<DeclaredTarget> {
    let topology = compiled.rules.topology();
    match target {
        Some(t) if t > 0 => topology
            .position(side.other(), (t - 1) as u8)
            .map(DeclaredTarget),
        Some(t) if t < 0 => topology.position(side, (-t - 1) as u8).map(DeclaredTarget),
        // No target in the script: a foe-directed move aims at the first foe; a move that needs
        // (or may take) an ally is left without one, as Showdown's singles choice leaves it,
        // and the engine resolves it (`TargetingRules::resolve`: the user, or no target).
        _ => match pattern {
            TargetPattern::SelectedAny
            | TargetPattern::SelectedAdjacent
            | TargetPattern::SelectedFoe
            | TargetPattern::SelectedAdjacentFoe => {
                topology.position(side.other(), 0).map(DeclaredTarget)
            }
            _ => None,
        },
    }
}

/// The gimmick suffix of a move choice (`move 1 terastallize`), as `MechanicChoice`
/// (DESIGN.md §44.8): Showdown's `chooseMove` event suffix, stripped off the slot text.
pub(in crate::support::scenario) fn split_mechanic(
    choice: &str,
) -> (String, Option<MechanicChoice>) {
    let mut words: Vec<&str> = choice.split_whitespace().collect();
    let mechanic = match words.last().copied() {
        Some("mega" | "megax" | "megay") => Some(MechanicChoice::MegaEvolve),
        // Ultra Burst is a mechanic of its own (Q1, DESIGN.md §44.3).
        Some("ultra") => Some(MechanicChoice::UltraBurst),
        Some("zmove") => Some(MechanicChoice::ZMove),
        Some("dynamax" | "max" | "gigantamax") => Some(MechanicChoice::Dynamax),
        Some("terastallize" | "terastal") => Some(MechanicChoice::Terastallize),
        _ => None,
    };
    if mechanic.is_some() {
        words.pop();
    }
    (words.join(" "), mechanic)
}

/// "move N" / "switch N" / "pass" in Showdown's choice syntax, for one active slot.
/// One side's turn choice in Showdown syntax: one comma-separated action per active slot
/// (`move N [T]`, `switch N`, `pass`); a missing entry is a pass.
pub(in crate::support::scenario) fn parse_choice(
    compiled: &mut Compiled,
    side: SideId,
    text: Option<&str>,
) -> SideChoice {
    let actives: Vec<Option<PokemonId>> = compiled.engine.state().side(side).active.to_vec();
    let parts: Vec<String> = text
        .map(|t| t.split(',').map(|p| p.trim().to_string()).collect())
        .unwrap_or_default();
    let mut actions = Vec::new();
    for (slot, actor) in actives.iter().enumerate() {
        let Some(actor) = *actor else {
            continue;
        };
        let part = parts.get(slot).map(String::as_str).unwrap_or("pass");
        let words: Vec<&str> = part.split_whitespace().collect();
        let action = match words.as_slice() {
            [] | ["pass"] => ActionChoice::Pass,
            ["move", ..] => {
                // The gimmick a choice asks for, as Showdown's `chooseMove` event suffixes
                // (DESIGN.md §44.8): `move 1 mega`, `move 1 zmove`, `move 2 dynamax`,
                // `move 1 terastallize`. Showdown strips a target and a suffix in either order
                // (`move 1 1 terastallize`, `move 1 terastallize 1`).
                let text = part["move".len()..].trim();
                let (choice, target, mechanic) = match split_mechanic(text) {
                    (rest, Some(mechanic)) => {
                        let (choice, target) = split_move_choice(&rest);
                        (choice, target, Some(mechanic))
                    }
                    (_, None) => {
                        let (choice, target) = split_move_choice(text);
                        let (choice, mechanic) = split_mechanic(&choice);
                        (choice, target, mechanic)
                    }
                };
                let pokemon = compiled.engine.state().pokemon(actor).unwrap();
                // `move N` counts in the request's move list; `move <name>` names the move
                // (Showdown matches it by id), which `tools/minimize.py` rewrites scripts into.
                let n = choice.parse::<usize>().unwrap_or_else(|_| {
                    let wanted = pokemon_battle_engine::data::to_id(&choice);
                    pokemon
                        .move_slots()
                        .iter()
                        .position(|slot| {
                            compiled.dex.move_by_id(slot.move_id).is_some_and(|m| {
                                pokemon_battle_engine::data::to_id(&m.name) == wanted
                            })
                        })
                        .unwrap_or_else(|| panic!("{actor:?} has no move named {choice}"))
                        + 1
                });
                // A hard-locked Pokémon (a two-turn move, a Rollout chain) gets a request with that
                // move alone (`move 1` names it whatever its slot); it aims where the lock does.
                // So does a semi-locked one (Gen 1-2 Bide: `getSemiLockedMove`), which can still
                // switch.
                let (slot_id, move_id) =
                    match pokemon.locked_move().or_else(|| pokemon.semi_locked_move()) {
                        // A lock onto a move the slots do not hold (a charged move a Metronome
                        // called): the request's only entry, which the engine reads as the lock.
                        Some(locked) => {
                            let index = pokemon
                                .move_slots()
                                .iter()
                                .position(|m| m.move_id == locked)
                                .unwrap_or(0);
                            (MoveSlot::new(index as u8).expect("move slot"), locked)
                        }
                        None => {
                            let slot_id =
                                MoveSlot::new(u8::try_from(n - 1).unwrap()).expect("move slot");
                            (slot_id, pokemon.move_slot(slot_id).unwrap().move_id)
                        }
                    };
                // The choice's target type (Showdown `chooseMove`, `engine::choice_target`: a Max
                // or Z-Move's own, else the request's, `getMoves`): a
                // copied slot keeps where the copied use went (a Sketch of a non-Ghost's Curse
                // needs no target); a non-Ghost's Curse takes its `nonGhostTarget` (itself), so a
                // script names no target and `resolveAction` then draws a foe for it, where a
                // Ghost by the time it moves aims (R-M9-37); a Terapagos-Stellar's Tera
                // Starstorm needs none either.
                let pattern = pokemon_battle_engine::engine::choice_target(
                    compiled.engine.state(),
                    &compiled.rules,
                    &compiled.dex,
                    pokemon.id(),
                    compiled.dex.move_by_id(move_id).unwrap(),
                    pokemon
                        .move_slot(slot_id)
                        .filter(|slot| slot.move_id == move_id)
                        .and_then(|slot| slot.target),
                    mechanic,
                );
                // A locked action aims as its lock does (Showdown `chooseMove`'s
                // `lockedMoveTargetLoc`; its choice names none): no target for it by default.
                let target = match pokemon.hard_lock() {
                    Some(lock) => lock.target.map(DeclaredTarget),
                    None => declared_target(compiled, side, target, pattern),
                };
                ActionChoice::Move {
                    slot: slot_id,
                    target,
                    mechanic,
                }
            }
            ["switch", ..] => {
                let n = switch_index(compiled, side, part["switch".len()..].trim());
                ActionChoice::Switch {
                    pokemon: take_switch_target(compiled, side, slot, n),
                }
            }
            other => panic!("unsupported choice syntax: {other:?}"),
        };
        actions.push(SlotChoice { actor, action });
    }
    SideChoice { side, actions }
}

// ---------------------------------------------------------------------------------------------
// Oracle decisions from the Showdown event stream
// ---------------------------------------------------------------------------------------------
