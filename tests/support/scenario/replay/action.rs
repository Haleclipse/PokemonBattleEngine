//! An action's step (`action_step`): the oracle's decision for it, the move it runs and where it
//! aims, the fates of its targets, the move as it strikes — then its plan and its roll searched.

use std::collections::BTreeMap;

use pokemon_battle_engine::BattleEngine;
use pokemon_battle_engine::dex::ResolvedMove;
use pokemon_battle_engine::engine::{
    BattleSnapshot, EngineStep, MechanicChoice, TraceEvent, two_turn,
};
use pokemon_battle_engine::ids::{MoveId, PokemonId};
use pokemon_battle_engine::rules::{DeclaredTarget, HitStepOrder, TargetPattern};
use pokemon_battle_engine::state::RandomOverride;

use crate::support::REPLAY_CONTEXT;
use crate::support::scenario::model::{
    ActionOracle, Compiled, Who, called_outcomes, follow_position_swaps, label_to_id,
};
use crate::support::scenario::plan::{Reflection, ReplayReport, TargetFate, who_to_id};
use crate::support::scenario::replay::action_plan::{
    action_template, finish_template, plan_dances, plan_drags, plan_durations, struck_targets,
};
use crate::support::scenario::replay::action_search::{
    open_doll_roll, open_foreseen_roll, open_last_damage, search_action, with_lookers,
};
use crate::support::scenario::replay::drive::{Boundary, Probed};
use crate::support::scenario::search::ReplayedStep;

