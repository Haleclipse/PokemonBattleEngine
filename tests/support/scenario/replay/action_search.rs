//! An action's rolls searched against the log's HP, the open choices that leave (`OpenChoices`),
//! and the switch-in draws of the Pokémon it brings in.

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::dex::ResolvedMove;
use pokemon_battle_engine::engine::{BattleSnapshot, EngineStep, TraceEvent};
use pokemon_battle_engine::ids::{PokemonId, SideId};
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::{
    ForeseenDamage, broke_a_doll, future_damage_hint, last_damage_read_later, other_last_damages,
};
use crate::support::scenario::model::{ActionOracle, Compiled, called_draw_choices, cut_log};
use crate::support::scenario::plan::{ReplayReport, restore_with_tape, who_to_id};
use crate::support::scenario::replay::drive::Boundary;
use crate::support::scenario::search::{RebuiltSteps, ReplayedStep, replay_steps, search_rolls};
use crate::support::scenario::tape_template::{
    RollSearch, ShownHolds, frame_substitute_hp, residual_substitute_strike, substitute_hp,
};
use crate::support::scenario::tapes::{
    called_z_variants, entrant_ability_tape, entrants, present_bands, traces,
};

/// The rolls searched against the log's HP: Present's other bands, a Z-Move's other callers,
/// an earlier step's other Substitute HP (the backtrack), a crash's hidden critical hit.
#[allow(clippy::too_many_arguments)]
pub(super) fn search_action(
    compiled: &mut Compiled,
    steps: &mut Vec<ReplayedStep>,
    before: &BattleSnapshot,
    trace_len: usize,
    actor: PokemonId,
    decision: &ActionOracle,
    move_def: &Option<ResolvedMove>,
    template: &[Option<RandomOverride>],
    expected: &[(PokemonId, u16)],
    hits: &[(PokemonId, bool)],
    substitutes: &[(PokemonId, Option<u16>)],
    deferred: &[PokemonId],
    holds: &ShownHolds,
) -> (RollSearch, Option<String>) {
    let mut unused = None;
    let mut search = search_rolls(
        compiled,
        before,
        trace_len,
        template,
        expected,
        hits,
        substitutes,
        deferred,
        holds,
        &mut unused,
    );
    // Present's drawn power shows only through the damage: its other bands.
    if search.chosen.is_none() {
        for variant in present_bands(template, move_def.as_ref()) {
            let retry = search_rolls(
                compiled,
                before,
                trace_len,
                &variant,
                expected,
                hits,
                substitutes,
                deferred,
                holds,
                &mut unused,
            );
            if retry.chosen.is_some() {
                search = retry;
                break;
            }
        }
    } else if !deferred.is_empty() {
        // On a Substitute a later action of the boundary strikes, the doll's HP is all that
        // shows the power: the other bands that fit are alternatives too, for the backtrack
        // below to take (R-M11-216).
        for variant in present_bands(template, move_def.as_ref()) {
            let other = search_rolls(
                compiled,
                before,
                trace_len,
                &variant,
                expected,
                hits,
                substitutes,
                deferred,
                holds,
                &mut None,
            );
            if let Some((_, _, tape)) = other.chosen {
                search.alternatives.push(tape);
                search.alternatives.extend(other.alternatives);
            }
        }
    }
    // A Z status move's call names its Z-Move, which several candidates may stand for (a
    // Z-Assist's Body Slam, Giga Impact and Round are all Breakneck Blitz): the others
    // (R-M11-219).
    if search.chosen.is_none() {
        let choices = called_draw_choices(
            &before.state,
            &compiled.rules,
            &compiled.dex,
            actor,
            decision,
        );
        for variant in called_z_variants(template, &choices) {
            let retry = search_rolls(
                compiled,
                before,
                trace_len,
                &variant,
                expected,
                hits,
                substitutes,
                deferred,
                holds,
                &mut unused,
            );
            if retry.chosen.is_some() {
                search = retry;
                break;
            }
        }
    }
    // Nothing fits: an earlier action of the boundary may have left a Substitute this one
    // strikes with the wrong HP. Retry it with its other HP values (latest first),
    // replaying the steps after it with the tapes they used, then search this one again.
    if search.chosen.is_none() {
        'backtrack: for from in (0..steps.len()).rev() {
            for tape in steps[from].alternatives.clone() {
                let RebuiltSteps {
                    engine,
                    steps: rebuilt,
                    events,
                    records,
                } = replay_steps(compiled, steps, from, &tape);
                // Candidates restored from the rebuilt step's snapshot trace from 0.
                let again = search_rolls(
                    compiled,
                    &engine.snapshot(),
                    0,
                    template,
                    expected,
                    hits,
                    substitutes,
                    deferred,
                    holds,
                    &mut None,
                );
                if again.chosen.is_some() {
                    // The log takes the rebuilt steps' events in place of the old ones.
                    cut_log(compiled, steps[from].log_len);
                    compiled.log.extend(events);
                    compiled.events.extend(records);
                    *steps = rebuilt;
                    search = again;
                    break 'backtrack;
                }
            }
        }
    }

    // Nothing fits and the plan holds a crash's hidden critical-hit check (planned as not):
    // try it as one.
    if search.chosen.is_none()
        && let Some(index) = template.iter().position(|entry| {
            entry.is_some_and(|decision| {
                decision.kind == RandomRequestKind::Critical && decision.optional
            })
        })
    {
        let mut critical = template.to_vec();
        critical[index] = Some(RandomOverride::bool(RandomRequestKind::Critical, true).optional());
        let again = search_rolls(
            compiled,
            before,
            trace_len,
            &critical,
            expected,
            hits,
            substitutes,
            deferred,
            holds,
            &mut None,
        );
        if again.chosen.is_some() {
            search = again;
        }
    }

    (search, unused)
}

