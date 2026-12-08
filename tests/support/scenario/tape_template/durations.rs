//! The durations an action draws, read off the boundary's frame and the later turns: confusion,
//! sleep, a bind, a binding lock, Taunt / Encore / Disable, Bide, Uproar, Thrash's lock.

use pokemon_battle_engine::engine::TraceEvent;
use pokemon_battle_engine::ids::{PokemonId, SideId};
use pokemon_battle_engine::rules::{ResidualKind, ResolvedRules};
use pokemon_battle_engine::state::BattleState;
use serde_json::Value;

use crate::support::scenario::frame_pokemon;
use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{ActionOracle, Who, berry_eaten};
use crate::support::scenario::plan::{same_pokemon, who_to_id};
use crate::support::scenario::tape_template::frames::frame_volatiles;

/// Recovers the confusion `time` Showdown rolled when `decisions[index]` confused `victim`:
/// the value shown in the boundary frame plus one for every BeforeMove tick the victim went
/// through afterwards this turn (a tick happens unless sleep, freeze or flinch stopped the
/// action first). If the confusion already ended within the turn, the ticks alone give it.
/// `member`: the victim's party index in the frame (`frame_member`).
pub(in crate::support::scenario) fn confusion_duration_hint(
    rules: &ResolvedRules,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    index: usize,
    victim: &Who,
    member: Option<usize>,
) -> Option<u16> {
    confusion_hint_after(rules, oracle_frame, &decisions[index + 1..], victim, member)
}

/// The confusion `time` rolled for `victim` before the actions `later`: the frame's, plus a tick
/// for each of them that reached its BeforeMove confusion check. A later lock's fatigue that
/// confuses the victim afresh (Gen 1's `-start|p|confusion|[silent]` replaces the time) leaves
/// the frame to the new confusion: this one only had to outlast the checks up to it.
/// The victim is read in the frame at `member`, its party index there (`None`: off the field);
/// its actions and events are matched by side and name, as an Ally Switch may move it to the
/// other slot within the turn (R-M8-175).
pub(in crate::support::scenario) fn confusion_hint_after(
    rules: &ResolvedRules,
    oracle_frame: &Value,
    later: &[ActionOracle],
    victim: &Who,
    member: Option<usize>,
) -> Option<u16> {
    if let Some(replaced) = later
        .iter()
        .position(|action| same_pokemon(&action.user, victim) && action.fatigue)
    {
        let ticks = confusion_ticks(&later[..=replaced], victim);
        return Some((ticks + 1).max(u16::from(rules.status().lifecycle.confusion_time_min)));
    }
    // Confused afresh by a later action this turn (a Teeter Dance after a Persim Berry cured
    // this one): the frame shows that confusion; this one ended before it, as the events up to
    // its first end tell (R-M11-187).
    let reconfused = later.iter().position(|action| {
        action
            .applied
            .iter()
            .any(|(who, kind)| same_pokemon(who, victim) && kind == "start:confusion")
    });
    let later = reconfused.map_or(later, |at| &later[..at]);
    let later_ticks = confusion_ticks(later, victim);
    // Off the field (the victim fell, no one in its place yet) shows no confusion.
    let at_boundary = member.filter(|_| reconfused.is_none()).and_then(|member| {
        oracle_frame["sides"][victim.side]["party"][member]["volatiles"]["confusion"].as_u64()
    });
    match at_boundary {
        Some(time) => Some(time as u16 + later_ticks),
        None => {
            let events = oracle_frame["events"].as_array()?;
            let mut ended = None;
            for (index, event) in events.iter().enumerate() {
                if event["kind"] == "end"
                    && event["args"][1] == "confusion"
                    && who_from_text(&event["args"][0])
                        .is_some_and(|who| same_pokemon(&who, victim))
                    && (reconfused.is_none() || ended.is_none())
                {
                    ended = Some(index);
                }
            }
            // Ended by a berry the victim ate (Persim; Lum after its status cure): any time
            // behaves the same.
            let eaten = |index: usize| {
                events[..index]
                    .iter()
                    .rev()
                    .take(2)
                    .find(|event| event["kind"] != "curestatus")
                    .is_some_and(|event| {
                        berry_eaten(event).is_some_and(|(eater, _)| eater == *victim)
                    })
            };
            // Ended by none of the victim's own checks (Gen 1 Haze, before it moved again):
            // any time behaves the same.
            // (An ability that cures it at once, Own Tempo behind a Mold Breaker's Teeter Dance:
            // no check ever ticked it — any time in the range behaves the same, R-M8-127.)
            let shortest = u16::from(rules.status().lifecycle.confusion_time_min);
            match ended {
                Some(index) => (!eaten(index))
                    .then(|| later_ticks.max(shortest))
                    .filter(|ticks| *ticks > 0),
                // Never ended: still confused as it left the field (fainted, switched or dragged
                // out — the volatile went with it), so longer than the checks it went through —
                // a dance's and its own action's (R-M8-156).
                None => Some((later_ticks + 1).max(shortest)),
            }
        }
    }
}

