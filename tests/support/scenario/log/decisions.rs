//! Who chose what and what each action did (`extract_decisions_with`), and the flinches the log
//! leaves silent.

use serde_json::Value;

use crate::support::LogReading;
use crate::support::scenario::log::reader::DecisionReader;
use crate::support::scenario::model::{ActionOracle, Who};

/// Whether the action's move hands an ability over, which starts there (Skill Swap, Role Play,
/// Entrainment, Doodle, Transform; Wandering Spirit's trade): the switch-in abilities' draws
/// (Forewarn's, Gen 4-5 Frisk's) are the action's.
pub(super) fn hands_over_an_ability(action: &ActionOracle) -> bool {
    action.ability_traded
        || matches!(
            action
                .called
                .last()
                .map(|called| called.name.as_str())
                .or(action.move_name.as_deref()),
            Some("Skill Swap" | "Role Play" | "Entrainment" | "Doodle" | "Transform")
        )
}

pub(in crate::support::scenario) fn current(
    out: &mut Vec<ActionOracle>,
    user: Who,
) -> &mut ActionOracle {
    let fresh = match out.last() {
        None => true,
        Some(last) => last.user != user || last.move_name.is_some() || last.cant.is_some(),
    };
    if fresh {
        out.push(ActionOracle::new(user));
    }
    out.last_mut().expect("just pushed")
}

/// The Pokémon that entered the field during a boundary (`switch` / `drag`), each with the
/// number of actions `extract_decisions` had read before it: the entry precedes that action.
pub fn extract_entries(events: &[Value], reading: &LogReading) -> Vec<(usize, Who)> {
    events
        .iter()
        .enumerate()
        .filter(|(_, event)| matches!(event["kind"].as_str(), Some("switch" | "drag")))
        .filter_map(|(position, event)| {
            let entrant = serde_json::from_value::<Who>(event["pokemon"].clone()).ok()?;
            Some((
                extract_decisions(&events[..position], reading).len(),
                entrant,
            ))
        })
        .collect()
}

pub fn extract_decisions(events: &[Value], reading: &LogReading) -> Vec<ActionOracle> {
    extract_decisions_with(events, reading, &|_, _| None, &|_, _, _| false)
}

/// `extract_decisions`, knowing whether a Pokémon's move can flinch as its user would use it
/// (`flinches`, `None` when it cannot tell): an item or ability gives a move a flinch of its own
/// (King's Rock, Razor Fang, Stench) or takes the move's away (Sheer Force), so a silent flinch
/// goes to the hit that could cause it before a later one that cannot.
pub fn extract_decisions_with(
    events: &[Value],
    reading: &LogReading,
    flinches: &dyn Fn(&Who, Option<&str>) -> Option<bool>,
    // Gen 1: whether this Pokémon's stat (`atk` …) reads 999 (`true`: a raise) or 1 (`false`:
    // a drop) — where its change prints an echo the other way (R-M9-42).
    stat_stuck: &dyn Fn(&Who, &str, bool) -> bool,
) -> Vec<ActionOracle> {
    let mut reader = DecisionReader::new(events, reading, flinches, stat_stuck);
    for (position, event) in events.iter().enumerate() {
        reader.read(position, event);
    }
    let mut out = reader.out;
    // A flinch is silent in the protocol (no `-start`), so the secondary that caused it is only
    // visible through the victim's later `cant flinch`: mark the most recent action that
    // damaged the victim.
    for index in 0..out.len() {
        if out[index].cant.as_deref() != Some("flinch") {
            continue;
        }
        let victim = out[index].user.clone();
        let (earlier, _) = out.split_at_mut(index);
        if let Some(cause) =
            flinch_cause(earlier, &victim, reading, flinches).map(|at| &mut earlier[at])
        {
            cause.secondary_applied = true;
            cause
                .secondary_on
                .push((victim, "flinch".to_string(), usize::MAX));
        }
    }
    out
}

