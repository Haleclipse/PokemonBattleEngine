//! The plan of an action's random calls: the durations it draws, the template, the dances, the
//! drags, the plan's tail, and the targets its hits struck.

use pokemon_battle_engine::dex::ResolvedMove;
use pokemon_battle_engine::engine::BattleSnapshot;
use pokemon_battle_engine::ids::{MoveId, PokemonId, SideId};
use pokemon_battle_engine::rules::{DeclaredTarget, ResidualKind, TargetPattern};
use pokemon_battle_engine::state::{RandomOverride, RandomRequestKind};
use serde_json::Value;

use crate::support::scenario::log::neutralizing_gas_tape;
use crate::support::scenario::model::{ActionOracle, Compiled, Who, label_to_id};
use crate::support::scenario::plan::{
    DurationKind, Reflection, TargetFate, drawn_target, frame_member, instructed_chance_tape,
    who_to_id,
};
use crate::support::scenario::replay::action::{Aim, HpCommits, Template};
use crate::support::scenario::replay::drive::Boundary;
use crate::support::scenario::tape_template::{
    MissedTick, ShownHolds, berry_draws_after_drag, bide_duration_hint, bind_duration_hint,
    binding_lock_hint, confusion_duration_hint, gen1_disable_hint, rampage_length_hint,
    sleep_duration_hint, sleep_steps, substitute_hint, tape_template, timed_duration_hint,
    uproar_turns_hint,
};

