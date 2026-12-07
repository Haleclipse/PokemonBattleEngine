//! What the end of the turn needs decided: the residual's cures and faints, the speed ties
//! Neutralizing Gas clearing draws.

use pokemon_battle_engine::engine::BattleSnapshot;
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::ResidualKind;
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::model::{Compiled, Who};
use crate::support::scenario::plan::{restore_with_tape, who_to_id};
use crate::support::scenario::who_from_text;

/// What Showdown reported for the end of the turn that needs a decision: who Shed Skin cured
/// (`-activate|p|ability: Shed Skin`), who thawed in the residual (Gen 2:
/// `-curestatus|p|frz|[msg]` after the turn's `residual` marker), who fell asleep there
/// (`-status|p|slp`: Yawn ran out), whom a Healer cured (the `-curestatus` right after its
/// `-activate|p|ability: Healer`), and who Harvest gave its berry back
/// (`-item|p|X|[from] ability: Harvest`).
pub fn extract_residual_cures(events: &[Value]) -> Vec<(Who, ResidualKind)> {
    let mut out = Vec::new();
    let mut in_residual = false;
    let mut healer_activated = false;
    for event in events {
        let healer = std::mem::take(&mut healer_activated);
        if event["kind"] == "residual" {
            in_residual = true;
        } else if event["kind"] == "activate"
            && let Some(args) = event["args"].as_array()
            && args.get(1).and_then(Value::as_str) == Some("ability: Healer")
        {
            healer_activated = true;
        } else if healer
            && event["kind"] == "curestatus"
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
        {
            out.push((who, ResidualKind::Healer));
        } else if event["kind"] == "activate"
            && let Some(args) = event["args"].as_array()
            && args.get(1).and_then(Value::as_str) == Some("ability: Shed Skin")
            && let Some(who) = args.first().and_then(who_from_text)
        {
            out.push((who, ResidualKind::ShedSkin));
        } else if event["kind"] == "item"
            && let Some(args) = event["args"].as_array()
            && args.get(2).and_then(Value::as_str) == Some("[from] ability: Harvest")
            && let Some(who) = args.first().and_then(who_from_text)
        {
            out.push((who, ResidualKind::Harvest));
        } else if in_residual
            && event["kind"] == "curestatus"
            && event["status"] == "frz"
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
        {
            out.push((who, ResidualKind::FreezeThaw));
        } else if in_residual
            && event["kind"] == "curestatus"
            && event["from"] == "[from] move: Uproar"
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
        {
            // Gen 3-4 (issues.md I63): woken by an uproar's turn-end step.
            out.push((who, ResidualKind::Uproar));
        } else if in_residual
            && event["kind"] == "status"
            && event["status"] == "slp"
            && let Ok(who) = serde_json::from_value::<Who>(event["pokemon"].clone())
        {
            out.push((who, ResidualKind::Yawn));
        } else if in_residual
            && event["kind"] == "start"
            && event["args"][1] == "confusion"
            && event["args"][2] == "[fatigue]"
            && let Some(who) = who_from_text(&event["args"][0])
        {
            // A lock (Thrash and its kind) that ended in the residual: its fatigue.
            out.push((who, ResidualKind::Rampage));
        }
    }
    out
}