/// An action's step: the oracle's decision for it, the plan of its random calls, the roll
/// searched.
#[allow(clippy::too_many_arguments)]
pub(super) fn action_step(
    boundary: Boundary,
    compiled: &mut Compiled,
    report: &mut ReplayReport,
    decision_index: &mut usize,
    steps: &mut Vec<ReplayedStep>,
    probed: Probed,
    actor: PokemonId,
) -> Option<EngineStep> {
    let Boundary {
        checkpoint,
        oracle_frame,
        decisions,
        intended,
        intended_mechanics,
        ..
    } = boundary;
    let Probed {
        before,
        trace_len,
        resort_ties,
        probe,
        probe_step,
        ..
    } = probed;

    // Sky Drop's carried Pokémon (§15.23): its action comes to nothing without a word
    // (`onFoeBeforeMove` → `null`), so the log has no action for it.
    // Gen 1's Desync Clause Mod ends an action the same way, the log showing only its
    // `-hint` lines (R-M8-150).
    let sky_dropped = probe.trace().events()[trace_len..].iter().any(|event| {
        matches!(
            event,
            TraceEvent::MoveFailed {
                actor: failed,
                reason: pokemon_battle_engine::engine::MoveFailReason::BeforeMove(
                    pokemon_battle_engine::engine::BeforeMoveBlockReason::SkyDropped
                        | pokemon_battle_engine::engine::BeforeMoveBlockReason::Commanding
                ) | pokemon_battle_engine::engine::MoveFailReason::Desync,
                ..
            } if *failed == actor
        )
    });
    if sky_dropped {
        steps.push(ReplayedStep {
            before,
            log_len: compiled.log.len(),
            tape: resort_ties,
            alternatives: Vec::new(),
        });
        compiled.engine = probe;
        if !matches!(probe_step, EngineStep::Progressed { .. }) {
            return Some(probe_step);
        }
        return None;
    }

    report.actions_replayed += 1;
    let Some(decision) = decisions.get(*decision_index).cloned() else {
        report.divergences.push(format!(
            "{checkpoint}: rust executed an extra action ({actor:?}) the oracle did not report"
        ));
        compiled.engine = probe;
        return None;
    };
    // This action's place in the oracle's list; the dances that follow it are the engine's
    // inside it (Dancer's `runMove`, R-M8-78).
    let index = *decision_index;
    *decision_index += 1;
    let mut dances = Vec::new();
    while let Some(next) = decisions.get(*decision_index).filter(|next| next.danced) {
        dances.push(next.clone());
        *decision_index += 1;
    }
    REPLAY_CONTEXT.with(|context| {
        *context.borrow_mut() = format!(
            "{checkpoint}: {} by {}",
            decision.move_name.as_deref().unwrap_or("-"),
            decision.user.name
        )
    });
    if who_to_id(&before.state, &decision.user) != Some(actor) {
        report.divergences.push(format!(
                "{checkpoint}: action order: rust actor {actor:?} but oracle's next action is {:?} by {:?}",
                decision.move_name, decision.user
            ));
    }

    let (aim, move_def) = action_move(
        compiled,
        &before,
        &probe,
        trace_len,
        actor,
        &decision,
        intended,
        intended_mechanics,
    );
    let (fates, reflections) = action_fates(compiled, &before, actor, &decision, &aim, &move_def);
    let move_def = striking_move(compiled, &before, actor, &decision, &aim, &fates, move_def);
    let duration_hints = plan_durations(
        boundary, compiled, &before, actor, index, &decision, &move_def,
    );
    let (mut template, substitutes) = action_template(
        boundary,
        compiled,
        &before,
        actor,
        index,
        &decision,
        &aim,
        &move_def,
        &fates,
        &reflections,
        &duration_hints,
    );
    if std::env::var_os("REPLAY_DEBUG").is_some() {
        eprintln!("  {checkpoint}: {actor:?} plans {template:?}");
        eprintln!(
            "    oracle: move {:?} → {:?}, hit {}, immune {:?}, missed {:?}; fates {fates:?}",
            decision.move_name,
            decision.move_target,
            decision.hit,
            decision.immune,
            decision.missed
        );
    }
    let (expected, dance_hits) = plan_dances(
        boundary,
        compiled,
        &before,
        actor,
        index,
        &decision,
        &dances,
        &duration_hints,
        &mut template,
    );
    plan_drags(compiled, &before, &decision, &dances, &mut template);
    finish_template(
        compiled,
        oracle_frame,
        decisions,
        decision_index,
        &before,
        &decision,
        &dances,
        &duration_hints,
        &resort_ties,
        &mut template,
    );
    let (hits, deferred, holds) = struck_targets(
        compiled,
        decisions,
        decision_index,
        &before,
        &decision,
        dance_hits,
    );
    let (mut search, unused) = search_action(
        compiled,
        steps,
        &before,
        trace_len,
        actor,
        &decision,
        &move_def,
        &template,
        &expected,
        &hits,
        &substitutes,
        &deferred,
        &holds,
    );
    open_last_damage(
        compiled,
        report,
        boundary,
        &before,
        trace_len,
        &decision,
        &substitutes,
        &deferred,
        &mut search,
    );
    open_foreseen_roll(
        compiled,
        report,
        boundary,
        &before,
        actor,
        &decision,
        &move_def,
        &mut search,
    );
    open_doll_roll(
        compiled,
        report,
        oracle_frame,
        &before,
        &decision,
        &mut search,
    );
    let search_chosen = with_lookers(compiled, &before, trace_len, oracle_frame, search.chosen);
    match search_chosen {
        Some((engine, step, tape)) => {
            steps.push(ReplayedStep {
                before,
                log_len: compiled.log.len(),
                tape,
                alternatives: search.alternatives,
            });
            compiled.engine = engine;
            follow_position_swaps(compiled, trace_len);
            if !matches!(step, EngineStep::Progressed { .. }) {
                return Some(step);
            }
        }
        None => {
            report.divergences.push(match unused {
                    Some(note) => format!(
                        "{checkpoint}: {} by {:?} (cant={:?}): HP matched but the plan is not the engine's: {note}",
                        decision.move_name.as_deref().unwrap_or("-"),
                        decision.user,
                        decision.cant,
                    ),
                    None => format!(
                        "{checkpoint}: {} by {:?} (cant={:?}): no tape reproduces showdown's HP outcome {:?}; rust gave {:?}",
                        decision.move_name.as_deref().unwrap_or("-"),
                        decision.user,
                        decision.cant,
                        expected,
                        search.seen
                    ),
                });
            compiled.engine = probe;
            follow_position_swaps(compiled, trace_len);
            if !matches!(probe_step, EngineStep::Progressed { .. }) {
                return Some(probe_step);
            }
        }
    }
    None
}

