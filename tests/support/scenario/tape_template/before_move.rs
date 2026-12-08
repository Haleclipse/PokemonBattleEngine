//! The stages before the move: BeforeMove's checks, the called move's target, a stop at TryMove,
//! Snatch's ties, Bide's release, and the Focus Band roll of the user's own damage.

use pokemon_battle_engine::dex::{ResolvedDex, ResolvedMove};
use pokemon_battle_engine::engine::two_turn;
use pokemon_battle_engine::ids::{MoveId, PokemonId};
use pokemon_battle_engine::rules::ResolvedRules;
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::{
    BattleState, BideState, NonVolatileStatus, PokemonState, RandomOverride, RandomRequestKind,
    VolatileConditionKind,
};

use crate::support::scenario::berry_decision;
use crate::support::scenario::model::{ActionOracle, TRY_MOVE_STOPPERS};
use crate::support::scenario::plan::{
    DurationKind, Stage, StagedTape, accuracy_in_move, called_at_random, drawn_target, who_to_id,
};
use crate::support::scenario::tape_template::reactions::{ChanceReactionHit, chance_reactions};
use crate::support::scenario::tape_template::template::Planning;

/// BeforeMove's checks in their order (`runBeforeMove`): the recharge turn, the major status,
/// a `cant`, confusion, infatuation, full paralysis, a Choice lock. `true` where the action
/// stops there.
#[allow(clippy::too_many_arguments)]
pub(super) fn before_move_ends(
    tape: &mut Vec<Option<RandomOverride>>,
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    actor: PokemonId,
    move_def: Option<&ResolvedMove>,
    oracle: &ActionOracle,
    pokemon: &PokemonState,
    cant: Option<&str>,
    duration_for: &dyn Fn(Option<PokemonId>, DurationKind) -> Option<u16>,
) -> bool {
    // 0. The recharge turn comes before any status check (`mustrecharge` `onBeforeMovePriority`
    //    11 over `frz`'s 10; Gen 1's freeze never thaws on its own): it asks nothing. Gen 3-4
    //    on the cartridge check it after sleep and freeze (issues.md I66): step 2.
    if cant == Some("recharge")
        && rules.conditions().recharge_check
            != pokemon_battle_engine::rules::RechargeCheck::AfterSleepAndFreeze
    {
        return true;
    }
    // 1. Major status. Sleep asks nothing; freeze asks Thaw. Waking with no move and no other
    //    reason (Gen 1) spends the turn; a Pokémon that wakes then meets its confusion check.
    if let Some(status) = pokemon.status {
        match status.kind {
            NonVolatileStatus::Sleep => {
                if cant == Some("slp")
                    || (oracle.cured.as_deref() == Some("slp")
                        && oracle.move_name.is_none()
                        && cant.is_none())
                {
                    return true;
                }
            }
            NonVolatileStatus::Freeze => {
                let thawed = oracle.cured.as_deref() == Some("frz") && !oracle.defrosted;
                // The freeze checks the move chosen: a caller's, not the move it calls
                // (Metronome's Scald thaws nothing, R-M11-150).
                let move_def = if oracle.called.is_empty() {
                    move_def
                } else {
                    oracle
                        .move_name
                        .as_deref()
                        .and_then(|name| dex.moves().iter().find(|m| m.name == name))
                        .or(move_def)
                };
                // The engine says whether a thaw is rolled here (Gen 2: in the residual; a
                // `defrost` move from Gen 5: no roll).
                let rolls = match move_def {
                    Some(m) => {
                        pokemon_battle_engine::engine::freeze_thaw_rolls(state, rules, actor, m)
                    }
                    None => {
                        rules.status().lifecycle.thaw_timing
                            == pokemon_battle_engine::rules::ThawTiming::BeforeMove
                    }
                };
                if rolls {
                    tape.push(Some(RandomOverride::bool(RandomRequestKind::Thaw, thawed)));
                }
                let defrost_moves = move_def.is_some_and(|m| {
                    pokemon_battle_engine::engine::defrost_move_for(state, rules, actor, m)
                }) && rules.status().lifecycle.defrost_user
                    != pokemon_battle_engine::rules::DefrostUser::Never;
                if !thawed && !defrost_moves {
                    return true;
                }
            }
            _ => {}
        }
    }
    // 2. Flinch asks nothing; neither do the recharge turn, Disable, Taunt or a Choice lock
    //    (`cant … recharge`, `cant … Disable`, `cant … move: Taunt`). A move with no PP left
    //    (`cant … nopp`) passed them all first.
    // An ability that stops the move at TryMove (Damp) comes after BeforeMove and after a
    // call (R-M8-70), and so does Powder blowing up a Fire move (a Metronome's Heat Wave,
    // R-M8-108): below.
    if cant.is_some_and(|reason| {
        !matches!(
            reason,
            "par" | "confusion" | "slp" | "frz" | "Attract" | "nopp" | "move: Powder"
        ) && !TRY_MOVE_STOPPERS.contains(&reason)
    }) {
        return true;
    }
    // 3. Confusion: after the tick, a remaining counter rolls for a self-hit.
    if pokemon
        .volatiles
        .confusion_time()
        .is_some_and(|time| time > 1)
    {
        let self_hit = cant == Some("confusion");
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::ConfusionSelfHit,
            self_hit,
        )));
        if self_hit {
            if rules.status().lifecycle.confusion_self_hit_varies {
                tape.push(None);
            }
            // Gen 1-2's self-hit is a `directDamage` no Focus Band sees (read from the
            // generation, so that the replay checks `confusion_self_hit_direct`).
            if let Some(decision) = self_focus_band(state, rules, actor, oracle)
                && rules.generation() >= Generation::Gen3
            {
                tape.push(Some(decision));
            }
            // A berry the self-hit's `Update` fed it: Starf Berry's stat (DESIGN.md R281) —
            // or another Pokémon, when the self-hit knocked out the Unnerve holder that held
            // its confusion berry back (R-M11-220).
            for (who, _, draw) in &oracle.berry_draws {
                let Some(eater) = who_to_id(state, who) else {
                    continue;
                };
                if let Some(decision) =
                    berry_decision(*draw, || duration_for(Some(eater), DurationKind::Confusion))
                {
                    tape.push(Some(decision));
                }
            }
            return true;
        }
    }
    // 3a. Attract: an infatuated Pokémon draws before paralysis (Gen 2: after it); `cant …
    //     Attract` is the one that took.
    let infatuated = pokemon.volatiles.contains(VolatileConditionKind::Attract);
    let late_attract = rules.conditions().attract_after_paralysis;
    let love = cant == Some("Attract");
    if infatuated && !late_attract {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::Infatuation,
            love,
        )));
        if love {
            return true;
        }
    }
    // 4. Full paralysis.
    if pokemon_battle_engine::engine::rolls_full_paralysis(state, rules, pokemon) {
        let fully = cant == Some("par");
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::FullParalysis,
            fully,
        )));
        if fully {
            return true;
        }
    }
    if infatuated && late_attract {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::Infatuation,
            love,
        )));
        if love {
            return true;
        }
    }
    // 5. A Choice item's lock (Gen 7+) or Gorilla Tactics' refuses any other move (`move
    //    …|[still]`, `-fail`): nothing more is drawn — a lock Magic Room held back, in force
    //    again once the room ended (R-M11-190).
    if oracle.failed
        && oracle.called.is_empty()
        && let Some(def) = move_def
        && pokemon_battle_engine::engine::choice_lock_refuses(state, rules, actor, def.id)
    {
        return true;
    }
    false
}