/// The actions of `victim` among `actions` that reached its BeforeMove confusion check.
pub(in crate::support::scenario) fn confusion_ticks(actions: &[ActionOracle], victim: &Who) -> u16 {
    actions
        .iter()
        .filter(|action| same_pokemon(&action.user, victim))
        // A turn stopped before confusion's own BeforeMove step (Showdown priority 3: recharge,
        // sleep, freeze, Truant, flinch, Disable, Heal Block, Throat Chop, Gravity, Taunt,
        // Imprison; the cartridges' order alike, issues.md I66, I105) does not tick it — nor does
        // a Gen 1 turn spent waking up.
        .filter(|action| {
            let before_confusion = matches!(
                action.cant.as_deref(),
                Some(
                    "recharge"
                        | "slp"
                        | "frz"
                        | "ability: Truant"
                        | "flinch"
                        | "Disable"
                        | "move: Heal Block"
                        | "move: Throat Chop"
                        | "move: Gravity"
                        | "move: Taunt"
                        | "move: Imprison"
                )
            );
            !before_confusion && !woke_without_acting(action)
        })
        .count() as u16
}

/// A Gen 1 turn spent waking up: the gen1 sleep check refuses the move even as the Pokémon
/// wakes (no `cant`, a `-curestatus`, no move), before any later BeforeMove check counts.
pub(in crate::support::scenario) fn woke_without_acting(action: &ActionOracle) -> bool {
    action.cured.as_deref() == Some("slp") && action.move_name.is_none() && action.cant.is_none()
}

/// Recovers Gen 1 Disable's `time` (1-8), counted down at every BeforeMove of the victim that
/// gets past sleep (the waking turn included), freeze, flinch, a partial trap and the recharge
/// (Showdown priorities 10-7 over Disable's 6): the frame's time plus the victim's later actions in the boundary. Ended by
/// the frame (`-end`): the actions that counted it out; gone without ending (the victim left):
/// one more, as any larger time behaves the same.
pub(in crate::support::scenario) fn gen1_disable_hint(
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    index: usize,
    victim: &Who,
) -> Option<u16> {
    let later_ticks = decisions[index + 1..]
        .iter()
        .filter(|action| action.user == *victim)
        .filter(|action| {
            !matches!(
                action.cant.as_deref(),
                Some("slp" | "frz" | "flinch" | "partiallytrapped" | "recharge")
            ) && !woke_without_acting(action)
        })
        .count() as u16;
    let side = &oracle_frame["sides"][victim.side];
    let at_boundary = victim
        .slot
        .and_then(|slot| side["active"][slot].as_u64())
        .and_then(|party_index| {
            side["party"][party_index as usize]["volatiles"]["disable"].as_u64()
        });
    let ended = oracle_frame["events"].as_array().is_some_and(|events| {
        events.iter().any(|event| {
            event["kind"] == "end"
                && event["args"][1] == "Disable"
                && who_from_text(&event["args"][0]).as_ref() == Some(victim)
        })
    });
    Some(match at_boundary {
        Some(time) => time as u16 + later_ticks,
        None if ended => later_ticks,
        None => later_ticks + 1,
    })
}

/// Recovers the Taunt / Encore / Disable duration Showdown rolled (Gen 3-4): the boundary
/// frame's turns plus the end-of-turn tick already taken (none at a mid-turn request, nor when
/// `ticked` says the battle ended in the residual before it), minus the `onStart` adjustment the
/// engine computes for the target at that moment. Gone by the frame (the victim left): the
/// rule's minimum reproduces the same frames.
pub(in crate::support::scenario) fn timed_duration_hint(
    oracle_frame: &Value,
    before: &BattleState,
    victim: &Who,
    volatile: &str,
    rule: pokemon_battle_engine::rules::TimedVolatileRules,
    ticked: bool,
) -> Option<u16> {
    let pokemon_battle_engine::rules::TimedDuration::Rolled { min, max } = rule.duration else {
        return None;
    };
    let side = &oracle_frame["sides"][victim.side];
    let party_index = side["active"][victim.slot?].as_u64()? as usize;
    let at_boundary = side["party"][party_index]["volatiles"][volatile].as_u64();
    let target = who_to_id(before, victim)?;
    let adjust = pokemon_battle_engine::engine::duration_adjustment(before, rule.adjust, target);
    let ticked = i16::from(ticked && residual_passed(oracle_frame));
    let rolled = match at_boundary {
        Some(turns) => turns as i16 + ticked - adjust,
        None => i16::from(min),
    };
    Some(rolled.clamp(i16::from(min), i16::from(max)) as u16)
}

