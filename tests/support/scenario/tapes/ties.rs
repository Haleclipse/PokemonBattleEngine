//! The speed ties drawn: the leads', a replacement's, the entrants', the residual's.

use pokemon_battle_engine::engine::TraceEvent;
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::ResidualKind;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::who_from_text;
use crate::support::scenario::model::{Compiled, Who, label_to_id};
use crate::support::scenario::plan::who_to_id;

/// The leads in the order `run_lead_switch_ins` starts them: fastest first, the ties in the
/// order Showdown first names them (as `lead_tie_tape` plans).
pub(in crate::support::scenario) fn lead_order(
    compiled: &Compiled,
    initial: Option<&Value>,
) -> Vec<PokemonId> {
    let shown_at = first_named_at(compiled, initial);
    let mut leads = compiled.engine.lead_speeds();
    leads.sort_by_key(|(id, speed)| (std::cmp::Reverse(*speed), shown_at(*id)));
    leads.into_iter().map(|(id, _)| id).collect()
}

/// Where each Pokémon is first named among a frame's events (switches aside): the leads in the
/// initial frame, simultaneous entrants in their replacements' frame. The Pokémon a Trace copies
/// from (its line's `[of]`) does nothing there: a lead tied with it is not behind it (R-M11-180).
pub(in crate::support::scenario) fn first_named_at(
    compiled: &Compiled,
    initial: Option<&Value>,
) -> impl Fn(PokemonId) -> usize {
    let events = initial
        .and_then(|frame| frame["events"].as_array())
        .cloned()
        .unwrap_or_default();
    let state = &compiled.engine.state();
    let mut named: Vec<PokemonId> = Vec::new();
    for event in events.iter().filter(|event| event["kind"] != "switch") {
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let traced = args
            .iter()
            .any(|arg| arg.as_str() == Some("[from] ability: Trace"));
        let whos = std::iter::once(serde_json::from_value::<Who>(event["pokemon"].clone()).ok())
            .chain(args.iter().map(|arg| {
                let text = arg.as_str()?;
                if traced && text.starts_with("[of] ") {
                    return None;
                }
                who_from_text(&Value::from(text.strip_prefix("[of] ").unwrap_or(text)))
            }))
            .flatten();
        for who in whos {
            if let Some(id) = label_to_id(compiled, &who).or_else(|| who_to_id(state, &who))
                && !named.contains(&id)
            {
                named.push(id);
            }
        }
    }
    move |id: PokemonId| named.iter().position(|n| *n == id).unwrap_or(usize::MAX)
}

/// The SpeedTie decisions of the leads' switch-in batch (`BattleEngine::lead_speed_ties`): tied
/// leads go in the order the initial frame first names them (the source of a weather, the
/// Intimidate user …); one it never names comes last.
pub(in crate::support::scenario) fn lead_tie_tape(
    compiled: &Compiled,
    initial: Option<&Value>,
) -> Vec<RandomOverride> {
    let ties = compiled.engine.lead_speed_ties();
    if ties.is_empty() {
        return Vec::new();
    }
    let shown_at = first_named_at(compiled, initial);
    ties.iter()
        .map(|(lead, speed)| {
            let mut members: Vec<PokemonId> = ties
                .iter()
                .filter(|(_, s)| s == speed)
                .map(|(id, _)| *id)
                .collect();
            members.sort_by_key(|id| shown_at(*id));
            let rank = members.iter().position(|id| id == lead).unwrap_or(0);
            RandomOverride::raw(RandomRequestKind::SpeedTie, (members.len() - rank) as u64)
        })
        .collect()
}

