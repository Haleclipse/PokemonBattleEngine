//! The oracle's frames read and compared: a Pokémon and its volatiles in a frame, the Substitutes
//! it shows, the damages an action's log reports, the frame's differences from the engine's.

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::engine::TraceEvent;
use pokemon_battle_engine::ids::{PokemonId, SideId};
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::state::{BattleState, NonVolatileStatus, VolatileCondition};
use serde_json::Value;

use crate::support::compare_json;
use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{ActionOracle, Who};
use crate::support::scenario::plan::{
    ReplayReport, frame_member, frame_member_at_slot, same_pokemon, who_to_id,
};

/// The `volatiles` of `who` in a boundary frame.
pub(in crate::support::scenario) fn frame_volatiles<'a>(
    frame: &'a Value,
    who: &Who,
) -> Option<&'a Value> {
    frame_pokemon(frame, who).map(|pokemon| &pokemon["volatiles"])
}

/// The active Pokémon `who` names, as the frame shows it.
pub(in crate::support::scenario) fn frame_pokemon<'a>(
    frame: &'a Value,
    who: &Who,
) -> Option<&'a Value> {
    let side = &frame["sides"][who.side];
    let index = side["active"][who.slot?].as_u64()? as usize;
    Some(&side["party"][index])
}

/// Showdown's id for a major status (`-status|p|brn`).
pub(crate) fn status_id(status: NonVolatileStatus) -> &'static str {
    match status {
        NonVolatileStatus::Burn => "brn",
        NonVolatileStatus::Freeze => "frz",
        NonVolatileStatus::Paralysis => "par",
        NonVolatileStatus::Poison => "psn",
        NonVolatileStatus::Toxic => "tox",
        NonVolatileStatus::Sleep => "slp",
    }
}

pub(in crate::support::scenario) fn normalise_oracle_frame(frame: &Value) -> Value {
    let mut frame = frame.clone();
    // Showdown reports one request kind per side (`wait|forced_switch`); the engine's request
    // is the side that is asked, so the first non-`wait` part is the comparable one.
    if let Some(request) = frame["request"].as_str() {
        let parts: Vec<&str> = request.split('|').collect();
        let asked = parts
            .iter()
            .find(|part| **part != "wait")
            .or(parts.first())
            .map(|part| part.to_string())
            .unwrap_or_default();
        frame["request"] = Value::String(asked);
    }
    // Each observer's knowledge (`views`, M10.4c) is compared on its own, against the
    // `BattleView`s.
    frame.as_object_mut().map(|o| {
        o.remove("events");
        o.remove("views")
    });
    for side in frame
        .get_mut("sides")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        for pokemon in side
            .get_mut("party")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(doll) = pokemon
                .get_mut("volatiles")
                .and_then(|volatiles| volatiles.get_mut("substitute"))
                && let Some(hp) = substitute_hp_value(doll)
            {
                *doll = Value::from(hp);
            }
        }
    }
    frame
}

/// A Substitute's HP in a Showdown frame, as the engine keeps it. Showdown's Gen 3+ Psywave
/// leaves a fraction on a doll: its `damageCallback` is not rounded (the HP damage is, in
/// `spreadDamage`), and `substitute.onTryPrimaryHit` subtracts it as it is. The cartridge's
/// damage is whole, and a doll at 1.79 breaks under the same whole hits as one at 2, so the
/// fraction (in hundredths: Psywave's `random(50, 151) × level / 100`) reads rounded up
/// (DESIGN.md R72).
pub(in crate::support::scenario) fn substitute_hp_value(doll: &Value) -> Option<u16> {
    let hundredths = (doll.as_f64()? * 100.0).round() as u32;
    Some(hundredths.div_ceil(100) as u16)
}

