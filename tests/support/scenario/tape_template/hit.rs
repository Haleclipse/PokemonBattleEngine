//! One hit (`plan_hit`) and its secondaries (`plan_secondary`).

use pokemon_battle_engine::dex::{
    MultiHit, ResolvedMove, SecondaryEffect, SecondaryEffectSpec, SecondaryTarget, SecondaryTrigger,
};
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::spec::Generation;
use pokemon_battle_engine::state::{
    NonVolatileStatus, RandomOverride, RandomRequestKind, VolatileConditionKind,
};

use crate::support::scenario::model::Who;
use crate::support::scenario::plan::{DurationKind, Stage, StagedTape, who_to_id};
use crate::support::scenario::tape_template::reactions::{ChanceReactionHit, chance_reactions};
use crate::support::scenario::tape_template::rolls::{open_optional_roll, open_psywave_roll};
use crate::support::scenario::tape_template::sequence::{Hits, Sequence};
use crate::support::scenario::tape_template::template::Planning;
use crate::support::scenario::tapes::psywave_roll;
use crate::support::scenario::{berry_decision, substitute_hp};
use crate::support::status_id;

/// One hit of a target's sequence: its accuracy again (`multiaccuracy`), the critical hit, the
/// damage roll, Focus Band, the lock it starts, the berries it feeds, the move's own `self`,
/// its secondaries and the reactions it sets off.
pub(super) fn plan_hit(
    plan: &Planning,
    move_def: &ResolvedMove,
    sequence: &Sequence,
    hit: usize,
    hits: &mut Hits,
    berry_confusions_planned: &mut Vec<Option<PokemonId>>,
    rolls_later_accuracy: &dyn Fn(Option<PokemonId>, usize) -> bool,
) {
    let Sequence {
        ref target,
        landed,
        same_damage,
        spread,
        contact_reaction,
        formula,
        crit_rolled,
        ..
    } = *sequence;
    let Planning {
        state,
        rules,
        actor,
        oracle,
        substitutes,
        pokemon,
        in_move,
        duration_for,
        ..
    } = *plan;
    let Hits {
        taken,
        bands_armed,
        staged,
        user_effects_left,
        lock_drawn,
        self_planned,
        cursed_body_done,
        ..
    } = hits;
    let hit_number = if same_damage {
        usize::from(landed)
    } else {
        hit + 1
    };
    // Showdown `multiaccuracy` (Triple Kick): every hit after the first checks
    // accuracy again.
    if hit > 0 && move_def.multi_accuracy && rolls_later_accuracy(*target, hit) {
        staged.push(
            Stage::Gate,
            RandomOverride::bool(RandomRequestKind::Accuracy, true),
        );
    }
    let reached = |index: usize| {
        oracle
            .hit_targets
            .get(index)
            .cloned()
            .flatten()
            .and_then(|who| who_to_id(state, &who))
    };
    let index = (0..taken.len())
        .find(|&i| !taken[i] && target.is_some() && reached(i) == *target)
        .or_else(|| (0..taken.len()).find(|&i| !taken[i]));
    if let Some(index) = index {
        taken[index] = true;
    }
    let crit = index.is_some_and(|i| oracle.crits[i]);
    let behind_substitute = index.is_some_and(|i| oracle.substitute_hits.get(i) == Some(&true));
    // The HP this hit took off its target: from the HP the target's previous
    // hit left it (or it had before the move) to this hit's. A Focus Band holding
    // a target already at 1 HP takes nothing (`damage` 0 for the Gen 3-4 contact
    // reactions).
    let before_after = match (*target, index) {
        (Some(id), Some(i)) => oracle.hit_hp[i].map(|after| {
            // A berry the `Update` after an earlier hit fed the target counts
            // (a Mago Berry between a Fury Attack's hits, R-M11-99).
            let before = oracle
                .hit_hp_before
                .get(i)
                .copied()
                .flatten()
                .or_else(|| {
                    (0..i)
                        .rev()
                        .find(|&j| reached(j) == Some(id) && oracle.hit_hp[j].is_some())
                        .and_then(|j| oracle.hit_hp[j])
                })
                .or_else(|| state.pokemon(id).map(|p| p.hp))
                .unwrap_or(after);
            (before, after)
        }),
        _ => None,
    };
    let dealt = before_after.map_or(1, |(before, after)| before.saturating_sub(after));
    // The hit left its target's HP exactly as it was (not healed in between).
    let took_nothing = before_after.is_some_and(|(before, after)| before == after);
    let damage_stage = if behind_substitute {
        Stage::SubstituteDamage
    } else {
        Stage::Damage
    };
    if formula {
        if crit_rolled {
            staged.push(
                damage_stage,
                RandomOverride::bool(RandomRequestKind::Critical, crit),
            );
        }
        // A BasePower participant's own chance (Fickle Beam), after the
        // critical-hit check.
        if move_def.behavior.power_chance.is_some() {
            staged.push(
                damage_stage,
                RandomOverride::bool(RandomRequestKind::PowerChance, oracle.power_chance),
            );
        }
        // A hit that took nothing off a target in the open may draw no roll: a
        // BasePower event that left 0 stops Showdown's `getDamage` before it
        // (R-M8-84). Its roll is searched as any other, but optional.
        let open = !move_def.no_damage_variance;
        if open && took_nothing && !behind_substitute {
            staged.push(damage_stage, open_optional_roll());
        } else if open {
            staged.push_roll(damage_stage);
        }
    } else if move_def.fixed_damage
                    == Some(pokemon_battle_engine::dex::FixedDamage::Psywave)
                    && let Some(id) = *target
                    // A range of one value asks the engine nothing: a level 1 user's Gen 2
                    // `random(1, 1)` (R-M11-182).
                    && let (min, max) = pokemon_battle_engine::engine::psywave_range(
                        rules,
                        state.pokemon(actor).map_or(1, |p| p.level),
                    )
                    && min < max
    {
        // Psywave's damage is the roll: read back from the HP it took — or, a
        // hold on 1 HP the log names (a Focus Band, a Focus Sash, Sturdy, Endure:
        // R-M11-288), the smallest roll that would have knocked the target out
        // (R-M10-48).
        let named = |who: &Who| who_to_id(state, who) == Some(id);
        let held = oracle
            .focus_band_held
            .iter()
            .any(|(who, hits)| Some(*hits) == index && named(who))
            || oracle.focus_sash_held.iter().any(named)
            || oracle.sturdy_held.iter().any(named)
            || oracle.endure_held.iter().any(named);
        let (dealt, after) = if held {
            (state.pokemon(id).map_or(0, |p| p.hp), Some(0))
        } else {
            (dealt, index.and_then(|i| oracle.hit_hp[i]))
        };
        // Behind a Substitute struck again later in the boundary (no hint for
        // it), the roll is the search's, with the later ones (R-M11-151).
        let deferred_doll =
            substitute_hp(state, id).is_some() && substitutes.iter().all(|(doll, _)| *doll != id);
        staged.push(
            damage_stage,
            if deferred_doll {
                open_psywave_roll(state.pokemon(actor).map_or(1, |p| p.level))
            } else {
                RandomOverride::range(
                    RandomRequestKind::DamageRoll,
                    psywave_roll(state, rules, actor, id, dealt, after, substitutes),
                )
            },
        );
    }
    // Focus Band (DESIGN.md R196): where it lasts the move (Gen 3-4, issues.md
    // I38) every hit rolls until one succeeds — the success nothing shows is
    // planned on the hit the band held (a Substitute's hit rolls with its damage);
    // elsewhere only a hit that would knock the holder out rolls: one it held or
    // one that left it fainted.
    if let (Some(id), Some(i)) = (*target, index)
        && pokemon_battle_engine::engine::held_item_id(state, rules, id)
            == Some(pokemon_battle_engine::ids::ItemId::FOCUS_BAND)
    {
        let held = oracle
            .focus_band_held
            .iter()
            .any(|(who, hits)| *hits == i && who_to_id(state, who) == Some(id));
        let decision = RandomOverride::bool(RandomRequestKind::FocusBand, held);
        // Read from the generation (I38), not the engine's rule table, so that
        // the replay checks the rule.
        if matches!(rules.generation(), Generation::Gen3 | Generation::Gen4) {
            if !bands_armed.contains(&id) {
                staged.push(
                    if behind_substitute {
                        Stage::SubstituteDamage
                    } else {
                        Stage::Land
                    },
                    decision,
                );
                if held {
                    bands_armed.push(id);
                }
            }
        } else if !behind_substitute {
            // Optional, on every hit: only a damage that would knock the holder
            // out draws it, and the damage-roll search tries rolls that would or
            // would not — the engine then goes on to the hit's next draw (a
            // secondary's chance, the next hit's critical-hit check). A hit the
            // log shows the holder standing through without the band held it
            // with no draw; a roll that would draw there is a wrong roll, and
            // the planned failure says so (DESIGN.md R251).
            staged.push(Stage::Land, decision.optional());
        }
    }
    // Thrash's lock starts with the hit (Gen 3+ `selfDrops`, before the
    // secondaries, §15.12): its length drawn.
    if move_def.behavior.rampage
        && !rules.conditions().rampage.counter.counts_uses()
        && pokemon.volatiles.rampage().is_none()
        && !std::mem::replace(lock_drawn, true)
        && let Some(length) = duration_for(Some(actor), DurationKind::Rampage)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, length),
        );
    }
    // So does Uproar (Gen 3-4: its turns drawn).
    let uproar_turns = rules.conditions().uproar.turns;
    if move_def.behavior.uproar
        && uproar_turns.0 != uproar_turns.1
        && pokemon.volatiles.uproar().is_none()
        && !std::mem::replace(lock_drawn, true)
        && let Some(turns) = duration_for(Some(actor), DurationKind::Uproar)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, turns),
        );
    }
    let multi_hit = move_def.multi_hit != MultiHit::Single;
    // A bare `-fail|target` on a target the move dealt nothing: the hit came to
    // nothing there (Gen 2's `moveHit` returns false — a Counter with nothing to
    // answer, Present's heal at full HP) before any secondary, King's Rock's flinch
    // included. (A target the move damaged may show one after its Synchronize
    // failed to send a status back: its secondaries rolled.)
    // So does a hit on a doll that shows nothing at all — no strike on it, no
    // damage: Gen 2's Substitute (`onTryPrimaryHit`) returns null without a word
    // when the move's damage is nothing (a Mirror Coat with nothing to answer,
    // R-M8-179).
    let came_to_nothing = target.is_some_and(|id| {
        let on_target = |who: &Who| who_to_id(state, who) == Some(id);
        let undamaged = !oracle.damages.iter().any(|(who, _)| on_target(who));
        let failed = oracle
            .applied
            .iter()
            .any(|(who, kind)| kind == "fail" && on_target(who));
        let doll_untouched = substitute_hp(state, id).is_some()
            && !oracle
                .substitute_struck
                .iter()
                .any(|(who, _)| on_target(who));
        undamaged && (failed || doll_untouched)
    });
    // Gen 1: a confusion secondary reaches past a doll the hit left standing
    // (`ConditionRules::confusion_secondary_through_substitute`, R-M8-93).
    let doll_stands = target.is_some_and(|id| {
        substitutes
            .iter()
            .any(|(holder, hp)| *holder == id && hp.is_some_and(|hp| hp > 0))
    });
    // The berries this hit fed the target or the user (`berry_draws`): one the
    // move itself stole and ate (Pluck, R-M9-48) or threw (Fling, R-M10-3) draws
    // in its `onHit` — ahead of the move's `self` and secondaries (King's Rock's
    // flinch, R-M11-119) as of the hit's reactions; any other after the reactions.
    let mut berries_after_reactions = Vec::new();
    for (who, hits, draw) in &oracle.berry_draws {
        let eater = who_to_id(state, who);
        if index.is_some_and(|i| i + 1 == *hits)
            && (eater == *target || eater == Some(actor))
            && !berry_confusions_planned.contains(&eater)
            && let Some(decision) =
                berry_decision(*draw, || duration_for(eater, DurationKind::Confusion))
        {
            berry_confusions_planned.push(eater);
            if oracle.stolen_berry.as_ref() == Some(who)
                || oracle.flung_berry.as_ref().map(|(eater, _)| eater) == Some(who)
            {
                staged.push(Stage::Effect, decision);
            } else {
                berries_after_reactions.push(decision);
            }
        }
    }
    // A Starf Berry Fling threw at a target the hit knocked out: eaten all the
    // same in the move's `onHit`, its stat drawn (`sample`) with no boost to show
    // it — `boost` does nothing at 0 HP (R-M11-153).
    if let Some((who, berry)) = &oracle.flung_berry
        && berry == "Starf Berry"
        && *target == who_to_id(state, who)
        && index.is_some_and(|i| oracle.hit_hp.get(i) == Some(&Some(0)))
        && !oracle.berry_draws.iter().any(|(eater, ..)| eater == who)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Sample, 0),
        );
    }
    // The move's own `self` lands with the hit, before its secondaries (Showdown
    // `selfDrops`): a multi-hit move's on every hit, a single-hit move's at the
    // first that went through — a spread move's before any target's secondaries
    // (R-M11-102). `selfBoost` never per hit.
    let move_self = multi_hit || (!came_to_nothing && !std::mem::replace(self_planned, true));
    let per_hit = move_def
        .secondaries
        .iter()
        .enumerate()
        .filter(|(_, s)| move_self && s.trigger == SecondaryTrigger::OnceAfterMove)
        .chain(
            move_def
                .secondaries
                .iter()
                .enumerate()
                .filter(|(_, s)| s.trigger == SecondaryTrigger::PerTargetHit),
        );
    let struck = Struck {
        hit_number,
        behind_substitute,
        multi_hit,
        came_to_nothing,
        doll_stands,
    };
    for (secondary_index, secondary) in per_hit {
        plan_secondary(
            plan,
            move_def,
            sequence,
            &struck,
            secondary_index,
            secondary,
            staged,
            user_effects_left,
        );
    }
    // Wandering Spirit traded on an earlier hit: the target now holds the user's
    // ability, whose own contact reaction answers the later hits (R-M9-35).
    let contact_reaction = match oracle.ability_taken_after {
        Some(after) if oracle.ability_traded && hit >= after => {
            pokemon_battle_engine::engine::move_makes_contact(state, rules, actor, move_def)
                && state.pokemon(actor).is_some_and(|user| {
                    pokemon_battle_engine::engine::ability_behavior(
                        rules,
                        pokemon_battle_engine::engine::raw_ability(user),
                    )
                    .contact_status
                    .is_some()
                })
        }
        _ => contact_reaction,
    };
    // A hit on the Substitute asks nothing; but a candidate damage roll that
    // breaks it sooner than Showdown did — on an earlier hit of the move — reaches
    // the body here and rolls, so the search meets an optional failed roll instead
    // of a desynchronized plan. The move's first hit on the target has no earlier
    // one: it plans nothing, or its optional roll would take the next target's
    // draw of the same kind (R-M11-88).
    let body_reachable = !behind_substitute || hit_number > 1;
    if contact_reaction && behind_substitute && body_reachable {
        staged.push(
            Stage::Reaction,
            RandomOverride::bool(RandomRequestKind::ContactReaction, false).optional(),
        );
    }
    if contact_reaction
        && !behind_substitute
        && !(rules.hits().contact_reaction_needs_damage && dealt == 0)
    {
        // The reaction that took is the one after the hit it followed; the
        // other hits' rolls failed — a later one's changes nothing while the
        // status stays, and one something cured in between (Lum Berry) would
        // show a second report (R-M8-134). A spread move reports every hit
        // before the reactions: the one that took is the holder's.
        let holder = oracle
            .contact_status_of
            .as_ref()
            .is_none_or(|who| target.is_none_or(|id| who_to_id(state, who) == Some(id)));
        let took = oracle.contact_status.is_some()
            && holder
            && (spread || index.is_none_or(|i| oracle.contact_status_hits.contains(&(i + 1))));
        staged.push(
            Stage::Reaction,
            RandomOverride::bool(RandomRequestKind::ContactReaction, took),
        );
    }
    if let Some(id) = *target
        && body_reachable
    {
        // Wandering Spirit traded on an earlier hit: the target's chance reaction
        // is the user's old ability's (Cute Charm), the user's its (R-M11-149).
        let traded_state;
        let reaction_state = match oracle.ability_taken_after {
            Some(after) if oracle.ability_traded && hit >= after => {
                let mut traded = in_move.clone();
                let abilities = (
                    traded.pokemon(actor).map(|p| p.battle_ability()),
                    traded.pokemon(id).map(|p| p.battle_ability()),
                );
                if let (Some(user), Some(holder)) = abilities {
                    if let Some(p) = traded.pokemon_mut(actor) {
                        p.change_ability(holder);
                    }
                    if let Some(p) = traded.pokemon_mut(id) {
                        p.change_ability(user);
                    }
                }
                traded_state = traded;
                &traded_state
            }
            _ => in_move,
        };
        chance_reactions(
            staged,
            ChanceReactionHit {
                // The user as the hit lands: Protean's type already its own (a
                // Grass type shrugs off Effect Spore's powder, R-M8-180).
                state: reaction_state,
                rules,
                actor,
                target: id,
                move_def,
                oracle,
                behind_substitute,
                dealt,
                // Which hit the reported reaction followed: a spread move reports
                // every hit before the reactions.
                reported_after: &|after| spread || index.is_none_or(|i| i + 1 == after),
                sleep_duration: duration_for(Some(actor), DurationKind::Sleep),
                user_keeps_ability: spread
                    || oracle
                        .ability_taken_after
                        .is_none_or(|after| index.is_none_or(|i| i < after)),
            },
            cursed_body_done,
        );
    }
    // A berry the `Update` after this hit fed the target (or the user, hurt by the
    // hit's reaction) draws after the reactions: a confusion berry's duration,
    // Starf Berry's stat.
    for decision in berries_after_reactions {
        staged.push(Stage::Reaction, decision);
    }
    staged.end_hit();
}

