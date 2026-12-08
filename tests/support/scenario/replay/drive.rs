//! A boundary driven and compared (`drive_and_compare`, `drive_to_boundary`): each step probed, and
//! driven as a gimmick's own step, a step with no action (the end of the turn, a switch) or an
//! action's.

use std::collections::BTreeMap;

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::engine::{BattleSnapshot, EngineStep, MechanicChoice, TraceEvent};
use pokemon_battle_engine::ids::{MoveId, PokemonId};
use pokemon_battle_engine::rules::{DeclaredTarget, ResidualKind};
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::capture;
use crate::support::scenario::log::{
    extract_future_strikes, extract_residual_cures, extract_residual_faints, neutralizing_gas_tape,
};
use crate::support::scenario::messages;
use crate::support::scenario::model::{
    ActionOracle, BerryConfusionAt, Compiled, Who, cut_log, flush_trace, follow_drags, label_to_id,
    residual_drag_tape, settle_party_swaps,
};
use crate::support::scenario::plan::{
    ReplayReport, frame_member_at_slot, restore_with_tape, who_to_id,
};
use crate::support::scenario::replay::action::action_step;
use crate::support::scenario::search::ReplayedStep;
use crate::support::scenario::tape_template::{
    MissedTick, bides_left_unticked, compare_frame, confusion_hint_after, frame_diffs,
    frame_substitute_hp, sleep_duration_hint, sleep_steps, substitute_hp,
    timed_volatiles_left_unticked,
};
use crate::support::scenario::tapes::{
    entrant_ability_tape, entrants, entry_berry_durations, moody_tape,
    outside_berry_confusion_hints, residual_end_berry_tape, residual_tape, residual_tie_tapes,
};

/// Drives a boundary from the answered request and compares its frame (DESIGN.md §31.5): a
/// Taunt / Encore / Disable duration is read off the frame as if the end of the turn ticked it;
/// a battle decided within the residual may stop before that tick — the engine says whether it
/// got there, and the boundary is driven again with those durations read as unticked.
#[allow(clippy::too_many_arguments)]
pub(in crate::support::scenario) fn drive_and_compare(
    compiled: &mut Compiled,
    report: &mut ReplayReport,
    checkpoint: &str,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    all_decisions: &[Vec<ActionOracle>],
    all_entries: &[Vec<(usize, Who)>],
    all_residuals: &[Vec<(Who, ResidualKind)>],
    boundary_frames: &[Option<&Value>],
    entry_index: usize,
    intended: &BTreeMap<PokemonId, (MoveId, Option<DeclaredTarget>)>,
    intended_mechanics: &BTreeMap<PokemonId, MechanicChoice>,
    boundary_trace: usize,
) -> EngineStep {
    flush_trace(compiled);
    let driven_from = (
        compiled.engine.snapshot(),
        compiled.party.clone(),
        compiled.pending_swaps.clone(),
        report.divergences.len(),
        report.actions_replayed,
        compiled.log.len(),
    );
    let mut step = drive_to_boundary(
        compiled,
        report,
        checkpoint,
        oracle_frame,
        decisions,
        all_decisions,
        all_entries,
        all_residuals,
        boundary_frames,
        entry_index,
        intended,
        intended_mechanics,
        &[],
    );
    let untick = if matches!(step, EngineStep::Finished(_)) {
        flush_trace(compiled);
        let events = &compiled.log[boundary_trace..];
        let mut untick = timed_volatiles_left_unticked(events);
        untick.extend(bides_left_unticked(
            compiled.engine.state(),
            &compiled.rules,
            oracle_frame,
            events,
        ));
        untick
    } else {
        Vec::new()
    };
    if !untick.is_empty() {
        let (snapshot, party, pending_swaps, divergences, actions, log) = driven_from;
        cut_log(compiled, log);
        compiled.engine =
            BattleEngine::restore(compiled.rules.clone(), compiled.dex.clone(), snapshot)
                .expect("restore");
        compiled
            .engine
            .set_event_mode(pokemon_battle_engine::events::EventMode::On);
        compiled.party = party;
        compiled.pending_swaps = pending_swaps;
        report.divergences.truncate(divergences);
        report.actions_replayed = actions;
        step = drive_to_boundary(
            compiled,
            report,
            checkpoint,
            oracle_frame,
            decisions,
            all_decisions,
            all_entries,
            all_residuals,
            boundary_frames,
            entry_index,
            intended,
            intended_mechanics,
            &untick,
        );
    }
    settle_party_swaps(compiled, boundary_trace);
    let rust = capture(&compiled.engine, checkpoint, Some(&step));
    compare_frame(report, checkpoint, &rust, oracle_frame);
    let frame = report.rust_frames.last().cloned().unwrap_or_default();
    crate::support::views::compare_views(report, checkpoint, compiled, &frame, oracle_frame);
    crate::support::fold::compare_folds(report, checkpoint, compiled);
    messages::compare_messages(report, checkpoint, compiled, oracle_frame);
    step
}

