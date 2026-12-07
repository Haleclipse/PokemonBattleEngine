//! Showdown's messages against the events' (DESIGN.md §48.4.5, E5): at each checkpoint, the
//! boundary's lines of the kinds compared against the records the engines rendered since the last
//! checkpoint, kind by kind and Pokémon by Pokémon.
//!
//! - E5a, the hit messages: `-miss`, `-crit`, `-supereffective`, `-resisted`, `-hitcount`.
//! - E5b, the other moves' notices: Snatch's, After You's, Quash's, Dancer's, Lightning Rod's and
//!   Storm Drain's `-activate`, Instruct's `-singleturn`, a Pledge's `-waiting` and `-combine`.
//! - E5c, a Substitute taking a hit: `-activate|p|Substitute|[damage]` (`move: Substitute` from
//!   Gen 6); Endure's, Focus Band's and Sturdy's hold on 1 HP; confusion's and infatuation's
//!   `-activate` as their holder comes to move; `-ohko`; Perish Song's `-start|p|perishN`;
//!   Gravity's `-activate` on each Pokémon it brings down.
//! - E5d, the other `-activate`s of an event the engine had: Protect's (Max Guard's) block, Bide
//!   storing, `trapped`, a partial trap starting (not in Gen 1, whose binding says nothing),
//!   Skill Swap, Mimic's copy (`-start|p|Mimic|move` in Gen 1 and from Gen 5) and Sketch's (Gen
//!   2-4 write Mimic's line), Quick Claw, Spite, Lock-On and Mind Reader (counted, not named).
//!
//! `MESSAGES_DEBUG=1` prints each checkpoint's events, both engines'.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::events::{
    BattleEvent, BlockReason, Cause, Effectiveness, EventRecord, TurnOrder,
};
use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId, PokemonId};
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::{FieldConditionKind, VolatileConditionKind};
use serde_json::Value;

use super::log::who_from_text;
use super::model::{Compiled, Who};
use super::plan::ReplayReport;