/// A turn-end tick the battle, decided in the residual, never got to (R-M8-121).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::support::scenario) enum MissedTick {
    /// A residual handler's: Taunt, Encore, Disable, a bind, a Gen 3-4 rampage.
    Residual(ResidualKind),
    /// Gen 2+ Bide's `duration`, a duration-only handler: Showdown runs the one handler after the
    /// knock-out that decided it (Perish Song's `onEnd` prints no faint until the next handler is
    /// over), so whether it ticked depends on the order — read from the engine (R-M8-158).
    Bide,
}

/// The Gen 2+ Bide users whose Bide started in these trace events but whose `duration` the
/// engine left as the plan drew it (`bide_duration_hint` with its tick): the residual that
/// decided the battle stopped before their turn-end tick.
pub(in crate::support::scenario) fn bides_left_unticked(
    state: &BattleState,
    rules: &ResolvedRules,
    oracle_frame: &Value,
    events: &[TraceEvent],
) -> Vec<(PokemonId, MissedTick)> {
    use pokemon_battle_engine::state::VolatileConditionKind as V;
    if rules.conditions().retaliation.bide.gen1 {
        return Vec::new();
    }
    events
        .iter()
        .filter_map(|event| match event {
            TraceEvent::VolatileStarted {
                target,
                kind: V::Bide,
            } => Some(*target),
            _ => None,
        })
        .filter(|target| {
            let Some(pokemon) = state.pokemon(*target) else {
                return false;
            };
            let Some(spec) = state
                .active_position(*target, rules.topology())
                .and_then(|position| rules.topology().spec(position))
            else {
                return false;
            };
            let who = Who {
                side: spec.side.index(),
                slot: Some(usize::from(spec.slot)),
                name: String::new(),
            };
            let drawn = bide_duration_hint(oracle_frame, rules, &who, true);
            pokemon
                .volatiles
                .bide()
                .and_then(|bide| bide.turns)
                .is_some_and(|turns| u16::from(turns) == drawn)
        })
        .map(|target| (target, MissedTick::Bide))
        .collect()
}

/// The Pokémon whose Taunt / Encore / Disable, bind, Gen 3-4 rampage or Uproar started in these trace
/// events but never reached its end-of-turn tick (the battle was decided in the residual before
/// it), with the tick it missed.
pub(in crate::support::scenario) fn timed_volatiles_left_unticked(
    events: &[TraceEvent],
) -> Vec<(PokemonId, MissedTick)> {
    use pokemon_battle_engine::rules::ResidualKind;
    use pokemon_battle_engine::state::VolatileConditionKind as V;
    events
        .iter()
        .filter_map(|event| match event {
            TraceEvent::VolatileStarted { target, kind } => match kind {
                V::Taunt => Some((*target, ResidualKind::Taunt)),
                V::Encore => Some((*target, ResidualKind::Encore)),
                V::Disable => Some((*target, ResidualKind::Disable)),
                V::PartiallyTrapped => Some((*target, ResidualKind::PartiallyTrapped)),
                V::Rampage => Some((*target, ResidualKind::Rampage)),
                V::Uproar => Some((*target, ResidualKind::Uproar)),
                _ => None,
            },
            _ => None,
        })
        .filter(|(target, residual)| {
            !events.iter().any(|event| {
                matches!(event, TraceEvent::ResidualEffect { holder, kind, .. }
                    if holder == target && kind == residual)
            })
        })
        .map(|(target, residual)| (target, MissedTick::Residual(residual)))
        .collect()
}