/// Which of `actions` flinched `victim`: the last hit on it that can flinch — the move the
/// action used (Copycat's Bite, R-M8-86) as its user would use it (`flinches`): its own flinch,
/// one its user's item or ability adds (King's Rock only on the Gen 2-4 list, R-M9-34), none
/// under Sheer Force (R-M11-71); by the move's name when that cannot be told. Failing that, the
/// last hit on it.
pub(in crate::support::scenario) fn flinch_cause(
    actions: &[ActionOracle],
    victim: &Who,
    reading: &LogReading,
    flinches: &dyn Fn(&Who, Option<&str>) -> Option<bool>,
) -> Option<usize> {
    let hit_victim =
        |action: &ActionOracle| action.damages.iter().any(|(target, _)| target == victim);
    actions
        .iter()
        .rposition(|action| {
            hit_victim(action)
                && flinches(&action.user, action.used_move().map(String::as_str)).unwrap_or_else(
                    || {
                        action
                            .used_move()
                            .is_some_and(|name| reading.flinching_moves.contains(name))
                    },
                )
        })
        .or_else(|| actions.iter().rposition(hit_victim))
}

/// A flinch is silent; besides the victim's later `cant flinch`, a frame taken before the turn
/// ends (a mid-turn request) shows it on a victim that had already moved, and a Gen 1 frame by
/// the recharge it cleared. Only a hit after the victim's own action can have left it there (an
/// earlier one would have stopped that action).
pub(in crate::support::scenario) fn attribute_frame_flinches(
    decisions: &mut [ActionOracle],
    frame: &Value,
    reading: &LogReading,
    flinches: &dyn Fn(&Who, Option<&str>) -> Option<bool>,
    // Whether this Pokémon began the boundary with a recharge to spend (`mustrecharge`).
    recharging: &dyn Fn(&Who) -> bool,
) {
    let mut victims: Vec<Who> = Vec::new();
    for (victim, _) in decisions.iter().flat_map(|action| &action.damages) {
        if !victims.contains(victim) {
            victims.push(victim.clone());
        }
    }
    for victim in victims {
        let side = &frame["sides"][victim.side];
        let volatiles = victim
            .slot
            .and_then(|slot| side["active"][slot].as_u64())
            .map(|party| &side["party"][party as usize]["volatiles"]);
        // A victim whose own action something checked before the flinch stopped (recharge 11,
        // sleep and freeze 10, Truant 9; the flinch is 8 in `BeforeMove`) never ran the flinch's
        // `onBeforeMove`: a hit before that action may have left it too (DESIGN.md R-M9-28).
        let since = decisions
            .iter()
            .rposition(|action| action.user == victim)
            .map_or(0, |at| {
                let stopped_first = decisions[at].cant.as_deref().is_some_and(|reason| {
                    matches!(reason, "recharge" | "slp" | "frz" | "ability: Truant")
                });
                if stopped_first { 0 } else { at + 1 }
            });
        // Gen 1: a flinch clears the recharge the victim's own recharge move left this boundary
        // (`flinch.onStart`): the frame shows no `mustrecharge` after a later flinching hit. A
        // recharge the move never left (a knock-out, a miss) makes the flinch as invisible as it
        // is to a Pokémon that already moved (R-M8-105). So does one it began the boundary with
        // and did not spend: a freeze or sleep stops its action before the recharge turn would
        // (Gen 1 `onBeforeMovePriority` 12 and 10 against 7), and the recharge waits (R-M11-239).
        let recharge_left = decisions[..since].iter().any(|action| {
            action.user == victim
                && action
                    .used_move()
                    .is_some_and(|name| reading.recharge_moves.contains(name))
        }) || (recharging(&victim)
            && !decisions
                .iter()
                .any(|action| action.user == victim && action.cant.as_deref() == Some("recharge")));
        let recharge_cleared = reading.flinch_clears_recharge
            && volatiles.is_some_and(|volatiles| volatiles.get("mustrecharge").is_none())
            && recharge_left
            && decisions[since..].iter().any(|action| {
                action.damages.iter().any(|(target, _)| *target == victim)
                    && action
                        .used_move()
                        .is_some_and(|name| reading.flinching_moves.contains(name))
            });
        let flinched = volatiles.is_some_and(|volatiles| !volatiles["flinch"].is_null());
        if !(flinched || recharge_cleared) {
            continue;
        }
        let later = &mut decisions[since..];
        if let Some(cause) =
            flinch_cause(later, &victim, reading, flinches).map(|at| &mut later[at])
            && !cause
                .secondary_on
                .iter()
                .any(|(who, label, _)| *who == victim && label == "flinch")
        {
            cause
                .secondary_on
                .push((victim, "flinch".to_string(), usize::MAX));
        }
    }
}
