//! The replay against the oracle (`replay_against_oracle`): its runs with the open choices pinned
//! (`replay_pinned`), boundary by boundary, and the event stream checked whole.

use std::collections::BTreeMap;

use pokemon_battle_engine::engine::{
    ActionChoice, BattleRequest, EngineStep, MechanicChoice, PriorityChance,
};
use pokemon_battle_engine::events::{BattleEvent, SwitchKind};
use pokemon_battle_engine::ids::{MoveId, PokemonId, SideId};
use pokemon_battle_engine::rules::{DeclaredTarget, ResidualKind};
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind, VolatileConditionKind};
use serde_json::Value;

use crate::support::capture;
use crate::support::scenario::log::{
    LogReading, attribute_frame_flinches, extract_decisions, extract_decisions_with,
    extract_entries, extract_residual_cures, who_from_text,
};
use crate::support::scenario::messages;
use crate::support::scenario::model::{
    ActionOracle, Compiled, Scenario, Who, compile, cut_log, flush_trace, label_to_id, parse_choice,
};
use crate::support::scenario::plan::{
    ReplayReport, announced_chance, restore_with_tape, who_to_id,
};
use crate::support::scenario::replay::drive::drive_and_compare;
use crate::support::scenario::search::{fixed_gender_mismatches, with_oracle_genders};
use crate::support::scenario::tape_template::{TurnRetry, attribute_frame_rage, compare_frame};
use crate::support::scenario::tapes::{
    answer_revive, entrant_ability_tape, entrants, entry_berry_durations, entry_tie_tape,
    forewarns, frisk_order, lead_ability_tape, lead_tie_tape, outside_berry_confusion_hints,
    parse_replacement, replacement_tie_tape, revive_answer, reviving_slot, traces,
};

/// Replays `scenario` against Showdown's recording, boundary by boundary. A replay that
/// diverges after open choices (`OpenChoices`) runs again with each other alternative of one
/// choice taken, the latest choice first (R-M8-102); one that gets further keeps it, and the
/// choices met after it are tried on top — a choice may only show its fit once an earlier one
/// is taken right (R-M8-164). The first run that diverges nowhere is the report, else the
/// first run's.
pub fn replay_against_oracle(scenario: &Scenario, oracle: &Value) -> ReplayReport {
    let report = replay_pinned(scenario, oracle, BTreeMap::new());
    if report.divergences.is_empty() {
        return report;
    }
    let progress = |report: &ReplayReport| (report.frames_compared, report.actions_replayed);
    let mut pins: BTreeMap<usize, usize> = BTreeMap::new();
    let mut furthest = progress(&report);
    let mut met = report.open_choices.met.clone();
    'refine: loop {
        for (choice, &count) in met.iter().enumerate().rev() {
            for pick in 0..count {
                if pins.get(&choice) == Some(&pick) {
                    continue;
                }
                // The choices after this one may come in another order once it changes.
                let mut tried: BTreeMap<usize, usize> =
                    pins.range(..choice).map(|(&c, &p)| (c, p)).collect();
                tried.insert(choice, pick);
                let again = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    replay_pinned(scenario, oracle, tried.clone())
                }));
                let Ok(again) = again else {
                    continue;
                };
                if again.divergences.is_empty() {
                    return again;
                }
                if progress(&again) > furthest {
                    furthest = progress(&again);
                    pins = tried;
                    met = again.open_choices.met.clone();
                    continue 'refine;
                }
            }
        }
        break;
    }
    report
}