/// Whether the boundary frame comes after the end-of-turn residual (its events carry the next
/// `turn`, or the `residual` marker; fixtures recorded before the marker existed have only the
/// former): a frame taken at a mid-turn request (U-turn, Volt Switch), or when the battle was
/// won before the end of the turn, comes before the duration ticks.
pub(in crate::support::scenario) fn residual_passed(oracle_frame: &Value) -> bool {
    oracle_frame["events"].as_array().is_some_and(|events| {
        let turn = events.iter().any(|event| event["kind"] == "turn");
        // A battle won before the end of the turn prints the marker (`win`'s blank line) and
        // nothing after it; a residual that printed nothing before a replacement request is
        // followed by nothing either, but the battle goes on.
        let decided = !oracle_frame["outcome"].is_null();
        let residual_ran = events
            .iter()
            .position(|event| event["kind"] == "residual")
            .is_some_and(|marker| marker + 1 < events.len() || !decided);
        turn || residual_ran
    })
}

/// Recovers the bind duration Showdown rolled: the boundary frame's `partiallytrapped` plus the
/// tick the end of that turn already took (none yet at a mid-turn request, nor when `ticked`
/// says a battle decided in the residual stopped before it). A bind that ended within the turn
/// (the trapper left) leaves no trace; the generation's minimum then reproduces the same frames.
/// The victim is read at `member`, its party index in the frame (`frame_member`).
pub(in crate::support::scenario) fn bind_duration_hint(
    oracle_frame: &Value,
    rules: &ResolvedRules,
    victim: &Who,
    member: Option<usize>,
    ticked: bool,
) -> Option<u16> {
    // The victim may be gone from the field by the boundary (fainted to the bind itself).
    let at_boundary = member.and_then(|member| {
        oracle_frame["sides"][victim.side]["party"][member]["volatiles"]["partiallytrapped"]
            .as_u64()
    });
    let ticked = u16::from(ticked && residual_passed(oracle_frame));
    let (min, max) = (
        u16::from(rules.conditions().bind_turns_min),
        u16::from(rules.conditions().bind_turns_max),
    );
    // A first reading that assumed a tick the residual never reached may overshoot the range;
    // the boundary is then read again unticked.
    Some(match at_boundary {
        Some(turns) => (turns as u16 + ticked).clamp(min, max),
        None => min,
    })
}

/// Recovers the turns Gen 1's binding lock rolled: the user's `partialtrappinglock` at the
/// boundary plus the end-of-turn tick (none when a faint cut the turn short). A lock gone by the
/// boundary (its target knocked out) leaves no trace; the shortest then reproduces the frames.
pub(in crate::support::scenario) fn binding_lock_hint(oracle_frame: &Value, user: &Who) -> u16 {
    let side = &oracle_frame["sides"][user.side];
    let left = user
        .slot
        .and_then(|slot| side["active"][slot].as_u64())
        .and_then(|index| {
            side["party"][index as usize]["volatiles"]["partialtrappinglock"].as_u64()
        });
    match left {
        Some(turns) => (turns as u16 + u16::from(residual_passed(oracle_frame))).clamp(2, 5),
        None => 2,
    }
}

/// Whether `who`'s confusion wore off in `frame`'s events before its own move line (Showdown's
/// `confusion.onBeforeMove`: `-end|p|confusion` as its action begins).
fn confusion_wore_off(frame: &Value, who: &Who) -> bool {
    for event in frame["events"].as_array().into_iter().flatten() {
        if event["kind"] == "move"
            && serde_json::from_value::<Who>(event["user"].clone())
                .ok()
                .as_ref()
                == Some(who)
        {
            return false;
        }
        if event["kind"] == "end"
            && event["args"][1] == "confusion"
            && who_from_text(&event["args"][0]).as_ref() == Some(who)
        {
            return true;
        }
    }
    false
}

