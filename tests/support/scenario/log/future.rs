//! The foreseen attacks' strikes (Future Sight, Doom Desire) and the damage their hints leave.

use serde_json::Value;

use crate::support::scenario::model::{BerryDraw, Who, berry_eaten};
use crate::support::scenario::tape_template::frame_pokemon;
use crate::support::scenario::who_from_text;

/// A foreseen attack's strike as the log shows it (`-end|<target>|move: Future Sight`, DESIGN.md
/// §15.22), with what followed it for that target.
#[derive(Debug, Clone)]
pub(in crate::support::scenario) struct FutureStrikeOracle {
    pub(in crate::support::scenario) target: Who,
    pub(in crate::support::scenario) missed: bool,
    pub(in crate::support::scenario) immune: bool,
    pub(in crate::support::scenario) critical: bool,
    /// The target's Focus Band held it (`-activate|<target>|item: Focus Band`).
    pub(in crate::support::scenario) focus_band_held: bool,
    /// What a berry the strike's `Update` fed the target drew (Starf Berry's stat).
    pub(in crate::support::scenario) berry_draw: Option<BerryDraw>,
    /// The user's Toxic Chain statused the target the strike damaged (`-status|target|tox|[from]
    /// ability: Toxic Chain`, its `onSourceDamagingHit`; R-M11-33).
    pub(in crate::support::scenario) dealt_status: bool,
    /// The target's HP after the strike's damage; none when it took none (a miss, an immunity,
    /// a Substitute).
    pub(in crate::support::scenario) hp_after: Option<u16>,
}

/// The foreseen attacks this boundary's residual struck with, in log order.
pub(in crate::support::scenario) fn extract_future_strikes(
    events: &[Value],
) -> Vec<FutureStrikeOracle> {
    let mut out: Vec<FutureStrikeOracle> = Vec::new();
    let mut open = false;
    let mut fed = false;
    let mut eaten: Option<(Who, String)> = None;
    for event in events {
        let kind = event["kind"].as_str().unwrap_or("");
        if kind == "end"
            && let Some(args) = event["args"].as_array()
            && matches!(
                args.get(1).and_then(Value::as_str),
                Some("move: Future Sight" | "move: Doom Desire")
            )
            && let Some(target) = args.first().and_then(who_from_text)
        {
            out.push(FutureStrikeOracle {
                target,
                missed: false,
                immune: false,
                critical: false,
                focus_band_held: false,
                berry_draw: None,
                dealt_status: false,
                hp_after: None,
            });
            open = true;
            fed = true;
            continue;
        }
        // The strike's `Update` (DESIGN.md R277): a berry it fed its target draws.
        let previous = eaten.take();
        eaten = berry_eaten(event);
        if fed
            && let Some(strike) = out.last_mut()
            && let Some((eater, Some(draw))) = BerryDraw::berry_boost(previous.as_ref(), event)
            && eater == strike.target
        {
            strike.berry_draw = Some(draw);
        }
        // The user's Toxic Chain on the target the strike damaged: after the damage line.
        if fed
            && kind == "status"
            && event["from"]
                .as_str()
                .is_some_and(|f| f.contains("ability: Toxic Chain"))
            && let Some(strike) = out.last_mut()
            && strike.hp_after.is_some()
            && serde_json::from_value::<Who>(event["pokemon"].clone())
                .ok()
                .is_some_and(|who| who.side == strike.target.side && who.name == strike.target.name)
        {
            strike.dealt_status = true;
        }
        if matches!(kind, "residual" | "turn" | "move") {
            fed = false;
        }
        if !open {
            continue;
        }
        let Some(strike) = out.last_mut() else {
            continue;
        };
        let about = |field: &str| {
            serde_json::from_value::<Who>(event[field].clone())
                .ok()
                .is_some_and(|who| who.side == strike.target.side && who.name == strike.target.name)
        };
        match kind {
            // `-miss|source|target`: the target in `detail`.
            "miss" => {
                strike.missed = true;
                open = false;
            }
            "immune" if about("pokemon") => {
                strike.immune = true;
                open = false;
            }
            "crit" if about("pokemon") => strike.critical = true,
            "activate"
                if event["args"].get(1).and_then(Value::as_str) == Some("item: Focus Band")
                    && event["args"]
                        .get(0)
                        .and_then(who_from_text)
                        .is_some_and(|who| who == strike.target) =>
            {
                strike.focus_band_held = true;
            }
            "damage" if about("pokemon") && event["from"].is_null() => {
                strike.hp_after = event["hp"].as_u64().map(|hp| hp as u16);
                open = false;
            }
            "residual" | "turn" => open = false,
            _ => {}
        }
    }
    out
}