pub(in crate::support::scenario) fn compare_frame(
    report: &mut ReplayReport,
    checkpoint: &str,
    rust: &crate::support::SemanticFrame,
    oracle: &Value,
) {
    let (rust, diffs) = frame_diffs(rust, oracle);
    report.rust_frames.push(rust);
    report.frames_compared += 1;
    for diff in diffs.iter().take(10) {
        report.divergences.push(format!(
            "{checkpoint}: {} rust={} showdown={}",
            diff.path, diff.actual, diff.expected
        ));
    }
}

/// The engine's frame as compared, and where it differs from the oracle's.
pub(in crate::support::scenario) fn frame_diffs(
    rust: &crate::support::SemanticFrame,
    oracle: &Value,
) -> (Value, Vec<crate::support::compare::SemanticDiff>) {
    let mut rust = serde_json::to_value(rust).expect("serialize frame");
    let expected = normalise_oracle_frame(oracle);
    // A recording made before the frames carried `types` / `ability` / `item` (2026-10-01),
    // `pp` (2026-10-02) or `species` (2026-10-04) has none: those fields are not compared.
    for (side, sides) in expected["sides"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (index, recorded) in sides["party"].as_array().into_iter().flatten().enumerate() {
            for field in ["types", "ability", "item", "pp", "species"] {
                if recorded.get(field).is_none()
                    && let Some(pokemon) = rust["sides"][side]["party"][index].as_object_mut()
                {
                    pokemon.remove(field);
                }
            }
        }
    }
    // Showdown is the expected side, the engine the actual one.
    let diffs = compare_json(&expected, &rust, &["$.checkpoint"]);
    (rust, diffs)
}

/// Every HP change one step committed, in order (damage, recoil, drain, self heal).
pub(in crate::support::scenario) fn substitute_hp(
    state: &BattleState,
    pokemon: PokemonId,
) -> Option<u16> {
    state
        .pokemon(pokemon)?
        .volatiles
        .entries()
        .iter()
        .find_map(|volatile| match volatile {
            VolatileCondition::Substitute { hp, .. } => Some(*hp),
            _ => None,
        })
}

/// The Substitute HP each Pokémon whose Substitute `decisions[index]` struck must be left
/// Each Rage user's rage at the boundary (`ActionOracle::raging_after`): nothing a later action
/// of the turn does starts or ends a Gen 3 rage, so the frame tells what its Rage left —
/// raging after a passed accuracy check, not after a miss (a fainted user shows neither).
pub(in crate::support::scenario) fn attribute_frame_rage(
    decisions: &mut [ActionOracle],
    oracle_frame: &Value,
) {
    for decision in decisions.iter_mut() {
        if decision.move_name.as_deref() != Some("Rage") {
            continue;
        }
        let side = &oracle_frame["sides"][decision.user.side];
        decision.raging_after = decision
            .user
            .slot
            .and_then(|slot| side["active"][slot].as_u64())
            .map(|party| {
                side["party"][party as usize]["volatiles"]
                    .as_object()
                    .is_some_and(|volatiles| volatiles.contains_key("rage"))
            });
    }
}

/// with: gone if the hit broke it; otherwise, when no later action this turn strikes it
/// again, what the boundary frame shows (nothing to say if it is gone by then). A Gen 4
/// foreseen attack that strikes it in the residual deals the damage stored at use: the frame's
/// HP plus that, when the doll outlasts the strike (R-M8-164).
pub(in crate::support::scenario) fn substitute_hint(
    state: &BattleState,
    rules: &ResolvedRules,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    index: usize,
) -> Vec<(PokemonId, Option<u16>)> {
    let mut hint = Vec::new();
    for (holder, broken) in &decisions[index].substitute_struck {
        let Some(id) = who_to_id(state, holder) else {
            continue;
        };
        if hint.iter().any(|(seen, _)| *seen == id) {
            hint.retain(|(seen, _)| *seen != id);
        }
        if *broken {
            hint.push((id, None));
            continue;
        }
        if decisions[index + 1..].iter().any(|later| {
            later
                .substitute_struck
                .iter()
                .any(|(who, _)| same_pokemon(who, holder))
        }) {
            continue;
        }
        // The holder where it stands at the boundary (an Ally Switch after the hit moves it to
        // the other slot); one no longer in passed its doll on with Baton Pass, to its slot.
        let side = &oracle_frame["sides"][holder.side];
        let at_boundary = frame_member(state, oracle_frame, holder)
            .or_else(|| frame_member_at_slot(oracle_frame, holder))
            .and_then(|party| {
                substitute_hp_value(&side["party"][party]["volatiles"]["substitute"])
            });
        let foreseen = if residual_substitute_strike(oracle_frame, holder) {
            match foreseen_strike_damage(state, rules, holder) {
                Some(damage) => Some(damage),
                None => continue,
            }
        } else {
            None
        };
        if let Some(hp) = at_boundary {
            hint.push((id, Some(hp + foreseen.unwrap_or(0))));
        }
    }
    hint
}