/// The durations the action draws, per victim, as the boundary's frame and the later turns
/// show them.
pub(super) fn plan_durations(
    boundary: Boundary,
    compiled: &Compiled,
    before: &BattleSnapshot,
    actor: PokemonId,
    index: usize,
    decision: &ActionOracle,
    move_def: &Option<ResolvedMove>,
) -> Vec<(PokemonId, DurationKind, u16)> {
    let Boundary {
        oracle_frame,
        decisions,
        all_decisions,
        all_entries,
        all_residuals,
        boundary_frames,
        turn_index,
        untick,
        ..
    } = boundary;
    // Duration hints, per victim (Teeter Dance confuses every Pokémon it reaches, each with
    // its own roll): confusion from the boundary frame, sleep from the later turns, binds
    // and Taunt / Encore / Disable (rolled before Gen 5) from the boundary frame.
    let mut duration_hints: Vec<(PokemonId, DurationKind, u16)> = Vec::new();
    for (who, kind) in &decision.applied {
        let Some(victim) = who_to_id(&before.state, who) else {
            continue;
        };
        let (class, hint) = if kind == "start:confusion" {
            (
                DurationKind::Confusion,
                confusion_duration_hint(
                    &compiled.rules,
                    oracle_frame,
                    decisions,
                    index,
                    who,
                    frame_member(&before.state, oracle_frame, who),
                ),
            )
        } else if kind == "status:slp" {
            (
                DurationKind::Sleep,
                sleep_duration_hint(
                    all_decisions,
                    all_entries,
                    all_residuals,
                    turn_index,
                    index,
                    who,
                    compiled.rules.status().lifecycle.sleep_resets_on_switch_in,
                    compiled
                        .rules
                        .status()
                        .lifecycle
                        .sleep_usable_turns_come_back,
                    u16::from(compiled.rules.status().lifecycle.sleep_time_min),
                    u16::from(compiled.rules.status().lifecycle.sleep_time_max),
                    &sleep_steps(
                        &before.state,
                        &compiled.rules,
                        who,
                        who_to_id(&before.state, who),
                        turn_index,
                        boundary_frames,
                    ),
                ),
            )
        } else if kind == "start:partiallytrapped" {
            let ticked = !who_to_id(&before.state, who).is_some_and(|id| {
                untick.contains(&(id, MissedTick::Residual(ResidualKind::PartiallyTrapped)))
            });
            (
                DurationKind::Bind,
                bind_duration_hint(
                    oracle_frame,
                    &compiled.rules,
                    who,
                    frame_member(&before.state, oracle_frame, who),
                    ticked,
                ),
            )
        } else {
            let conditions = compiled.rules.conditions();
            let (volatile, rule, residual) = if kind == "start:move: Taunt" {
                ("taunt", conditions.taunt, ResidualKind::Taunt)
            } else if kind == "start:Encore" {
                ("encore", conditions.encore, ResidualKind::Encore)
            } else if kind.starts_with("start:Disable") {
                ("disable", conditions.disable, ResidualKind::Disable)
            } else {
                continue;
            };
            let ticked = !who_to_id(&before.state, who)
                .is_some_and(|id| untick.contains(&(id, MissedTick::Residual(residual))));
            let hint = if volatile == "disable" && conditions.disable_gen1 {
                gen1_disable_hint(oracle_frame, decisions, index, who)
            } else {
                timed_duration_hint(oracle_frame, &before.state, who, volatile, rule, ticked)
            };
            (DurationKind::Timed, hint)
        };
        if let Some(hint) = hint
            && !duration_hints
                .iter()
                .any(|(v, c, _)| *v == victim && *c == class)
        {
            duration_hints.push((victim, class, hint));
        }
    }
    // Gen 1's binding lock (§30.9): its turns from the user's `partialtrappinglock` at the
    // boundary, plus the tick the end of the turn already took.
    if compiled.rules.conditions().switching.binding_locks_user
        && move_def
            .as_ref()
            .is_some_and(|def| def.behavior.binding_lock)
    {
        let hint = binding_lock_hint(oracle_frame, &decision.user);
        duration_hints.push((actor, DurationKind::BindingLock, hint));
    }
    // Bide's duration (Gen 2) or time (Gen 1): the user's `bide` at the boundary.
    if move_def.as_ref().is_some_and(|def| def.id == MoveId::BIDE) {
        let ticked = !untick.contains(&(actor, MissedTick::Bide));
        let hint = bide_duration_hint(oracle_frame, &compiled.rules, &decision.user, ticked);
        duration_hints.push((actor, DurationKind::Bide, hint));
    }
    // Uproar (§15.12): Gen 3-4's turns, from the user's `uproar` at the boundary.
    if move_def.as_ref().is_some_and(|def| def.behavior.uproar) {
        let ticked = !untick.contains(&(actor, MissedTick::Residual(ResidualKind::Uproar)));
        let hint = uproar_turns_hint(oracle_frame, &compiled.rules, &decision.user, ticked);
        duration_hints.push((actor, DurationKind::Uproar, hint));
    }
    // Thrash and its kind (§15.12): the lock's length, and the fatigue's confusion.
    if move_def.as_ref().is_some_and(|def| def.behavior.rampage) {
        let hint = rampage_length_hint(
            &compiled.rules,
            &boundary_frames[turn_index..],
            &all_decisions[turn_index..],
            &all_residuals[turn_index..],
            &decision.user,
            !untick.contains(&(actor, MissedTick::Residual(ResidualKind::Rampage))),
        );
        duration_hints.push((actor, DurationKind::Rampage, hint));
    }
    if decision.fatigue
        && !duration_hints
            .iter()
            .any(|(v, c, _)| *v == actor && *c == DurationKind::Confusion)
        && let Some(hint) = confusion_duration_hint(
            &compiled.rules,
            oracle_frame,
            decisions,
            index,
            &decision.user,
            frame_member(&before.state, oracle_frame, &decision.user),
        )
    {
        duration_hints.push((actor, DurationKind::Confusion, hint));
    }
    duration_hints
}