/// The called move's target, drawn among the adjacent foes when its caller names none.
pub(super) fn plan_called_target(
    tape: &mut Vec<Option<RandomOverride>>,
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    move_def: Option<&ResolvedMove>,
    oracle: &ActionOracle,
) {
    if let Some(called) = oracle.called.iter().rev().find(|called| {
        called.user == oracle.user || called.from.as_deref() == Some("[from] Snatch")
    }) && called_at_random(rules, dex, called.from.as_deref())
        && let Some(def) = move_def
        && let Some(user) = who_to_id(state, &called.user)
        && let Some(candidates) = pokemon_battle_engine::engine::random_retarget_candidates(
            state,
            rules,
            user,
            dex.move_by_id(def.id).unwrap_or(def),
            None,
        )
        && candidates.len() > 1
    {
        let picked = drawn_target(
            state,
            &candidates,
            called.target.as_ref(),
            called.redirected_by.as_ref(),
        )
        .unwrap_or(0);
        tape.push(Some(
            RandomOverride::range(RandomRequestKind::RandomTarget, picked as u16).optional(),
        ));
    }
}

/// A move with no PP left, or stopped at TryMove (Damp, Powder): `true`, and Damp's ties.
pub(super) fn stopped_at_try_move(
    tape: &mut Vec<Option<RandomOverride>>,
    state: &BattleState,
    rules: &ResolvedRules,
    oracle: &ActionOracle,
    cant: Option<&str>,
) -> bool {
    if cant.is_some_and(|reason| {
        reason == "nopp" || reason == "move: Powder" || TRY_MOVE_STOPPERS.contains(&reason)
    }) {
        // Damp's holders sharing a handler speed draw a SpeedTie each, in the field's order
        // (`damp_stopper`); the one the `cant` line names draws the larger (R-M11-173).
        if cant == Some("ability: Damp")
            && let Some(named) = oracle
                .cant_holder
                .as_ref()
                .and_then(|who| who_to_id(state, who))
        {
            let holders = pokemon_battle_engine::engine::damp_holders(state, rules);
            for &(id, speed) in &holders {
                if holders.iter().filter(|(_, other)| *other == speed).count() > 1 {
                    let rank = if id == named { 2 } else { 1 };
                    tape.push(Some(
                        RandomOverride::raw(RandomRequestKind::SpeedTie, rank).optional(),
                    ));
                }
            }
        }
        return true;
    }
    false
}

