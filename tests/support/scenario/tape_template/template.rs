//! `tape_template`: the plan of an action's random calls, stage by stage, and what the stages
//! after the call share (`Planning`).

use pokemon_battle_engine::dex::{ResolvedDex, ResolvedMove};
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::rules::{HitStepOrder, ResolvedRules};
use pokemon_battle_engine::state::{BattleState, PokemonState, RandomOverride, RandomRequestKind};

use crate::support::scenario::model::{ActionOracle, called_draws};
use crate::support::scenario::plan::{
    DurationKind, Reflection, TargetFate, accuracy_in_move, move_under_way, who_to_id,
};
use crate::support::scenario::tape_template::after_move::plan_after_move;
use crate::support::scenario::tape_template::before_move::{
    before_move_ends, plan_bide_release, plan_called_target, plan_snatch, stopped_at_try_move,
};
use crate::support::scenario::tape_template::move_steps::plan_move;

#[allow(clippy::too_many_arguments)]
pub(in crate::support::scenario) fn tape_template(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    move_def: Option<&ResolvedMove>,
    fates: &[(Option<PokemonId>, TargetFate)],
    reflections: &[Reflection],
    oracle: &ActionOracle,
    duration_hints: &[(PokemonId, DurationKind, u16)],
    substitutes: &[(PokemonId, Option<u16>)],
) -> Vec<Option<RandomOverride>> {
    // The duration recovered for a victim; a target the replay cannot name takes the first.
    // One nothing shows (the victim was dragged out, cured or knocked out before the frame) is
    // still rolled: any legal value fits what was observed, so it takes the shortest.
    let duration_for = |target: Option<PokemonId>, class: DurationKind| {
        duration_hints
            .iter()
            .find(|(victim, c, _)| *c == class && target.is_none_or(|t| t == *victim))
            .map(|(_, _, hint)| *hint)
            .or(match class {
                DurationKind::Confusion => {
                    Some(u16::from(rules.status().lifecycle.confusion_time_min))
                }
                DurationKind::Sleep => Some(u16::from(rules.status().lifecycle.sleep_time_min)),
                DurationKind::Bind => Some(u16::from(rules.conditions().bind_turns_min)),
                DurationKind::BindingLock => Some(2),
                DurationKind::Bide => Some(u16::from(rules.conditions().retaliation.bide.turns.0)),
                DurationKind::Rampage => Some(2),
                DurationKind::Uproar => Some(u16::from(rules.conditions().uproar.turns.0)),
                DurationKind::Timed => None,
            })
    };
    // Gen 3+ Thrash's lock ending with its move: the fatigue's confusion duration.
    let fatigue_time = || {
        (oracle.fatigue && !rules.conditions().rampage.counter.counts_uses())
            .then(|| duration_for(Some(actor), DurationKind::Confusion))
            .flatten()
    };
    // A Z status move's effect comes before its hit steps (Showdown `runZPower` in
    // `useMoveInner`): Z-Attract's `clearnegativeboost` puts the user's lowered stages back to
    // 0, and the accuracy the move then checks reads them (R-M11-81).
    let z_cleared;
    let state = if oracle.z_status
        && move_def.is_some_and(|m| {
            m.z_status == Some(pokemon_battle_engine::dex::ZStatusEffect::ClearNegativeBoost)
        }) {
        let mut cleared = state.clone();
        if let Some(user) = cleared.pokemon_mut(actor) {
            for stat in pokemon_battle_engine::engine::STAGED_STATS {
                if user.stages.get(stat) < 0 {
                    user.stages.set(stat, 0);
                }
            }
        }
        z_cleared = cleared;
        &z_cleared
    } else {
        state
    };
    // A move the user's own move called checks its accuracy after the caller's: a caller that
    // runs the `Accuracy` event itself (Gen 5+ Mirror Move, Me First: not a status move on its
    // user) spent the user's Micle Berry there (`-enditem|user|Micle Berry` before the called
    // move's line), so the called move's chance has no boost (R-M11-202).
    let micle_spent;
    let state = if let Some(caller) = oracle
        .called
        .first()
        .filter(|called| called.user == oracle.user)
        .and(oracle.move_name.as_deref())
        .and_then(|name| dex.moves().iter().find(|m| m.name == name))
    {
        let mut spent = state.clone();
        if pokemon_battle_engine::engine::spend_accuracy_check(
            &mut spent, rules, actor, actor, caller,
        )
        .micle_berry
        {
            micle_spent = spent;
            &micle_spent
        } else {
            state
        }
    } else {
        state
    };
    let mut tape = Vec::new();
    let Some(pokemon) = state.pokemon(actor) else {
        return tape;
    };
    let cant = oracle.cant.as_deref();
    // The state the move's own checks see (`move_under_way`), with the status the actor shook
    // off as its action began gone (a Gen 2-3 Beat Up counts it a member again, R-M8-134).
    let in_move_state = move_def.map(|m| {
        let mut in_move = move_under_way(state, rules, actor, m);
        if (oracle.cured.is_some() || oracle.defrosted)
            && let Some(user) = in_move.pokemon_mut(actor)
        {
            user.status = None;
        }
        in_move
    });
    let in_move = in_move_state.as_ref().unwrap_or(state);
    // The eaters whose berry draw a hit already planned.
    let mut berry_confusions_planned: Vec<Option<PokemonId>> = Vec::new();

    // Gen 3-4 Pursuit striking a Pokémon as it switches out runs without BeforeMove (§15.11):
    // Showdown's gen3 / gen4 Pursuit condition calls `useMove`, not `runMove`. Read from the
    // generation, not the engine's rule table, so that the replay checks the rule.
    let skips_before_move = oracle.intercepted
        && matches!(
            rules.generation(),
            pokemon_battle_engine::spec::Generation::Gen3
                | pokemon_battle_engine::spec::Generation::Gen4
        );
    if !skips_before_move
        && before_move_ends(
            &mut tape,
            state,
            rules,
            dex,
            actor,
            move_def,
            oracle,
            pokemon,
            cant,
            &duration_for,
        )
    {
        return tape;
    }
    // The moves this action called, one after another (Metronome, or Copycat copying a
    // Metronome, §42.1): each caller's draw among its candidates, in the callers' order, whose
    // place the log's called move names.
    tape.extend(called_draws(state, rules, dex, actor, oracle));
    // The called move's target: a caller that names none (Metronome, Assist, Copycat …:
    // Showdown `useMove` without a target, `getRandomTarget`) has it drawn among the adjacent
    // foes, after the draw that picked the move; the `move` line names the one it went to. A
    // caller that names one (a reflection, Me First, Gen 5+ Mirror Move) draws nothing
    // (`engine::called_move_aims_at_random`): an entry planned for it anyway was taken by the
    // next RandomTarget the action drew — a Roar it called dragging in another Pokémon
    // (R-M8-144). The entry stays optional (DESIGN.md R-M8-55). The draw is the last move the
    // action's own user was called to use: a reflection after it (another user's, §42.8) aims
    // where it was told, and its line names another target (R-M8-67). A snatched move is the
    // snatcher's, and Snatch names no target either: the snatcher draws it among its own
    // adjacent foes (Gen 3-4 Psych Up, R-M9-33). The draw is for the move as called, before
    // `ModifyMove` (the dex's: a Metronome's Expanding Force aims at one foe as it is drawn,
    // all of them only once Psychic Terrain spreads it, R-M10-56).
    plan_called_target(&mut tape, state, rules, dex, move_def, oracle);
    // A move with no PP left as its turn came (§15.15) stops right after BeforeMove; one an
    // ability or Powder stops at TryMove (Damp: a called Explosion too) after its call.
    if stopped_at_try_move(&mut tape, state, rules, oracle, cant) {
        return tape;
    }
    // Snatch (`onAnyPrepareHit`): the holders sharing a handler speed draw a SpeedTie each, in
    // party order (`snatch_steals`); the one whose steal took the move — the first called move's
    // other user — draws the larger (DESIGN.md R-M8-93).
    plan_snatch(&mut tape, state, rules, actor, move_def, oracle);
    // A reflection (the last called move another Pokémon used, §42.8): where the generation
    // rolls accuracy before TryHit (Gen 3-4, `HitStepOrder`), the move it sends back rolled its
    // accuracy at the reflector first, and hit (R-M8-69).
    // A spread move some of whose targets reflected it (`reflections`): the user's check at each
    // reflector comes in its turn among the targets, right before the reflection's (the status
    // moves' accuracy loop, R-M8-173, R-M8-176).
    let accuracy_before_try_hit = matches!(
        rules.hits().step_order,
        HitStepOrder::AccuracyFirst | HitStepOrder::AccuracyBeforeTryHit
    );
    let check_at = |reflector: PokemonId| -> Option<Option<RandomOverride>> {
        let def = move_def?;
        (accuracy_before_try_hit && accuracy_in_move(state, rules, actor, reflector, def) < 10_000)
            .then_some(Some(RandomOverride::bool(
                RandomRequestKind::Accuracy,
                true,
            )))
    };
    if reflections.is_empty()
        && let Some(reflection) = oracle
            .called
            .last()
            .filter(|called| called.user != oracle.user)
        && let Some(reflector) = who_to_id(state, &reflection.user)
        && let Some(check) = check_at(reflector)
    {
        tape.push(check);
    }
    // Each reflection strikes with the move as its reflector's (`modified_move`, as below).
    let reflected_moves: Vec<Option<ResolvedMove>> = reflections
        .iter()
        .map(|reflection| {
            move_def.and_then(|def| dex.move_by_id(def.id)).map(|own| {
                pokemon_battle_engine::engine::modified_move(
                    state,
                    rules,
                    reflection.reflector,
                    own,
                    false,
                )
                .0
            })
        })
        .collect();
    let user = actor;
    let own_move_def = move_def;
    // A move another Pokémon took over (a reflection, a snatch: the last called move has another
    // user) is that Pokémon's: its accuracy and the rest read its user's stages (R-M8-81), and
    // the move is the new user's (Showdown `getActiveMove(move.id)` that its own `ModifyMove`
    // shapes: a Turboblaze reflector's move ignores the target's Wonder Skin, R-M8-92).
    let taker = oracle
        .called
        .last()
        .filter(|called| called.user != oracle.user)
        .and_then(|called| who_to_id(state, &called.user));
    let taken_over = taker.zip(move_def).and_then(|(taker, def)| {
        dex.move_by_id(def.id).map(|own| {
            pokemon_battle_engine::engine::modified_move(state, rules, taker, own, false).0
        })
    });
    let move_def = taken_over.as_ref().or(move_def);
    let actor = taker.unwrap_or(actor);
    // 5. The move itself. A charging turn (Showdown `-prepare`) asks nothing more, nor does a
    //    damaging move that failed before hitting (`-fail|user`).
    // Bide's later turns (§15.10): storing asks nothing; the release draws its random target
    // when the Pokémon that damaged the holder last is gone (Gen 1: always), then — in Gen 2-3,
    // through the hit steps — its accuracy.
    let plan = Planning {
        state,
        rules,
        dex,
        actor,
        user,
        taker,
        own_move_def,
        move_def,
        fates,
        reflections,
        oracle,
        substitutes,
        pokemon,
        in_move,
        reflected_moves: &reflected_moves,
        duration_for: &duration_for,
        fatigue_time: &fatigue_time,
        check_at: &check_at,
    };
    if let Some(bide) = pokemon.volatiles.bide().copied() {
        plan_bide_release(&plan, bide, &mut tape);
        return tape;
    }
    if let Some(move_def) = move_def
        && plan_move(&plan, move_def, &mut tape, &mut berry_confusions_planned)
    {
        return tape;
    }
    plan_after_move(&plan, &mut tape, &mut berry_confusions_planned);
    tape
}