/// A plan of an action's random calls (`tape_template`): `None` where a roll is searched.
pub(super) type Template = Vec<Option<RandomOverride>>;

/// The HP commits an action's log shows: each Pokémon with its HP after.
pub(super) type HpCommits = Vec<(PokemonId, u16)>;

/// Where an action aims and the moves behind its own: what the stages after `action_move` read
/// of it.
pub(super) struct Aim<'d> {
    /// An Encore overriding the actor's choice.
    pub(super) encored: Option<MoveId>,
    /// No move left to choose: Struggle.
    pub(super) struggling: bool,
    pub(super) chosen_target: Option<DeclaredTarget>,
    /// The move the action chose (the caller, when it called another).
    pub(super) chosen_move: Option<&'d ResolvedMove>,
    /// The move the action runs, as the dex has it.
    pub(super) dex_move: Option<&'d ResolvedMove>,
    /// The Max or Z move Showdown's `runMove` aims by.
    pub(super) aimed_move: Option<ResolvedMove>,
}

/// The move an action runs, as the engine will run it — an Encore's, Struggle, Instruct's
/// injected one, the move it called, a Z-Move or a Max Move — and where it aims.
#[allow(clippy::too_many_arguments)]
fn action_move<'d>(
    compiled: &'d Compiled,
    before: &BattleSnapshot,
    probe: &BattleEngine,
    trace_len: usize,
    actor: PokemonId,
    decision: &ActionOracle,
    intended: &BTreeMap<PokemonId, (MoveId, Option<DeclaredTarget>)>,
    intended_mechanics: &BTreeMap<PokemonId, MechanicChoice>,
) -> (Aim<'d>, Option<ResolvedMove>) {
    // An Encore that landed before the actor moved overrides its choice (Showdown
    // `OverrideAction`); the engine uses the Encored move, so the plan does too. Gen 3 keeps
    // a lock a caller brought in, which the slots do not hold, and its target with it
    // (`CallRules::encore_overrides_a_called_lock`, R-M8-137).
    let encored = before
        .state
        .pokemon(actor)
        .filter(|p| {
            compiled
                .rules
                .conditions()
                .calls
                .encore_overrides_a_called_lock
                || p.hard_lock()
                    .is_none_or(|lock| p.move_slots().iter().any(|m| m.move_id == lock.move_id))
        })
        .and_then(|p| p.volatiles.encored_move())
        .filter(|encored| {
            intended
                .get(&actor)
                .is_some_and(|(chosen, _)| chosen != encored)
        });
    // No move was left to choose: the engine's action is Struggle (`BattleState::struggling`,
    // decided at the choice) — the user's own, not an action Instruct injected (R-M11-108).
    let struggling = !decision.instructed && before.state.struggling.contains(&actor);
    let encored = encored.filter(|_| !struggling);
    let move_def = (if struggling {
        Some(MoveId::STRUGGLE)
    } else {
        encored.or_else(|| intended.get(&actor).map(|(id, _)| *id))
    })
    // Gen 1: a user locked into its binding move uses it, whatever it chose (§30.9).
    .map(|id| {
        pokemon_battle_engine::engine::binding_locked_move(&before.state, actor).unwrap_or(id)
    })
    .and_then(|id| compiled.dex.move_by_id(id));
    // An action the engine runs with another move than the one chosen — Instruct's injected
    // action repeats the target's last move (DESIGN.md §42.9): the move the probe used at the
    // top level, when the log's action names it too (R-M8-57).
    let engine_used = probe.trace().events()[trace_len..]
        .iter()
        .find_map(|event| match event {
            TraceEvent::MoveUsed {
                actor: user,
                move_id,
                declared_target,
                called_by: None,
                ..
            } if *user == actor => Some((*move_id, *declared_target)),
            _ => None,
        })
        .and_then(|(id, target)| compiled.dex.move_by_id(id).map(|def| (def, target)))
        .filter(|(used, _)| {
            move_def.is_none_or(|chosen| chosen.id != used.id)
                && decision.move_name.as_deref() == Some(used.name.as_str())
        });
    // An action Instruct injected that BeforeMove stopped (a `cant` line, nothing the probe
    // used at the top level): the target's last move at its last move's target, as the
    // engine queued it (`BattleContext::instruct`: `last_move_target`, Showdown's
    // `lastMoveTargetLoc`) — not the Pokémon's own choice for the turn (R-M11-116).
    let injected = (decision.instructed && engine_used.is_none())
        .then(|| before.state.pokemon(actor))
        .flatten()
        .and_then(|pokemon| {
            let def = compiled.dex.move_by_id(pokemon.last_move?)?;
            Some((def, pokemon.last_move_target.map(DeclaredTarget)))
        });
    let move_def = engine_used.or(injected).map(|(used, _)| used).or(move_def);
    // Where the action aims: the choice's target, or the injected action's own (Instruct's
    // `lastMoveTargetLoc`).
    let chosen_target = match engine_used.or(injected) {
        Some((_, target)) => target,
        None => intended.get(&actor).and_then(|(_, target)| *target),
    };
    // The move the action chose (the caller, when it called another).
    let chosen_move = move_def;
    // The move the action called (Showdown's `[from] move: …` line, DESIGN.md §42.1): the
    // engine runs it instead, so the plan, the fates and the HP search are its.
    let move_def = decision
        .called
        .last()
        .and_then(|called| compiled.dex.moves().iter().find(|m| m.name == called.name))
        .or(move_def);
    let dex_move = move_def;
    // As the user will use it (Weather Ball's type, an -ate ability): the engine's own
    // `modified_move`, on the state before the action (Shell Side Arm's category comes once
    // its target is known, below).
    // A Z-Move replaces the slot's move (Showdown `getActiveZMove` before `ModifyMove`):
    // the engine's own resolution, so the plan sees the move it will run.
    let z_move = intended_mechanics
        .get(&actor)
        .filter(|mechanic| **mechanic == MechanicChoice::ZMove)
        .and_then(|_| {
            pokemon_battle_engine::engine::z_move_execution(
                &before.state,
                &compiled.rules,
                &compiled.dex,
                actor,
                dex_move?,
            )
            .map(|z| z.move_def)
        });
    // A Dynamaxed Pokémon's move is its Max Move (DESIGN.md §44.5), the engine's own
    // resolution again.
    let max_move = {
        let modified = z_move.clone().or(dex_move.cloned()).map(|def| {
            pokemon_battle_engine::engine::modified_move(
                &before.state,
                &compiled.rules,
                actor,
                &def,
                false,
            )
            .0
        });
        modified.and_then(|modified| {
            pokemon_battle_engine::engine::max_move_execution(
                &before.state,
                &compiled.dex,
                actor,
                &modified,
            )
            .map(|max| max.move_def)
        })
    };
    // Showdown `runMove` aims a Max or Z action by the move it runs (`getTarget(pokemon,
    // maxMove || zMove || move, targetLoc)`): Mirror Coat's Max Mindstorm keeps the chosen
    // foe, where the base move (`scripted`) would have one drawn (R-M9-45). An action that
    // called another aims by its own move, the caller.
    let aimed_move = if decision.called.is_empty() {
        max_move.clone().or_else(|| z_move.clone())
    } else {
        None
    };
    // A move its user's own move called ignores abilities as the caller does (Showdown
    // `useMoveInner`: `move.ignoreAbility = sourceEffect.ignoreAbility`; the engine's
    // `execute_called_with`), its user's `ModifyMove` adding Mold Breaker's again: Sunsteel
    // Strike called by Assist meets a Snow Cloak (R-M11-321).
    let caller_ignores = decision
        .called
        .last()
        .filter(|called| called.user == decision.user)
        .and(chosen_move)
        .map(|caller| {
            pokemon_battle_engine::engine::modified_move(
                &before.state,
                &compiled.rules,
                actor,
                caller,
                false,
            )
            .0
            .ignores_ability
        });
    let move_def = max_move.or(z_move).or(dex_move.cloned()).map(|mut def| {
        if let Some(ignores) = caller_ignores {
            def.ignores_ability = ignores;
        }
        pokemon_battle_engine::engine::modified_move(
            &before.state,
            &compiled.rules,
            actor,
            &def,
            false,
        )
        .0
    });
    (
        Aim {
            encored,
            struggling,
            chosen_target,
            chosen_move,
            dex_move,
            aimed_move,
        },
        move_def,
    )
}