/// The plan of the action's random calls (`tape_template`), its target drawn first where
/// one is, and the Substitutes the frame shows.
#[allow(clippy::too_many_arguments)]
pub(super) fn action_template(
    boundary: Boundary,
    compiled: &Compiled,
    before: &BattleSnapshot,
    actor: PokemonId,
    index: usize,
    decision: &ActionOracle,
    aim: &Aim,
    move_def: &Option<ResolvedMove>,
    fates: &[(Option<PokemonId>, TargetFate)],
    reflections: &[Reflection],
    duration_hints: &[(PokemonId, DurationKind, u16)],
) -> (Template, Vec<(PokemonId, Option<u16>)>) {
    let Boundary {
        oracle_frame,
        decisions,
        ..
    } = boundary;
    let Aim {
        encored,
        struggling,
        chosen_target,
        chosen_move,
        ref aimed_move,
        ..
    } = *aim;
    let substitutes = substitute_hint(
        &before.state,
        &compiled.rules,
        oracle_frame,
        decisions,
        index,
    );
    // An intercepting Pursuit (§15.11) runs while its target is being called back: the
    // engine's accuracy (Gen 3+ never misses it) reads `called_back`.
    let intercept_state;
    let plan_state = if decision.intercepted {
        let mut state = before.state.clone();
        state.called_back = fates.first().and_then(|(target, _)| *target);
        intercept_state = state;
        &intercept_state
    } else if before.state.pending_movers.contains(&actor) && !decision.instructed {
        // The actor's action is under way: it no longer waits to move (Showdown's queue
        // shifted it out) — a move reflected back at it reads that (Zoom Lens:
        // `!queue.willMove(target)`, R-M8-125). An instructed use is an extra action: the
        // actor's own still waits (R-M8-149).
        let mut state = before.state.clone();
        state.pending_movers.retain(|pokemon| *pokemon != actor);
        intercept_state = state;
        &intercept_state
    } else {
        &before.state
    };
    let template = tape_template(
        plan_state,
        &compiled.rules,
        &compiled.dex,
        actor,
        move_def.as_ref(),
        fates,
        reflections,
        decision,
        duration_hints,
        &substitutes,
    );
    // A single-target move whose declared target is gone, or overridden by Encore, picks a
    // random adjacent foe first (Showdown `getRandomTarget`): the engine says whether it
    // draws, among whom; Showdown's `move` event names the one it picked.
    // The move as chosen, before `ModifyMove` (a non-Ghost's Curse aims at a random foe
    // there, its `self` target comes after: DESIGN.md R281) — the caller's, when it called
    // another: a called move's own target is drawn after the call (`tape_template`).
    let mut template = template;
    // The Curse glitch aims the action at its side's first slot as it starts
    // (`BattleState::curse_glitched`): no foe is drawn for it (R-M9-37).
    let curse_glitched = before.state.curse_glitched.contains(&actor);
    if let Some(def) = aimed_move
        .as_ref()
        .or(chosen_move)
        .filter(|_| !curse_glitched)
    {
        let declared = chosen_target.filter(|_| encored.is_none() && !struggling);
        if let Some(candidates) = pokemon_battle_engine::engine::random_retarget_candidates(
                &before.state,
                &compiled.rules,
                actor,
                def,
                declared,
            ) && candidates.len() > 1
                // The draw comes before BeforeMove: a move that never came (full paralysis, a
                // confusion self-hit) shows no target, and any pick behaves the same.
                // A target outside the candidates was redirected afterwards (Lightning Rod,
                // Follow Me): the draw still came, and any pick ends the same.
                // The action's own line names the pick: a reflection's names its own user
                // (R-M10-73).
                && let Some(picked) = match decision.move_name {
                    None => Some(0),
                    Some(_) => decision
                        .own_target
                        .as_ref()
                        .and_then(|who| who_to_id(&before.state, who))
                        .map(|_| {
                            drawn_target(
                                &before.state,
                                &candidates,
                                decision.own_target.as_ref(),
                                decision.redirected_by.as_ref(),
                            )
                            .unwrap_or(0)
                        }),
                }
        {
            template.insert(
                0,
                Some(RandomOverride::range(
                    RandomRequestKind::RandomTarget,
                    picked as u16,
                )),
            );
        }
    }
    // Gen 9 Curse from a Ghost type aimed at an ally (§15.16): the foe it goes to, drawn
    // after BeforeMove — the last of its decisions (it has no others).
    if let Some(def) = move_def.as_ref()
        && decision.move_name.is_some()
        && let Some(candidates) = pokemon_battle_engine::engine::curse_redirect_candidates(
            &before.state,
            &compiled.rules,
            actor,
            def,
            chosen_target,
        )
        && candidates.len() > 1
    {
        let picked = decision
            .move_target
            .as_ref()
            .and_then(|who| who_to_id(&before.state, who))
            .and_then(|id| candidates.iter().position(|c| *c == id))
            .unwrap_or(0);
        template.push(Some(RandomOverride::range(
            RandomRequestKind::RandomTarget,
            picked as u16,
        )));
    }
    (template, substitutes)
}