/// How many of each message a checkpoint has: by kind, the Pokémon it names (a miss its user,
/// an `-activate` its holder, a hit message its target; `-combine` none) and a hit count's
/// number.
type Tally = BTreeMap<(&'static str, Option<PokemonId>, u8), usize>;

/// The kinds of a Pokémon's own line compared, as the oracle names them.
const KINDS: [&str; 6] = [
    "miss",
    "crit",
    "supereffective",
    "resisted",
    "hitcount",
    "waiting",
];

/// The `-singleturn` effect compared.
const INSTRUCT: &str = "move: Instruct";

pub(super) fn compare_messages(
    report: &mut ReplayReport,
    checkpoint: &str,
    compiled: &mut Compiled,
    oracle_frame: &Value,
) {
    let mut ours = Tally::new();
    // `MESSAGES_DEBUG=1`: each checkpoint's events, both engines'.
    let debug = std::env::var_os("MESSAGES_DEBUG").is_some();
    let seen = {
        let records: Vec<&EventRecord> = compiled
            .events
            .iter()
            .map(|(_, record)| record)
            .chain(compiled.engine.events())
            .collect();
        let from = compiled.messages_compared.min(records.len());
        for record in &records[from..] {
            tally(&mut ours, record.omniscient(), compiled.rules.generation());
            if debug {
                eprintln!("{checkpoint} rust: {:?}", record.omniscient());
            }
        }
        records.len()
    };
    compiled.messages_compared = seen;
    let mut theirs = Tally::new();
    let events = oracle_frame["events"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for event in events {
        if debug {
            eprintln!("{checkpoint} showdown: {event}");
        }
        let Some((kind, who)) = showdown_kind(event) else {
            continue;
        };
        let pokemon = match who {
            Some(who) => match named(compiled, &who) {
                Some(pokemon) => Some(pokemon),
                None => {
                    report
                        .divergences
                        .push(format!("{checkpoint}: messages: no Pokémon for {event}"));
                    continue;
                }
            },
            None => None,
        };
        // A hit count's number; Perish Song's count, off `perishN`.
        let count = match kind {
            "perish" => event["args"][1]
                .as_str()
                .and_then(|effect| effect.strip_prefix("perish"))
                .and_then(|count| count.parse().ok()),
            _ => event["count"]
                .as_u64()
                .and_then(|count| u8::try_from(count).ok()),
        }
        .unwrap_or(0);
        *theirs.entry((kind, pokemon, count)).or_default() += 1;
    }
    let keys: BTreeSet<_> = ours.keys().chain(theirs.keys()).copied().collect();
    for key in keys {
        let (rust, showdown) = (
            ours.get(&key).copied().unwrap_or(0),
            theirs.get(&key).copied().unwrap_or(0),
        );
        if rust != showdown {
            let (kind, pokemon, count) = key;
            report.divergences.push(format!(
                "{checkpoint}: messages: {kind} {pokemon:?}{} rust={rust} showdown={showdown}",
                if matches!(kind, "hitcount" | "perish") {
                    format!(" ×{count}")
                } else {
                    String::new()
                }
            ));
        }
    }
}

/// The kind an oracle event is compared as, with the Pokémon it names (none for `-combine`), or
/// none for a kind not compared.
fn showdown_kind(event: &Value) -> Option<(&'static str, Option<Who>)> {
    let who = || serde_json::from_value::<Who>(event["pokemon"].clone()).ok();
    match event["kind"].as_str()? {
        "activate"
            if matches!(
                event["args"][1].as_str(),
                Some("Substitute" | "move: Substitute")
            ) && event["args"][2].as_str() == Some("[damage]") =>
        {
            Some(("substitute", Some(who_from_text(&event["args"][0])?)))
        }
        "activate" => {
            let kind = activate_kind(event["args"][1].as_str()?)?;
            if kind == "lock-on" {
                return Some((kind, None));
            }
            Some((kind, Some(who_from_text(&event["args"][0])?)))
        }
        "singleturn" if event["move"].as_str() == Some(INSTRUCT) => Some((INSTRUCT, who())),
        "combine" => Some(("combine", None)),
        "ohko" => Some(("ohko", None)),
        // Perish Song's count as the turn ends (`-start|p|perishN`; the use's are `[silent]`).
        "start"
            if event["args"][1]
                .as_str()
                .is_some_and(|effect| effect.starts_with("perish"))
                && event["args"].as_array().is_some_and(|args| args.len() == 2) =>
        {
            Some(("perish", Some(who_from_text(&event["args"][0])?)))
        }
        // Mimic's copy as later generations write it (`-start|p|Mimic|move`).
        "start" if event["args"][1].as_str() == Some("Mimic") => {
            Some(("mimic", Some(who_from_text(&event["args"][0])?)))
        }
        // Sturdy holding a hit (`-ability|p|Sturdy`, no `[from]`).
        "ability"
            if event["args"][1].as_str() == Some("Sturdy")
                && event["args"].as_array().is_some_and(|args| args.len() == 2) =>
        {
            Some(("ability: Sturdy", Some(who_from_text(&event["args"][0])?)))
        }
        kind => {
            let kind = KINDS.into_iter().find(|known| *known == kind)?;
            Some((kind, who()))
        }
    }
}

/// The kind an `-activate` effect is compared as (the Pokémon it names first), or none for one
/// not compared.
fn activate_kind(effect: &str) -> Option<&'static str> {
    Some(match effect {
        // E5b.
        "move: Snatch" => "move: Snatch",
        "move: After You" => "move: After You",
        "move: Quash" => "move: Quash",
        "ability: Dancer" => "ability: Dancer",
        "ability: Lightning Rod" => "ability: Lightning Rod",
        "ability: Storm Drain" => "ability: Storm Drain",
        // E5c.
        "move: Endure" => "move: Endure",
        "item: Focus Band" => "item: Focus Band",
        "move: Gravity" => "gravity",
        "confusion" => "confusion",
        "move: Attract" => "attract",
        // E5d.
        "move: Protect" | "Protect" | "move: Max Guard" => "protect",
        "move: Bide" | "Bide" => "bide",
        "trapped" => "trapped",
        "move: Wrap" | "move: Bind" | "move: Fire Spin" | "move: Sand Tomb" | "move: Whirlpool"
        | "move: Clamp" | "move: Infestation" | "move: Magma Storm" | "move: Snap Trap"
        | "move: Thunder Cage" => "partial trap",
        "Skill Swap" | "move: Skill Swap" => "skill swap",
        "move: Mimic" => "mimic",
        "move: Sketch" => "sketch",
        "item: Quick Claw" => "item: Quick Claw",
        "move: Spite" => "spite",
        "move: Lock-On" | "move: Mind Reader" => "lock-on",
        _ => return None,
    })
}

/// Adds what `event` says to `tally`.
fn tally(tally: &mut Tally, event: &BattleEvent, generation: Generation) {
    let mut add = |kind: &'static str, pokemon: Option<PokemonId>, count: u8| {
        *tally.entry((kind, pokemon, count)).or_default() += 1;
    };
    match *event {
        BattleEvent::Missed { user, .. } => add("miss", Some(user.pokemon), 0),
        BattleEvent::HitResult {
            target,
            critical,
            effectiveness,
        } => {
            match effectiveness {
                Effectiveness::Super => add("supereffective", Some(target.pokemon), 0),
                Effectiveness::Resisted => add("resisted", Some(target.pokemon), 0),
                _ => {}
            }
            if critical {
                add("crit", Some(target.pokemon), 0);
            }
        }
        BattleEvent::HitCount { target, hits } => add("hitcount", Some(target.pokemon), hits),
        BattleEvent::MoveSnatched { pokemon, .. } => add("move: Snatch", Some(pokemon.pokemon), 0),
        BattleEvent::SubstituteHit {
            pokemon,
            broken: false,
        } => add("substitute", Some(pokemon.pokemon), 0),
        BattleEvent::OneHitKo { .. } => add("ohko", None, 0),
        BattleEvent::FieldConditionActivated {
            pokemon,
            kind: FieldConditionKind::Gravity,
        } => add("gravity", Some(pokemon.pokemon), 0),
        BattleEvent::PerishCount { pokemon, count } => add("perish", Some(pokemon.pokemon), count),
        BattleEvent::VolatileActivated { pokemon, kind } => match kind {
            VolatileConditionKind::Confusion => add("confusion", Some(pokemon.pokemon), 0),
            VolatileConditionKind::Attract => add("attract", Some(pokemon.pokemon), 0),
            VolatileConditionKind::Bide => add("bide", Some(pokemon.pokemon), 0),
            _ => {}
        },
        BattleEvent::VolatileStarted { pokemon, kind, .. } => match kind {
            VolatileConditionKind::Trapped => add("trapped", Some(pokemon.pokemon), 0),
            // Gen 1's binding says nothing as it starts (Showdown's gen1 mod; `cant` follows).
            VolatileConditionKind::PartiallyTrapped if generation != Generation::Gen1 => {
                add("partial trap", Some(pokemon.pokemon), 0);
            }
            // Counted, not named: Gen 2's lock is the target's flag, the line its user's.
            VolatileConditionKind::LockOn | VolatileConditionKind::LockedOn => {
                add("lock-on", None, 0);
            }
            _ => {}
        },
        BattleEvent::MoveBlocked {
            target,
            reason: BlockReason::Protected,
            ..
        } => add("protect", Some(target.pokemon), 0),
        BattleEvent::AbilitiesSwapped { source, .. } => add("skill swap", Some(source.pokemon), 0),
        BattleEvent::MoveCopied {
            pokemon,
            by: MoveId::MIMIC,
            ..
        } => add("mimic", Some(pokemon.pokemon), 0),
        // Gen 2-4's Sketch writes Mimic's line (Showdown's gen4 mod).
        BattleEvent::MoveCopied {
            pokemon,
            by: MoveId::SKETCH,
            ..
        } => add(
            if matches!(
                generation,
                Generation::Gen2 | Generation::Gen3 | Generation::Gen4
            ) {
                "mimic"
            } else {
                "sketch"
            },
            Some(pokemon.pokemon),
            0,
        ),
        BattleEvent::ItemActivated {
            pokemon,
            item: ItemId::QUICK_CLAW,
        } => add("item: Quick Claw", Some(pokemon.pokemon), 0),
        BattleEvent::PpChanged {
            pokemon,
            cause:
                Some(Cause::Move {
                    move_id: MoveId::SPITE,
                    ..
                }),
            ..
        } => add("spite", Some(pokemon.pokemon), 0),
        BattleEvent::Endured {
            pokemon,
            cause: Some(cause),
        } => {
            let kind = match cause {
                Cause::Move {
                    move_id: MoveId::ENDURE,
                    ..
                } => "move: Endure",
                Cause::Item {
                    item: ItemId::FOCUS_BAND,
                    ..
                } => "item: Focus Band",
                Cause::Ability {
                    ability: AbilityId::STURDY,
                    ..
                } => "ability: Sturdy",
                _ => return,
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::OrderChanged { pokemon, to } => {
            let kind = match to {
                TurnOrder::Next => "move: After You",
                _ => "move: Quash",
            };
            add(kind, Some(pokemon.pokemon), 0);
        }
        BattleEvent::AbilityShown {
            pokemon,
            ability: AbilityId::DANCER,
        } => add("ability: Dancer", Some(pokemon.pokemon), 0),
        BattleEvent::MoveRedirected {
            to,
            cause: Some(Cause::Ability { ability, .. }),
            ..
        } if matches!(ability, AbilityId::LIGHTNING_ROD | AbilityId::STORM_DRAIN) => {
            let kind = if ability == AbilityId::LIGHTNING_ROD {
                "ability: Lightning Rod"
            } else {
                "ability: Storm Drain"
            };
            add(kind, Some(to.pokemon), 0);
        }
        BattleEvent::Instructed { pokemon, .. } => add(INSTRUCT, Some(pokemon.pokemon), 0),
        BattleEvent::PledgeWaiting { pokemon, .. } => add("waiting", Some(pokemon.pokemon), 0),
        BattleEvent::PledgesCombined { .. } => add("combine", None, 0),
        _ => {}
    }
}

/// The Pokémon Showdown calls `who`: by its name on its side.
fn named(compiled: &Compiled, who: &Who) -> Option<PokemonId> {
    let index = compiled.names[who.side]
        .iter()
        .position(|name| *name == who.name)?;
    compiled.teams[who.side].get(index).copied()
}