/// Gen 1's open choice of the `lastDamage` a roll on a Substitute leaves (`OpenChoices`,
/// R-M8-102).
#[allow(clippy::too_many_arguments)]
pub(super) fn open_last_damage(
    compiled: &Compiled,
    report: &mut ReplayReport,
    boundary: Boundary,
    before: &BattleSnapshot,
    trace_len: usize,
    decision: &ActionOracle,
    substitutes: &[(PokemonId, Option<u16>)],
    deferred: &[PokemonId],
    search: &mut RollSearch,
) {
    let Boundary {
        boundary_frames,
        turn_index,
        ..
    } = boundary;
    // Gen 1: a roll that broke a Substitute leaves `lastDamage` uncapped, which only a later
    // Bide release, Counter or binding lock's next turn shows: the roll sets leaving another
    // value are an open choice, taken where the replay was told to (`OpenChoices`, R-M8-102).
    // So does a roll on a doll left standing that the boundary frame no longer shows (its
    // holder fainted to poison by then): no HP of it pins the roll (R-M11-184).
    let unseen_dolls: Vec<PokemonId> = decision
        .substitute_struck
        .iter()
        .filter(|(_, broken)| !broken)
        .filter_map(|(holder, _)| who_to_id(&before.state, holder))
        .filter(|id| substitutes.iter().all(|(doll, _)| doll != id) && !deferred.contains(id))
        .collect();
    if compiled.rules.conditions().retaliation.gen1_last_damage
        && let Some((engine, _, tape)) = &search.chosen
        && (broke_a_doll(&before.state, engine.state()) || !unseen_dolls.is_empty())
        && last_damage_read_later(boundary_frames, turn_index)
    {
        let others = other_last_damages(compiled, before, trace_len, tape, engine, &unseen_dolls);
        if !others.is_empty() {
            let choice = report.open_choices.met.len();
            report.open_choices.met.push(others.len());
            if let Some(other) = report
                .open_choices
                .pins
                .get(&choice)
                .and_then(|pick| others.get(*pick))
            {
                let mut again = restore_with_tape(compiled, before, other.clone());
                if let Ok(again_step) = again.step() {
                    search.chosen = Some((again, again_step, other.clone()));
                }
            }
        }
    }
}