/// What one hit did, as its secondaries read it.
struct Struck {
    pub(super) hit_number: usize,
    pub(super) behind_substitute: bool,
    pub(super) multi_hit: bool,
    pub(super) came_to_nothing: bool,
    pub(super) doll_stands: bool,
}

/// One secondary of a hit: its chance on the target (or the user), its effect's own draws, the
/// user-directed ones counted against what the user shows.
#[allow(clippy::too_many_arguments)]
fn plan_secondary(
    plan: &Planning,
    move_def: &ResolvedMove,
    sequence: &Sequence,
    struck: &Struck,
    secondary_index: usize,
    secondary: &SecondaryEffectSpec,
    staged: &mut StagedTape,
    user_effects_left: &mut [Option<usize>],
) {
    let Sequence {
        ref target,
        planned,
        ..
    } = *sequence;
    let Struck {
        hit_number,
        behind_substitute,
        multi_hit,
        came_to_nothing,
        doll_stands,
    } = *struck;
    let Planning {
        state,
        rules,
        actor,
        oracle,
        in_move,
        duration_for,
        ..
    } = *plan;
    let past_the_doll = rules.conditions().confusion_secondary_through_substitute
        && doll_stands
        && secondary.effect == SecondaryEffect::Volatile(VolatileConditionKind::Confusion);
    // A hit on a Substitute rolls nothing for the target behind it.
    if came_to_nothing
        || (behind_substitute && secondary.target == SecondaryTarget::Target && !past_the_doll)
        || pokemon_battle_engine::engine::secondary_withheld(
            rules,
            move_def,
            hit_number as u8,
            planned as u8,
            secondary,
        )
    {
        return;
    }
    // Did this secondary land on this target? Per target for a
    // target-directed one (spread moves roll each target separately); on the
    // user for a self-directed one.
    // What this secondary shows when it lands on its target. A stage
    // change goes the secondary's way (the other with Contrary): a Rage
    // user's Attack boost from the hit is not Aurora Beam's drop (R-M8-151).
    let shows = |label: &str, contrary: bool| match secondary.effect {
        SecondaryEffect::Status(status) => label == format!("status:{}", status_id(status)),
        SecondaryEffect::StatStage { stat, delta } => {
            (stat_changed(label, stat)
                && label.starts_with(if (delta < 0) != contrary {
                    "unboost:"
                } else {
                    "boost:"
                }))
                || (delta < 0 && label == "reflected")
        }
        SecondaryEffect::Volatile(VolatileConditionKind::Flinch) => label == "flinch",
        SecondaryEffect::Volatile(VolatileConditionKind::Confusion) => label == "start:confusion",
        SecondaryEffect::Volatile(VolatileConditionKind::PartiallyTrapped) => {
            label == "start:partiallytrapped"
        }
        SecondaryEffect::Volatile(_) => label.starts_with("start:"),
        SecondaryEffect::RandomStatus(pool) => pool
            .iter()
            .any(|status| label == format!("status:{}", status_id(*status))),
        SecondaryEffect::StealItem => label == "stolen",
        // A certain one (Eerie Spell's): nothing is planned from it.
        SecondaryEffect::EerieSpell => false,
    };
    let landed = match (secondary.target, target) {
        // A multi-hit move's roll after this hit: what showed before the next.
        (SecondaryTarget::Target, Some(id)) => {
            // The target's Contrary as the move meets it: a Mold Breaker
            // user's move ignores it (`ability_running` in the move, R-M10-57).
            let contrary = in_move.pokemon(*id).is_some_and(|pokemon| {
                pokemon_battle_engine::engine::ability_running(in_move, rules, pokemon)
                    == Some(pokemon_battle_engine::ids::AbilityId::CONTRARY)
            });
            oracle.secondary_on.iter().any(|(who, label, hits)| {
                who_to_id(state, who) == Some(*id)
                    && shows(label, contrary)
                    && (!multi_hit || *hits == usize::MAX || *hits == hit_number)
            })
        }
        // Only the effect this secondary causes counts: a contact
        // reaction's paralysis on the user is not Metal Claw's boost.
        (SecondaryTarget::User, _) => {
            // (either direction: Contrary turns a boost into a drop).
            let caused = |kind: &str| match secondary.effect {
                SecondaryEffect::StatStage { stat, .. } => stat_changed(kind, stat),
                SecondaryEffect::Status(_) | SecondaryEffect::RandomStatus(_) => {
                    kind.starts_with("status")
                }
                SecondaryEffect::Volatile(_) => kind.starts_with("start"),
                SecondaryEffect::StealItem | SecondaryEffect::EerieSpell => false,
            };
            if multi_hit {
                // A multi-hit move's roll after this hit: the effect shown
                // before the next (Parental Bond Fiery Dance's second).
                oracle
                    .user_applied_hits
                    .iter()
                    .any(|(kind, hits)| *hits == hit_number && caused(kind))
            } else {
                let left = user_effects_left[secondary_index].get_or_insert_with(|| {
                    oracle
                        .applied
                        .iter()
                        .filter(|(who, kind)| *who == oracle.user && caused(kind))
                        .count()
                });
                let landed = *left > 0;
                *left = left.saturating_sub(1);
                landed
            }
        }
        (SecondaryTarget::Target, None) => oracle.secondary_applied,
    };
    // Serene Grace doubles the chance; a certain one asks nothing, nor does
    // one Gen 2 skips before the roll.
    let affected = match secondary.target {
        SecondaryTarget::Target => target.unwrap_or(actor),
        SecondaryTarget::User => actor,
    };
    // A random status (Tri Attack, Dire Claw): which one was drawn. Showdown
    // shows it when it lands; otherwise the draw is one that changes nothing
    // — Gen 2 Tri Attack on a frozen target draws a burn exactly when its hit
    // thaws the target.
    let random_pick = match (secondary.effect, target) {
        (SecondaryEffect::RandomStatus(pool), Some(id)) => {
            let shown = pool.iter().position(|status| {
                oracle.secondary_on.iter().any(|(who, label, _)| {
                    who_to_id(state, who) == Some(*id)
                        && *label == format!("status:{}", status_id(*status))
                })
            });
            let refused = || {
                let pokemon = state.pokemon(*id)?;
                if pokemon.has_status(NonVolatileStatus::Freeze)
                    && move_def.behavior.status_pick_before_chance
                {
                    let thawed = oracle
                        .thawed
                        .iter()
                        .any(|who| who_to_id(state, who) == Some(*id));
                    return pool
                        .iter()
                        .position(|status| (*status == NonVolatileStatus::Burn) == thawed);
                }
                if pokemon.status.is_some() {
                    return Some(0);
                }
                pool.iter().position(|status| {
                    pokemon_battle_engine::engine::status_type_immune(state, rules, *id, *status)
                })
            };
            Some((shown.or_else(refused).unwrap_or(0) as u16, pool, shown))
        }
        _ => None,
    };
    // Gen 2 Tri Attack's `onHit` draws before the chance, every hit.
    if let Some((pick, ..)) = random_pick
        && move_def.behavior.status_pick_before_chance
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Sample, pick),
        );
    }
    let roll = pokemon_battle_engine::engine::secondary_roll(
        in_move, rules, actor, affected, move_def, secondary,
    );
    // A roll the next secondaries share (Silver Wind's five boosts) landed if
    // any of them shows: a stat already at +6 shows nothing.
    let group_landed = landed
        || (secondary.target == SecondaryTarget::User
            && move_def.secondaries[secondary_index + 1..]
                .iter()
                .take_while(|next| next.shares_roll)
                .any(|next| match next.effect {
                    // A multi-hit move's: shown after this hit (a Parental
                    // Bond Ancient Power's boosts after its second hit are
                    // the second's roll, R-M8-108).
                    SecondaryEffect::StatStage { stat, .. } if multi_hit => oracle
                        .user_applied_hits
                        .iter()
                        .any(|(kind, hits)| *hits == hit_number && stat_changed(kind, stat)),
                    SecondaryEffect::StatStage { stat, .. } => oracle
                        .applied
                        .iter()
                        .any(|(who, kind)| *who == oracle.user && stat_changed(kind, stat)),
                    _ => false,
                }));
    if !secondary.shares_roll
        && let pokemon_battle_engine::engine::SecondaryRoll::Chance(..) = roll
    {
        staged.push(
            Stage::Effect,
            RandomOverride::bool(RandomRequestKind::Secondary, group_landed),
        );
    }
    if let Some((pick, pool, shown)) = random_pick {
        // Otherwise the draw follows a chance that succeeded.
        if !move_def.behavior.status_pick_before_chance
            && (landed || roll == pokemon_battle_engine::engine::SecondaryRoll::Certain)
        {
            staged.push(
                Stage::Effect,
                RandomOverride::range(RandomRequestKind::Sample, pick),
            );
        }
        // A sleep it put the target to rolls its duration — not one drawn and
        // stopped (Sweet Veil's `-block` shows it, but no `-status`, R-M11-124),
        // nor one a later hit drew (a Parental Bond Dire Claw's second).
        if landed
            && shown.is_some_and(|index| pool[index] == NonVolatileStatus::Sleep)
            && oracle
                .applied
                .iter()
                .any(|(who, kind)| kind == "status:slp" && who_to_id(state, who) == Some(affected))
            && let Some(duration) = duration_for(Some(affected), DurationKind::Sleep)
        {
            staged.push(
                Stage::Effect,
                RandomOverride::range(RandomRequestKind::Duration, duration),
            );
        }
    }
    // A sleep secondary that took (Secret Power in Grassy Terrain) rolls its
    // duration — not one a clause stopped after its chance (Sleep Clause Mod:
    // no `-status`, R-M10-83).
    if landed
        && secondary.effect == SecondaryEffect::Status(NonVolatileStatus::Sleep)
        && oracle
            .applied
            .iter()
            .any(|(who, kind)| kind == "status:slp" && who_to_id(state, who) == Some(affected))
        && let Some(duration) = duration_for(Some(affected), DurationKind::Sleep)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, duration),
        );
    }
    // Poison Puppeteer: a poison secondary that took confuses the target too —
    // only the holder's (a confusion berry the poison fed it rolls its own,
    // R-M9-35).
    if landed
        && pokemon_battle_engine::engine::poison_puppeteer_confuses(state, rules, actor)
        && matches!(
            secondary.effect,
            SecondaryEffect::Status(NonVolatileStatus::Poison | NonVolatileStatus::Toxic)
        )
        && target.is_some_and(|id| {
            oracle
                .applied
                .iter()
                .any(|(who, kind)| kind == "start:confusion" && who_to_id(state, who) == Some(id))
        })
        && let Some(duration) = duration_for(Some(affected), DurationKind::Confusion)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, duration),
        );
    }
    // Applying confusion rolls its duration right after the secondary lands.
    let confuses = matches!(
        secondary.effect,
        SecondaryEffect::Volatile(VolatileConditionKind::Confusion)
    );
    if landed
        && confuses
        && let Some(duration) = duration_for(Some(affected), DurationKind::Confusion)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, duration),
        );
    } else if confuses
        && !landed
        && oracle
            .damages
            .iter()
            .any(|(who, hp)| *hp == 0 && target.is_some_and(|id| who_to_id(state, who) == Some(id)))
        && pokemon_battle_engine::engine::secondary_roll(
            in_move, rules, actor, affected, move_def, secondary,
        ) == pokemon_battle_engine::engine::SecondaryRoll::Certain
    {
        // A certain confusion the knock-out kept off (Dynamic Punch): a
        // smaller damage roll the search tries leaves the target standing and
        // confused, asking for a duration — optional.
        staged.push(
            Stage::Effect,
            RandomOverride::range(
                RandomRequestKind::Duration,
                u16::from(rules.status().lifecycle.confusion_time_min),
            )
            .optional(),
        );
    }
    // A bind (Bind / Wrap / Fire Spin …) rolls its duration when it takes.
    // One that did not because the hit knocked the target out may still
    // be asked for by a smaller damage roll the search tries: optional.
    let binds = matches!(
        secondary.effect,
        SecondaryEffect::Volatile(VolatileConditionKind::PartiallyTrapped)
    );
    let knocked_out = oracle
        .damages
        .iter()
        .any(|(who, hp)| *hp == 0 && target.is_some_and(|id| who_to_id(state, who) == Some(id)));
    // A multi-hit move binds on the hit that shows it; the later hits find
    // the target bound and roll nothing (Parental Bond Infestation).
    let bound = if multi_hit {
        oracle.secondary_on.iter().any(|(who, label, hits)| {
            label == "start:partiallytrapped"
                && *hits == hit_number
                && target.is_some_and(|id| who_to_id(state, who) == Some(id))
        })
    } else {
        oracle
            .applied
            .iter()
            .any(|(_, kind)| kind == "start:partiallytrapped")
    };
    // A trapper holding Grip Claw rolls no duration (its fixed turns).
    let grip_claw = pokemon_battle_engine::engine::held_item_id(state, rules, actor)
        == Some(pokemon_battle_engine::ids::ItemId::GRIP_CLAW);
    if binds
        && bound
        && !grip_claw
        && let Some(duration) = duration_for(*target, DurationKind::Bind)
    {
        staged.push(
            Stage::Effect,
            RandomOverride::range(RandomRequestKind::Duration, duration),
        );
    } else if binds && knocked_out && !rules.conditions().switching.binding_locks_user {
        // (Gen 1's bind rolls nothing of its own: the lock's turns are
        // rolled after the hit, KO or not.)
        staged.push(
            Stage::Effect,
            RandomOverride::range(
                RandomRequestKind::Duration,
                u16::from(rules.conditions().bind_turns_min),
            )
            .optional(),
        );
    }
}

/// Whether an effect label shows `stat` changed, in either direction (Contrary turns a boost
/// into a drop): `boost:spd`, `unboost:spd`.
pub(in crate::support::scenario) fn stat_changed(
    label: &str,
    stat: pokemon_battle_engine::state::Stat,
) -> bool {
    use pokemon_battle_engine::state::Stat;
    let id = match stat {
        Stat::Attack => "atk",
        Stat::Defense => "def",
        Stat::SpecialAttack => "spa",
        Stat::SpecialDefense => "spd",
        Stat::Speed => "spe",
        Stat::Accuracy => "accuracy",
        Stat::Evasion => "evasion",
    };
    label
        .strip_prefix("boost:")
        .or_else(|| label.strip_prefix("unboost:"))
        == Some(id)
}
