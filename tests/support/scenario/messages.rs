//! Showdown's hit messages against the events' (DESIGN.md §48.4.5, E5a): at each checkpoint, the
//! boundary's `-miss`, `-crit`, `-supereffective`, `-resisted` and `-hitcount` lines against the
//! records the engines rendered since the last checkpoint, kind by kind and Pokémon by Pokémon.

use std::collections::{BTreeMap, BTreeSet};

use pokemon_battle_engine::events::{BattleEvent, Effectiveness, EventRecord};
use pokemon_battle_engine::ids::PokemonId;
use serde_json::Value;

use super::model::{Compiled, Who};
use super::plan::ReplayReport;

/// How many of each message a checkpoint has: by kind, the Pokémon it names (a miss its user,
/// the others their target) and a hit count's number.
type Tally = BTreeMap<(&'static str, PokemonId, u8), usize>;

/// The kinds compared, as the oracle names them.
const KINDS: [&str; 5] = ["miss", "crit", "supereffective", "resisted", "hitcount"];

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
        let Some(kind) = KINDS
            .iter()
            .find(|kind| event["kind"].as_str() == Some(**kind))
        else {
            continue;
        };
        let Some(pokemon) = serde_json::from_value::<Who>(event["pokemon"].clone())
            .ok()
            .and_then(|who| named(compiled, &who))
        else {
            report
                .divergences
                .push(format!("{checkpoint}: messages: no Pokémon for {event}"));
            continue;
        };
        let count = event["count"]
            .as_u64()
            .and_then(|count| u8::try_from(count).ok())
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
                if kind == "hitcount" {
                    format!(" ×{count}")
                } else {
                    String::new()
                }
            ));
        }
    }
}

/// Adds what `event` says to `tally`.
fn tally(tally: &mut Tally, event: &BattleEvent) {
    let mut add = |kind: &'static str, pokemon: PokemonId, count: u8| {
        *tally.entry((kind, pokemon, count)).or_default() += 1;
    };
    match *event {
        BattleEvent::Missed { user, .. } => add("miss", user.pokemon, 0),
        BattleEvent::HitResult {
            target,
            critical,
            effectiveness,
        } => {
            match effectiveness {
                Effectiveness::Super => add("supereffective", target.pokemon, 0),
                Effectiveness::Resisted => add("resisted", target.pokemon, 0),
                _ => {}
            }
            if critical {
                add("crit", target.pokemon, 0);
            }
        }
        BattleEvent::HitCount { target, hits } => add("hitcount", target.pokemon, hits),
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