/// The Pokémon the move will strike, in the engine's target order, each with what Showdown
/// reported for it, and the reflections among them.
fn action_fates(
    compiled: &Compiled,
    before: &BattleSnapshot,
    actor: PokemonId,
    decision: &ActionOracle,
    aim: &Aim,
    move_def: &Option<ResolvedMove>,
) -> (Vec<(Option<PokemonId>, TargetFate)>, Vec<Reflection>) {
    let Aim {
        encored,
        struggling,
        chosen_target,
        ..
    } = *aim;
    // The Pokémon the move will strike, in the engine's target order, each with what
    // Showdown reported for it (a spread move misses or is immune per target).
    let (fates, reflections) = move_def
        .as_ref()
        .and_then(|def| {
            // An overriding Encore re-chooses the target (Showdown: `getRandomTarget`).
            let declared = chosen_target.filter(|_| encored.is_none() && !struggling);
            compiled
                .rules
                .targeting()
                .resolve(
                    compiled.rules.topology(),
                    &before.state,
                    actor,
                    def.target,
                    declared,
                )
                .ok()
                // The declared target is gone (fainted earlier this turn): the engine
                // retargets, and Showdown's `move` event below names where it went.
                .or_else(|| {
                    Some(pokemon_battle_engine::rules::ResolvedTargets {
                        targets: Default::default(),
                    })
                })
        })
        .map(|targets| {
            let mut ids: Vec<PokemonId> = targets
                .targets
                .iter()
                .filter_map(|t| match t {
                    pokemon_battle_engine::rules::ResolvedTarget::Pokemon(p) if *p != actor => {
                        Some(*p)
                    }
                    _ => None,
                })
                .collect();
            // A single-target move goes where Showdown's `move` event says (Follow Me,
            // Lightning Rod and a fainted target change it at execution time).
            let single = matches!(
                move_def.as_ref().map(|def| def.target),
                Some(
                    TargetPattern::SelectedAny
                        | TargetPattern::SelectedAdjacent
                        | TargetPattern::SelectedFoe
                        | TargetPattern::SelectedAdjacentFoe
                        | TargetPattern::RandomAdjacentFoe
                )
            );
            // A reflection (Magic Coat, Magic Bounce: the last called move another Pokémon
            // used) goes back at the actor itself (R-M8-68).
            let reflected_back = decision
                .called
                .last()
                .is_some_and(|called| called.user != decision.user);
            if single
                && let Some(actual) = decision
                    .move_target
                    .as_ref()
                    .and_then(|who| label_to_id(compiled, who).or(who_to_id(&before.state, who)))
                && (actual != actor || reflected_back)
            {
                ids = vec![actual];
            }
            // A move with several targets some of them reflected: each reflection — aimed
            // back from its reflector, at the actor's side — takes the reflector's place.
            // Where every target's TryHit comes before any accuracy (Gen 5+, R-M8-77) they
            // strike first, in turn, then the move its other targets; Gen 3-4 roll each
            // target's accuracy before its TryHit, target by target, so each strikes in its
            // reflector's turn (R-M8-152). A reflection and the move never share a target, so
            // the action's lists tell their fates apart; two reflections strike the same
            // Pokémon, each reported in its own stretch (`called_outcomes`, R-M8-176).
            let mut reflections: Vec<Reflection> = Vec::new();
            // Each id with the reflection that strikes it (`None`: the move itself).
            let mut entries: Vec<(PokemonId, Option<usize>)> =
                ids.iter().map(|id| (*id, None)).collect();
            if reflected_back
                && !single
                && let Some(def) = move_def.as_ref()
            {
                let sent_back: Vec<(usize, PokemonId)> = decision
                    .called
                    .iter()
                    .enumerate()
                    .filter(|(_, called)| called.user != decision.user)
                    .filter_map(|(index, called)| {
                        who_to_id(&before.state, &called.user).map(|id| (index, id))
                    })
                    .filter(|(_, reflector)| ids.contains(reflector))
                    .collect();
                let back_from = |reflector: PokemonId| -> Vec<PokemonId> {
                    compiled
                        .rules
                        .targeting()
                        .resolve(
                            compiled.rules.topology(),
                            &before.state,
                            reflector,
                            def.target,
                            before
                                .state
                                .active_position(actor, compiled.rules.topology())
                                .map(DeclaredTarget),
                        )
                        .map(|targets| targets.pokemon_ids().filter(|p| *p != reflector).collect())
                        .unwrap_or_default()
                };
                let accuracy_before_try_hit = matches!(
                    compiled.rules.hits().step_order,
                    HitStepOrder::AccuracyFirst | HitStepOrder::AccuracyBeforeTryHit
                );
                let reflection_of =
                    |id: PokemonId| sent_back.iter().position(|(_, reflector)| *reflector == id);
                let strikes = |at: usize| {
                    let (_, reflector) = sent_back[at];
                    back_from(reflector)
                        .into_iter()
                        .map(move |id| (id, Some(at)))
                };
                entries = if accuracy_before_try_hit {
                    ids.iter()
                        .flat_map(|id| match reflection_of(*id) {
                            Some(at) => strikes(at).collect::<Vec<_>>(),
                            None => vec![(*id, None)],
                        })
                        .collect()
                } else {
                    (0..sent_back.len())
                        .flat_map(strikes)
                        .chain(
                            ids.iter()
                                .filter(|id| reflection_of(**id).is_none())
                                .map(|id| (*id, None)),
                        )
                        .collect()
                };
                reflections = sent_back
                    .iter()
                    .enumerate()
                    .map(|(at, (called, reflector))| {
                        let first = entries.iter().position(|(_, by)| *by == Some(at));
                        let len = entries.iter().filter(|(_, by)| *by == Some(at)).count();
                        let first = first.unwrap_or(entries.len());
                        Reflection {
                            reflector: *reflector,
                            called: *called,
                            back: first..first + len,
                        }
                    })
                    .collect();
            }
            let listed = |whos: &[Who], id: PokemonId| {
                whos.iter()
                    .any(|who| who_to_id(&before.state, who) == Some(id))
            };
            // The user's own misses: those outside every reflection's stretch (R-M11-292).
            let own_missed: Vec<Who> = {
                let stretches: Vec<std::ops::Range<usize>> = reflections
                    .iter()
                    .map(|reflection| {
                        let start = decision.called[reflection.called].outcomes_from.0;
                        let end = decision
                            .called
                            .get(reflection.called + 1)
                            .map_or(decision.missed.len(), |next| next.outcomes_from.0);
                        start..end
                    })
                    .collect();
                decision
                    .missed
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| !stretches.iter().any(|stretch| stretch.contains(at)))
                    .map(|(_, who)| who.clone())
                    .collect()
            };
            let mut fates: Vec<(Option<PokemonId>, TargetFate)> = entries
                .iter()
                .map(|(id, by)| {
                    // A reflection's target: by its reflector, in its own stretch.
                    let (attacker, missed, immune) = match by {
                        Some(at) => {
                            let outcomes = called_outcomes(decision, reflections[*at].called);
                            (reflections[*at].reflector, outcomes.missed, outcomes.immune)
                        }
                        None => (actor, &own_missed[..], &decision.immune[..]),
                    };
                    // The hit gate's own question: a sure hit, No Guard or a Lock-On
                    // reaches a hiding target.
                    let dodged = move_def.as_ref().is_some_and(|def| {
                        two_turn::dodged_by(&before.state, &compiled.rules, attacker, *id, def)
                            .is_some()
                    });
                    let fate = if dodged {
                        TargetFate::Dodged
                    } else if listed(immune, *id) {
                        TargetFate::Immune
                    } else if listed(missed, *id) {
                        TargetFate::Miss
                    } else {
                        TargetFate::Hit
                    };
                    (Some(*id), fate)
                })
                .collect();
            // A miss reported without a target applies to the first.
            if !decision.hit
                && decision.cant.is_none()
                && fates.iter().all(|(_, f)| *f == TargetFate::Hit)
                && let Some((_, first)) = fates.first_mut()
            {
                *first = TargetFate::Miss;
            }
            (fates, reflections)
        })
        .unwrap_or_default();
    // Dragon Darts (`smartTarget`) in doubles: the declared target and its partner, as the
    // engine splits them; one that took no dart failed its hit steps without a word —
    // immune, behind Protect, or else missed.
    let fates = match move_def.as_ref() {
        Some(def) if def.smart_target => {
            let declared = chosen_target
                .and_then(|position| {
                    before
                        .state
                        .pokemon_at_position(position.0, compiled.rules.topology())
                })
                .or_else(|| fates.first().and_then(|(target, _)| *target));
            // A center of attention (Follow Me …) or a drawing ability holds both darts
            // (`engine::redirector_cancels_smart_target`, R-M8-169).
            let held = declared
                .and_then(|target| {
                    pokemon_battle_engine::engine::deciding_redirector(
                        &before.state,
                        &compiled.rules,
                        &compiled.dex,
                        actor,
                        def,
                        Some(target),
                    )
                })
                .is_some_and(|(_, by)| {
                    pokemon_battle_engine::engine::redirector_cancels_smart_target(by)
                });
            let split = declared
                .filter(|_| !held)
                .map(|target| {
                    pokemon_battle_engine::engine::smart_targets(
                        &before.state,
                        &compiled.rules,
                        actor,
                        target,
                    )
                })
                .unwrap_or_default();
            if split.len() > 1 {
                split
                    .into_iter()
                    .map(|id| {
                        let struck = decision.hit_targets.iter().any(|who| {
                            who.as_ref().and_then(|w| who_to_id(&before.state, w)) == Some(id)
                        });
                        let blocked = pokemon_battle_engine::engine::type_immunity(
                            &before.state,
                            &compiled.rules,
                            id,
                            def,
                        )
                        .1
                        .is_some()
                            || before.state.pokemon(id).is_some_and(|p| {
                                p.volatiles.contains(
                                    pokemon_battle_engine::state::VolatileConditionKind::Protect,
                                )
                            });
                        let fate = if struck {
                            TargetFate::Hit
                        } else if blocked {
                            TargetFate::Immune
                        } else {
                            TargetFate::Miss
                        };
                        (Some(id), fate)
                    })
                    .collect()
            } else {
                fates
            }
        }
        _ => fates,
    };
    (fates, reflections)
}

