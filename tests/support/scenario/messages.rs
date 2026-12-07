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

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::events::{BattleEvent, Cause, Effectiveness, EventRecord, TurnOrder};
use pokemon_battle_engine::ids::{AbilityId, ItemId, MoveId, PokemonId};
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

/// The `-activate` effects compared.
const ACTIVATED: [&str; 8] = [
    "move: Snatch",
    "move: After You",
    "move: Quash",
    "ability: Dancer",
    "ability: Lightning Rod",
    "ability: Storm Drain",
    "move: Endure",
    "item: Focus Band",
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
    let seen = {
        let records: Vec<&EventRecord> = compiled
            .events
            .iter()
            .map(|(_, record)| record)
            .chain(compiled.engine.events())
            .collect();
        let from = compiled.messages_compared.min(records.len());
        for record in &records[from..] {
            tally(&mut ours, record.omniscient());
        }
        records.len()
    };
    compiled.messages_compared = seen;
    let mut theirs = Tally::new();
    let events = oracle_frame["events"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for event in events {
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
        "activate" if event["args"][1].as_str() == Some("move: Gravity") => {
            Some(("gravity", Some(who_from_text(&event["args"][0])?)))
        }
        "activate" if event["args"][1].as_str() == Some("confusion") => {
            Some(("confusion", Some(who_from_text(&event["args"][0])?)))
        }
        "activate" if event["args"][1].as_str() == Some("move: Attract") => {
            Some(("attract", Some(who_from_text(&event["args"][0])?)))
        }
        "activate" => {
            let effect = event["args"][1].as_str()?;
            let kind = ACTIVATED.into_iter().find(|kind| *kind == effect)?;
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

/// Adds what `event` says to `tally`.
fn tally(tally: &mut Tally, event: &BattleEvent) {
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
            _ => {}
        },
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