thread_local! {
    /// The boundary and action being replayed, so a panic inside the engine can be reported
    /// where it happened (`tests/campaign.rs`).
    pub static REPLAY_CONTEXT: std::cell::RefCell<String> =
        const { std::cell::RefCell::new(String::new()) };
}

/// Drives the engine from a freshly answered request to the next one, action by action: each
/// step is probed to learn whose action it is, the oracle's matching decision fixes the
/// semantic random calls, and the damage roll is searched. Returns the step that stopped the
/// drive (a request, or the end of the battle).
#[allow(clippy::too_many_arguments)]
pub(in crate::support::scenario) fn drive_to_boundary(
    compiled: &mut Compiled,
    report: &mut ReplayReport,
    checkpoint: &str,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    all_decisions: &[Vec<ActionOracle>],
    all_entries: &[Vec<(usize, Who)>],
    all_residuals: &[Vec<(Who, ResidualKind)>],
    boundary_frames: &[Option<&Value>],
    turn_index: usize,
    intended: &BTreeMap<PokemonId, (MoveId, Option<DeclaredTarget>)>,
    intended_mechanics: &BTreeMap<PokemonId, MechanicChoice>,
    untick: &[(PokemonId, MissedTick)],
) -> EngineStep {
    let boundary = Boundary {
        checkpoint,
        oracle_frame,
        decisions,
        all_decisions,
        all_entries,
        all_residuals,
        boundary_frames,
        turn_index,
        intended,
        intended_mechanics,
        untick,
    };
    let hints = ResidualHints::read(compiled, boundary);
    let mut decision_index = 0;
    // Every step of the boundary so far, for the Substitute backtracking below.
    let mut steps: Vec<ReplayedStep> = Vec::new();
    let step = loop {
        let probed = probe_next(compiled, decisions, decision_index);
        let stop = if probed.gimmick {
            gimmick_step(compiled, oracle_frame, &mut steps, probed)
        } else if let Some(actor) = probed.acting {
            action_step(
                boundary,
                compiled,
                report,
                &mut decision_index,
                &mut steps,
                probed,
                actor,
            )
        } else {
            idle_step(
                boundary,
                compiled,
                &hints,
                &mut decision_index,
                &mut steps,
                probed,
            )
        };
        if let Some(step) = stop {
            break step;
        }
    };
    // An action the oracle reported that the engine never ran (a turn Gen 1 lost to
    // `cannotmove` where Showdown's Pokémon acted and was stopped): the boundary is over, the
    // log still has it (R190). Only a move or a `cant` counts: a bare cure of sleep is
    // read as a waking Pokémon's action even when another's move cured it (Haze, Wake-Up
    // Slap).
    if let Some(decision) = decisions[decision_index.min(decisions.len())..]
        .iter()
        .find(|decision| decision.move_name.is_some() || decision.cant.is_some())
    {
        report.divergences.push(format!(
            "{checkpoint}: the oracle's action {:?} by {:?} (cant={:?}) never ran in rust",
            decision.move_name, decision.user, decision.cant
        ));
    }
    step
}

