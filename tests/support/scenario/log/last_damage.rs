//! Gen 1's `lastDamage`: whether a later boundary reads it, and the other roll sets that leave
//! another one.

use pokemon_battle_engine::dex::FixedDamage;
use pokemon_battle_engine::engine::{BattleSnapshot, TraceEvent};
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};
use pokemon_battle_engine::{BattleEngine, engine};
use serde_json::Value;

use crate::support::scenario::model::Compiled;
use crate::support::scenario::plan::restore_with_tape;
use crate::support::scenario::tape_template::{damages_in, substitute_hp};

/// Whether an action broke a Substitute: a Pokémon that had one before has none after.
pub(in crate::support::scenario) fn broke_a_doll(
    before: &BattleState,
    after: &BattleState,
) -> bool {
    before.all_pokemon().iter().any(|pokemon| {
        substitute_hp(before, pokemon.id()).is_some()
            && substitute_hp(after, pokemon.id()).is_none()
    })
}

/// Whether Gen 1's `lastDamage` is read from boundary `from` on: a Bide release (`-end|p|Bide`),
/// a Counter (R-M8-102), or a binding lock's next turn (`move|p|Wrap|…|[from] Wrap`), which
/// repeats the damage its first hit left there (R-M8-143).
pub(in crate::support::scenario) fn last_damage_read_later(
    frames: &[Option<&Value>],
    from: usize,
) -> bool {
    frames[from.min(frames.len())..]
        .iter()
        .flatten()
        .filter_map(|frame| frame["events"].as_array())
        .flatten()
        .any(|event| {
            (event["kind"] == "end"
                && matches!(
                    event["args"].get(1).and_then(Value::as_str),
                    Some("Bide" | "move: Bide")
                ))
                || (event["kind"] == "move" && event["move"] == "Counter")
                || (event["kind"] == "move"
                    && event["move"]
                        .as_str()
                        .is_some_and(|name| event["from"] == format!("[from] {name}").as_str()))
        })
}

/// Gen 1's open choice after a roll that broke a Substitute (`OpenChoices`, R-M8-102): the
/// other roll sets that reproduce the action as well as `chosen` — the same HP commits and
/// Substitutes, the plan used up — but leave another `lastDamage`, one per value. The dolls in
/// `unseen` (left standing, gone from the boundary frame, R-M11-184) may end at any HP.
pub(in crate::support::scenario) fn other_last_damages(
    compiled: &Compiled,
    before: &BattleSnapshot,
    trace_len: usize,
    tape: &[RandomOverride],
    chosen: &BattleEngine,
    unseen: &[PokemonId],
) -> Vec<Vec<RandomOverride>> {
    let damage = compiled.rules.damage();
    let dolls = |engine: &BattleEngine| {
        let state = engine.state();
        state
            .all_pokemon()
            .iter()
            .filter(|pokemon| !unseen.contains(&pokemon.id()))
            .map(|pokemon| substitute_hp(state, pokemon.id()))
            .collect::<Vec<_>>()
    };
    let dealt = damages_in(chosen, trace_len);
    // The roll's own range: Psywave's damage is the roll (`psywave_range` by its user's level),
    // any other move's roll the damage formula's random factor (R-M9-48).
    let psywave_level = chosen.trace().events()[trace_len..]
        .iter()
        .find_map(|event| match event {
            TraceEvent::MoveUsed { actor, move_id, .. }
                if compiled
                    .dex
                    .move_by_id(*move_id)
                    .is_some_and(|m| m.fixed_damage == Some(FixedDamage::Psywave)) =>
            {
                before.state.pokemon(*actor).map(|pokemon| pokemon.level)
            }
            _ => None,
        });
    let (min, max) = psywave_level.map_or((damage.random_min, damage.random_max), |level| {
        engine::psywave_range(&compiled.rules, level)
    });
    let mut values = vec![chosen.state().last_damage];
    let mut found = Vec::new();
    for (at, decision) in tape.iter().enumerate() {
        if decision.kind != RandomRequestKind::DamageRoll {
            continue;
        }
        for roll in (min..=max).rev() {
            let mut other = tape.to_vec();
            other[at] = RandomOverride::range(RandomRequestKind::DamageRoll, roll);
            if decision.optional {
                other[at] = other[at].optional();
            }
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut candidate = restore_with_tape(compiled, before, other.clone());
                candidate.step().ok().map(|_| candidate)
            }));
            let Ok(Some(candidate)) = run else {
                continue;
            };
            let last_damage = candidate.state().last_damage;
            if damages_in(&candidate, trace_len) == dealt
                && dolls(&candidate) == dolls(chosen)
                && candidate.state().rng.semantic_tape_exhausted()
                && !values.contains(&last_damage)
            {
                values.push(last_damage);
                found.push(other);
            }
        }
    }
    found
}
