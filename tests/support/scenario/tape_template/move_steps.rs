//! The move's own steps: what it draws as it starts, a status move's checks, the draws of the moves
//! with their own.

use pokemon_battle_engine::dex::{
    FollowUp, MoveCategory, PrimaryEffect, ResolvedMove, StatusMoveEffect,
};
use pokemon_battle_engine::engine::two_turn;
use pokemon_battle_engine::ids::{MoveId, PokemonId};
use pokemon_battle_engine::rules::HitStepOrder;
use pokemon_battle_engine::state::{
    BattleState, NonVolatileStatus, RandomOverride, RandomRequestKind, VolatileConditionKind,
};

use crate::support::scenario::model::called_outcomes;
use crate::support::scenario::plan::{
    DurationKind, TargetFate, accuracy_in_move, rolls_stall, who_to_id,
};
use crate::support::scenario::tape_template::sequence::plan_hits;
use crate::support::scenario::tape_template::template::{AccuracyBeforeBlock, Planning};
use crate::support::scenario::tapes::{
    acupressure_tape, behind_substitute, conversion_tape, drawn_value,
};

/// The move's own steps: what it draws as it starts, its accuracy, its effect or each target's
/// hits. `true` where the plan ends with it (a charging turn, a failure).
pub(super) fn plan_move(
    plan: &Planning,
    move_def: &ResolvedMove,
    tape: &mut Vec<Option<RandomOverride>>,
    berry_confusions_planned: &mut Vec<Option<PokemonId>>,
) -> bool {
    let Planning {
        state,
        rules,
        actor,
        fates,
        oracle,
        ..
    } = *plan;
    if move_start_ends(plan, move_def, tape) {
        return true;
    }
    // Whether an accuracy decision is drawn against a target: the engine's own chance with
    // the current accuracy / evasion stages (Muddy Water's accuracy drop makes a 100 %
    // move miss-able), not the move's base accuracy — of the Pokémon checking it with its
    // move (a spread move some targets sent back: the user at the others, R-M11-198).
    let rolls_accuracy =
        |actor: PokemonId, move_def: &ResolvedMove, target: Option<PokemonId>| match target {
            Some(id) => accuracy_in_move(state, rules, actor, id, move_def) < 10_000,
            None => {
                !pokemon_battle_engine::engine::sure_hit(state, rules, actor, move_def)
                    && move_def.accuracy.is_some_and(|accuracy| accuracy < 100)
            }
        };
    // A `multiaccuracy` move's checks after the first (`hit`, from 0): on the state the first
    // check left (Micle Berry's boost and a Lock-On on the target used up,
    // `engine::spend_accuracy_check`), with the ability the target's Mummy, Lingering Aroma
    // or Wandering Spirit took from the user on an earlier hit — a Compound Eyes traded away
    // boosts the later checks no more, and a 90 % one rolls again.
    let rolls_later_accuracy = |target: Option<PokemonId>, hit: usize| match target {
        Some(id) => {
            let mut after = state.clone();
            pokemon_battle_engine::engine::spend_accuracy_check(
                &mut after, rules, actor, id, move_def,
            );
            if oracle.ability_taken_after.is_some_and(|taken| hit >= taken) {
                take_ability(&mut after, actor, id, oracle.ability_traded);
            }
            accuracy_in_move(&after, rules, actor, id, move_def) < 10_000
        }
        None => rolls_accuracy(actor, move_def, None),
    };
    // A target that did not take the move (`Immune`: a type immunity, or a TryHit block such
    // as Protect or an absorbing ability) may still have drawn an accuracy decision, by the
    // generation's hit-step order (engine `HitStepOrder`): Gen 4 rolls accuracy before
    // TryHit, Gen 3 even before reporting a type immunity (a hit then meets TryHit, so a
    // TryHit block means the roll hit). Returns the decision's value.
    let accuracy_before_block =
        |actor: PokemonId, move_def: &ResolvedMove, target: Option<PokemonId>| -> Option<bool> {
            let id = target?;
            if pokemon_battle_engine::engine::ohko_blocked(state, rules, actor, id, move_def)
                || !rolls_accuracy(actor, move_def, target)
            {
                return None;
            }
            // Gen 7+'s Dark-type immunity to a Prankster status move is the type check's too.
            let type_immune =
                pokemon_battle_engine::engine::type_immunity(state, rules, id, move_def)
                    .1
                    .is_some()
                    || pokemon_battle_engine::engine::prankster_immune(
                        state,
                        rules,
                        actor,
                        id,
                        move_def.category == MoveCategory::Status,
                    );
            // A type-immune target reports `-immune` whether the roll hit or missed; one that
            // TryHit stopped (Volt Absorb on a Ground type) was hit.
            let stopped_at_try_hit = oracle
                .try_hit_blocked
                .iter()
                .any(|who| who_to_id(state, who) == Some(id));
            // A status move's own status immunity (Poison Gas on a Steel type; Toxic Thread's
            // after its Speed drop) only shows when the status lands, after the accuracy check —
            // unless the gate stopped it first (a Grass type against a powder move from Gen 6).
            let powder_blocked = move_def.flags.powder
                && pokemon_battle_engine::engine::powder_immunity(state, rules, id).is_some();
            if !type_immune
                && !powder_blocked
                && let PrimaryEffect::Status(
                    StatusMoveEffect::SetStatus(status)
                    | StatusMoveEffect::StagesThen(_, FollowUp::Status(status)),
                ) = move_def.primary_effect
                && ((!stopped_at_try_hit
                    && pokemon_battle_engine::engine::status_type_immune(state, rules, id, status))
                    // Or an ability refusing the status as it is set (Limber, Pastel Veil):
                    // its `-immune … [from] ability:` comes once the move landed (R277) —
                    // unless a guard (Protect, Max Guard) stopped the move first (R-M8-109), an
                    // absorbing ability did (a Liquid Voice Sing Storm Drain takes, R-M11-146),
                    // or another TryHit of the target's own (a Soundproof stopping the Sing an
                    // ally's Flower Veil would refuse, R-M11-236).
                    || (!oracle
                        .absorbed
                        .iter()
                        .any(|who| who_to_id(state, who) == Some(id))
                        && !oracle
                        .guarded
                        .iter()
                        .any(|who| who_to_id(state, who) == Some(id))
                        && !(stopped_at_try_hit
                            && pokemon_battle_engine::engine::holders_try_hit(
                                state, rules, actor, id, move_def,
                            )
                            .is_some())
                        && pokemon_battle_engine::engine::ability_refuses_status(
                            state,
                            rules,
                            id,
                            status,
                            pokemon_battle_engine::engine::EffectSource::Move {
                                pokemon: actor,
                                move_id: move_def.id,
                            },
                        )))
            {
                return Some(true);
            }
            // Sky Drop letting a Flying type go: its `onTryHit` refuses it (`-immune`) in
            // `spreadMoveHit`, after the accuracy check, which hit (R-M11-290).
            if move_def.behavior.sky_drop
                && state
                    .pokemon(actor)
                    .and_then(|pokemon| pokemon.volatiles.sky_drop_target())
                    == Some(id)
                && state.pokemon(id).is_some_and(|pokemon| {
                    pokemon_battle_engine::engine::has_type(
                        state,
                        rules,
                        pokemon,
                        pokemon_battle_engine::dex::PokemonType::Flying,
                    )
                })
            {
                return Some(true);
            }
            // Gen 3 reports the move's own immunity (Dream Eater on an awake target) with the
            // type's; Gen 4 checks it right after a hit.
            let move_immune =
                pokemon_battle_engine::engine::move_immune(state, rules, actor, id, move_def);
            match rules.hits().step_order {
                // Gen 3 Rage against a type immunity: its flag is the roll's (§15.19).
                HitStepOrder::AccuracyFirst
                    if type_immune
                        && !stopped_at_try_hit
                        && move_def.behavior.rage
                        && rules.conditions().rage.accuracy_sets =>
                {
                    Some(oracle.raging_after.unwrap_or(false))
                }
                HitStepOrder::AccuracyFirst => {
                    Some(!(type_immune || move_immune) || stopped_at_try_hit)
                }
                HitStepOrder::AccuracyBeforeTryHit if !type_immune => Some(true),
                _ => None,
            }
        };
    let targets: Vec<(Option<PokemonId>, TargetFate)> = if fates.is_empty() {
        vec![(
            None,
            if oracle.hit {
                TargetFate::Hit
            } else {
                TargetFate::Miss
            },
        )]
    } else {
        fates.to_vec()
    };
    // A status move checks accuracy once per Pokémon target (immune targets ask nothing),
    // and sleep, confusion, Taunt and Encore roll their duration on each target they land
    // on, right after its check.
    if move_def.primary_effect != PrimaryEffect::Damage {
        plan_status_move(plan, move_def, &targets, &accuracy_before_block, tape);
    }
    plan_move_draws(plan, move_def, &targets, tape);
    if move_def.primary_effect == PrimaryEffect::Damage {
        plan_hits(
            plan,
            move_def,
            &targets,
            berry_confusions_planned,
            &rolls_later_accuracy,
            &accuracy_before_block,
            tape,
        );
    }
    false
}