/// The boundary `drive_to_boundary` drives: what the oracle says of it, and the replay's plan.
#[derive(Clone, Copy)]
pub(super) struct Boundary<'a> {
    pub(super) checkpoint: &'a str,
    pub(super) oracle_frame: &'a Value,
    pub(super) decisions: &'a [ActionOracle],
    pub(super) all_decisions: &'a [Vec<ActionOracle>],
    pub(super) all_entries: &'a [Vec<(usize, Who)>],
    pub(super) all_residuals: &'a [Vec<(Who, ResidualKind)>],
    pub(super) boundary_frames: &'a [Option<&'a Value>],
    pub(super) turn_index: usize,
    pub(super) intended: &'a BTreeMap<PokemonId, (MoveId, Option<DeclaredTarget>)>,
    pub(super) intended_mechanics: &'a BTreeMap<PokemonId, MechanicChoice>,
    pub(super) untick: &'a [(PokemonId, MissedTick)],
}

/// What the end of the turn needs, read off the boundary's frame once.
struct ResidualHints {
    pub(super) residual_cures: Vec<(Who, ResidualKind)>,
    pub(super) residual_faints: Vec<(Who, ResidualKind, Who)>,
    pub(super) yawn_sleeps: Vec<(Who, u16)>,
    pub(super) fatigues: Vec<(Who, u16)>,
    pub(super) berry_confusions: Vec<(Who, RandomOverride, BerryConfusionAt)>,
}