/// The SpeedTie decisions of the order simultaneous replacements come in (a probe's
/// `ReplacementTiesDrawn`): tied entrants go in the order the frame's `switch` events name them.
pub(in crate::support::scenario) fn replacement_tie_tape(
    compiled: &Compiled,
    events: &[TraceEvent],
    frame: &Value,
) -> Vec<RandomOverride> {
    let state = compiled.engine.state();
    let switched: Vec<PokemonId> = frame["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "switch")
        .filter_map(|event| {
            let who = serde_json::from_value::<Who>(event["pokemon"].clone()).ok()?;
            label_to_id(compiled, &who).or_else(|| who_to_id(state, &who))
        })
        .collect();
    let shown_at = |id: PokemonId| switched.iter().position(|s| *s == id).unwrap_or(usize::MAX);
    events
        .iter()
        .filter_map(|event| match event {
            TraceEvent::ReplacementTiesDrawn { tied } => Some(tied),
            _ => None,
        })
        .flat_map(|tied| {
            tied.iter().map(|(entrant, speed)| {
                let mut members: Vec<PokemonId> = tied
                    .iter()
                    .filter(|(_, s)| s == speed)
                    .map(|(id, _)| *id)
                    .collect();
                members.sort_by_key(|id| shown_at(*id));
                let rank = members.iter().position(|id| id == entrant).unwrap_or(0);
                RandomOverride::raw(RandomRequestKind::SpeedTie, (members.len() - rank) as u64)
            })
        })
        .collect()
}

/// The SpeedTie decisions of simultaneous replacements (a probe's `SwitchInTiesDrawn`): tied
/// entrants go in the order the frame first names them, as the leads do. Unplanned, the
/// decisions fell to the PRNG — and a Trace entrant's optional foe draw, planned next, was
/// passed over by the first of them (R-M8-140).
pub(in crate::support::scenario) fn entry_tie_tape(
    compiled: &Compiled,
    events: &[TraceEvent],
    frame: &Value,
) -> Vec<RandomOverride> {
    let shown_at = first_named_at(compiled, Some(frame));
    events
        .iter()
        .filter_map(|event| match event {
            TraceEvent::SwitchInTiesDrawn { tied } => Some(tied),
            _ => None,
        })
        .flat_map(|tied| {
            tied.iter().map(|(entrant, speed)| {
                let mut members: Vec<PokemonId> = tied
                    .iter()
                    .filter(|(_, s)| s == speed)
                    .map(|(id, _)| *id)
                    .collect();
                members.sort_by_key(|id| shown_at(*id));
                let rank = members.iter().position(|id| id == entrant).unwrap_or(0);
                RandomOverride::raw(RandomRequestKind::SpeedTie, (members.len() - rank) as u64)
            })
        })
        .collect()
}

/// The residual's `SpeedTie` decisions: the tapes to try, the first the plan. A tied handler
/// the log shows goes where it shows; one it does not — a duration-only handler, counting down
/// in silence — keeps its collection order in the plan, and the other tapes put it everywhere
/// else among its group. No frame shows that order unless the battle ends between them (the
/// residual stops there): the replay then takes the tape whose frame is the oracle's.
pub(in crate::support::scenario) fn residual_tie_tapes(
    compiled: &Compiled,
    state: &BattleState,
    oracle_frame: &Value,
) -> (Vec<Vec<RandomOverride>>, Vec<RandomOverride>) {
    let ties = compiled.engine.pending_residual_ties();
    if ties.handlers.is_empty() && ties.durations.is_empty() && ties.weather.is_empty() {
        return (vec![Vec::new()], Vec::new());
    }
    // What each closing event stands for: a residual kind on a Pokémon, or (`None`) the
    // weather's chip on it.
    let events = oracle_frame["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let start = events
        .iter()
        .position(|event| event["kind"] == "residual")
        .map_or(events.len(), |marker| marker + 1);
    let id_of = |who: &Who| label_to_id(compiled, who).or_else(|| who_to_id(state, who));
    let mut shown: Vec<(PokemonId, Option<ResidualKind>)> = Vec::new();
    for event in &events[start..] {
        let from = event["from"].as_str().unwrap_or("");
        let args = event["args"].as_array().cloned().unwrap_or_default();
        let arg = |i: usize| args.get(i).and_then(Value::as_str).unwrap_or("");
        let pokemon = serde_json::from_value::<Who>(event["pokemon"].clone()).ok();
        let (who, what) = match event["kind"].as_str().unwrap_or("") {
            // Bad Dreams' chip on a sleeping foe (`-damage|foe|…|[from] ability: Bad Dreams|[of]
            // holder`) is its holder's handler: a holder the other's chip knocks out first runs
            // none, and shows nowhere (R-M11-342).
            "damage" if from == "[from] ability: Bad Dreams" => (
                event["of"]
                    .as_str()
                    .and_then(|of| of.strip_prefix("[of] "))
                    .map(Value::from)
                    .as_ref()
                    .and_then(who_from_text),
                Some(ResidualKind::BadDreams),
            ),
            "damage" | "heal" => {
                let what = if from.contains("Leech Seed") {
                    Some(ResidualKind::LeechSeed)
                } else if from == "[from] psn" {
                    Some(ResidualKind::Poison)
                } else if from == "[from] brn" {
                    Some(ResidualKind::Burn)
                } else if from == "[from] item: Leftovers" {
                    Some(ResidualKind::Leftovers)
                } else if from == "[from] item: Black Sludge" {
                    Some(ResidualKind::BlackSludge)
                } else if from == "[from] move: Ingrain" {
                    Some(ResidualKind::Ingrain)
                } else if from == "[from] Grassy Terrain" {
                    Some(ResidualKind::GrassyTerrain)
                } else if from == "[from] Salt Cure" {
                    Some(ResidualKind::SaltCure)
                } else if event["of"].as_str() == Some("[partiallytrapped]") {
                    Some(ResidualKind::PartiallyTrapped)
                } else if from == "[from] Sandstorm" || from == "[from] Hail" {
                    None
                } else {
                    continue;
                };
                (pokemon, what)
            }
            "status" if from.contains("item: Toxic Orb") || from.contains("item: Flame Orb") => {
                (pokemon, Some(ResidualKind::StatusOrb))
            }
            "boost" if event["stat"] == "spe" => (pokemon, Some(ResidualKind::SpeedBoost)),
            "unboost" if event["stat"] == "spe" => (pokemon, Some(ResidualKind::SyrupBomb)),
            "curestatus" if event["status"] == "frz" => (pokemon, Some(ResidualKind::FreezeThaw)),
            "activate" if arg(1) == "ability: Shed Skin" => {
                (who_from_text(&args[0]), Some(ResidualKind::ShedSkin))
            }
            "activate" if arg(1) == "ability: Cud Chew" => {
                (who_from_text(&args[0]), Some(ResidualKind::CudChew))
            }
            // Moody (`-ability|p|Moody|boost`, then its `-boost` / `-unboost`).
            "ability" if arg(1) == "Moody" && arg(2) == "boost" => (
                args.first().and_then(who_from_text),
                Some(ResidualKind::Moody),
            ),
            "item" if arg(2) == "[from] ability: Harvest" => (
                args.first().and_then(who_from_text),
                Some(ResidualKind::Harvest),
            ),
            // Pickup's find (`-item|p|X|[from] ability: Pickup`): two holders that tie pick up in
            // the order shown — the first's find may be the second's to pick up (R-M8-84).
            "item" if arg(2) == "[from] ability: Pickup" => (
                args.first().and_then(who_from_text),
                Some(ResidualKind::Pickup),
            ),
            // A lock's fatigue (Thrash and its kind) ending in the residual: its `-start … confusion
            // [fatigue]` orders the tied handlers — two locks may end on the same turn
            // (DESIGN.md R-M8-44).
            "start"
                if arg(1) == "confusion"
                    && args.iter().any(|a| matches!(a.as_str(), Some("[fatigue]"))) =>
            {
                // A `-start` names its Pokémon in its first argument (R-M8-79).
                (
                    args.first().and_then(who_from_text),
                    Some(ResidualKind::Rampage),
                )
            }
            // Perish Song's count (`-start|p|perishN`), its end at 0 included.
            "start" if arg(1).starts_with("perish") => (
                args.first().and_then(who_from_text),
                Some(ResidualKind::PerishSong),
            ),
            "end" => {
                let what = match arg(1) {
                    // A foreseen attack striking (DESIGN.md R277).
                    "move: Future Sight" | "move: Doom Desire" => ResidualKind::FutureAttack,
                    "move: Yawn" => ResidualKind::Yawn,
                    "move: Taunt" => ResidualKind::Taunt,
                    "Encore" => ResidualKind::Encore,
                    "Disable" => ResidualKind::Disable,
                    _ => continue,
                };
                (args.first().and_then(who_from_text), Some(what))
            }
            _ => continue,
        };
        if let Some(id) = who.as_ref().and_then(id_of)
            && !shown.contains(&(id, what))
        {
            shown.push((id, what));
        }
    }
    let same = |kind: ResidualKind| match kind {
        ResidualKind::Toxic => ResidualKind::Poison,
        other => other,
    };
    let position = |id: PokemonId, what: Option<ResidualKind>| {
        shown
            .iter()
            .position(|(who, w)| *who == id && w.map(same) == what.map(same))
            .unwrap_or(usize::MAX)
    };
    let ranked = |members: Vec<(usize, usize)>, of: usize| {
        let mut ordered = members;
        ordered.sort_by_key(|(_, shown_at)| *shown_at);
        let rank = ordered.iter().position(|(i, _)| *i == of).unwrap_or(0);
        RandomOverride::raw(RandomRequestKind::SpeedTie, (ordered.len() - rank) as u64)
    };
    // The handlers' decisions in draw order — the ones with a callback, then the duration-only
    // ones — each with its group and where the log shows it (`usize::MAX`: nowhere).
    let drawn: Vec<(usize, usize)> = ties
        .handlers
        .iter()
        .map(|(holder, kind, group)| (*group, position(*holder, Some(*kind))))
        .chain(ties.durations.iter().map(|(_, group)| (*group, usize::MAX)))
        .collect();
    let mut weather = Vec::new();
    for (index, (_, group)) in ties.weather.iter().enumerate() {
        let members = ties
            .weather
            .iter()
            .enumerate()
            .filter(|(_, (_, g))| g == group)
            .map(|(i, (pokemon, _))| (i, position(*pokemon, None)))
            .collect();
        weather.push(ranked(members, index));
    }
    // Each group's orders: the plan's (shown first, the rest in draw order), then — for a
    // group with a handler the log does not show — every other order that keeps the shown ones
    // as shown. An order lists the group's members (indices into `drawn`) first to last.
    let mut groups: Vec<usize> = drawn.iter().map(|(group, _)| *group).collect();
    groups.dedup();
    groups.sort_unstable();
    groups.dedup();
    let orders: Vec<Vec<Vec<usize>>> = groups
        .iter()
        .map(|group| {
            let mut members: Vec<usize> =
                (0..drawn.len()).filter(|i| drawn[*i].0 == *group).collect();
            members.sort_by_key(|i| (drawn[*i].1, *i));
            let mut orders = vec![members.clone()];
            if members.iter().any(|i| drawn[*i].1 == usize::MAX) && members.len() <= 5 {
                let shown: Vec<usize> = members
                    .iter()
                    .copied()
                    .filter(|i| drawn[*i].1 != usize::MAX)
                    .collect();
                for order in permutations(&members) {
                    let keeps_shown = order
                        .iter()
                        .copied()
                        .filter(|i| drawn[*i].1 != usize::MAX)
                        .eq(shown.iter().copied());
                    if keeps_shown && order != members {
                        orders.push(order);
                    }
                }
            }
            orders
        })
        .collect();
    let tape_for = |choice: &[usize]| {
        let mut values = vec![0u64; drawn.len()];
        for (group, &pick) in choice.iter().enumerate() {
            let order = &orders[group][pick];
            for (rank, member) in order.iter().enumerate() {
                values[*member] = (order.len() - rank) as u64;
            }
        }
        values
            .into_iter()
            .map(|value| RandomOverride::raw(RandomRequestKind::SpeedTie, value))
            .collect::<Vec<RandomOverride>>()
    };
    // The plan, then each group's other orders one group at a time, then their combinations
    // (a handful at most: tied silent handlers come in twos and threes).
    let mut choice = vec![0usize; orders.len()];
    let mut tapes = vec![tape_for(&choice)];
    'combinations: loop {
        let mut digit = 0;
        loop {
            if digit == orders.len() {
                break 'combinations;
            }
            choice[digit] += 1;
            if choice[digit] < orders[digit].len() {
                break;
            }
            choice[digit] = 0;
            digit += 1;
        }
        tapes.push(tape_for(&choice));
        if tapes.len() >= 64 {
            break;
        }
    }
    (tapes, weather)
}

/// Every order of `items`.
pub(in crate::support::scenario) fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut all = Vec::new();
    for (index, first) in items.iter().enumerate() {
        let mut rest = items.to_vec();
        rest.remove(index);
        for mut tail in permutations(&rest) {
            tail.insert(0, *first);
            all.push(tail);
        }
    }
    all
}