/// Gen 4 Future Sight / Doom Desire (§15.22): the damage the strike dealt to the foreseen slot
/// (`target`'s side and slot), read from the boundary frames after `from` — its occupant's HP
/// before the strike (its last HP in that boundary's events, or the frame before's) less the HP
/// after — and whether it knocked the occupant out (any larger damage then fits). None when no
/// strike shows HP damage (a miss, an immunity, a battle over before it). A Substitute that took
/// the strike shows it by its HP; one another move struck earlier that turn leaves the strike's
/// share open, at most the turn's whole loss (`ForeseenDamage::AtMost`, R-M8-164).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::support::scenario) enum ForeseenDamage {
    /// What the strike dealt, and whether it knocked out (or broke the doll).
    Dealt(u16, bool),
    /// A doll struck earlier in the strike's turn too: the strike took at most this much (or,
    /// when it broke the doll, anything).
    AtMost(u16, bool),
}

pub(in crate::support::scenario) fn future_damage_hint(
    frames: &[Option<&Value>],
    from: usize,
    target: &Who,
) -> Option<ForeseenDamage> {
    let same = |event: &Value, who: &Who| {
        serde_json::from_value::<Who>(event["pokemon"].clone())
            .ok()
            .is_some_and(|other| other.side == who.side && other.name == who.name)
    };
    for index in from + 1..frames.len() {
        let Some(frame) = frames[index] else {
            continue;
        };
        let events = frame["events"].as_array()?;
        for (at, event) in events.iter().enumerate() {
            let Some(args) = event["args"].as_array() else {
                continue;
            };
            if event["kind"] != "end"
                || !matches!(
                    args.get(1).and_then(Value::as_str),
                    Some("move: Future Sight" | "move: Doom Desire")
                )
            {
                continue;
            }
            let Some(struck) = args.first().and_then(who_from_text) else {
                continue;
            };
            // A target named without a place (a fainted foe, `p2: Slaking`): the slot the use
            // aimed at, the first (`foreseen_spot`, R-M8-89).
            if struck.side != target.side || struck.slot != target.slot.or(Some(0)) {
                continue;
            }
            // A strike a Substitute took (`-activate|p|Substitute|[damage]`, `-end|p|Substitute`
            // as it breaks): the doll's HP the frames show, before and at this boundary — a
            // broken doll took at least what it had (R-M8-101).
            let on_doll = events[at + 1..]
                .iter()
                .take_while(|later| later["kind"] != "residual" && later["kind"] != "damage")
                .find_map(|later| {
                    let args = later["args"].as_array()?;
                    let doll = args.first().and_then(who_from_text)? == struck
                        && args.get(1).and_then(Value::as_str) == Some("Substitute");
                    match later["kind"].as_str() {
                        Some("activate") if doll => Some(false),
                        Some("end") if doll => Some(true),
                        _ => None,
                    }
                });
            if let Some(broken) = on_doll {
                let doll_hp = |frame: &Value| {
                    frame_pokemon(frame, &struck)?["volatiles"]["substitute"].as_u64()
                };
                let previous = frames[..index].iter().rev().find_map(|frame| *frame)?;
                // A doll put up earlier in the strike's turn (`-start|p|Substitute`) is in no
                // earlier frame: it started with a quarter of the max HP (`floor(maxhp / 4)`,
                // DESIGN.md R-M9-28).
                let made_this_turn = || {
                    events[..at].iter().any(|earlier| {
                        earlier["kind"] == "start"
                            && earlier["args"].as_array().is_some_and(|args| {
                                args.first().and_then(who_from_text).as_ref() == Some(&struck)
                                    && args.get(1).and_then(Value::as_str) == Some("Substitute")
                            })
                    })
                };
                let had = match doll_hp(previous) {
                    Some(hp) => hp as u16,
                    None if made_this_turn() => {
                        (frame_pokemon(frame, &struck)?["max_hp"].as_u64()? / 4) as u16
                    }
                    None => return None,
                };
                // Another move struck the doll earlier that turn: the loss is both hits'.
                let struck_before = events[..at].iter().any(|earlier| {
                    earlier["kind"] == "activate"
                        && earlier["args"].as_array().is_some_and(|args| {
                            args.first().and_then(who_from_text).as_ref() == Some(&struck)
                                && args.get(1).and_then(Value::as_str) == Some("Substitute")
                        })
                });
                let lost = if broken {
                    had
                } else {
                    had.saturating_sub(doll_hp(frame)? as u16)
                };
                return Some(if struck_before {
                    ForeseenDamage::AtMost(lost, broken)
                } else {
                    ForeseenDamage::Dealt(lost, broken)
                });
            }
            let before = events[..at]
                .iter()
                .rev()
                .filter(|earlier| same(earlier, &struck))
                .find_map(|earlier| earlier["hp"].as_u64())
                .or_else(|| {
                    let previous = frames[..index].iter().rev().find_map(|frame| *frame)?;
                    frame_pokemon(previous, &struck)?["hp"].as_u64()
                })? as u16;
            let after = events[at + 1..]
                .iter()
                .take_while(|later| later["kind"] != "residual" && later["kind"] != "end")
                .find(|later| {
                    later["kind"] == "damage" && same(later, &struck) && later["from"].is_null()
                })?["hp"]
                .as_u64()? as u16;
            return Some(ForeseenDamage::Dealt(
                before.saturating_sub(after),
                after == 0,
            ));
        }
    }
    None
}