/// What the move draws as it starts — Shell Side Arm's tie, a drawn power, Gen 1-2 Thrash's
/// uses — and where the plan ends with the start: a charging turn, a failure, `onTry`, Sky
/// Drop's carrying turn, a foreseen attack's use. `true` where it ends.
fn move_start_ends(
    plan: &Planning,
    move_def: &ResolvedMove,
    tape: &mut Vec<Option<RandomOverride>>,
) -> bool {
    let Planning {
        state,
        rules,
        dex,
        actor,
        fates,
        oracle,
        pokemon,
        in_move,
        duration_for,
        fatigue_time,
        ..
    } = *plan;
    // A power drawn as the move starts (Magnitude), announced before it hits.
    // Shell Side Arm's coin flip on a tie, as its hint names the category — not with
    // nobody to aim at (`[notarget]`: its `onModifyMove` returns without a target, R-M8-155).
    if move_def.behavior.category_by_estimate
        && !oracle.no_target
        && let Some(target) = fates.first().and_then(|(target, _)| *target)
        && pokemon_battle_engine::engine::physical_by_estimate(
            state, rules, actor, target, move_def,
        )
        .is_none()
    {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::CategoryTie,
            oracle.physical_hint == Some(true),
        )));
    }
    if let Some(random) = move_def.behavior.random_power {
        tape.push(Some(RandomOverride::range(
            RandomRequestKind::Sample,
            drawn_value(random, oracle, behind_substitute(state, fates)),
        )));
    }
    // Gen 1-2 Thrash's lock as the move starts (§15.12): its uses drawn on the first, the
    // fatigue's confusion on the last.
    if move_def.behavior.rampage && rules.conditions().rampage.counter.counts_uses() {
        if pokemon.volatiles.rampage().is_none() {
            if let Some(uses) = duration_for(Some(actor), DurationKind::Rampage) {
                tape.push(Some(RandomOverride::range(
                    RandomRequestKind::Duration,
                    uses,
                )));
            }
        } else if oracle.fatigue
            && let Some(time) = duration_for(Some(actor), DurationKind::Confusion)
        {
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::Duration,
                time,
            )));
        }
    }
    if two_turn::will_charge(state, rules, actor, move_def) {
        return true;
    }
    if (oracle.failed && move_def.category != MoveCategory::Status) || oracle.no_target {
        // A lock's turn with nobody to aim at (`[notarget]`) or that failed still ends the
        // lock as the move is over (Gen 5+ `onAfterMove`): its fatigue's confusion.
        if let Some(time) = fatigue_time() {
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::Duration,
                time,
            )));
        }
        return true;
    }
    // A move its `onTry` stops (Dark Void for anyone but Darkrai) draws nothing more — as
    // the user is once its BeforeMove is over: one that woke up there no longer snores; nor
    // does one a Gen 3-4 uproar wakes there (the cartridge's `CANCELLER_ASLEEP`, its
    // `-curestatus` printed with the uproar's start, R-M8-160).
    let uproar_woke = pokemon_battle_engine::engine::uproar_wakes_before_move(state, rules, actor);
    let woke = (oracle.cured.as_deref() == Some("slp") || uproar_woke).then(|| {
        let mut woke = in_move.clone();
        if let Some(pokemon) = woke.pokemon_mut(actor) {
            pokemon.status = None;
        }
        woke
    });
    // The `onTry` runs once the action spent its PP, which marked the chosen move's slot
    // used (`deductPP`): Copycat's Last Resort counts Copycat as used (R-M8-167).
    let mut tried = woke.clone().unwrap_or_else(|| state.clone());
    if let Some(chosen) = oracle
        .move_name
        .as_deref()
        .and_then(|name| dex.move_by_name(name))
        && let Some(user) = tried.pokemon_mut(actor)
    {
        for slot in user.move_slots_mut() {
            if slot.move_id == chosen.id {
                slot.used = true;
            }
        }
    }
    if let Some(try_use) = move_def.behavior.try_use
        && !pokemon_battle_engine::engine::try_use_holds(
            &tried,
            rules,
            actor,
            fates.first().and_then(|(target, _)| *target),
            try_use,
        )
    {
        return true;
    }
    // Sky Drop's carrying turn (§15.23): sure to hit, no damage — nothing to draw.
    if move_def.behavior.sky_drop && !pokemon.volatiles.contains(VolatileConditionKind::SkyDrop) {
        return true;
    }
    // Future Sight, Doom Desire (§15.22): the use only foresees; Gen 2-4 compute the damage
    // then (planned below from the strike's), Gen 5+ at the strike (`residual_tape`).
    if move_def.behavior.future_attack {
        // Gen 4 draws the computed damage's random factor at use: an open roll, settled
        // from the strike's damage (`future_damage_hint`).
        if rules.conditions().future_attack.damage_at_use
            == Some(pokemon_battle_engine::rules::ForeseenRoll::AtUse)
            && !oracle.failed
        {
            tape.push(None);
        }
        return true;
    }
    false
}