/// Snatch's holders sharing a handler speed: a SpeedTie each.
pub(super) fn plan_snatch(
    tape: &mut Vec<Option<RandomOverride>>,
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    move_def: Option<&ResolvedMove>,
    oracle: &ActionOracle,
) {
    if let Some(def) = move_def
        && def.flags.snatch
        && let Some(snatcher) = oracle
            .called
            .iter()
            .find(|called| called.user != oracle.user)
            .and_then(|called| who_to_id(state, &called.user))
    {
        let holders: Vec<(PokemonId, u32)> = state
            .all_pokemon()
            .iter()
            .filter(|pokemon| {
                pokemon.id() != actor
                    && !pokemon.is_fainted()
                    && state
                        .active_position(pokemon.id(), rules.topology())
                        .is_some()
                    && pokemon
                        .volatiles
                        .contains(pokemon_battle_engine::state::VolatileConditionKind::Snatch)
            })
            .map(|pokemon| (pokemon.id(), state.handler_speed(pokemon.id())))
            .collect();
        if holders.iter().any(|(id, _)| *id == snatcher) {
            for &(id, speed) in &holders {
                if holders.iter().filter(|(_, other)| *other == speed).count() > 1 {
                    let rank = if id == snatcher { 2 } else { 1 };
                    tape.push(Some(
                        RandomOverride::raw(RandomRequestKind::SpeedTie, rank).optional(),
                    ));
                }
            }
        }
    }
}