/// Gen 4's foreseen attack: the roll at use that stores the damage the strike shows two turns
/// later (§15.22).
#[allow(clippy::too_many_arguments)]
pub(super) fn open_foreseen_roll(
    compiled: &Compiled,
    report: &mut ReplayReport,
    boundary: Boundary,
    before: &BattleSnapshot,
    actor: PokemonId,
    decision: &ActionOracle,
    move_def: &Option<ResolvedMove>,
    search: &mut RollSearch,
) {
    let Boundary {
        boundary_frames,
        turn_index,
        ..
    } = boundary;
    // Gen 4 Future Sight / Doom Desire (§15.22): the damage computed at use drew its random
    // factor, which only the strike two turns later shows: the roll that stores that
    // damage (a strike that knocked its target out: any that stores enough).
    let foresight = compiled.rules.conditions().future_attack;
    if let Some(move_def) = move_def.as_ref()
        && move_def.behavior.future_attack
        && foresight.damage_at_use == Some(pokemon_battle_engine::rules::ForeseenRoll::AtUse)
        && let Some((_, _, tape)) = &search.chosen
        && let Some(roll_at) = tape
            .iter()
            .position(|decision| decision.kind == RandomRequestKind::DamageRoll)
        && let Some(target) = decision.move_target.as_ref()
        && let Some(foreseen) = future_damage_hint(boundary_frames, turn_index, target)
    {
        let damage = compiled.rules.damage();
        let tape = tape.clone();
        // A doll another move also struck that turn: every roll whose stored damage fits under
        // the turn's loss is an open choice, the highest first (`OpenChoices`, R-M8-164).
        let mut open: Vec<(BattleEngine, EngineStep, Vec<RandomOverride>)> = Vec::new();
        for roll in (damage.random_min..=damage.random_max).rev() {
            let mut again_tape = tape.clone();
            again_tape[roll_at] = RandomOverride::range(RandomRequestKind::DamageRoll, roll);
            let mut again = restore_with_tape(compiled, before, again_tape.clone());
            let Ok(again_step) = again.step() else {
                continue;
            };
            // The attack this use foresaw: the user's on the target's slot (an earlier one
            // of the user's may still be waiting elsewhere, DESIGN.md R277).
            let side = if target.side == 0 {
                SideId::P1
            } else {
                SideId::P2
            };
            let stored = again
                .state()
                .side(side)
                .future_attacks
                .iter()
                .find(|attack| {
                    attack.source == actor && Some(attack.slot) == target.slot.or(Some(0))
                })
                .and_then(|attack| attack.damage);
            match foreseen {
                ForeseenDamage::Dealt(dealt, knocked_out) => {
                    let fits = stored.is_some_and(|stored| {
                        if knocked_out {
                            stored >= dealt
                        } else {
                            stored == dealt
                        }
                    });
                    if fits {
                        search.chosen = Some((again, again_step, again_tape));
                        break;
                    }
                }
                ForeseenDamage::AtMost(lost, broken) => {
                    if stored.is_some_and(|stored| broken || stored <= lost) {
                        open.push((again, again_step, again_tape));
                    }
                }
            }
        }
        if !open.is_empty() {
            let choice = report.open_choices.met.len();
            report.open_choices.met.push(open.len() - 1);
            let pick = report
                .open_choices
                .pins
                .get(&choice)
                .map_or(0, |pick| pick + 1)
                .min(open.len() - 1);
            search.chosen = Some(open.swap_remove(pick));
        }
    }
}

/// From Gen 5: the open roll on a doll a foreseen attack strikes again in the residual
/// (`OpenChoices`, R-M10-21).
pub(super) fn open_doll_roll(
    compiled: &Compiled,
    report: &mut ReplayReport,
    oracle_frame: &Value,
    before: &BattleSnapshot,
    decision: &ActionOracle,
    search: &mut RollSearch,
) {
    let foresight = compiled.rules.conditions().future_attack;
    // From Gen 5 a foreseen attack draws its random factor as it strikes (§15.22): one that
    // strikes, in the residual, a doll this action struck leaves the boundary frame showing
    // the doll after both, so the action's roll on the doll is open — every roll that leaves
    // the doll standing above the frame's HP, the highest first (`OpenChoices`, R-M10-21).
    // The roll on the doll is the one that moves its HP: a spread move rolls once a target
    // (an Incinerate on the doll and its partner, R-M11-40). Gen 4's strike deals what it
    // stored at use, which `substitute_hint` adds.
    if foresight.damage_at_use != Some(pokemon_battle_engine::rules::ForeseenRoll::AtUse)
        && let Some((_, _, tape)) = &search.chosen
        && let [(holder, false)] = &decision.substitute_struck[..]
        && residual_substitute_strike(oracle_frame, holder)
        && let Some(at_boundary) = frame_substitute_hp(oracle_frame, holder)
        && let Some(id) = who_to_id(&before.state, holder)
        && let Some(roll_at) = doll_roll(compiled, before, tape, id)
    {
        let damage = compiled.rules.damage();
        let tape = tape.clone();
        let mut open: Vec<(BattleEngine, EngineStep, Vec<RandomOverride>)> = Vec::new();
        let mut dolls: Vec<u16> = Vec::new();
        for roll in (damage.random_min..=damage.random_max).rev() {
            let mut again_tape = tape.clone();
            again_tape[roll_at] = RandomOverride::range(RandomRequestKind::DamageRoll, roll);
            let mut again = restore_with_tape(compiled, before, again_tape.clone());
            let Ok(again_step) = again.step() else {
                continue;
            };
            // Rolls that leave the doll the same HP are one alternative.
            if let Some(doll) = substitute_hp(again.state(), id)
                && doll > at_boundary
                && !dolls.contains(&doll)
            {
                dolls.push(doll);
                open.push((again, again_step, again_tape));
            }
        }
        if !open.is_empty() {
            let choice = report.open_choices.met.len();
            report.open_choices.met.push(open.len() - 1);
            let pick = report
                .open_choices
                .pins
                .get(&choice)
                .map_or(0, |pick| pick + 1)
                .min(open.len() - 1);
            search.chosen = Some(open.swap_remove(pick));
        }
    }
}