impl ResidualHints {
    fn read(compiled: &Compiled, boundary: Boundary) -> Self {
        let Boundary {
            oracle_frame,
            decisions,
            all_decisions,
            all_entries,
            all_residuals,
            boundary_frames,
            turn_index,
            ..
        } = boundary;
        let residual_cures = extract_residual_cures(
            &oracle_frame["events"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        let residual_faints = extract_residual_faints(
            &oracle_frame["events"]
                .as_array()
                .cloned()
                .unwrap_or_default(),
        );
        // The sleep a Yawn brought on in this residual: its duration, recovered from the turns
        // after this one like a move's.
        let lifecycle = compiled.rules.status().lifecycle;
        let yawn_sleeps: Vec<(Who, u16)> = residual_cures
            .iter()
            .filter(|(_, kind)| *kind == ResidualKind::Yawn)
            .filter_map(|(who, _)| {
                let after_last_action = all_decisions.get(turn_index).map_or(0, Vec::len);
                sleep_duration_hint(
                    all_decisions,
                    all_entries,
                    all_residuals,
                    turn_index,
                    after_last_action,
                    who,
                    lifecycle.sleep_resets_on_switch_in,
                    lifecycle.sleep_usable_turns_come_back,
                    u16::from(lifecycle.sleep_time_min),
                    u16::from(lifecycle.sleep_time_max),
                    // The sleeper by name: the residual names it in the slot it ended the turn in,
                    // which another may have held as the turn began (an Ally Switch, R-M11-189).
                    &sleep_steps(
                        compiled.engine.state(),
                        &compiled.rules,
                        who,
                        label_to_id(compiled, who)
                            .or_else(|| who_to_id(compiled.engine.state(), who)),
                        turn_index,
                        boundary_frames,
                    ),
                )
                .map(|time| (who.clone(), time))
            })
            .collect();
        // The locks (Thrash and its kind) the residual ended with their fatigue: the confusion's
        // duration from the frame.
        let fatigues: Vec<(Who, u16)> = residual_cures
            .iter()
            .filter(|(_, kind)| *kind == ResidualKind::Rampage)
            .map(|(who, _)| {
                let member = frame_member_at_slot(oracle_frame, who);
                let time = confusion_hint_after(&compiled.rules, oracle_frame, &[], who, member)
                    .unwrap_or(u16::from(lifecycle.confusion_time_min));
                (who.clone(), time)
            })
            .collect();
        // The confusion berries eaten outside the actions, with their durations: in the residual
        // (the frame shows the time as rolled) and in a switch-in (plus the entrant's later ticks).
        let berry_confusions = outside_berry_confusion_hints(compiled, oracle_frame, decisions);
        Self {
            residual_cures,
            residual_faints,
            yawn_sleeps,
            fatigues,
            berry_confusions,
        }
    }
}

/// The next step probed with only the re-sort's ties decided (the PRNG after) to learn whose
/// action it is.
pub(super) struct Probed {
    pub(super) before: BattleSnapshot,
    pub(super) trace_len: usize,
    pub(super) resort_ties: Vec<RandomOverride>,
    pub(super) probe: BattleEngine,
    pub(super) probe_step: EngineStep,
    pub(super) acting: Option<PokemonId>,
    /// A Terastallization's, Mega Evolution's or Ultra Burst's own queue step.
    pub(super) gimmick: bool,
}

fn probe_next(
    compiled: &mut Compiled,
    decisions: &[ActionOracle],
    decision_index: usize,
) -> Probed {
    flush_trace(compiled);
    let before = compiled.engine.snapshot();
    let trace_len = compiled.engine.trace().events().len();

    // A Gen 8+ step re-sorts the queue first and reshuffles its speed ties: the engine says
    // which pending actions tie, the oracle's remaining order says who won (earlier movers
    // get the larger draw, as at the start of the turn).
    let resort_ties: Vec<RandomOverride> = {
        let tied = compiled.engine.pending_speed_ties();
        let next_move = |actor: PokemonId| {
            decisions[decision_index.min(decisions.len())..]
                .iter()
                .filter(|d| !d.danced && !d.instructed)
                .position(|d| {
                    label_to_id(compiled, &d.user).or_else(|| who_to_id(&before.state, &d.user))
                        == Some(actor)
                })
                .unwrap_or(usize::MAX)
        };
        tied.iter()
            .map(|(actor, group)| {
                let mut members: Vec<PokemonId> = tied
                    .iter()
                    .filter(|(_, g)| g == group)
                    .map(|(a, _)| *a)
                    .collect();
                members.sort_by_key(|a| next_move(*a));
                let rank = members.iter().position(|a| a == actor).unwrap_or(0);
                RandomOverride::raw(RandomRequestKind::SpeedTie, (members.len() - rank) as u64)
            })
            .collect()
    };

    // Probe with only those decisions (PRNG fallback after) to learn whose action this
    // step is.
    let mut probe = restore_with_tape(compiled, &before, resort_ties.clone());

    let probe_step = probe.step().expect("step");
    let acting = probe.trace().events()[trace_len..]
        .iter()
        .find_map(|event| match event {
            TraceEvent::BeforeMoveResolved { actor, .. } => Some(*actor),
            _ => None,
        });

    // Terastallization's own queue step (DESIGN.md §44.2): Showdown logs `-terastallize`
    // before the move it belongs to, and no `move` line of its own, so it consumes no
    // oracle action — the move that follows does. Mega Evolution's and Ultra Burst's steps
    // are the same (`-mega` / `-burst`), and in Gen 7 they re-queue the Pokémon's move.
    let gimmick = probe.trace().events()[trace_len..]
        .iter()
        .find_map(|event| match event {
            TraceEvent::Terastallized { .. } | TraceEvent::MegaEvolved { .. } => Some(()),
            _ => None,
        });
    Probed {
        before,
        trace_len,
        resort_ties,
        probe,
        probe_step,
        acting,
        gimmick: gimmick.is_some(),
    }
}

/// A gimmick's own queue step (DESIGN.md §44.2): no oracle action of its own.
fn gimmick_step(
    compiled: &mut Compiled,
    oracle_frame: &Value,
    steps: &mut Vec<ReplayedStep>,
    probed: Probed,
) -> Option<EngineStep> {
    let Probed {
        before,
        trace_len,
        resort_ties,
        mut probe,
        probe_step,
        ..
    } = probed;
    // A Mega Evolution's new ability starts at once (`formeChange` → `setAbility`'s
    // `Start`): Mega Alakazam's Trace draws its foe there, as an entrant's does
    // (`entrant_ability_tape`, R-M11-133).
    let mut tape = resort_ties;
    let mut probe_step = probe_step;
    let mega = probe.trace().events()[trace_len..]
        .iter()
        .find_map(|event| match event {
            TraceEvent::MegaEvolved { pokemon, .. } => Some(*pokemon),
            _ => None,
        });
    if let Some(holder) = mega {
        let draws = entrant_ability_tape(
            compiled,
            &before.state,
            &before.state,
            &[holder],
            oracle_frame,
        );
        if !draws.is_empty() {
            tape.extend(draws);
            probe = restore_with_tape(compiled, &before, tape.clone());
            probe_step = probe.step().expect("step");
        }
    }
    steps.push(ReplayedStep {
        before,
        log_len: compiled.log.len(),
        tape,
        alternatives: Vec::new(),
    });
    compiled.engine = probe;
    if !matches!(probe_step, EngineStep::Progressed { .. }) {
        return Some(probe_step);
    }
    None
}

/// A step that is no action: the end of the turn, or a switch.
fn idle_step(
    boundary: Boundary,
    compiled: &mut Compiled,
    hints: &ResidualHints,
    decision_index: &mut usize,
    steps: &mut Vec<ReplayedStep>,
    probed: Probed,
) -> Option<EngineStep> {
    let Boundary {
        checkpoint,
        oracle_frame,
        decisions,
        ..
    } = boundary;
    let ResidualHints {
        residual_cures,
        residual_faints,
        yawn_sleeps,
        fatigues,
        berry_confusions,
    } = hints;
    let Probed {
        before,
        trace_len,
        resort_ties,
        probe,
        probe_step,
        ..
    } = probed;
    // Gen 1's Pokémon held by a trapping move that goes on (`cannotmove`): its action is
    // its own after-action residual (poison, burn, Leech Seed), which the log shows as a
    // silent action of its own — first in the turn when it won a tie (R-M8-108).
    if let Some(next) = decisions.get(*decision_index)
        && next.move_name.is_none()
        && next.cant.is_none()
        && let Some(silent) = who_to_id(&before.state, &next.user)
        && probe.trace().events()[trace_len..].iter().any(
            |event| matches!(event, TraceEvent::DamageApplied { target, .. } if *target == silent),
        )
    {
        *decision_index += 1;
    }
    // Not an action: the end of the turn (or a switch). Its speed ties come first
    // (Showdown shuffles tied residual handlers, then the weather's tied targets: the
    // closing events show who went first), then its decisions (Shed Skin, per statused
    // holder in schedule order).
    let ends_turn = probe.trace().events()[trace_len..].iter().any(|event| {
        matches!(
            event,
            TraceEvent::PhaseChanged {
                to: pokemon_battle_engine::state::BattlePhase::EndTurn,
                ..
            }
        )
    });
    // The foreseen attacks the residual strikes with (§15.22): their damage rolls,
    // searched below against the log's HP.
    let strikes = if ends_turn {
        extract_future_strikes(
            oracle_frame["events"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
        )
    } else {
        Vec::new()
    };
    // The entrants this step brings in (a switch-only turn: the switches run inside the
    // same step as the end of turn).
    let entrants_now = entrants(&probe.trace().events()[trace_len..]);
    // The entrants' switch-in draws (Frisk's reveal, Trace's copy): they run before the
    // step's other handlers — the switches a turn ends with come before its residual
    // (DESIGN.md R-M8-48) — and are optional, so a step that brings nobody only passes
    // over them when its own ask is of another kind.
    let entrant_tape = entrant_ability_tape(
        compiled,
        &before.state,
        probe.state(),
        &entrants_now,
        oracle_frame,
    );
    // The residual's tie decisions: the plan first, then the other orders of the ties the
    // log does not show.
    let (tie_tapes, weather_ties) = if ends_turn {
        residual_tie_tapes(compiled, &before.state, oracle_frame)
    } else {
        (vec![Vec::new()], Vec::new())
    };
    let build_residual = |rolls: &[Option<u16>], ties: &[RandomOverride]| {
        let mut residual = resort_ties.clone();
        residual.extend(entrant_tape.iter().copied());
        // Neutralizing Gas clearing (a switch: at once; the end of the turn: as its holder
        // faints, after the residual's own ties).
        let gas = neutralizing_gas_tape(compiled, &before, oracle_frame);
        if !ends_turn {
            residual.extend(gas.iter().copied());
        }
        residual.extend(ties.iter().copied());
        let moody = moody_tape(&before.state, &compiled.rules, &compiled.dex, oracle_frame);
        residual.extend(residual_tape(
            &before.state,
            &compiled.rules,
            &compiled.dex,
            residual_cures,
            residual_faints,
            yawn_sleeps,
            berry_confusions,
            fatigues,
            &strikes,
            rolls,
            &moody,
            &weather_ties,
        ));
        residual.extend(residual_end_berry_tape(
            &before.state,
            &compiled.rules,
            berry_confusions,
        ));
        if ends_turn {
            residual.extend(residual_drag_tape(compiled, &before.state, oracle_frame));
            residual.extend(gas);
        }
        // A switch action: the confusion berry (optional: the step may be another's).
        if !ends_turn {
            residual.extend(entry_berry_durations(berry_confusions));
        }
        residual
    };
    let mut rolls: Vec<Option<u16>> = vec![None; strikes.len()];
    // Each strike's roll in turn, the one that leaves its target the HP the log shows —
    // or, a strike on a Substitute, the Substitute HP the frame shows (none: broken),
    // the turn's last word on it (R-M8-84).
    for index in 0..strikes.len() {
        let strike = &strikes[index];
        let Some(target) = who_to_id(&before.state, &strike.target) else {
            continue;
        };
        let on_substitute = strike.hp_after.is_none() && !strike.missed && !strike.immune;
        if on_substitute {
            let expected = frame_substitute_hp(oracle_frame, &strike.target);
            let damage = compiled.rules.damage();
            for roll in (damage.random_min..=damage.random_max).rev() {
                rolls[index] = Some(roll);
                let mut candidate =
                    restore_with_tape(compiled, &before, build_residual(&rolls, &tie_tapes[0]));
                if candidate.step().is_ok() && substitute_hp(candidate.state(), target) == expected
                {
                    break;
                }
            }
            continue;
        }
        let Some(expected) = strike.hp_after else {
            continue;
        };
        let damage = compiled.rules.damage();
        for roll in (damage.random_min..=damage.random_max).rev() {
            rolls[index] = Some(roll);
            let mut candidate =
                restore_with_tape(compiled, &before, build_residual(&rolls, &tie_tapes[0]));
            if candidate.step().is_err() {
                continue;
            }
            let struck =
                candidate.trace().events()[trace_len..]
                    .iter()
                    .find_map(|event| match event {
                        TraceEvent::DamageApplied {
                            target: struck,
                            hp_after,
                            source:
                                pokemon_battle_engine::engine::EffectSource::Move { move_id, .. },
                            ..
                        } if *struck == target
                            && matches!(*move_id, MoveId::FUTURE_SIGHT | MoveId::DOOM_DESIRE) =>
                        {
                            Some(*hp_after)
                        }
                        _ => None,
                    });
            if struck == Some(expected) {
                break;
            }
        }
    }
    let mut residual = build_residual(&rolls, &tie_tapes[0]);
    // A battle the residual decides stops it where it is decided: whether a silent
    // handler tied with others counted down before shows in the last frame alone. Take
    // the tie order whose frame is the oracle's.
    if tie_tapes.len() > 1 {
        let fits = |tape: Vec<RandomOverride>| {
            let mut candidate = restore_with_tape(compiled, &before, tape);
            let Ok(step) = candidate.step() else {
                return None;
            };
            candidate.state().outcome?;
            let frame = capture(&candidate, checkpoint, Some(&step));
            Some(frame_diffs(&frame, oracle_frame).1.is_empty())
        };
        if fits(residual.clone()) == Some(false)
            && let Some(found) = tie_tapes[1..]
                .iter()
                .map(|ties| build_residual(&rolls, ties))
                .find(|tape| fits(tape.clone()) == Some(true))
        {
            residual = found;
        }
    }
    let (engine, step, tape) = if residual == resort_ties {
        (probe, probe_step, resort_ties)
    } else {
        let mut engine = restore_with_tape(compiled, &before, residual.clone());
        let step = engine.step().expect("step");
        (engine, step, residual)
    };

    steps.push(ReplayedStep {
        before,
        log_len: compiled.log.len(),
        tape,
        alternatives: Vec::new(),
    });
    compiled.engine = engine;
    follow_drags(compiled, trace_len);
    if !matches!(step, EngineStep::Progressed { .. }) {
        return Some(step);
    }
    None
}
