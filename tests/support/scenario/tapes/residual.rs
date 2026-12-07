//! The residual's plan, and the berries' draws around it.

use pokemon_battle_engine::dex::ResolvedDex;
use pokemon_battle_engine::ids::{PokemonId, SideId};
use pokemon_battle_engine::rules::{ResidualKind, ResolvedRules};
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::{
    BattleState, NonVolatileStatus, RandomOverride, RandomRequestKind, VolatileConditionKind,
};
use serde_json::Value;

use crate::support::scenario::log::{FutureStrikeOracle, LogReading, extract_decisions};
use crate::support::scenario::model::{
    ActionOracle, BerryConfusionAt, BerryDraw, Compiled, Who, outside_berry_confusions,
};
use crate::support::scenario::plan::{frame_member_at_slot, who_to_id};
use crate::support::scenario::tape_template::{berry_decision, confusion_hint_after};

/// The scheduler's sort key: order, faster first, sub-order, position.
pub(in crate::support::scenario) type ResidualScheduleKey =
    (u8, std::cmp::Reverse<u32>, u8, usize, usize);

/// `outside_berry_confusions` with each draw's decision (a confusion's duration, Starf Berry's
/// stat).
pub(in crate::support::scenario) fn outside_berry_confusion_hints(
    compiled: &Compiled,
    oracle_frame: &Value,
    decisions: &[ActionOracle],
) -> Vec<(Who, RandomOverride, BerryConfusionAt)> {
    let reading = LogReading::for_rules(&compiled.rules, &compiled.dex);
    let events = oracle_frame["events"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    outside_berry_confusions(&events, compiled.rules.update().after_weather)
        .into_iter()
        .filter_map(|(position, who, at, draw)| {
            let before = extract_decisions(&events[..position], &reading).len();
            let later = decisions.get(before..).unwrap_or(&[]);
            berry_decision(draw, || {
                confusion_hint_after(
                    &compiled.rules,
                    oracle_frame,
                    later,
                    &who,
                    frame_member_at_slot(oracle_frame, &who),
                )
            })
            .map(|decision| (who, decision, at))
        })
        .collect()
}

/// The berry draws of the residual's closing `Update` (no berry handler of its own: Gen 4+), after
/// every residual handler — Moody's included (DESIGN.md R263) — in the active order.
pub(in crate::support::scenario) fn residual_end_berry_tape(
    state: &BattleState,
    rules: &ResolvedRules,
    berry_confusions: &[(Who, RandomOverride, BerryConfusionAt)],
) -> Vec<RandomOverride> {
    if rules.residual().key(ResidualKind::Berry).is_some() {
        return Vec::new();
    }
    [SideId::P1, SideId::P2]
        .into_iter()
        .flat_map(|side| state.side(side).active.iter().copied().flatten())
        .flat_map(|id| {
            berry_confusions
                .iter()
                .filter(move |(who, _, at)| {
                    *at == BerryConfusionAt::ResidualEnd && who_to_id(state, who) == Some(id)
                })
                .map(|(_, decision, _)| *decision)
        })
        .collect()
}

/// The switch-ins' berry draws, optional (whichever switch-in asks takes one).
pub(in crate::support::scenario) fn entry_berry_durations(
    berry_confusions: &[(Who, RandomOverride, BerryConfusionAt)],
) -> Vec<RandomOverride> {
    berry_confusions
        .iter()
        .filter(|(_, _, at)| *at == BerryConfusionAt::Entry)
        .map(|(_, decision, _)| decision.optional())
        .collect()
}

/// The end-of-turn decisions in schedule order (order, faster first, sub-order, position — as
/// the scheduler orders them): Shed Skin for every statused holder on the field, and Gen 2's
/// thaw roll for every frozen one.
#[allow(clippy::too_many_arguments)]
pub(in crate::support::scenario) fn residual_tape(
    state: &BattleState,
    rules: &ResolvedRules,
    dex: &ResolvedDex,
    cures: &[(Who, ResidualKind)],
    faints: &[(Who, ResidualKind, Who)],
    yawn_sleeps: &[(Who, u16)],
    berry_confusions: &[(Who, RandomOverride, BerryConfusionAt)],
    fatigues: &[(Who, u16)],
    strikes: &[FutureStrikeOracle],
    rolls: &[Option<u16>],
    moody: &[(PokemonId, ResidualKind, RandomOverride)],
    weather_ties: &[RandomOverride],
) -> Vec<RandomOverride> {
    let mut decisions: Vec<(ResidualScheduleKey, RandomOverride)> = Vec::new();
    // The weather's targets tied in speed (`residual_tie_tapes`): shuffled as the weather's own
    // handler runs (its chip's `eachEvent('Weather')`), at its place in the residual — after a
    // Gen 2 foreseen attack's strike, before its chip (R-M11-114). The engine keys the field's
    // handler at speed 0.
    if let Some((order, sub_order)) = rules.residual().key(ResidualKind::Weather) {
        for (rank, tie) in weather_ties.iter().enumerate() {
            decisions.push(((order, std::cmp::Reverse(0), sub_order, 0, rank), *tie));
        }
    }
    // Moody's and Pickup's draws, by their handler's place: the log's order breaks a tie in speed
    // (`residual_tie_tape` planned it), and one holder's draws keep their own order.
    for (rank, (holder, kind, draw)) in moody.iter().enumerate() {
        let (order, sub_order) = rules.residual().key(*kind).unwrap_or((u8::MAX, u8::MAX));
        let speed = pokemon_battle_engine::engine::residual_speed(state, rules, *holder);
        decisions.push((
            (order, std::cmp::Reverse(speed), sub_order, rank, usize::MAX),
            *draw,
        ));
    }
    // Handlers tied in order, speed and sub-order run in the order Showdown's shuffle gave them
    // (the tie decisions planned from the log): the order the log shows their outcomes in.
    let shown_at = |id: PokemonId| {
        cures
            .iter()
            .map(|(who, _)| who)
            .chain(yawn_sleeps.iter().map(|(who, _)| who))
            .position(|who| who_to_id(state, who) == Some(id))
            .unwrap_or(usize::MAX)
    };
    // A berry the residual fed its holder draws (a confusion's duration, Starf Berry's stat) at
    // the `Update` after the weather (Gen 7+) or at the residual's closing one — or, where the
    // berries are residual handlers of their own (Gen 2-3 `ResidualKind::Berry`), at the
    // holder's berry.
    let weather = rules
        .residual()
        .key(ResidualKind::Weather)
        .map_or(0, |(order, _)| order);
    let berry = rules.residual().key(ResidualKind::Berry);
    let active = [SideId::P1, SideId::P2]
        .into_iter()
        .flat_map(|side| state.side(side).active.iter().copied().flatten());
    for (index, id) in active.clone().enumerate() {
        for (who, decision, at) in berry_confusions {
            if who_to_id(state, who) != Some(id) {
                continue;
            }
            let speed = pokemon_battle_engine::engine::residual_speed(state, rules, id);
            let key = match (at, berry) {
                (BerryConfusionAt::AfterWeather, _) => (
                    weather,
                    std::cmp::Reverse(0),
                    u8::MAX,
                    usize::MAX,
                    usize::MAX,
                ),
                (BerryConfusionAt::ResidualEnd, Some((order, sub_order))) => (
                    order,
                    std::cmp::Reverse(speed),
                    sub_order,
                    shown_at(id),
                    index,
                ),
                // At the residual's closing `Update`: after every handler, Moody's too
                // (`residual_end_berry_tape`).
                (BerryConfusionAt::ResidualEnd, None) | (BerryConfusionAt::Entry, _) => continue,
            };
            decisions.push((key, *decision));
        }
    }
    // Where in the residual a Shed Skin or a Healer cured a Pokémon (the log): a status roll for it
    // that comes later never comes — the status is gone (Showdown's Healer asks
    // `allyActive.status`, Shed Skin `pokemon.status`; R-M9-48).
    let actives: Vec<PokemonId> = active.clone().collect();
    let key_of = |id: PokemonId, kind: ResidualKind| -> Option<ResidualScheduleKey> {
        let (order, sub_order) = rules.residual().key(kind)?;
        let index = actives.iter().position(|active| *active == id)?;
        let speed = pokemon_battle_engine::engine::residual_speed(state, rules, id);
        Some((
            order,
            std::cmp::Reverse(speed),
            sub_order,
            shown_at(id),
            index,
        ))
    };
    let healer_of = |id: PokemonId| {
        state.pokemon(id).is_some_and(|pokemon| {
            pokemon_battle_engine::engine::ability_handlers(state, rules, pokemon)
                .residual
                .is_some_and(|participant| participant.kind == ResidualKind::Healer)
        })
    };
    let cured_at = |target: PokemonId| -> Option<ResidualScheduleKey> {
        cures
            .iter()
            .filter(|(who, _)| who_to_id(state, who) == Some(target))
            .filter_map(|(_, kind)| match kind {
                ResidualKind::ShedSkin => key_of(target, ResidualKind::ShedSkin),
                ResidualKind::Healer => {
                    let position = state.active_position(target, rules.topology())?;
                    rules
                        .topology()
                        .adjacent_allies(position)
                        .into_iter()
                        .filter_map(|p| state.pokemon_at_position(p, rules.topology()))
                        .filter(|ally| healer_of(*ally))
                        .filter_map(|ally| key_of(ally, ResidualKind::Healer))
                        .min()
                }
                _ => None,
            })
            .min()
    };
    let cured_before = |target: PokemonId, key: Option<ResidualScheduleKey>| matches!((cured_at(target), key), (Some(at), Some(key)) if at < key);
    // Where in the residual a Pokémon fell (the log): a roll of a handler of its own, or one
    // aimed at it, that comes later never comes — Showdown's `fieldEvent` skips a fainted
    // holder's handlers, and Healer's `adjacentAllies()` leaves a fainted ally out (R-M9-51).
    let fell_before = |target: PokemonId, key: Option<ResidualScheduleKey>| {
        let fell_at = faints
            .iter()
            .filter(|(who, _, _)| who_to_id(state, who) == Some(target))
            .filter_map(|(_, kind, holder)| key_of(who_to_id(state, holder)?, *kind))
            .min();
        matches!((fell_at, key), (Some(at), Some(key)) if at < key)
    };
    for (index, id) in active.enumerate() {
        let Some(pokemon) = state.pokemon(id) else {
            continue;
        };
        if pokemon.is_fainted() {
            continue;
        }
        let speed = pokemon_battle_engine::engine::residual_speed(state, rules, id);
        let cured = |kind: ResidualKind| {
            cures
                .iter()
                .any(|(who, k)| *k == kind && who_to_id(state, who) == Some(id))
        };
        let mut push = |kind: ResidualKind, request: RandomRequestKind| {
            if let Some((order, sub_order)) = rules.residual().key(kind) {
                decisions.push((
                    (
                        order,
                        std::cmp::Reverse(speed),
                        sub_order,
                        shown_at(id),
                        index,
                    ),
                    RandomOverride::bool(request, cured(kind)),
                ));
            }
        };
        let sheds = pokemon_battle_engine::engine::ability_handlers(state, rules, pokemon)
            .residual
            .is_some_and(|participant| participant.kind == ResidualKind::ShedSkin);
        if sheds
            && pokemon.status.is_some()
            && !cured_before(id, key_of(id, ResidualKind::ShedSkin))
            && !fell_before(id, key_of(id, ResidualKind::ShedSkin))
        {
            push(ResidualKind::ShedSkin, RandomRequestKind::ShedSkin);
        }
        if pokemon.has_status(NonVolatileStatus::Freeze)
            && !fell_before(id, key_of(id, ResidualKind::FreezeThaw))
        {
            push(ResidualKind::FreezeThaw, RandomRequestKind::Thaw);
        }
        // Harvest rolls at every turn's end out of the sun, with a berry to bring back or not:
        // it succeeded when the berry came back. Optional: in the sun it rolls nothing, and a
        // sun that runs out in this residual leaves it rolling after all.
        let harvests = pokemon_battle_engine::engine::ability_handlers(state, rules, pokemon)
            .residual
            .is_some_and(|participant| participant.kind == ResidualKind::Harvest);
        if harvests
            && !fell_before(id, key_of(id, ResidualKind::Harvest))
            && let Some((order, sub_order)) = rules.residual().key(ResidualKind::Harvest)
        {
            decisions.push((
                (
                    order,
                    std::cmp::Reverse(speed),
                    sub_order,
                    shown_at(id),
                    index,
                ),
                RandomOverride::bool(RandomRequestKind::Harvest, cured(ResidualKind::Harvest))
                    .optional(),
            ));
        }
        // Healer: one roll per adjacent ally with a status, in adjacency order.
        let healer = pokemon_battle_engine::engine::ability_handlers(state, rules, pokemon)
            .residual
            .is_some_and(|participant| participant.kind == ResidualKind::Healer);
        if healer
            && !fell_before(id, key_of(id, ResidualKind::Healer))
            && let Some((order, sub_order)) = rules.residual().key(ResidualKind::Healer)
            && let Some(position) = state.active_position(id, rules.topology())
        {
            for ally in rules
                .topology()
                .adjacent_allies(position)
                .into_iter()
                .filter_map(|p| state.pokemon_at_position(p, rules.topology()))
                .filter_map(|ally| state.pokemon(ally).map(|p| (ally, p)))
                .filter(|(_, p)| !p.is_fainted() && p.status.is_some())
                .map(|(ally, _)| ally)
                .filter(|ally| !cured_before(*ally, key_of(id, ResidualKind::Healer)))
                .filter(|ally| !fell_before(*ally, key_of(id, ResidualKind::Healer)))
            {
                let cured = cures.iter().any(|(who, k)| {
                    *k == ResidualKind::Healer && who_to_id(state, who) == Some(ally)
                });
                decisions.push((
                    (
                        order,
                        std::cmp::Reverse(speed),
                        sub_order,
                        shown_at(id),
                        index,
                    ),
                    RandomOverride::bool(RandomRequestKind::Healer, cured),
                ));
            }
        }
        // A Yawn that ran out and put the holder to sleep draws the sleep's duration.
        if pokemon.volatiles.contains(VolatileConditionKind::Yawn)
            && let Some((_, time)) = yawn_sleeps
                .iter()
                .find(|(who, _)| who_to_id(state, who) == Some(id))
            && let Some((order, sub_order)) = rules.residual().key(ResidualKind::Yawn)
        {
            decisions.push((
                (
                    order,
                    std::cmp::Reverse(speed),
                    sub_order,
                    shown_at(id),
                    index,
                ),
                RandomOverride::range(RandomRequestKind::Duration, *time),
            ));
        }
    }
    // A lock (Thrash and its kind, §15.12) that ended in the residual with its fatigue draws the
    // confusion's duration at the lock's place: Gen 3-4 the cartridge's (`ResidualKind::Rampage`),
    // Gen 5+ a duration with no order, at the holder's speed.
    for (index, id) in [SideId::P1, SideId::P2]
        .into_iter()
        .flat_map(|side| state.side(side).active.iter().copied().flatten())
        .enumerate()
    {
        let Some((_, time)) = fatigues
            .iter()
            .find(|(who, _)| who_to_id(state, who) == Some(id))
        else {
            continue;
        };
        let speed = pokemon_battle_engine::engine::residual_speed(state, rules, id);
        let (order, sub_order) = rules.residual().key(ResidualKind::Rampage).unwrap_or((
            u8::MAX,
            pokemon_battle_engine::rules::UNORDERED_VOLATILE_SUB_ORDER,
        ));
        // Two locks ending in one residual at a speed tie: in the order the log shows their
        // fatigue (R-M8-79).
        decisions.push((
            (
                order,
                std::cmp::Reverse(speed),
                sub_order,
                shown_at(id),
                index,
            ),
            RandomOverride::range(RandomRequestKind::Duration, *time),
        ));
    }
    // The foreseen attacks' strikes (§15.22), at their place in the residual and the target's
    // speed: the hit steps' accuracy, then (Gen 5+) the critical hit and the damage roll, or
    // (Gen 2-3 on the cartridge) the random factor of the damage computed at use.
    if let Some((order, sub_order)) = rules.residual().key(ResidualKind::FutureAttack) {
        for (index, strike) in strikes.iter().enumerate() {
            let Some(target) = who_to_id(state, &strike.target) else {
                continue;
            };
            let Some(position) = state.active_position(target, rules.topology()) else {
                continue;
            };
            let Some(spec) = rules.topology().spec(position) else {
                continue;
            };
            let Some(attack) = state
                .side(spec.side)
                .future_attacks
                .iter()
                .find(|attack| attack.slot == usize::from(spec.slot))
            else {
                continue;
            };
            let Some(strike_def) = pokemon_battle_engine::engine::future_strike(rules, dex, attack)
            else {
                continue;
            };
            let source = attack.source;
            // Gen 3 on the cartridge (issues.md I111): by battler, not by speed.
            let speed = if rules.conditions().future_attack.battler_order {
                u32::MAX - (u32::from(spec.slot) * 2 + u32::from(spec.side == SideId::P2))
            } else {
                pokemon_battle_engine::engine::residual_speed(state, rules, target)
            };
            let key = (
                order,
                std::cmp::Reverse(speed),
                sub_order,
                usize::MAX,
                index,
            );
            let roll = rolls
                .get(index)
                .copied()
                .flatten()
                .unwrap_or(rules.damage().random_max);
            // Gen 2 on the cartridge: the random factor first, hit, miss or dodge (none for 1).
            if rules.conditions().future_attack.damage_at_use
                == Some(pokemon_battle_engine::rules::ForeseenRoll::BeforeAccuracy)
                && attack.damage.is_some_and(|damage| damage > 1)
            {
                decisions.push((
                    key,
                    RandomOverride::range(RandomRequestKind::DamageRoll, roll),
                ));
            }
            if strike.immune
                || pokemon_battle_engine::engine::two_turn::dodged_by(
                    state,
                    rules,
                    source,
                    target,
                    &strike_def,
                )
                .is_some()
            {
                continue;
            }
            // Optional when it hit: the check is the strike's own, on the field the earlier
            // strikes left (a user they knocked out has lost its Lock-On, DESIGN.md R277).
            let accuracy = RandomOverride::bool(RandomRequestKind::Accuracy, !strike.missed);
            decisions.push((
                key,
                if strike.missed {
                    accuracy
                } else {
                    accuracy.optional()
                },
            ));
            if strike.missed {
                continue;
            }
            if strike_def.fixed_damage.is_none()
                && matches!(
                    pokemon_battle_engine::engine::critical_roll(
                        state,
                        rules,
                        dex,
                        source,
                        target,
                        &strike_def
                    ),
                    pokemon_battle_engine::engine::CriticalRoll::Chance(..)
                )
            {
                decisions.push((
                    key,
                    RandomOverride::bool(RandomRequestKind::Critical, strike.critical),
                ));
            }
            match strike_def.fixed_damage {
                None => decisions.push((
                    key,
                    RandomOverride::range(RandomRequestKind::DamageRoll, roll),
                )),
                Some(pokemon_battle_engine::dex::FixedDamage::Foreseen(_)) => decisions.push((
                    key,
                    RandomOverride::range(RandomRequestKind::DamageRoll, roll).optional(),
                )),
                Some(_) => {}
            }
            // The target's Focus Band, as any hit's (DESIGN.md R277): Gen 3-4 on every hit,
            // later only on one that would knock it out — optional, as the damage search tries
            // rolls that would or would not.
            if pokemon_battle_engine::engine::held_item_id(state, rules, target)
                == Some(pokemon_battle_engine::ids::ItemId::FOCUS_BAND)
            {
                let decision =
                    RandomOverride::bool(RandomRequestKind::FocusBand, strike.focus_band_held);
                decisions.push((
                    key,
                    if matches!(rules.generation(), Generation::Gen3 | Generation::Gen4) {
                        decision
                    } else {
                        decision.optional()
                    },
                ));
            }
            // The user's Toxic Chain (`onSourceDamagingHit`, any move but contact-only Poison
            // Touch): it rolls on a strike that reached the target's HP, as the engine's hit
            // reactions have it (R-M11-33).
            if strike.hp_after.is_some()
                && pokemon_battle_engine::engine::dealt_hit_status(
                    state,
                    rules,
                    pokemon_battle_engine::engine::chance_reactors(state, rules, source, target),
                    target,
                    &strike_def,
                )
                .is_some()
            {
                decisions.push((
                    key,
                    RandomOverride::bool(RandomRequestKind::HitReaction, strike.dealt_status),
                ));
            }
            // A Starf Berry the strike's `Update` fed the target: its stat.
            if let Some(draw @ BerryDraw::Stat(_)) = strike.berry_draw
                && let Some(decision) = berry_decision(draw, || None)
            {
                decisions.push((key, decision));
            }
        }
    }
    decisions.sort_by_key(|(key, _)| *key);
    decisions
        .into_iter()
        .map(|(_, decision)| decision)
        .collect()
}