/// `plan_move`'s `accuracy_before_block`: the accuracy decision drawn against a target that did
/// not take the move (by the Pokémon checking it with its move), if one was.
pub(super) type AccuracyBeforeBlock<'a> =
    dyn Fn(PokemonId, &ResolvedMove, Option<PokemonId>) -> Option<bool> + 'a;

/// What `tape_template`'s stages after the call read: the action (its move and actor the
/// taker's, once another Pokémon took the move over), the state it plans on, and the helpers
/// they share.
pub(super) struct Planning<'a> {
    pub(super) state: &'a BattleState,
    pub(super) rules: &'a ResolvedRules,
    pub(super) dex: &'a ResolvedDex,
    pub(super) actor: PokemonId,
    /// The action's own user (`actor` before a take-over).
    pub(super) user: PokemonId,
    /// The Pokémon that took the move over (a reflection, a snatch), if any.
    pub(super) taker: Option<PokemonId>,
    /// The move as the action's own user had it (before a take-over).
    pub(super) own_move_def: Option<&'a ResolvedMove>,
    pub(super) move_def: Option<&'a ResolvedMove>,
    pub(super) fates: &'a [(Option<PokemonId>, TargetFate)],
    pub(super) reflections: &'a [Reflection],
    pub(super) oracle: &'a ActionOracle,
    pub(super) substitutes: &'a [(PokemonId, Option<u16>)],
    /// The action's own user as the state holds it.
    pub(super) pokemon: &'a PokemonState,
    pub(super) in_move: &'a BattleState,
    pub(super) reflected_moves: &'a [Option<ResolvedMove>],
    pub(super) duration_for: &'a dyn Fn(Option<PokemonId>, DurationKind) -> Option<u16>,
    pub(super) fatigue_time: &'a dyn Fn() -> Option<u16>,
    pub(super) check_at: &'a dyn Fn(PokemonId) -> Option<Option<RandomOverride>>,
}