/// The HP commits the action's log shows, and the dances that followed it (Dancer's
/// `runMove` inside the action, R-M8-78): each planned as an action's move is, its draws added
/// to the plan, its HP commits and hits after the action's own.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_dances(
    boundary: Boundary,
    compiled: &Compiled,
    before: &BattleSnapshot,
    actor: PokemonId,
    index: usize,
    decision: &ActionOracle,
    dances: &[ActionOracle],
    duration_hints: &[(PokemonId, DurationKind, u16)],
    template: &mut Vec<Option<RandomOverride>>,
) -> (HpCommits, Vec<(PokemonId, bool)>) {
    let Boundary {
        oracle_frame,
        decisions,
        all_decisions,
        all_residuals,
        boundary_frames,
        turn_index,
        ..
    } = boundary;
    // By slot, unless the Pokémon in that slot before the action is not the one named (a
    // Pokémon dragged in during the action): then by label.
    let expected: Vec<(PokemonId, u16)> = decision
        .damages
        .iter()
        .filter_map(|(who, hp)| {
            let by_slot = who_to_id(&before.state, who);
            let by_label = label_to_id(compiled, who);
            let id = match (by_slot, by_label) {
                (Some(slot), Some(label)) if slot != label => label,
                (Some(slot), _) => slot,
                (None, label) => label?,
            };
            Some((id, *hp))
        })
        .collect();
    // The dances that followed it (Dancer's `runMove` inside this action, R-M8-78): each
    // dancer, the actor of its own move, uses it at the target its line names — planned as
    // an action's move is, on the state before the action — and its HP commits and hits
    // come after the action's own.
    let mut expected = expected;
    let mut dance_hits: Vec<(PokemonId, bool)> = Vec::new();
    for (offset, dance) in dances.iter().enumerate() {
        let Some(dancer) = who_to_id(&before.state, &dance.user) else {
            continue;
        };
        let modified = |name: &str| {
            compiled
                .dex
                .moves()
                .iter()
                .find(|m| m.name == name)
                .map(|def| {
                    pokemon_battle_engine::engine::modified_move(
                        &before.state,
                        &compiled.rules,
                        dancer,
                        def,
                        false,
                    )
                    .0
                })
        };
        let dance_def = dance.move_name.as_deref().and_then(modified);
        // A dance BeforeMove stopped (a confusion self-hit) prints no move line: it was the
        // action's move all the same, its random target drawn before the check (R-M8-122) —
        // nothing past BeforeMove (R-M8-126).
        let drawn_def = dance_def
            .clone()
            .or_else(|| decision.move_name.as_deref().and_then(modified));
        let listed = |whos: &[Who], id: PokemonId| {
            whos.iter()
                .any(|who| who_to_id(&before.state, who) == Some(id))
        };
        let aimed = dance
            .move_target
            .as_ref()
            .and_then(|who| who_to_id(&before.state, who));
        // A dance BeforeMove stopped shows no move line; it aimed where Dancer sends it all the
        // same (`dancersTarget`, the engine's `dancer_target`), so a move that takes a target
        // has none drawn — only a `randomNormal` one draws (R-M9-47).
        let declared = aimed
            .or_else(|| {
                let original = decision
                    .move_target
                    .as_ref()
                    .and_then(|who| who_to_id(&before.state, who));
                Some(pokemon_battle_engine::engine::dancer_target(
                    &before.state,
                    actor,
                    dancer,
                    original,
                ))
            })
            .and_then(|id| before.state.active_position(id, compiled.rules.topology()))
            .map(DeclaredTarget);
        let dance_fates: Vec<(Option<PokemonId>, TargetFate)> = dance_def
            .as_ref()
            .map(|def| {
                let mut ids: Vec<PokemonId> = compiled
                    .rules
                    .targeting()
                    .resolve(
                        compiled.rules.topology(),
                        &before.state,
                        dancer,
                        def.target,
                        declared,
                    )
                    .map(|targets| targets.pokemon_ids().filter(|p| *p != dancer).collect())
                    .unwrap_or_default();
                if matches!(
                    def.target,
                    TargetPattern::SelectedAny
                        | TargetPattern::SelectedAdjacent
                        | TargetPattern::SelectedFoe
                        | TargetPattern::SelectedAdjacentFoe
                        | TargetPattern::RandomAdjacentFoe
                ) && let Some(actual) = aimed.filter(|id| *id != dancer)
                {
                    ids = vec![actual];
                }
                ids.into_iter()
                    .map(|id| {
                        let fate = if listed(&dance.immune, id) {
                            TargetFate::Immune
                        } else if listed(&dance.missed, id) {
                            TargetFate::Miss
                        } else {
                            TargetFate::Hit
                        };
                        (Some(id), fate)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let dance_index = index + 1 + offset;
        let mut dance_hints: Vec<(PokemonId, DurationKind, u16)> = Vec::new();
        for (who, kind) in &dance.applied {
            if kind == "start:confusion"
                && let Some(victim) = who_to_id(&before.state, who)
                && let Some(hint) = confusion_duration_hint(
                    &compiled.rules,
                    oracle_frame,
                    decisions,
                    dance_index,
                    who,
                    frame_member(&before.state, oracle_frame, who),
                )
            {
                dance_hints.push((victim, DurationKind::Confusion, hint));
            }
        }
        // A dancer's lock (Petal Dance) is drawn, then dropped after the dance (`noLock`).
        if dance_def.as_ref().is_some_and(|def| def.behavior.rampage) {
            let hint = rampage_length_hint(
                &compiled.rules,
                &boundary_frames[turn_index..],
                &all_decisions[turn_index..],
                &all_residuals[turn_index..],
                &dance.user,
                true,
            );
            dance_hints.push((dancer, DurationKind::Rampage, hint));
        }
        let dance_substitutes = substitute_hint(
            &before.state,
            &compiled.rules,
            oracle_frame,
            decisions,
            dance_index,
        );
        // A `randomNormal` dance (Petal Dance) draws its target among the dancer's adjacent
        // foes first (`getRandomTarget`, before BeforeMove, R-M8-78); its line names the pick.
        // The candidates are those still standing as it dances: the action's move (or an
        // earlier dance) may have knocked one out, leaving one alone and nothing to draw
        // (R-M11-58).
        let fallen: Vec<PokemonId> = expected
            .iter()
            .filter(|(_, hp)| *hp == 0)
            .map(|(id, _)| *id)
            .collect();
        if let Some(def) = drawn_def.as_ref()
            && let Some(mut candidates) = pokemon_battle_engine::engine::random_retarget_candidates(
                &before.state,
                &compiled.rules,
                dancer,
                def,
                declared,
            )
            && {
                candidates.retain(|candidate| !fallen.contains(candidate));
                candidates.len() > 1
            }
        {
            let picked = aimed
                .and_then(|id| candidates.iter().position(|c| *c == id))
                .unwrap_or(0);
            template.push(Some(RandomOverride::range(
                RandomRequestKind::RandomTarget,
                picked as u16,
            )));
        }
        // A dancer the move it dances confused (Teeter Dance) meets that confusion at its
        // BeforeMove: the dance is planned on a state where it has it, as long as the action
        // gave it (R-M8-126).
        let confused_by_the_move;
        let dance_state = match duration_hints
            .iter()
            .find(|(victim, kind, _)| *victim == dancer && *kind == DurationKind::Confusion)
        {
            Some((_, _, time))
                if before
                    .state
                    .pokemon(dancer)
                    .is_some_and(|p| p.volatiles.confusion_time().is_none()) =>
            {
                let mut state = before.state.clone();
                if let Some(pokemon) = state.pokemon_mut(dancer) {
                    pokemon.volatiles.set_confusion(actor, *time);
                }
                confused_by_the_move = state;
                &confused_by_the_move
            }
            _ => &before.state,
        };
        template.extend(tape_template(
            dance_state,
            &compiled.rules,
            &compiled.dex,
            dancer,
            dance_def.as_ref(),
            &dance_fates,
            &[],
            dance,
            &dance_hints,
            &dance_substitutes,
        ));
        expected.extend(dance.damages.iter().filter_map(|(who, hp)| {
            let id = who_to_id(&before.state, who).or_else(|| label_to_id(compiled, who))?;
            Some((id, *hp))
        }));
        dance_hits.extend(
            dance
                .hit_targets
                .iter()
                .zip(&dance.substitute_hits)
                .filter_map(|(who, on_substitute)| {
                    Some((who_to_id(&before.state, who.as_ref()?)?, *on_substitute))
                }),
        );
    }
    (expected, dance_hits)
}

/// The Pokémon the action dragged in: each one's draw from the bench, and the party order
/// the drag swaps.
pub(super) fn plan_drags(
    compiled: &mut Compiled,
    before: &BattleSnapshot,
    decision: &ActionOracle,
    dances: &[ActionOracle],
    template: &mut Vec<Option<RandomOverride>>,
) {
    // Forced entries (Roar / Dragon Tail / Red Card): the engine picks from the healthy
    // bench in team order with a RandomTarget decision (none when the bench has one
    // Pokémon); the oracle's `drag` event names who came in. The drag also swaps the
    // Showdown party order like any switch. A Red Card drags as the action ends, after the
    // dances it set off: the log shows the `drag` after them, so it is read off the last
    // dance — the action's all the same, after the dances' draws (R-M9-53).
    let drags: Vec<&Who> = decision
        .dragged_in
        .iter()
        .chain(dances.iter().flat_map(|dance| dance.dragged_in.iter()))
        .collect();
    for entrant_who in drags {
        let Some(entrant) = label_to_id(compiled, entrant_who) else {
            continue;
        };
        let side = if entrant_who.side == 0 {
            SideId::P1
        } else {
            SideId::P2
        };
        let bench = before.state.healthy_bench(side);
        if bench.len() > 1
            && let Some(index) = bench.iter().position(|id| *id == entrant)
        {
            template.push(Some(RandomOverride::range(
                RandomRequestKind::RandomTarget,
                index as u16,
            )));
        }
        let slot = entrant_who.slot.unwrap_or(0);
        let outgoing = before.state.side(side).active.get(slot).copied().flatten();
        let party = &mut compiled.party[side.index()];
        if let (Some(from), Some(to)) = (
            outgoing.and_then(|o| party.iter().position(|p| *p == o)),
            party.iter().position(|p| *p == entrant),
        ) {
            party.swap(from, to);
        }
    }
}

/// The plan's tail: the berries eaten after the drag, the re-sort's ties first, Neutralizing
/// Gas's ties and the instructed use's priority chances last.
#[allow(clippy::too_many_arguments)]
pub(super) fn finish_template(
    compiled: &Compiled,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
    decision_index: &usize,
    before: &BattleSnapshot,
    decision: &ActionOracle,
    dances: &[ActionOracle],
    duration_hints: &[(PokemonId, DurationKind, u16)],
    resort_ties: &[RandomOverride],
    template: &mut Vec<Option<RandomOverride>>,
) {
    // The berries eaten at the `Update` after the drag (R-M11-60).
    template.extend(berry_draws_after_drag(
        &before.state,
        &compiled.rules,
        decision,
        duration_hints,
    ));
    for dance in dances {
        template.extend(berry_draws_after_drag(
            &before.state,
            &compiled.rules,
            dance,
            duration_hints,
        ));
    }
    // The re-sort's tie decisions come before anything the action itself draws; the ties of
    // Neutralizing Gas clearing (Gastro Acid on its holder, or the holder fainting) after.
    template.splice(0..0, resort_ties.iter().copied().map(Some));
    template.extend(
        neutralizing_gas_tape(compiled, before, oracle_frame)
            .into_iter()
            .map(Some),
    );
    // Instruct's target's use, built as this action ends (`resolveAction`): its priority
    // chances roll then, the last of this action's decisions (R-M9-32).
    if let Some(next) = decisions
        .get(*decision_index)
        .filter(|next| next.instructed)
    {
        template.extend(instructed_chance_tape(compiled, &before.state, next));
    }
}

/// The targets the action's hits struck (a Substitute's or not), the Substitutes whose roll
/// a later action of the boundary settles, and the holds on 1 HP the log shows.
pub(super) fn struck_targets(
    compiled: &Compiled,
    decisions: &[ActionOracle],
    decision_index: &usize,
    before: &BattleSnapshot,
    decision: &ActionOracle,
    dance_hits: Vec<(PokemonId, bool)>,
) -> (Vec<(PokemonId, bool)>, Vec<PokemonId>, ShownHolds) {
    let hits: Vec<(PokemonId, bool)> = decision
        .hit_targets
        .iter()
        .zip(&decision.substitute_hits)
        .filter_map(|(who, on_substitute)| {
            Some((who_to_id(&before.state, who.as_ref()?)?, *on_substitute))
        })
        .chain(dance_hits)
        .collect();
    // A Substitute this action strikes and leaves standing, and a later action strikes
    // again: the boundary frame only shows it after both, so this action's roll on it stays
    // open. One a later hit of this action breaks (Rock Blast's second, the holder making a
    // new doll later) is not: it does not stand after the action (R-M8-183).
    let broken_here = |holder: &Who| {
        decision
            .substitute_struck
            .iter()
            .any(|(who, broken)| who == holder && *broken)
    };
    let deferred: Vec<PokemonId> = decision
        .substitute_struck
        .iter()
        .filter(|(holder, broken)| {
            !broken
                && !broken_here(holder)
                && decisions[*decision_index..]
                    .iter()
                    .any(|later| later.substitute_struck.iter().any(|(who, _)| who == holder))
        })
        .filter_map(|(holder, _)| who_to_id(&before.state, holder))
        .collect();
    let ids = |whos: Vec<&Who>| -> Vec<PokemonId> {
        whos.into_iter()
            .filter_map(|who| who_to_id(&before.state, who))
            .collect()
    };
    let holds = ShownHolds {
        sashes: ids(decision.focus_sash_held.iter().collect()),
        bands: ids(decision
            .focus_band_held
            .iter()
            .map(|(holder, _)| holder)
            .collect()),
        sturdy: ids(decision.sturdy_held.iter().collect()),
        endures: ids(decision.endure_held.iter().collect()),
        // Gen 4's sash (`holds_for_the_move`) is used after the move, which a Knock Off took
        // it from; Gen 5+'s is used as it holds, so one knocked off did not.
        unseen_sashes: if pokemon_battle_engine::engine::item_behavior(
            &compiled.rules,
            pokemon_battle_engine::ids::ItemId::FOCUS_SASH,
        )
        .holds_for_the_move
        .is_some()
        {
            ids(decision.focus_sash_knocked_off.iter().collect())
        } else {
            Vec::new()
        },
    }
    .settled();
    (hits, deferred, holds)
}