/// Recovers the length a lock (Thrash and its kind, §15.12) drew as it started this turn, from
/// `frames` / `decisions` / `residuals` (this boundary's first). Gen 1: the uses left in the
/// frame (`time`, not yet counted down); Gen 2 one more. Gen 3-4 (the cartridge's count): the frame's count plus
/// the end of the turn's, if it ran (not at a replacement request mid-turn). Gen 5+ (the hidden length): only a later turn tells — a fatigue there
/// (in the user's action or the residual) means 2, a lock still there after it 3, a lock that
/// ended silently after a hit 2 (the confusion did not take) unless the user fell asleep
/// unconfused (the sleep ended it in the residual: 3), otherwise 3; a lock gone with no action
/// of its user's and no fatigue ran out on a 3. Where nothing tells, any length behaves the
/// same: 2.
pub(in crate::support::scenario) fn rampage_length_hint(
    rules: &ResolvedRules,
    frames: &[Option<&Value>],
    decisions: &[Vec<ActionOracle>],
    residuals: &[Vec<(Who, ResidualKind)>],
    who: &Who,
    ticked: bool,
) -> u16 {
    use pokemon_battle_engine::rules::RampageCounter;
    let locked = |frame: Option<&Value>| {
        frame
            .and_then(|frame| frame_volatiles(frame, who))
            .and_then(|volatiles| volatiles["lockedmove"].as_u64())
    };
    match rules.conditions().rampage.counter {
        RampageCounter::Gen1Uses => {
            locked(frames.first().copied().flatten()).map_or(2, |uses| uses.clamp(2, 3) as u16)
        }
        // Gen 2: the uses after the first (the drawn length less one).
        RampageCounter::Gen2Uses => locked(frames.first().copied().flatten())
            .map_or(2, |more| (more as u16 + 1).clamp(2, 3)),
        RampageCounter::Cartridge => {
            let frame = frames.first().copied().flatten();
            // The end of the turn's count-down has not run at a replacement request the
            // turn's faint made (Showdown: before the residual), nor when the battle was decided
            // in the residual before it (`ticked`: `timed_volatiles_left_unticked`, R-M8-121).
            let ticked = ticked && frame.is_some_and(residual_passed);
            locked(frame).map_or(2, |count| (count as u16 + u16::from(ticked)).clamp(2, 3))
        }
        RampageCounter::HiddenLength => {
            // The user by its place in the party: an Ally Switch moves it to the other slot,
            // where the later turns' actions, residuals and frames name it (R-M8-152).
            let member = frames
                .first()
                .copied()
                .flatten()
                .and_then(|frame| frame["sides"][who.side]["active"][who.slot?].as_u64());
            fn slot_of(frame: &Value, who: &Who, member: Option<u64>) -> Option<usize> {
                match member {
                    Some(member) => frame["sides"][who.side]["active"]
                        .as_array()?
                        .iter()
                        .position(|index| index.as_u64() == Some(member)),
                    None => who.slot,
                }
            }
            // The user as `frame` shows it: none once it has left the field.
            fn user_in<'f>(frame: &'f Value, who: &Who, member: Option<u64>) -> Option<&'f Value> {
                match member {
                    Some(member) => slot_of(frame, who, Some(member))
                        .map(|_| &frame["sides"][who.side]["party"][member as usize]),
                    None => frame_pokemon(frame, who),
                }
            }
            let slot_in = |frame: &Value| slot_of(frame, who, member);
            let locked = |frame: Option<&Value>| {
                frame
                    .and_then(|frame| user_in(frame, who, member))
                    .and_then(|pokemon| pokemon["volatiles"]["lockedmove"].as_u64())
            };
            // The user's stopped action at a replacement request mid-turn (a Baton Pass after it):
            // the end of that turn, in the next boundary, still has to tell.
            let mut carried: Option<&ActionOracle> = None;
            for (index, frame) in frames.iter().enumerate().skip(1) {
                // Where it stood as the turn ran: its slot at the boundary, or — dragged out or
                // gone by then — the one it had at the boundary before.
                let user = Who {
                    side: who.side,
                    slot: frame
                        .and_then(slot_in)
                        .or_else(|| frames[index - 1].and_then(slot_in))
                        .or(who.slot),
                    name: who.name.clone(),
                };
                if residuals.get(index).is_some_and(|r| {
                    r.iter()
                        .any(|(w, k)| *w == user && *k == ResidualKind::Rampage)
                }) {
                    return 2;
                }
                // Its action that turn, by the slot it had then: an Ally Switch later in the turn
                // (its partner's) has it in the other slot at the boundary (R-M11-96).
                let before = Who {
                    slot: frames[index - 1].and_then(slot_in).or(user.slot),
                    ..user.clone()
                };
                let action = decisions
                    .get(index)
                    .and_then(|actions| {
                        actions
                            .iter()
                            .find(|action| action.user == user)
                            .or_else(|| actions.iter().find(|action| action.user == before))
                    })
                    .or(carried.take());
                if let Some(action) = action {
                    if action.fatigue {
                        return 2;
                    }
                    if locked(*frame).is_some() {
                        // A turn the lock was stopped (Disable's `cant`) ends it with the turn's
                        // residual, not in the action (no `onRestart`, no `onAfterMove`): before
                        // that, the lock is still there whatever its length — a 2 shows its
                        // fatigue there (R-M8-105). A use that went on decided in its AfterMove.
                        if action.cant.is_some()
                            && frame.is_some_and(|frame| !residual_passed(frame))
                        {
                            carried = Some(action);
                            continue;
                        }
                        return 3;
                    }
                    // Off the field by the boundary after it moved (a Dancer's dance knocked it
                    // out; a Red Card dragged it out, another standing in its slot, R-M8-136): its
                    // lock went through AfterMove, where a 2 shows its fatigue — unless it was
                    // confused already, when either length leaves the same (R-M8-78).
                    let in_slot = |frame: Option<&Value>| {
                        frame.and_then(|frame| {
                            frame["sides"][who.side]["active"][who.slot?].as_u64()
                        })
                    };
                    let gone = frame.is_some_and(|frame| {
                        user_in(frame, who, member).is_none_or(|p| p["hp"] == 0)
                    }) || (member.is_none()
                        && in_slot(*frame) != in_slot(frames[index - 1]));
                    if gone {
                        // (A confusion that wore off as the action began, `-end|user|confusion`
                        // before its move line, no longer stood at AfterMove: a 2 would have
                        // shown its fatigue, R-M11-209.)
                        let confused_before = frames[index - 1].is_some_and(|frame| {
                            user_in(frame, who, member)
                                .is_some_and(|p| p["volatiles"].get("confusion").is_some())
                        }) && !frame
                            .is_some_and(|frame| confusion_wore_off(frame, &user));
                        return if confused_before { 2 } else { 3 };
                    }
                    let landed = action.damages.iter().any(|(target, _)| *target != user)
                        || action.substitute_hits.iter().any(|hit| *hit);
                    // A lock gone silently from a user asleep and not confused at the
                    // boundary went on after its hit and lost to the sleep at the end of the
                    // turn (`lockedmove.onResidual`): 3. (Confused already, the user would
                    // show a 2's fatigue no more — either length leaves the same then.)
                    let asleep_unconfused = frame.is_some_and(|frame| {
                        user_in(frame, who, member).is_some_and(|pokemon| {
                            pokemon["status"]["kind"] == "slp"
                                && pokemon["volatiles"].get("confusion").is_none()
                        })
                    });
                    return if landed && !asleep_unconfused { 2 } else { 3 };
                }
                // Gone with no action of its user's this turn — one Sky Drop carries cannot move,
                // and its `onFoeBeforeMove` says nothing — and no fatigue in the residual (above):
                // its `duration` ran out on a hidden length still above 1, so 3 (R-M10-76). A
                // fatigue the confusion could not take, or a lock the user lost leaving the field,
                // leaves the same with either.
                if locked(*frame).is_none() {
                    return 3;
                }
            }
            2
        }
    }
}