/// The chosen run with the switch-in draws of the Pokémon the action brings in, and of a
/// Trace holder that starts looking during it (DESIGN.md R263, R-M10-42).
pub(super) fn with_lookers(
    compiled: &Compiled,
    before: &BattleSnapshot,
    trace_len: usize,
    oracle_frame: &Value,
    chosen: Option<(BattleEngine, EngineStep, Vec<RandomOverride>)>,
) -> Option<(BattleEngine, EngineStep, Vec<RandomOverride>)> {
    // A Pokémon the action brings in (a Roar's drag) draws its switch-in ability's foe —
    // Trace's, Gen 4-5 Frisk's, Forewarn's — and so does a Trace holder that starts looking
    // during the action (its Neutralizing Gas holder fell), as the action's last draws
    // (DESIGN.md R263, R-M10-42): read from the chosen run, then run again.

    chosen.map(|(engine, step, tape)| {
        let events = &engine.trace().events()[trace_len..];
        let mut lookers = entrants(events);
        if lookers.is_empty() && !traces(oracle_frame) {
            return (engine, step, tape);
        }
        for event in events {
            if let TraceEvent::AbilityChanged { pokemon, from, .. } = event
                && *from == pokemon_battle_engine::ids::AbilityId::TRACE
                && !lookers.contains(pokemon)
            {
                lookers.push(*pokemon);
            }
        }
        let traced = entrant_ability_tape(
            compiled,
            &before.state,
            engine.state(),
            &lookers,
            oracle_frame,
        );
        if traced.is_empty() {
            return (engine, step, tape);
        }
        let mut again_tape = tape.clone();
        again_tape.extend(traced);
        let mut again = restore_with_tape(compiled, before, again_tape.clone());
        match again.step() {
            Ok(again_step) => (again, again_step, again_tape),
            Err(_) => (engine, step, tape),
        }
    })
}

/// Which of `tape`'s damage rolls struck the doll `holder` stands behind: the only one, or the
/// one whose lowest and highest values leave the doll different HP (R-M11-40).
fn doll_roll(
    compiled: &Compiled,
    before: &BattleSnapshot,
    tape: &[RandomOverride],
    holder: PokemonId,
) -> Option<usize> {
    let rolls: Vec<usize> = tape
        .iter()
        .enumerate()
        .filter(|(_, decision)| decision.kind == RandomRequestKind::DamageRoll)
        .map(|(at, _)| at)
        .collect();
    if let [only] = rolls[..] {
        return Some(only);
    }
    let damage = compiled.rules.damage();
    let doll_with = |at: usize, roll: u16| {
        let mut again = tape.to_vec();
        again[at] = RandomOverride::range(RandomRequestKind::DamageRoll, roll);
        let mut engine = restore_with_tape(compiled, before, again);
        engine.step().ok()?;
        substitute_hp(engine.state(), holder)
    };
    rolls.into_iter().find(|&at| {
        let low = doll_with(at, damage.random_min);
        low.is_some() && low != doll_with(at, damage.random_max)
    })
}