/// `replay_against_oracle` with the open choices in `pins` taken.
pub(in crate::support::scenario) fn replay_pinned(
    scenario: &Scenario,
    oracle: &Value,
    pins: BTreeMap<usize, usize>,
) -> ReplayReport {
    assert_eq!(
        scenario.schema, 1,
        "{}: unsupported scenario schema",
        scenario.id
    );
    let mut report = ReplayReport::default();
    report.open_choices.pins = pins;
    let declared = scenario;
    let scenario = &with_oracle_genders(scenario, oracle);
    let mut compiled = compile(scenario);
    report
        .divergences
        .extend(fixed_gender_mismatches(declared, scenario, &compiled.dex));
    report.provenance = serde_json::json!({
        "scenario": scenario.id,
        "generation": scenario.battle.generation,
        "rules_fingerprint": compiled.rules.fingerprint().0,
        "dex_fingerprint": compiled.dex.fingerprint(),
    });
    let frames = oracle["frames"].as_array().expect("frames");
    let frame_named = |name: &str| frames.iter().find(|f| f["checkpoint"] == name);
    let reading = LogReading::for_rules(&compiled.rules, &compiled.dex);
    let all_decisions: Vec<Vec<ActionOracle>> = (0..scenario.script.len())
        .map(|i| {
            frame_named(&format!("boundary_{}", i + 1))
                .and_then(|f| f["events"].as_array())
                .map(|events| extract_decisions(events, &reading))
                .unwrap_or_default()
        })
        .collect();
    let all_entries: Vec<Vec<(usize, Who)>> = (0..scenario.script.len())
        .map(|i| {
            frame_named(&format!("boundary_{}", i + 1))
                .and_then(|f| f["events"].as_array())
                .map(|events| extract_entries(events, &reading))
                .unwrap_or_default()
        })
        .collect();

    // What each boundary's residual did to whom (Yawn's sleep, Healer's and Shed Skin's cures):
    // a sleep that ends there has no wake-up of its own to read its time from.
    let all_residuals: Vec<Vec<(Who, ResidualKind)>> = (0..scenario.script.len())
        .map(|i| {
            frame_named(&format!("boundary_{}", i + 1))
                .and_then(|f| f["events"].as_array())
                .map(|events| extract_residual_cures(events))
                .unwrap_or_default()
        })
        .collect();

    // Every boundary's frame, for the decisions only a later turn tells (a lock's length).
    let boundary_frames: Vec<Option<&Value>> = (0..scenario.script.len())
        .map(|i| frame_named(&format!("boundary_{}", i + 1)))
        .collect();

    // A real format's Team Preview, before any battle (M9.4).
    if let (Some(state), Some(frame)) = (&compiled.preview, frame_named("team_preview")) {
        let rust = crate::support::capture_state(
            state,
            &compiled.rules,
            &compiled.dex,
            "team_preview",
            Some("team_preview".into()),
        );
        compare_frame(&mut report, "team_preview", &rust, frame);
    }

    // Showdown runs the leads' switch-in (Intimidate, a weather …) before the first request;
    // the initial frame is captured after it. Tied leads go in the order it reports them.
    let mut lead_tape = lead_tie_tape(&compiled, frame_named("initial"));
    if let Some(initial) = frame_named("initial") {
        let leads = frisk_order(&compiled, compiled.engine.state(), initial);
        lead_tape.extend(lead_ability_tape(
            &compiled,
            compiled.engine.state(),
            &leads,
            initial,
        ));
    }
    flush_trace(&mut compiled);
    let snapshot = compiled.engine.snapshot();
    compiled.engine = restore_with_tape(&compiled, &snapshot, lead_tape);
    compiled.engine.run_lead_switch_ins();

    let step = compiled.engine.step().expect("initial step");
    if let Some(initial) = frame_named("initial") {
        let rust = capture(&compiled.engine, "initial", Some(&step));
        compare_frame(&mut report, "initial", &rust, initial);
        let frame = report.rust_frames.last().cloned().unwrap_or_default();
        crate::support::views::compare_views(&mut report, "initial", &compiled, &frame, initial);
        crate::support::fold::compare_folds(&mut report, "initial", &compiled);
        messages::compare_messages(&mut report, "initial", &mut compiled, initial);
    }

    // What each actor intends to use this turn, so the tape can be planned even when the
    // action ends up blocked before the move is announced. Kept across a mid-turn suspension:
    // the actions still pending after a replacement were declared by the earlier entry.
    let mut intended: BTreeMap<PokemonId, (MoveId, Option<DeclaredTarget>)> = BTreeMap::new();
    // The gimmick each choice asked for: a Z-Move runs in place of the slot's move, so the plan
    // must be built on the move the engine will actually use (DESIGN.md §44.4).
    let mut intended_mechanics: BTreeMap<PokemonId, MechanicChoice> = BTreeMap::new();
    let mut last_step = step;
    for (entry_index, entry) in scenario.script.iter().enumerate() {
        let checkpoint = format!("boundary_{}", entry_index + 1);
        let mut turn_retry: Option<TurnRetry> = None;
        flush_trace(&mut compiled);
        let boundary_trace = compiled.log.len();
        let Some(oracle_frame) = frame_named(&checkpoint) else {
            report
                .divergences
                .push(format!("{checkpoint}: missing from oracle output"));
            break;
        };
        let events = oracle_frame["events"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        // Whether this move can flinch as its user would use it, the battle as it stands: the
        // move as the engine edits it carries a flinch — its own, or one the user's item or
        // ability adds (King's Rock, Razor Fang; Gen 5+ Stench, R-M8-102; Gen 2-4 the items only
        // on their list, R-M9-34) — unless Sheer Force took it away (R-M11-71).
        let flinches = |who: &Who, move_name: Option<&str>| {
            let state = compiled.engine.state();
            let id = who_to_id(state, who)?;
            let def = move_name.and_then(|name| compiled.dex.move_by_name(name))?;
            Some(
                pokemon_battle_engine::engine::modified_move(
                    state,
                    &compiled.rules,
                    id,
                    def,
                    false,
                )
                .0
                .secondaries
                .iter()
                .any(|secondary| {
                    secondary.effect
                        == pokemon_battle_engine::dex::SecondaryEffect::Volatile(
                            VolatileConditionKind::Flinch,
                        )
                }),
            )
        };
        // Gen 1 stats at their bounds as the turn begins (Showdown `modifiedStats`): 999 to raise,
        // 1 to drop (R-M9-42).
        let stat_stuck = |who: &Who, stat: &str, raised: bool| {
            use pokemon_battle_engine::state::Stat;
            let state = compiled.engine.state();
            let stat = match stat {
                "atk" => Stat::Attack,
                "def" => Stat::Defense,
                "spa" => Stat::SpecialAttack,
                "spd" => Stat::SpecialDefense,
                "spe" => Stat::Speed,
                _ => return false,
            };
            who_to_id(state, who)
                .and_then(|id| state.pokemon(id))
                .and_then(|pokemon| pokemon.modified_stats)
                .and_then(|stats| stats.get(stat))
                .is_some_and(|value| if raised { value == 999 } else { value == 1 })
        };
        // A recharge a Pokémon carries into the boundary (a freeze kept it from its recharge
        // turn), for the Gen 1 flinch that clears it (R-M11-239).
        let recharging = |who: &Who| {
            let state = compiled.engine.state();
            who_to_id(state, who)
                .and_then(|id| state.pokemon(id))
                .is_some_and(|pokemon| {
                    pokemon
                        .volatiles
                        .contains(VolatileConditionKind::MustRecharge)
                })
        };
        let mut decisions = extract_decisions_with(&events, &reading, &flinches, &stat_stuck);
        attribute_frame_flinches(
            &mut decisions,
            oracle_frame,
            &reading,
            &flinches,
            &recharging,
        );
        attribute_frame_rage(&mut decisions, oracle_frame);

        // A script entry answers whatever the engine is waiting for: the turn's choices, or
        // the replacements of a turn suspended mid-way (U-turn / Volt Switch) or ended by a
        // faint. Both engines read the same entry, so the boundaries stay aligned.
        if let EngineStep::Awaiting(BattleRequest::Revive { side, .. }) = &last_step {
            // Revival Blessing: the asked side names a fainted Pokémon with Showdown's `switch N`
            // (`pass` for its other slots); the party index names it, no swap follows.
            let side = *side;
            let text = if side == SideId::P1 {
                entry.p1.as_deref()
            } else {
                entry.p2.as_deref()
            };
            let Some(named) = revive_answer(&compiled, side, text) else {
                report.divergences.push(format!(
                    "{checkpoint}: rust asks {side:?} to name a Pokémon to revive but the script answers {text:?}"
                ));
                break;
            };
            if let Err(error) = answer_revive(&mut compiled, side, &named, oracle_frame) {
                report.divergences.push(format!(
                    "{checkpoint}: rust refused the script's revive: {error:?}"
                ));
                break;
            }
        } else if let EngineStep::Awaiting(BattleRequest::ForcedSwitch { replacements }) =
            &last_step
        {
            // The engine wants replacements; the script must answer with switches. Anything
            // else means the request boundaries drifted apart: report where and stop.
            let answers_switch = |text: Option<&str>| {
                text.is_none_or(|t| {
                    t.split(',').map(str::trim).all(|part| {
                        part.is_empty() || part == "pass" || part.starts_with("switch ")
                    })
                })
            };
            if !answers_switch(entry.p1.as_deref()) || !answers_switch(entry.p2.as_deref()) {
                report.divergences.push(format!(
                    "{checkpoint}: rust asks for a forced switch ({:?}) but the script answers a turn ({:?} / {:?})",
                    replacements
                        .iter()
                        .map(|r| (r.side, r.required_count))
                        .collect::<Vec<_>>(),
                    entry.p1,
                    entry.p2
                ));
                break;
            }
            let choices = [
                parse_replacement(&mut compiled, replacements, SideId::P1, entry.p1.as_deref()),
                parse_replacement(&mut compiled, replacements, SideId::P2, entry.p2.as_deref()),
            ];
            // The entrants' confusion berries (hazards on the way in) draw their durations; a
            // Gen 4-5 Frisk entrant its foe first, Trace its foe (probed: which entrants came in).
            // Entrants sharing a speed draw their order first (R-M8-140), after the replacements
            // that replace Pokémon sharing a speed draw the order they come in (R-M11-68).
            let berries = entry_berry_durations(&outside_berry_confusion_hints(
                &compiled,
                oracle_frame,
                &decisions,
            ));
            let mut entry_tape = Vec::new();
            let ability_draws = compiled.rules.conditions().frisk_one_random_foe
                || traces(oracle_frame)
                || forewarns(oracle_frame);
            let together = choices
                .iter()
                .map(|choice| choice.replacements.len())
                .sum::<usize>()
                > 1;
            if ability_draws || together {
                flush_trace(&mut compiled);
                let snapshot = compiled.engine.snapshot();
                let trace_len = compiled.engine.trace().events().len();
                let mut probe = restore_with_tape(&compiled, &snapshot, berries.clone());
                if probe.resolve_forced_switches(choices.clone()).is_ok() {
                    let events = &probe.trace().events()[trace_len..];
                    entry_tape = replacement_tie_tape(&compiled, events, oracle_frame);
                    entry_tape.extend(entry_tie_tape(&compiled, events, oracle_frame));
                    if ability_draws {
                        entry_tape.extend(entrant_ability_tape(
                            &compiled,
                            compiled.engine.state(),
                            probe.state(),
                            &entrants(events),
                            oracle_frame,
                        ));
                    }
                }
            }
            entry_tape.extend(berries);
            if !entry_tape.is_empty() {
                flush_trace(&mut compiled);
                let snapshot = compiled.engine.snapshot();
                compiled.engine = restore_with_tape(&compiled, &snapshot, entry_tape);
            }
            let resolved = compiled.engine.resolve_forced_switches(choices);
            // Showdown asks a mid-turn switch and a Revival Blessing of one side in one request
            // (one part per slot) and runs the switch first; the engine asks the revive next, and
            // this entry's part for the reviving user's slot answers it (R-M8-171).
            let resolved = resolved.and_then(|result| {
                if compiled.engine.state().phase
                    != pokemon_battle_engine::state::BattlePhase::Revive
                {
                    return Ok(result);
                }
                for side in [SideId::P1, SideId::P2] {
                    let Some(user) = compiled.engine.state().side(side).reviving else {
                        continue;
                    };
                    let text = if side == SideId::P1 {
                        entry.p1.as_deref()
                    } else {
                        entry.p2.as_deref()
                    };
                    let slot = reviving_slot(&compiled, user);
                    let named = text.and_then(|t| {
                        t.split(',')
                            .map(str::trim)
                            .nth(slot?)
                            .and_then(|part| part.strip_prefix("switch "))
                            .map(str::to_string)
                    });
                    if let Some(named) = named {
                        answer_revive(&mut compiled, side, &named, oracle_frame)?;
                    }
                }
                Ok(result)
            });
            if let Err(error) = resolved {
                report.divergences.push(format!(
                    "{checkpoint}: rust refused the script's replacements: {error:?} (rust asked {:?})",
                    replacements
                        .iter()
                        .map(|r| (r.side, r.required_count))
                        .collect::<Vec<_>>()
                ));
                let rust = capture(&compiled.engine, &checkpoint, Some(&last_step));
                report
                    .rust_frames
                    .push(serde_json::to_value(rust).expect("frame"));
                break;
            }
        } else {
            let choices = [
                parse_choice(&mut compiled, SideId::P1, entry.p1.as_deref()),
                parse_choice(&mut compiled, SideId::P2, entry.p2.as_deref()),
            ];
            intended.clear();
            intended_mechanics.clear();
            for choice in &choices {
                for slot in &choice.actions {
                    if let ActionChoice::Move {
                        slot: move_slot,
                        target,
                        mechanic,
                    } = slot.action
                        && let Some(pokemon) = compiled.engine.state().pokemon(slot.actor)
                        // A hard lock onto a move the slots do not hold (a charged move a
                        // Metronome called): the named slot means the lock, as the engine's
                        // choice validation reads it.
                        && let Some(id) = pokemon
                            .hard_lock()
                            .map(|lock| lock.move_id)
                            .filter(|locked| {
                                pokemon.move_slots().iter().all(|m| m.move_id != *locked)
                            })
                            .or_else(|| pokemon.move_slot(move_slot).map(|m| m.move_id))
                    {
                        intended.insert(slot.actor, (id, target));
                        if let Some(mechanic) = mechanic {
                            intended_mechanics.insert(slot.actor, mechanic);
                        }
                    }
                }
            }

            // Speed ties: the engine says which actions will draw a SpeedTie decision; the
            // oracle's action order says who won each tie. Earlier movers get the larger draw.
            // The turn's actions run on past a mid-turn replacement (Gen 1-3 after a faint,
            // U-turn): the later boundaries of the same turn carry them, named by label since
            // the replacement changed who stands in a slot.
            flush_trace(&mut compiled);
            let snapshot = compiled.engine.snapshot();
            let frame_turn = |boundary: usize| {
                let name = if boundary == 0 {
                    "initial".to_owned()
                } else {
                    format!("boundary_{boundary}")
                };
                frame_named(&name).and_then(|f| f["turn"].as_u64())
            };
            let turn = frame_turn(entry_index);
            let turn_decisions: Vec<&ActionOracle> = decisions
                .iter()
                .chain(
                    (entry_index + 1..all_decisions.len())
                        .take_while(|&later| frame_turn(later) == turn)
                        .flat_map(|later| all_decisions[later].iter()),
                )
                .collect();
            // Where each declared action shows in Showdown's log: a move by its user's first
            // action, a switch by its entrant's `switch` line (tied switches go in that order).
            let entrants: Vec<PokemonId> = all_entries
                .get(entry_index)
                .into_iter()
                .flatten()
                .filter_map(|(_, who)| label_to_id(&compiled, who))
                .collect();
            let switching_in = |actor: PokemonId| {
                choices
                    .iter()
                    .flat_map(|c| &c.actions)
                    .find_map(|slot| match slot.action {
                        ActionChoice::Switch { pokemon } if slot.actor == actor => Some(pokemon),
                        _ => None,
                    })
            };
            let first_move = |actor: PokemonId| {
                if let Some(entrant) = switching_in(actor) {
                    return entrants
                        .iter()
                        .position(|id| *id == entrant)
                        .unwrap_or(usize::MAX);
                }
                let is_actor = |who: &Who| {
                    label_to_id(&compiled, who).or_else(|| who_to_id(&snapshot.state, who))
                        == Some(actor)
                };
                // A move by its user's first action — a dance is another's (R-M8-78); a Pokémon
                // knocked out before it could act comes right after the action that knocked it out.
                turn_decisions
                    .iter()
                    .position(|d| !d.danced && !d.instructed && is_actor(&d.user))
                    .map(|index| 2 * index + 2)
                    .or_else(|| {
                        turn_decisions
                            .iter()
                            .position(|d| {
                                d.damages.iter().any(|(who, hp)| *hp == 0 && is_actor(who))
                            })
                            .map(|index| 2 * index + 3)
                    })
                    .or_else(|| {
                        // Sky Drop's carried Pokémon shows nothing: its action came to nothing
                        // before its carrier let it go — after, it would have acted (DESIGN.md
                        // R281).
                        let carrier = snapshot.state.pokemon(actor)?.volatiles.sky_dropped_by()?;
                        turn_decisions
                            .iter()
                            .position(|d| {
                                label_to_id(&compiled, &d.user)
                                    .or_else(|| who_to_id(&snapshot.state, &d.user))
                                    == Some(carrier)
                            })
                            .map(|index| 2 * index + 1)
                    })
                    .unwrap_or(usize::MAX)
            };
            // Priority chances (DESIGN.md §12.4): a Quick Claw or Quick Draw that went off
            // announces itself as the turn starts; Gen 2-3's turn roll is silent, so it is read
            // from the order — it went off when the order without it contradicts the oracle's.
            // One Instruct's `resolveAction` rolled for its target (right after the
            // `-singleturn`) is that action's, not the turn's (R-M9-32).
            let instructed_at = |index: usize| {
                events[..index]
                    .iter()
                    .rev()
                    .find(|event| {
                        event["kind"] != "activate"
                            || event["args"]
                                .get(1)
                                .and_then(Value::as_str)
                                .and_then(announced_chance)
                                .is_none()
                    })
                    .is_some_and(|event| {
                        event["kind"] == "singleturn" && event["move"] == "move: Instruct"
                    })
            };
            let announced: Vec<(PokemonId, PriorityChance)> = events
                .iter()
                .enumerate()
                .filter(|(index, event)| event["kind"] == "activate" && !instructed_at(*index))
                .filter_map(|(_, event)| {
                    let args = event["args"].as_array()?;
                    let chance = announced_chance(args.get(1).and_then(Value::as_str)?)?;
                    let who = args.first().and_then(who_from_text)?;
                    let id = label_to_id(&compiled, &who)
                        .or_else(|| who_to_id(&snapshot.state, &who))?;
                    Some((id, chance))
                })
                .collect();
            let preview = |turn_roll: bool| {
                compiled
                    .engine
                    .preview_action_order(&choices, &|actor, chance| match chance {
                        PriorityChance::QuickClawTurn => turn_roll,
                        _ => announced.contains(&(actor, chance)),
                    })
                    .unwrap_or_else(|error| panic!("{}: {checkpoint}: {error:?}", scenario.id))
            };
            // Whether Showdown's order fits the brackets: every actor of an earlier bracket could
            // have come before every actor of a later one. An actor that acted sits at its
            // action; one knocked out before acting only after the action that knocked it out.
            let consistent = |order: &[Vec<PokemonId>]| {
                let spans: Vec<Vec<(usize, usize)>> = order
                    .iter()
                    .map(|bracket| {
                        bracket
                            .iter()
                            .filter(|actor| switching_in(**actor).is_none())
                            .map(|actor| first_move(*actor))
                            .filter(|position| *position != usize::MAX)
                            .map(|position| {
                                if position % 2 == 0 {
                                    (position, position)
                                } else {
                                    (position, usize::MAX)
                                }
                            })
                            .collect()
                    })
                    .collect();
                spans.iter().enumerate().all(|(index, earlier)| {
                    spans[index + 1..]
                        .iter()
                        .flatten()
                        .all(|later| earlier.iter().all(|(earliest, _)| *earliest < later.1))
                })
            };
            // The turn roll also sets the holders' Speed for the residual: when the action order
            // cannot tell, the other outcome is kept to retry the boundary with.
            let mut plan = preview(false);
            let mut undecided = None;
            if plan
                .chances
                .iter()
                .any(|(_, chance, _)| *chance == PriorityChance::QuickClawTurn)
            {
                let rolled = preview(true);
                match (consistent(&plan.order), consistent(&rolled.order)) {
                    (false, true) => plan = rolled,
                    (true, true) => undecided = Some(rolled),
                    _ => {}
                }
            }
            let tape_for = |plan: &pokemon_battle_engine::engine::ActionOrderPreview| {
                let ties = plan.ties.iter().map(|(actor, group)| {
                    let mut members: Vec<PokemonId> = plan
                        .ties
                        .iter()
                        .filter(|(_, g)| g == group)
                        .map(|(a, _)| *a)
                        .collect();
                    members.sort_by_key(|a| first_move(*a));
                    let rank = members.iter().position(|a| a == actor).unwrap_or(0);
                    RandomOverride::raw(RandomRequestKind::SpeedTie, (members.len() - rank) as u64)
                });
                plan.chances
                    .iter()
                    .map(|(_, _, rolled)| {
                        RandomOverride::bool(RandomRequestKind::PriorityChance, *rolled)
                    })
                    .chain(ties)
                    .collect::<Vec<RandomOverride>>()
            };
            let tie_tape = tape_for(&plan);
            if std::env::var_os("REPLAY_DEBUG").is_some() {
                eprintln!(
                    "  {checkpoint}: priority chances {:?}, speed ties {:?} → {tie_tape:?}",
                    plan.chances, plan.ties
                );
            }
            if let Some(other) = &undecided {
                turn_retry = Some((
                    snapshot.clone(),
                    choices.clone(),
                    tie_tape.clone(),
                    tape_for(other),
                ));
            }
            compiled.engine = restore_with_tape(&compiled, &snapshot, tie_tape);
            if let Err(error) = compiled.engine.submit_turn_choices(choices) {
                report.divergences.push(format!(
                    "{checkpoint}: rust refused the script's turn choices: {error:?}"
                ));
                break;
            }
        }

        let marks = (
            compiled.party.clone(),
            compiled.pending_swaps.clone(),
            report.divergences.len(),
            report.actions_replayed,
            report.frames_compared,
            report.rust_frames.len(),
            // The log as the turn's choices went in: a retry from the turn's snapshot drops what
            // the failed drive traced (R-M10-6).
            compiled.log.len(),
        );
        let drive = |compiled: &mut Compiled, report: &mut ReplayReport| {
            drive_and_compare(
                compiled,
                report,
                &checkpoint,
                oracle_frame,
                &decisions,
                &all_decisions,
                &all_entries,
                &all_residuals,
                &boundary_frames,
                entry_index,
                &intended,
                &intended_mechanics,
                boundary_trace,
            )
        };
        let mut step = drive(&mut compiled, &mut report);
        // The other Quick Claw outcome, then (both failing) the first again, for its report.
        if report.divergences.len() > marks.2
            && let Some((snapshot, choices, first, other)) = turn_retry
        {
            for tape in [other, first] {
                compiled.party = marks.0.clone();
                compiled.pending_swaps = marks.1.clone();
                report.divergences.truncate(marks.2);
                report.actions_replayed = marks.3;
                report.frames_compared = marks.4;
                report.rust_frames.truncate(marks.5);
                cut_log(&mut compiled, marks.6);
                compiled.engine = restore_with_tape(&compiled, &snapshot, tape);
                compiled
                    .engine
                    .submit_turn_choices(choices.clone())
                    .expect("the same choices were accepted");
                step = drive(&mut compiled, &mut report);
                if report.divergences.len() == marks.2 {
                    break;
                }
            }
        }
        let finished = matches!(step, EngineStep::Finished(_));
        last_step = step;
        // A diverged battle stops at that boundary: the later ones replay a different battle,
        // and a panic there would hide the divergence that explains it.
        if finished || report.divergences.len() > marks.2 {
            break;
        }
    }
    flush_trace(&mut compiled);
    report.trace = compiled
        .log
        .iter()
        .map(|event| format!("{event:?}"))
        .collect();
    event_stream_diffs(&mut report, &compiled);
    report
}

/// The public events the replay's engines rendered make one stream (DESIGN.md §48.4.5): the
/// leads came in, and each turn started once, after the last — across every engine the replay
/// restored, probed and threw away.
fn event_stream_diffs(report: &mut ReplayReport, compiled: &Compiled) {
    let mut turn = 0;
    for (_, record) in &compiled.events {
        if let BattleEvent::TurnStarted { turn: started } = record.omniscient() {
            if *started != turn + 1 {
                report
                    .divergences
                    .push(format!("events: turn {started} started after turn {turn}"));
                return;
            }
            turn = *started;
        }
    }
    let leads = compiled.events.iter().any(|(_, record)| {
        matches!(
            record.omniscient(),
            BattleEvent::SwitchedIn {
                kind: SwitchKind::Lead,
                ..
            }
        )
    });
    if !leads {
        report
            .divergences
            .push("events: no lead came in".to_string());
    }
}