/// The move as it strikes: Shell Side Arm's category by its estimates, then as its
/// `onPrepareHit` handlers leave it.
fn striking_move(
    compiled: &Compiled,
    before: &BattleSnapshot,
    actor: PokemonId,
    decision: &ActionOracle,
    aim: &Aim,
    fates: &[(Option<PokemonId>, TargetFate)],
    move_def: Option<ResolvedMove>,
) -> Option<ResolvedMove> {
    let Aim { dex_move, .. } = *aim;
    // Shell Side Arm as it will strike: physical by its estimates against the first target,
    // a tie as its hint says (the plan reads contact reactions off the category's contact).
    let move_def = move_def.map(|def| match fates.first().and_then(|(target, _)| *target) {
        Some(target) if def.behavior.category_by_estimate => {
            let physical = pokemon_battle_engine::engine::physical_by_estimate(
                &before.state,
                &compiled.rules,
                actor,
                target,
                &def,
            )
            .unwrap_or(decision.physical_hint == Some(true));
            match dex_move {
                Some(dex_def) if physical => {
                    pokemon_battle_engine::engine::modified_move(
                        &before.state,
                        &compiled.rules,
                        actor,
                        dex_def,
                        true,
                    )
                    .0
                }
                _ => def,
            }
        }
        _ => def,
    });
    // The move as its `onPrepareHit` handlers leave it: Fling's and Natural Gift's power
    // and Fling's secondary from the item, Parental Bond's two strikes unless it hits
    // several targets.

    move_def.map(|def| {
        pokemon_battle_engine::engine::prepared_move(
            &before.state,
            &compiled.rules,
            actor,
            def,
            fates.len(),
            fates.iter().find_map(|(target, _)| *target),
        )
    })
}