/// A status move's checks: its accuracy once per Pokémon target, the reflections' in their
/// turns, its effect's draws.
fn plan_status_move(
    plan: &Planning,
    move_def: &ResolvedMove,
    targets: &[(Option<PokemonId>, TargetFate)],
    accuracy_before_block: &AccuracyBeforeBlock<'_>,
    tape: &mut Vec<Option<RandomOverride>>,
) {
    let Planning {
        state,
        rules,
        actor,
        user,
        own_move_def,
        reflections,
        oracle,
        reflected_moves,
        duration_for,
        check_at,
        ..
    } = *plan;
    let rolled = |rule: pokemon_battle_engine::rules::TimedVolatileRules| {
        matches!(
            rule.duration,
            pokemon_battle_engine::rules::TimedDuration::Rolled { .. }
        )
    };
    let duration_roll = match &move_def.primary_effect {
        PrimaryEffect::Status(StatusMoveEffect::SetStatus(NonVolatileStatus::Sleep)) => {
            Some(("status:slp", DurationKind::Sleep))
        }
        // Psycho Shift carrying a sleep (a sleeper's Sleep Talk called it): the sleep
        // it gives rolls its own duration (`setStatus`).
        PrimaryEffect::Status(StatusMoveEffect::TransferStatus)
            if state
                .pokemon(actor)
                .is_some_and(|p| p.has_status(NonVolatileStatus::Sleep)) =>
        {
            Some(("status:slp", DurationKind::Sleep))
        }
        PrimaryEffect::Status(
            StatusMoveEffect::Volatile(VolatileConditionKind::Confusion)
            | StatusMoveEffect::StagesThen(_, FollowUp::Volatile(VolatileConditionKind::Confusion)),
        ) => Some(("start:confusion", DurationKind::Confusion)),
        // Gen 3-4 roll Taunt / Encore durations when they take.
        PrimaryEffect::Status(StatusMoveEffect::Volatile(VolatileConditionKind::Taunt))
            if rolled(rules.conditions().taunt) =>
        {
            Some(("start:move: Taunt", DurationKind::Timed))
        }
        PrimaryEffect::Status(StatusMoveEffect::Volatile(VolatileConditionKind::Encore))
            if rolled(rules.conditions().encore) =>
        {
            Some(("start:Encore", DurationKind::Timed))
        }
        _ => None,
    };
    // A spread move checks each target's accuracy in turn on the state the earlier ones
    // left: the first check spends the user's Micle Berry, so a later target rolls the
    // plain accuracy (Showdown `hitStepAccuracy`'s loop, DESIGN.md R-M8-44).
    let mut accuracy_state = state.clone();
    for (index, (target, fate)) in targets.iter().enumerate() {
        // A spread move some of its targets sent back: the targets the move strikes
        // itself are the user's, checked by it with its move; a reflection's are its
        // reflector's, with the reflector's move, after the user's check at the reflector
        // (R-M8-173), each reported in its own stretch of the action (R-M8-176).
        let reflection = reflections
            .iter()
            .position(|reflection| reflection.back.contains(&index));
        if let Some(at) = reflection
            && reflections[at].back.start == index
            && let Some(check) = check_at(reflections[at].reflector)
        {
            tape.push(check);
        }
        let (actor, move_def) = match reflection {
            Some(at) => (
                reflections[at].reflector,
                reflected_moves[at].as_ref().unwrap_or(move_def),
            ),
            None if !reflections.is_empty() => (user, own_move_def.unwrap_or(move_def)),
            None => (actor, move_def),
        };
        let applied = match reflection {
            Some(at) => called_outcomes(oracle, reflections[at].called).applied,
            None => &oracle.applied[..],
        };
        if *fate == TargetFate::Immune {
            if let Some(hit) = accuracy_before_block(actor, move_def, *target) {
                tape.push(Some(RandomOverride::bool(RandomRequestKind::Accuracy, hit)));
            }
        } else if *fate != TargetFate::Dodged
            && match target {
                // No target the replay can name: the move's own accuracy decides (a
                // sure-hit move and one of 100 never draw).
                None => {
                    !pokemon_battle_engine::engine::sure_hit(
                        &accuracy_state,
                        rules,
                        actor,
                        move_def,
                    ) && move_def.accuracy.is_some_and(|accuracy| accuracy < 100)
                }
                Some(id) => accuracy_in_move(&accuracy_state, rules, actor, *id, move_def) < 10_000,
            }
        {
            tape.push(Some(RandomOverride::bool(
                RandomRequestKind::Accuracy,
                *fate == TargetFate::Hit,
            )));
        }
        if let Some(id) = target
            && matches!(*fate, TargetFate::Hit | TargetFate::Miss)
        {
            pokemon_battle_engine::engine::spend_accuracy_check(
                &mut accuracy_state,
                rules,
                actor,
                *id,
                move_def,
            );
        }
        if *fate == TargetFate::Hit
            && let Some((label, class)) = duration_roll
            && applied.iter().any(|(who, kind)| {
                kind == label && target.is_none_or(|id| who_to_id(state, who) == Some(id))
            })
            && let Some(duration) = duration_for(*target, class)
        {
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::Duration,
                duration,
            )));
        }
        // Poison Puppeteer: the poison confuses the target too, rolling its duration —
        // only the holder's (a confusion berry the poison fed it rolls its own, R-M9-35).
        if *fate == TargetFate::Hit
            && pokemon_battle_engine::engine::poison_puppeteer_confuses(state, rules, actor)
            && matches!(
                move_def.primary_effect,
                PrimaryEffect::Status(StatusMoveEffect::SetStatus(
                    NonVolatileStatus::Poison | NonVolatileStatus::Toxic
                ))
            )
            && applied.iter().any(|(who, kind)| {
                kind == "start:confusion"
                    && target.is_none_or(|id| who_to_id(state, who) == Some(id))
            })
            && let Some(duration) = duration_for(*target, DurationKind::Confusion)
        {
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::Duration,
                duration,
            )));
        }
    }
}