/// Who fell in the residual, and at which handler (whose holder): the source of the last damage
/// the log shows it before its `faint` — the weather (Sandstorm, Hail, Dry Skin, Solar Power), its
/// own poison, burn, Leech Seed, binding, Nightmare, Curse, Salt Cure, Sticky Barb, Black Sludge,
/// a foreseen strike, a foe's Bad Dreams — or Perish Song's count. A fall the log does not tie to
/// a handler is left out (R-M9-51).
pub fn extract_residual_faints(events: &[Value]) -> Vec<(Who, ResidualKind, Who)> {
    let mut out = Vec::new();
    let mut in_residual = false;
    let mut last: Vec<(Who, ResidualKind, Who)> = Vec::new();
    let mut foreseen: Option<Who> = None;
    for event in events {
        let kind = event["kind"].as_str().unwrap_or("");
        if kind == "residual" {
            in_residual = true;
            continue;
        }
        if !in_residual {
            continue;
        }
        let pokemon = serde_json::from_value::<Who>(event["pokemon"].clone()).ok();
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let arg = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or("");
        let mut mark = |who: Who, what: ResidualKind, holder: Who| {
            last.retain(|(w, _, _)| *w != who);
            last.push((who, what, holder));
        };
        match kind {
            "end" if arg(1).contains("Future Sight") || arg(1).contains("Doom Desire") => {
                foreseen = who_from_text(&args[0]);
            }
            "damage" => {
                let Some(who) = pokemon else { continue };
                let from = event["from"].as_str().unwrap_or("");
                let of = event["of"].as_str().unwrap_or("");
                let what = if from.is_empty() && foreseen.as_ref() == Some(&who) {
                    Some(ResidualKind::FutureAttack)
                } else if ["Sandstorm", "Hail", "Dry Skin", "Solar Power"]
                    .iter()
                    .any(|weather| from.contains(weather))
                {
                    Some(ResidualKind::Weather)
                } else if from == "[from] psn" {
                    Some(ResidualKind::Poison)
                } else if from == "[from] brn" {
                    Some(ResidualKind::Burn)
                } else if from.contains("Leech Seed") {
                    Some(ResidualKind::LeechSeed)
                } else if of == "[partiallytrapped]" {
                    Some(ResidualKind::PartiallyTrapped)
                } else if from.contains("Nightmare") {
                    Some(ResidualKind::Nightmare)
                } else if from.contains("Curse") {
                    Some(ResidualKind::Curse)
                } else if from.contains("Salt Cure") {
                    Some(ResidualKind::SaltCure)
                } else if from.contains("Sticky Barb") {
                    Some(ResidualKind::StickyBarb)
                } else if from.contains("Black Sludge") {
                    Some(ResidualKind::BlackSludge)
                } else if from.contains("Bad Dreams") {
                    // The handler is the foe's: its holder is the `[of]`.
                    if let Some(holder) =
                        who_from_text(&Value::from(of.strip_prefix("[of] ").unwrap_or(of)))
                    {
                        mark(who, ResidualKind::BadDreams, holder);
                    }
                    continue;
                } else {
                    None
                };
                match what {
                    Some(what) => mark(who.clone(), what, who),
                    None => last.retain(|(w, _, _)| *w != who),
                }
            }
            "start" if arg(1) == "perish0" => {
                if let Some(who) = who_from_text(&args[0]) {
                    mark(who.clone(), ResidualKind::PerishSong, who);
                }
            }
            "faint" => {
                if let Some(who) = pokemon
                    && let Some(fall) = last.iter().find(|(w, _, _)| *w == who)
                {
                    out.push(fall.clone());
                }
            }
            _ => {}
        }
    }
    out
}

/// Neutralizing Gas clearing in this boundary (`-end|<holder>|ability: Neutralizing Gas`,
/// DESIGN.md R203): the Pokémon that draw a `SpeedTie` as the others' abilities start again
/// (`BattleEngine::neutralizing_gas_restart_ties`), each ranked by the order the restarted
/// abilities announce themselves after it (`-ability`, a weather's or terrain's `[of]`).
/// Optional: the step may not be the one the gas clears in.
pub(in crate::support::scenario) fn neutralizing_gas_tape(
    compiled: &Compiled,
    before: &BattleSnapshot,
    oracle_frame: &Value,
) -> Vec<RandomOverride> {
    let events = oracle_frame["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let Some(at) = events
        .iter()
        .position(|e| e["kind"] == "end" && e["args"][1] == "ability: Neutralizing Gas")
    else {
        return Vec::new();
    };
    let Some(holder) =
        who_from_text(&events[at]["args"][0]).and_then(|who| who_to_id(&before.state, &who))
    else {
        return Vec::new();
    };
    let drawing =
        restore_with_tape(compiled, before, Vec::new()).neutralizing_gas_restart_ties(holder);
    let mut shown: Vec<PokemonId> = Vec::new();
    for event in &events[at + 1..] {
        let args = event["args"].as_array();
        let who = match event["kind"].as_str() {
            Some("ability") => args.and_then(|args| args.first()).and_then(who_from_text),
            Some("weather" | "fieldstart") => args
                .into_iter()
                .flatten()
                .find_map(|arg| arg.as_str()?.strip_prefix("[of] ").map(str::to_owned))
                .and_then(|text| who_from_text(&Value::String(text))),
            _ => None,
        };
        if let Some(id) = who.and_then(|who| who_to_id(&before.state, &who))
            && !shown.contains(&id)
        {
            shown.push(id);
        }
    }
    let mut ranked = drawing.clone();
    ranked.sort_by_key(|id| shown.iter().position(|s| s == id).unwrap_or(usize::MAX));
    drawing
        .iter()
        .map(|id| {
            let rank = ranked.iter().position(|r| r == id).unwrap_or(0);
            RandomOverride::raw(RandomRequestKind::SpeedTie, (drawing.len() - rank) as u64)
                .optional()
        })
        .collect()
}