/// Bide's later turns (§15.10): storing asks nothing; the release draws its random target, its
/// accuracy (Gen 2-3) and the struck Pokémon's reactions.
pub(super) fn plan_bide_release(
    plan: &Planning,
    bide: BideState,
    tape: &mut Vec<Option<RandomOverride>>,
) {
    let Planning {
        state,
        rules,
        dex,
        actor,
        oracle,
        in_move,
        duration_for,
        ..
    } = *plan;
    let bide_rules = rules.conditions().retaliation.bide;
    let releases = if bide_rules.gen1 {
        bide.time <= 1
    } else {
        bide.turns == Some(1)
    };
    let stored = if bide_rules.gen1 {
        bide.damage + u32::from(state.last_damage)
    } else {
        bide.damage
    };
    if !releases || stored == 0 || (!bide_rules.gen1 && bide.source.is_none()) {
        return;
    }
    let Some(mut release) = dex.move_by_id(MoveId::BIDE).cloned() else {
        return;
    };
    release.target = pokemon_battle_engine::rules::TargetPattern::SelectedAdjacent;
    // Whom the release went at: the Pokémon it damaged, missed, or that was immune to it
    // (Wonder Guard on a Gen 3 target the random retarget drew, R-M8-105) — or whose
    // Substitute took it, no HP commit (R-M10-3).
    let struck = oracle
        .damages
        .iter()
        .map(|(who, _)| who)
        .chain(oracle.missed.iter())
        .chain(oracle.immune.iter())
        .chain(oracle.hit_targets.iter().flatten())
        .find_map(|who| who_to_id(state, who));
    let source = bide.source.filter(|source| {
        !bide_rules.gen1
            && state.active_position(*source, rules.topology()).is_some()
            && state.pokemon(*source).is_some_and(|p| !p.is_fainted())
    });
    let target = match source {
        Some(source) => Some(source),
        None => {
            let candidates = pokemon_battle_engine::engine::random_retarget_candidates(
                state, rules, actor, &release, None,
            )
            .unwrap_or_default();
            if candidates.len() > 1 {
                let index = struck
                    .and_then(|target| candidates.iter().position(|c| *c == target))
                    .unwrap_or(0);
                tape.push(Some(RandomOverride::range(
                    RandomRequestKind::RandomTarget,
                    index as u16,
                )));
            }
            struck.or_else(|| candidates.first().copied())
        }
    };
    // (A type immunity stops the release before its accuracy check, and so does a target
    // out of reach — underwater, underground: the invulnerability step, R-M10-49; Gen 2
    // reports a miss with no target.)
    if bide_rules.release_hit_steps
        && oracle.immune.is_empty()
        && let Some(target) = target
        && two_turn::dodged_by(state, rules, actor, target, &release).is_none()
        && accuracy_in_move(state, rules, actor, target, &release) < 10_000
    {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::Accuracy,
            oracle.hit,
        )));
    }
    // The release is a contact hit of fixed damage (no critical hit, no roll): the struck
    // Pokémon's reactions to it roll as after any hit — Static and its kind, then Effect
    // Spore, Cute Charm … (R190). Not off a Substitute.
    if oracle.hit
        && oracle.immune.is_empty()
        && let Some(target) = target
        && state
            .pokemon(target)
            .is_some_and(|p| !p.volatiles.contains(VolatileConditionKind::Substitute))
    {
        let mut staged = StagedTape::new(false);
        // Focus Band against the release, as against any hit (R196, I38): Gen 3-4 roll it
        // on the hit; elsewhere only a release that would knock the holder out does.
        if pokemon_battle_engine::engine::held_item_id(state, rules, target)
            == Some(pokemon_battle_engine::ids::ItemId::FOCUS_BAND)
        {
            let held = oracle
                .focus_band_held
                .iter()
                .any(|(who, hits)| *hits == 0 && who_to_id(state, who) == Some(target));
            let decision = RandomOverride::bool(RandomRequestKind::FocusBand, held);
            if matches!(rules.generation(), Generation::Gen3 | Generation::Gen4) {
                staged.push(Stage::Land, decision);
            } else if held || oracle.hit_hp.first() == Some(&Some(0)) {
                staged.push(Stage::Land, decision.optional());
            }
        }
        if release.flags.contact
            && state.pokemon(target).is_some_and(|p| {
                pokemon_battle_engine::engine::ability_handlers(state, rules, p)
                    .contact_status
                    .is_some()
            })
        {
            let took = oracle.contact_status.is_some()
                && oracle
                    .contact_status_of
                    .as_ref()
                    .is_none_or(|who| who_to_id(state, who) == Some(target));
            staged.push(
                Stage::Reaction,
                RandomOverride::bool(RandomRequestKind::ContactReaction, took),
            );
        }
        chance_reactions(
            &mut staged,
            ChanceReactionHit {
                state: in_move,
                rules,
                actor,
                target,
                move_def: &release,
                oracle,
                behind_substitute: false,
                dealt: oracle.hit_hp.first().copied().flatten().map_or(1, |after| {
                    state
                        .pokemon(target)
                        .map_or(after, |p| p.hp)
                        .saturating_sub(after)
                }),
                reported_after: &|_| true,
                sleep_duration: duration_for(Some(actor), DurationKind::Sleep),
                user_keeps_ability: true,
            },
            &mut false,
        );
        // A berry the hit's `Update` fed the struck Pokémon (or the holder, hurt by its
        // reaction): Starf Berry's stat, a confusion berry's duration.
        for (who, _, draw) in &oracle.berry_draws {
            let eater = who_to_id(state, who);
            if (eater == Some(target) || eater == Some(actor))
                && let Some(decision) =
                    berry_decision(*draw, || duration_for(eater, DurationKind::Confusion))
            {
                staged.push(Stage::Reaction, decision);
            }
        }
        tape.extend(staged.finish());
    }
}

/// The Focus Band roll of damage the user's own action dealt it (a confusion self-hit, a crash):
/// drawn when it would knock the user out — the band held it, or the user fainted.
pub(in crate::support::scenario) fn self_focus_band(
    state: &BattleState,
    rules: &ResolvedRules,
    actor: PokemonId,
    oracle: &ActionOracle,
) -> Option<RandomOverride> {
    if pokemon_battle_engine::engine::held_item_id(state, rules, actor)
        != Some(pokemon_battle_engine::ids::ItemId::FOCUS_BAND)
    {
        return None;
    }
    let held = oracle
        .focus_band_held
        .iter()
        .any(|(who, _)| *who == oracle.user);
    let fainted = oracle
        .damages
        .iter()
        .any(|(who, hp)| *who == oracle.user && *hp == 0);
    // Optional, as a hit's: a crash's damage follows the move's damage roll, and the rolls the
    // search tries need not knock the user out.
    (held || fainted).then(|| RandomOverride::bool(RandomRequestKind::FocusBand, held).optional())
}