/// Recovers Bide's draw (§15.10): the user's `bide` at the boundary — Gen 1's `time`, which only
/// its later turns count down, or Gen 2's `duration` plus the end-of-turn tick. Gone by the
/// boundary (the user switched out or fainted), the shortest reproduces the frames.
pub(in crate::support::scenario) fn bide_duration_hint(
    oracle_frame: &Value,
    rules: &ResolvedRules,
    user: &Who,
    ticked: bool,
) -> u16 {
    let bide = rules.conditions().retaliation.bide;
    let side = &oracle_frame["sides"][user.side];
    let left = user
        .slot
        .and_then(|slot| side["active"][slot].as_u64())
        .and_then(|index| side["party"][index as usize]["volatiles"]["bide"].as_u64());
    // `ticked`: not when a battle the residual decided stopped before Bide's `duration`
    // (`MissedTick::Bide`, R-M8-158).
    let ticked = u16::from(!bide.gen1 && ticked && residual_passed(oracle_frame));
    match left {
        Some(turns) => {
            (turns as u16 + ticked).clamp(u16::from(bide.turns.0), u16::from(bide.turns.1))
        }
        None => u16::from(bide.turns.0),
    }
}

/// Recovers the turns Gen 3-4 Uproar drew as it started (`UproarRules::turns`): the user's
/// `uproar` at the boundary, plus the tick its turn-end step already took — none when a battle
/// the residual decided stopped before it (`ticked`: `timed_volatiles_left_unticked`,
/// R-M8-163). Gone by then (the user fainted, or Gen 3 cancelled it): any value behaves the
/// same, so the shortest.
pub(in crate::support::scenario) fn uproar_turns_hint(
    oracle_frame: &Value,
    rules: &ResolvedRules,
    user: &Who,
    ticked: bool,
) -> u16 {
    let (low, high) = rules.conditions().uproar.turns;
    let side = &oracle_frame["sides"][user.side];
    let left = user
        .slot
        .and_then(|slot| side["active"][slot].as_u64())
        .and_then(|index| side["party"][index as usize]["volatiles"]["uproar"].as_u64());
    let ticked = u16::from(ticked && residual_passed(oracle_frame));
    match left {
        Some(turns) => (turns as u16 + ticked).clamp(u16::from(low), u16::from(high)),
        None => u16::from(low),
    }
}