/// The draws of the moves with their own: Gen 1 Mimic's and Disable's, Spite's PP, a
/// duration, Bide's start, Acupressure's stat, Conversion's type, Ally Switch's and the
/// stalling moves' chances.
fn plan_move_draws(
    plan: &Planning,
    move_def: &ResolvedMove,
    targets: &[(Option<PokemonId>, TargetFate)],
    tape: &mut Vec<Option<RandomOverride>>,
) {
    let Planning {
        state,
        rules,
        dex,
        actor,
        taker,
        oracle,
        pokemon,
        in_move,
        duration_for,
        ..
    } = *plan;
    // Gen 1 Mimic draws among the target's move slots as it learns (`this.sample(target.moves)`,
    // `copyable`): the position of the move it learned, read off the log's `-start|…|Mimic|…`
    // line. The draw comes after the move's own accuracy check (Gen 1 rolls the byte even for
    // a move of 100), and a Mimic that failed draws nothing — the entry is optional, like any
    // decision an action that never got there does not ask for.
    // The move the action actually ends up using: Mimic itself, or the Mimic a caller
    // (Mirror Move, Metronome) called — both draw it.
    let innermost_move = oracle
        .called
        .last()
        .map(|called| called.name.as_str())
        .or(oracle.move_name.as_deref());
    if innermost_move == Some("Mimic")
        && rules.conditions().calls.mimic_draws_from_the_slots
        && let Some(learned) = oracle.mimicked.as_deref()
        && let Some(target) = oracle
            .move_target
            .as_ref()
            .and_then(|who| who_to_id(state, who))
        && let Some(target_state) = state.pokemon(target)
        && let Some(learned_def) = dex.moves().iter().find(|def| def.name == learned)
        && let Some(index) = target_state
            .move_slots()
            .iter()
            .position(|slot| slot.move_id == learned_def.id)
    {
        tape.push(Some(
            RandomOverride::range(RandomRequestKind::Sample, index as u16).optional(),
        ));
    }
    // Gen 1 Disable picks one of the target's moves with PP (drawn when there is a choice),
    // then its `time`.
    if move_def.id == MoveId::DISABLE
        && rules.conditions().disable_gen1
        && let Some(sealed) = oracle.disabled_move.as_deref()
        && let Some(victim) = targets
            .first()
            .and_then(|(target, _)| *target)
            .and_then(|id| state.pokemon(id))
    {
        let candidates: Vec<(usize, &str)> = victim
            .move_slots()
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.pp > 0)
            .filter_map(|(index, slot)| {
                dex.move_by_id(slot.move_id)
                    .map(|m| (index, m.name.as_str()))
            })
            .collect();
        if candidates.len() > 1 {
            // The slot it drew where the oracle names it (a Mimic's copy beside the
            // original, R-M8-161); otherwise the first slot holding the move.
            let index = oracle
                .disabled_slot
                .and_then(|drawn| candidates.iter().position(|(slot, _)| *slot == drawn))
                .or_else(|| candidates.iter().position(|(_, name)| *name == sealed))
                .unwrap_or(0);
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::DisableSlot,
                index as u16,
            )));
        }
        if let Some(duration) = duration_for(Some(victim.id()), DurationKind::Timed) {
            tape.push(Some(RandomOverride::range(
                RandomRequestKind::Duration,
                duration,
            )));
        }
    }
    // Gen 2-3 Spite (§15.15): the PP it took, drawn once its checks passed — the number its
    // `-activate` shows.
    if move_def.id == MoveId::SPITE
        && matches!(
            rules.conditions().pp.spite.amount,
            pokemon_battle_engine::rules::SpiteAmount::Rolled { .. }
        )
        && let Some(drop) = oracle.spite_drop
    {
        tape.push(Some(RandomOverride::range(RandomRequestKind::PpDrop, drop)));
    }
    // Disable (a Custom move) rolls its duration when it takes, before Gen 5.
    if move_def.id == MoveId::DISABLE
        && !rules.conditions().disable_gen1
        && oracle
            .applied
            .iter()
            .any(|(_, kind)| kind.starts_with("start:Disable"))
        && matches!(
            rules.conditions().disable.duration,
            pokemon_battle_engine::rules::TimedDuration::Rolled { .. }
        )
        && let Some(duration) = duration_for(
            targets.first().and_then(|(target, _)| *target),
            DurationKind::Timed,
        )
    {
        tape.push(Some(RandomOverride::range(
            RandomRequestKind::Duration,
            duration,
        )));
    }
    // Bide (a Custom move) as it starts: Gen 2's duration, Gen 1's time (§15.10).
    let bide_turns = rules.conditions().retaliation.bide.turns;
    if move_def.id == MoveId::BIDE
        && bide_turns.0 != bide_turns.1
        && oracle
            .applied
            .iter()
            .any(|(_, kind)| matches!(kind.as_str(), "start:move: Bide" | "start:Bide"))
        && let Some(duration) = duration_for(Some(actor), DurationKind::Bide)
    {
        tape.push(Some(RandomOverride::range(
            RandomRequestKind::Duration,
            duration,
        )));
    }
    // Acupressure: the stat `sample` drew (R166) — on its snatcher, when another Pokémon
    // took it over (Snatch uses it anew, at its own default target: itself). Not on a target
    // whose ability took the move in (an Electric one under Ion Deluge into Motor Drive):
    // the raise that follows is the ability's, and no stat is drawn (R-M11-168).
    if move_def.id == MoveId::ACUPRESSURE
        && let Some(victim) = taker.or_else(|| {
            targets.first().and_then(|(target, _)| *target).or_else(|| {
                oracle
                    .move_target
                    .as_ref()
                    .and_then(|who| who_to_id(state, who))
            })
        })
        && !oracle
            .absorbed
            .iter()
            .any(|who| who_to_id(state, who) == Some(victim))
    {
        tape.extend(acupressure_tape(state, victim, oracle));
    }
    // Conversion, Conversion 2: the type `sample` drew (R254) — once the move reached its
    // `onHit`: not on a target that dodged, was missed or was not affected (Good as Gold,
    // Protect; DESIGN.md R263).
    if matches!(move_def.id, MoveId::CONVERSION | MoveId::CONVERSION_2)
        && targets
            .first()
            .is_none_or(|(_, fate)| *fate == TargetFate::Hit)
    {
        let target = targets.first().and_then(|(target, _)| *target).or_else(|| {
            oracle
                .move_target
                .as_ref()
                .and_then(|who| who_to_id(state, who))
        });
        tape.extend(conversion_tape(
            in_move,
            rules,
            dex,
            actor,
            target,
            move_def.id,
            oracle,
        ));
    }
    // Gen 9 Ally Switch (`onPrepareHit`): 1 / its own counter while one stands, rolled
    // before anything else the move does. A failed roll is `PrepareHit`'s bare `-fail`; a
    // roll that went through can still fail the swap itself (no partner: a single battle),
    // which names the move (`-fail|p|move: Ally Switch`, R-M8-58).
    if rules.conditions().calls.ally_switch_consecutive_chance
        && move_def.id == MoveId::ALLY_SWITCH
        && pokemon.volatiles.ally_switch_counter().is_some()
    {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::ProtectSuccess,
            !oracle.failed || oracle.fail_named_the_move,
        )));
    }
    // A stalling move right after a use (Protect and its variants, Endure; Gen 5's guards —
    // `rolls_stall`): 1 / stall counter, only rolled when somebody else still acts
    // this turn (otherwise the move just fails).
    // The roll held when the move went on: its `-singleturn`, or — a second use in the
    // turn (Instruct), the protection already up — no `-fail` (R-M8-84).
    // An instructed use (`queue.willAct()`: any action left) counts its user's own action
    // still to come (R-M8-149).
    if rolls_stall(rules, move_def)
        && pokemon.volatiles.stall_counter().is_some()
        && state
            .pending_movers
            .iter()
            .any(|mover| *mover != actor || oracle.instructed)
    {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::ProtectSuccess,
            oracle.protected || !oracle.failed,
        )));
    }
    // A stalling move Snatch took (a Gen 5 guard): the snatcher's own roll, 1 / its stall
    // counter, while somebody else — not the action's user, whose action this is — still
    // acts; it held when the snatcher's `-singleturn` came (R-M11-113).
    if rolls_stall(rules, move_def)
        && let Some(snatcher) = oracle
            .snatched_by
            .as_ref()
            .and_then(|who| who_to_id(state, who))
        && state
            .pokemon(snatcher)
            .is_some_and(|p| p.volatiles.stall_counter().is_some())
        && state
            .pending_movers
            .iter()
            .any(|mover| *mover != snatcher && *mover != actor)
    {
        tape.push(Some(RandomOverride::bool(
            RandomRequestKind::ProtectSuccess,
            oracle.snatcher_protected,
        )));
    }
}

/// `state` once the target's Mummy, Lingering Aroma or Wandering Spirit took the user's ability
/// (`ActionOracle::ability_taken_after`): the user holds the target's, and Wandering Spirit's
/// trade (`traded`) gives the target the user's.
fn take_ability(state: &mut BattleState, user: PokemonId, holder: PokemonId, traded: bool) {
    let abilities = (
        state.pokemon(user).map(|p| p.battle_ability()),
        state.pokemon(holder).map(|p| p.battle_ability()),
    );
    let (Some(own), Some(theirs)) = abilities else {
        return;
    };
    if let Some(pokemon) = state.pokemon_mut(user) {
        pokemon.change_ability(theirs);
    }
    if traded && let Some(pokemon) = state.pokemon_mut(holder) {
        pokemon.change_ability(own);
    }
}