/// The damage a Gen 4 foreseen attack (`ForeseenRoll::AtUse`) on `holder`'s slot stored at use
/// (§15.22): what its strike deals, a fixed amount. None in other generations, whose strike
/// draws its random factor (or computes the damage) as it strikes.
pub(in crate::support::scenario) fn foreseen_strike_damage(
    state: &BattleState,
    rules: &ResolvedRules,
    holder: &Who,
) -> Option<u16> {
    if rules.conditions().future_attack.damage_at_use
        != Some(pokemon_battle_engine::rules::ForeseenRoll::AtUse)
    {
        return None;
    }
    let side = if holder.side == 0 {
        SideId::P1
    } else {
        SideId::P2
    };
    state
        .side(side)
        .future_attacks
        .iter()
        .find(|attack| attack.slot == holder.slot.unwrap_or(0))
        .and_then(|attack| attack.damage)
}

/// The Substitute HP the frame shows on the Pokémon in `who`'s place, if it has one.
pub(in crate::support::scenario) fn frame_substitute_hp(
    oracle_frame: &Value,
    who: &Who,
) -> Option<u16> {
    let side = &oracle_frame["sides"][who.side];
    who.slot
        .and_then(|slot| side["active"][slot].as_u64())
        .and_then(|party| {
            substitute_hp_value(&side["party"][party as usize]["volatiles"]["substitute"])
        })
}

/// Whether a foreseen attack strikes `holder`'s Substitute in the boundary's residual
/// (`-activate|holder|move: Substitute|[damage]` or its `-end` after the `residual` marker): the
/// frame's Substitute HP is after that strike, not after the turn's last action (R-M8-84).
pub(in crate::support::scenario) fn residual_substitute_strike(
    oracle_frame: &Value,
    holder: &Who,
) -> bool {
    oracle_frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .skip_while(|event| event["kind"] != "residual")
        .any(|event| {
            matches!(event["kind"].as_str(), Some("activate" | "end"))
                && event["args"][1]
                    .as_str()
                    .is_some_and(|what| what.ends_with("Substitute"))
                && who_from_text(&event["args"][0]).as_ref() == Some(holder)
        })
}

pub(in crate::support::scenario) fn damages_in(
    engine: &BattleEngine,
    from: usize,
) -> Vec<(PokemonId, u16)> {
    engine.trace().events()[from..]
        .iter()
        .filter_map(|event| match event {
            // Regenerator heals in silence (`pokemon.heal` with no message): a holder a move
            // dragged out (Circle Throw) shows no HP line for it (R-M8-106).
            TraceEvent::HealApplied {
                source:
                    pokemon_battle_engine::engine::EffectSource::Ability {
                        ability: pokemon_battle_engine::ids::AbilityId::REGENERATOR,
                        ..
                    },
                ..
            } => None,
            TraceEvent::DamageApplied {
                target, hp_after, ..
            }
            | TraceEvent::HealApplied {
                target, hp_after, ..
            } => Some((*target, *hp_after)),
            _ => None,
        })
        .collect()
}