/// Recovers the sleep `time` Showdown rolled when `all[turn][index]` put `victim` to sleep:
/// one more than the number of `cant slp` actions before the `-curestatus slp`. If the victim
/// is still asleep when the scenario ends, any time of at least that many counts behaves
/// identically within the scenario, so the smallest such value (capped by the generation's
/// maximum) is used. Each `cant slp` took its turn's `step_at` off the time (Early Bird: 2 —
/// a Skill Swap may give it or take it away during the sleep), so a wake-up after those says
/// the time was above what they took and at most one more step; the top of that range is used.
#[allow(clippy::too_many_arguments)]
pub(in crate::support::scenario) fn sleep_duration_hint(
    all: &[Vec<ActionOracle>],
    entries: &[Vec<(usize, Who)>],
    residuals: &[Vec<(Who, ResidualKind)>],
    turn: usize,
    index: usize,
    victim: &Who,
    resets_on_switch_in: bool,
    sleep_usable_turns_come_back: bool,
    min_time: u16,
    max_time: u16,
    step_at: &dyn Fn(usize) -> u16,
) -> Option<u16> {
    // The same Pokémon by side and name: it may come back into another slot after a switch.
    let same = |who: &Who| who.side == victim.side && who.name == victim.name;
    let mut cants: u16 = 0;
    // What the `cant slp`s took off the time so far.
    let mut taken: u16 = 0;
    // Gen 5 restarts the count at each entry; a stretch that ended without waking up still
    // says the rolled time is longer than it.
    let mut at_least: u16 = 0;
    // Gen 3: the turns spent on Snore / Sleep Talk since sleep last stopped it, given back at
    // the next entry (`skippedTime`, R-M8-79).
    let mut skipped: u16 = 0;
    for (t, decisions) in all.iter().enumerate().skip(turn) {
        let start = if t == turn { index + 1 } else { 0 };
        let entered = entries.get(t).map_or(&[][..], Vec::as_slice);
        for position in start..=decisions.len() {
            let comes_in = entered
                .iter()
                .any(|(before, who)| *before == position && same(who));
            // Gen 5: the counter goes back to the rolled time as the sleeper comes in.
            if resets_on_switch_in && comes_in {
                at_least = at_least.max(taken + 1);
                cants = 0;
                taken = 0;
            }
            if sleep_usable_turns_come_back && comes_in {
                // The sleep the turns given back had not ended still says the time is longer
                // than what was taken before them (R-M8-152).
                at_least = at_least.max(taken + 1);
                taken = taken.saturating_sub(skipped);
                skipped = 0;
            }
            let Some(action) = decisions.get(position) else {
                // The turn's residual cured it (Healer, Shed Skin, an uproar) or put it to sleep
                // anew (Yawn): the sleep ended without a wake-up of its own, so any time above
                // the turns seen behaves the same.
                if residuals.get(t).is_some_and(|done| {
                    done.iter().any(|(who, kind)| {
                        same(who)
                            && matches!(
                                kind,
                                ResidualKind::Healer
                                    | ResidualKind::ShedSkin
                                    | ResidualKind::Yawn
                                    | ResidualKind::Uproar
                            )
                    })
                }) {
                    return Some((taken + 1).max(at_least).clamp(min_time, max_time));
                }
                break;
            };
            // An ability a move gave it earlier this turn (Entrainment before its BeforeMove), or
            // set aside (Gastro Acid: none), counts over the one the frame before the turn shows
            // (R-M11-181, R-M11-306).
            let step = decisions[..position]
                .iter()
                .flat_map(|earlier| &earlier.abilities_set)
                .rfind(|(who, _)| same(who))
                .map_or_else(
                    || step_at(t),
                    |(_, ability)| if ability == "Early Bird" { 2 } else { 1 },
                );
            // A turn it slept through counts before what the action then did: a Sleep Talk
            // that calls Rest sleeps anew after its BeforeMove took the turn (R-M11-32).
            let slept_here = same(&action.user)
                && (action.cant.as_deref() == Some("slp") || action.slept_through);
            if slept_here {
                cants += 1;
                taken += step;
                skipped = if action.slept_through { skipped + 1 } else { 0 };
            }
            // Put to sleep again, or cured by another's move (Purify): the first sleep ended
            // without a wake-up of its own (Shed Skin, a switch-out cure …), so any time above
            // the turns seen behaves the same.
            if action
                .applied
                .iter()
                .any(|(who, kind)| same(who) && (kind == "status:slp" || kind == "curestatus:slp"))
            {
                return Some((taken + 1).max(at_least).clamp(min_time, max_time));
            }
            if !same(&action.user) || slept_here {
                continue;
            }
            // Gen 3-4 (issues.md I63): an uproar woke it as it was about to move, before this
            // BeforeMove counted: any time that does not run out here behaves the same.
            if action
                .applied
                .iter()
                .any(|(who, kind)| same(who) && kind == "uproar:slp")
            {
                return Some((taken + step + 1).max(at_least).clamp(min_time, max_time));
            }
            if action.cured.as_deref() == Some("slp") {
                // Early Bird's range may reach past the generation's maximum.
                return Some((taken + step).min(max_time.max(cants + 1)));
            }
        }
    }
    // Never woke within the scenario (switched out, knocked out, battle over): any time above
    // the sleeping turns seen behaves the same; keep it inside the generation's range.
    Some((taken + 1).max(at_least).clamp(min_time, max_time))
}

/// How much each BeforeMove takes off `victim`'s sleep (Early Bird: 2), turn by turn: as the
/// engine has it now for this turn, and for a later one as the frame before it
/// (`boundary_frames[t - 1]`) shows the Pokémon — its ability (a Skill Swap during the sleep),
/// Gastro Acid, and a Neutralizing Gas on the field. `id` is the sleeper in `state`, as the
/// caller names it.
pub(in crate::support::scenario) fn sleep_steps<'a>(
    state: &'a BattleState,
    rules: &'a ResolvedRules,
    victim: &'a Who,
    id: Option<PokemonId>,
    turn: usize,
    boundary_frames: &'a [Option<&'a Value>],
) -> impl Fn(usize) -> u16 + 'a {
    let pokemon = id.and_then(|id| state.pokemon(id));
    let now = pokemon.is_some_and(|p| {
        pokemon_battle_engine::engine::ability_active(state, rules, p)
            == Some(pokemon_battle_engine::ids::AbilityId::EARLY_BIRD)
    });
    let party = id.and_then(|id| {
        state
            .side(if victim.side == 0 {
                SideId::P1
            } else {
                SideId::P2
            })
            .team
            .iter()
            .position(|member| *member == id)
    });
    move |t: usize| {
        let frame = (t > turn)
            .then(|| t.checked_sub(1))
            .flatten()
            .and_then(|before| boundary_frames.get(before).copied().flatten());
        let shown = frame
            .zip(party)
            .map(|(frame, party)| &frame["sides"][victim.side]["party"][party]);
        let early = match (frame, shown) {
            // As the frame before that turn has it: the ability it shows (a Skill Swap during
            // the sleep), not set aside by Gastro Acid nor by a Neutralizing Gas on the field
            // (one that has left since the sleep began counts no more, R-M8-126) — save behind
            // Ability Shield.
            (Some(frame), Some(entry)) if entry["ability"].as_str().is_some() => {
                entry["ability"] == "earlybird"
                    && entry["volatiles"].get("gastroacid").is_none()
                    && (entry["item"] == "abilityshield" || !neutralizing_gas_shown(frame))
            }
            _ => now,
        };
        if early { 2 } else { 1 }
    }
}

/// Whether a boundary frame shows a Neutralizing Gas at work: an active Pokémon standing with the
/// ability, not under Gastro Acid.
pub(in crate::support::scenario) fn neutralizing_gas_shown(frame: &Value) -> bool {
    frame["sides"].as_array().is_some_and(|sides| {
        sides.iter().any(|side| {
            side["active"].as_array().is_some_and(|active| {
                active.iter().filter_map(Value::as_u64).any(|index| {
                    let pokemon = &side["party"][index as usize];
                    pokemon["ability"] == "neutralizinggas"
                        && pokemon["hp"].as_u64().is_some_and(|hp| hp > 0)
                        // (A volatile with no value shows as `null`: its key is what counts.)
                        && pokemon["volatiles"].get("gastroacid").is_none()
                })
            })
        })
    })
}
