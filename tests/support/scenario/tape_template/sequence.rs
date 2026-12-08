//! A damaging move's hits: target by target (`plan_target`), what they carry from one to the next
//! (`Hits`), and a target's sequence as it is settled before its hits (`Sequence`).

use pokemon_battle_engine::dex::{MultiHit, ResolvedMove};
use pokemon_battle_engine::ids::PokemonId;
use pokemon_battle_engine::state::{BattleState, RandomOverride, RandomRequestKind};

use crate::support::scenario::plan::{
    DurationKind, Stage, StagedTape, TargetFate, accuracy_draws, who_to_id,
};
use crate::support::scenario::tape_template::before_move::self_focus_band;
use crate::support::scenario::tape_template::hit::plan_hit;
use crate::support::scenario::tape_template::template::{AccuracyBeforeBlock, Planning};
use crate::support::scenario::tapes::{behind_substitute, drawn_value};

/// What a damaging move's hits carry from target to target and hit to hit.
pub(super) struct Hits {
    /// The same per-target accuracy chain as above: the first check spends the Micle Berry
    /// (DESIGN.md R-M8-44).
    pub(super) accuracy_state: BattleState,
    /// Each target's hits, in order: a hit reported for a Pokémon matches that target; one the
    /// replay cannot place is taken in order.
    pub(super) taken: Vec<bool>,
    /// Gen 3-4 Focus Bands this move armed (they roll no more).
    pub(super) bands_armed: Vec<PokemonId>,
    pub(super) staged: StagedTape,
    /// A user-directed secondary rolls once per target and hit; the user shows one effect per
    /// success (Gen 6 Diamond Storm's Defense +1 on each foe it rolls for): that many rolls
    /// landed, the first ones — which ones cannot be told, nor matters.
    pub(super) user_effects_left: Vec<Option<usize>>,
    /// Thrash's or Uproar's lock is drawn as the first hit starts it; a later hit (Parental Bond's
    /// second) adds the volatile again, which draws nothing (DESIGN.md R281).
    pub(super) lock_drawn: bool,
    /// A single-hit move's own `self` lands with its first hit that went through (Showdown
    /// `selfDropped`).
    pub(super) self_planned: bool,
    /// Cursed Body rolls until it disables the user's move, on whichever target.
    pub(super) cursed_body_done: bool,
}

/// A damaging move's hits, target by target and hit by hit: the accuracy, the critical hit,
/// the damage roll, the secondaries and the reactions each hit sets off.
pub(super) fn plan_hits(
    plan: &Planning,
    move_def: &ResolvedMove,
    targets: &[(Option<PokemonId>, TargetFate)],
    berry_confusions_planned: &mut Vec<Option<PokemonId>>,
    rolls_later_accuracy: &dyn Fn(Option<PokemonId>, usize) -> bool,
    accuracy_before_block: &AccuracyBeforeBlock<'_>,
    tape: &mut Vec<Option<RandomOverride>>,
) {
    let Planning {
        state,
        rules,
        dex,
        actor,
        oracle,
        pokemon,
        in_move,
        duration_for,
        ..
    } = *plan;
    // Hit sequence per target, in target order: the count is fixed to what Showdown
    // reported (a sequence cut short by a faint reports the hits that landed, which
    // reproduces the same outcome), then every hit rolls critical + damage (Gen 1: once
    // for the whole sequence) and its per-hit secondaries. `-crit` events are consumed
    // in order across targets.
    let landed = oracle.hit_count.unwrap_or(1).max(1);
    let same_damage = rules.hits().same_damage_each_hit;
    // A spread move resolves stage by stage (engine `apply_spread_hit`): every target's
    // accuracy, then the Substitutes' damage, the other targets' damage, the
    // secondaries and the reactions, each stage in target order. Gen 1-3 hit each
    // target in full before the next (`staged_spread_hits`).
    let spread = rules.hits().staged_spread_hits
        && move_def.multi_hit == MultiHit::Single
        && targets
            .iter()
            .filter(|(target, _)| target.is_some())
            .count()
            > 1;
    let mut staged = StagedTape::new(spread);
    staged.gates_first = move_def.smart_target && targets.len() > 1;
    let mut hits = Hits {
        accuracy_state: state.clone(),
        taken: vec![false; oracle.crits.len()],
        bands_armed: Vec::new(),
        staged,
        user_effects_left: vec![None; move_def.secondaries.len()],
        lock_drawn: false,
        self_planned: false,
        cursed_body_done: false,
    };
    for (target, fate) in targets {
        plan_target(
            plan,
            move_def,
            target,
            fate,
            landed,
            same_damage,
            spread,
            &mut hits,
            berry_confusions_planned,
            rolls_later_accuracy,
            accuracy_before_block,
        );
    }
    let Hits { staged, .. } = hits;
    tape.extend(staged.finish());
    // Gen 1: a binding move that reached its target locks a user not locked onto it yet
    // (§30.9), rolling the lock's turns last (a knocked-out target too: the roll comes
    // before the lock's `onStart` finds no foe).
    if rules.conditions().switching.binding_locks_user
        && move_def.behavior.binding_lock
        && let Some((Some(target), TargetFate::Hit)) = targets.first().copied()
        && (oracle
            .damages
            .iter()
            .any(|(who, _)| who_to_id(state, who) == Some(target))
            || oracle.substitute_hits.iter().any(|hit| *hit))
        && pokemon
            .volatiles
            .partial_trapping_lock()
            .is_none_or(|(locked, ..)| locked != target)
        && let Some(duration) = duration_for(Some(actor), DurationKind::BindingLock)
    {
        tape.push(Some(RandomOverride::range(
            RandomRequestKind::Duration,
            duration,
        )));
    }
    // Gen 2-4 crash (`HitRules::crash`): what the move would have dealt its target is
    // computed afresh — a critical-hit check nothing shows (planned as not, the search
    // retries it as one) and a damage roll the crash's HP settles. A target immune to
    // the move's type computes nothing.
    let first_target = targets.iter().find_map(|(target, _)| *target);
    if oracle.crashed
        && matches!(
            rules.hits().crash,
            pokemon_battle_engine::rules::CrashDamage::ShareOfDamage { .. }
        )
        && let Some(target) = first_target
        && pokemon_battle_engine::engine::type_immunity(state, rules, target, move_def)
            .1
            .is_none()
    {
        if matches!(
            pokemon_battle_engine::engine::critical_roll(
                in_move, rules, dex, actor, target, move_def
            ),
            pokemon_battle_engine::engine::CriticalRoll::Chance(..)
        ) {
            tape.push(Some(
                RandomOverride::bool(RandomRequestKind::Critical, false).optional(),
            ));
        }
        if !move_def.no_damage_variance {
            tape.push(None);
        }
        if let Some(decision) = self_focus_band(state, rules, actor, oracle) {
            tape.push(Some(decision));
        }
    }
}

/// One target's hit sequence: its accuracy, then hit by hit the critical hit, the damage roll,
/// the secondaries and the reactions each hit sets off.
#[allow(clippy::too_many_arguments)]
fn plan_target(
    plan: &Planning,
    move_def: &ResolvedMove,
    target: &Option<PokemonId>,
    fate: &TargetFate,
    landed: u16,
    same_damage: bool,
    spread: bool,
    hits: &mut Hits,
    berry_confusions_planned: &mut Vec<Option<PokemonId>>,
    rolls_later_accuracy: &dyn Fn(Option<PokemonId>, usize) -> bool,
    accuracy_before_block: &AccuracyBeforeBlock<'_>,
) {
    let Planning {
        state,
        rules,
        dex,
        actor,
        fates,
        oracle,
        in_move,
        ..
    } = *plan;
    // Dragon Darts shows no `-hitcount`: its darts per target are the hits the log
    // names on it.
    let landed = if move_def.smart_target {
        let on_target = oracle
            .hit_targets
            .iter()
            .filter(|who| who.as_ref().and_then(|w| who_to_id(state, w)) == *target)
            .count() as u16;
        on_target.max(1)
    } else {
        landed
    };
    // Static / Flame Body / Poison Point roll after every hit that reaches the
    // target's HP on a contact move (a Substitute takes the hit instead).
    // Per hit, only a hit on the body reacts: a multi-hit move that breaks a
    // Substitute meets the ability on the hits after it. A move counts as contact as
    // the engine has it (`checkMoveMakesContact`: an attacker's Protective Pads take
    // the contact away, R-M8-153).
    let contact_reaction = target.is_some_and(|id| {
        pokemon_battle_engine::engine::move_makes_contact(state, rules, actor, move_def)
            && state.pokemon(id).is_some_and(|p| {
                pokemon_battle_engine::engine::ability_handlers(state, rules, p)
                    .contact_status
                    .is_some()
            })
    });
    match fate {
        TargetFate::Immune => {
            if let Some(hit) = accuracy_before_block(actor, move_def, *target) {
                hits.staged.push(
                    Stage::Gate,
                    RandomOverride::bool(RandomRequestKind::Accuracy, hit),
                );
            }
            return;
        }
        TargetFate::Dodged => return,
        TargetFate::Miss | TargetFate::Hit => {
            if accuracy_draws(&hits.accuracy_state, rules, actor, *target, move_def) {
                hits.staged.push(
                    Stage::Gate,
                    RandomOverride::bool(RandomRequestKind::Accuracy, *fate == TargetFate::Hit),
                );
            }
            // A miss spent the check too: Micle Berry's `-enditem` comes before the
            // `-miss`, and the next target rolls the plain accuracy (R-M11-215).
            if let Some(id) = target {
                pokemon_battle_engine::engine::spend_accuracy_check(
                    &mut hits.accuracy_state,
                    rules,
                    actor,
                    *id,
                    move_def,
                );
            }
            if *fate == TargetFate::Miss {
                return;
            }
        }
    }
    // Present's heal, Pollen Puff on an ally: no critical hit, no damage roll.
    let drawn = move_def
        .behavior
        .random_power
        .map(|random| random.effect(drawn_value(random, oracle, behind_substitute(state, fates))));
    if target.is_some_and(|id| {
        pokemon_battle_engine::engine::heals_instead(state, rules, actor, id, move_def, drawn)
            .is_some()
    }) {
        return;
    }
    if let MultiHit::Range { min, .. } = move_def.multi_hit {
        // A sequence cut short by a faint after fewer hits than the minimum: any
        // legal count stops at the same hit.
        hits.staged.push(
            Stage::Gate,
            RandomOverride::range(RandomRequestKind::MultiHitCount, landed.max(u16::from(min))),
        );
    }
    // A power of nothing (Gen 2-4 Beat Up without members, a Frustration of full
    // happiness in Gen 2) stops before the hit: no critical hit, no roll, no
    // secondary (not even an item's flinch).
    if target.is_some_and(|id| {
        pokemon_battle_engine::engine::zero_power_does_nothing(
            in_move, rules, dex, actor, id, move_def,
        )
    }) {
        return;
    }
    // Fixed damage and one-hit KOs roll neither a critical hit nor damage; the
    // engine says whether a critical-hit decision is drawn (`willCrit`, a ratio of 0,
    // Gen 1 without a species ask nothing).
    let formula = target.is_none_or(|id| {
        pokemon_battle_engine::engine::fixed_damage(state, rules, actor, id, move_def).is_none()
            && pokemon_battle_engine::engine::binding_damage(state, rules, actor, id, move_def)
                .is_none()
            && move_def.fixed_damage.is_none()
            && !pokemon_battle_engine::engine::zero_power_does_nothing(
                in_move, rules, dex, actor, id, move_def,
            )
    });
    let crit_rolled = matches!(
        pokemon_battle_engine::engine::critical_roll(
            in_move,
            rules,
            dex,
            actor,
            target.unwrap_or(actor),
            move_def
        ),
        pokemon_battle_engine::engine::CriticalRoll::Chance(..)
    );
    // The hits the sequence was decided to have (Beat Up: one per member, as the
    // engine fixes them when the move starts); Gen 1 plans its one damage roll on
    // the first hit and its secondaries with it, as of the hit that rolls them.
    let planned = match move_def.multi_hit {
        _ if move_def.behavior.beat_up => {
            pokemon_battle_engine::engine::beat_up_members(in_move, rules, actor).len() as u16
        }
        MultiHit::Single => 1,
        MultiHit::Fixed(count) => u16::from(count),
        MultiHit::Range { min, .. } => landed.max(u16::from(min)),
    };
    let sequence = Sequence {
        target: *target,
        landed,
        same_damage,
        spread,
        contact_reaction,
        formula,
        crit_rolled,
        planned,
    };
    for hit in 0..usize::from(landed) {
        if hit > 0 && same_damage {
            break;
        }
        plan_hit(
            plan,
            move_def,
            &sequence,
            hit,
            hits,
            berry_confusions_planned,
            rolls_later_accuracy,
        );
    }
    // A `multiaccuracy` sequence cut short with both sides standing missed its next
    // hit (nothing shows it but the hit count) — unless a hit's reaction put the user
    // to sleep, which stops the sequence before the check (DESIGN.md R263). A user
    // its Life Orb knocked out after the hits stood through them (R-M11-185).
    if move_def.multi_accuracy
        && let MultiHit::Fixed(count) = move_def.multi_hit
        && landed < u16::from(count)
        && oracle.contact_status.as_deref() != Some("slp")
        && rolls_later_accuracy(*target, usize::from(landed))
        && !oracle.damages.iter().any(|(who, hp)| {
            *hp == 0
                && ((*who == oracle.user && !oracle.fell_after_move)
                    || target.is_some_and(|id| who_to_id(state, who) == Some(id)))
        })
    {
        hits.staged.push(
            Stage::Gate,
            RandomOverride::bool(RandomRequestKind::Accuracy, false),
        );
    }
    hits.staged.end_hit();
}

/// One target's hit sequence as `plan_target` settles it before the hits.
pub(super) struct Sequence {
    pub(super) target: Option<PokemonId>,
    pub(super) landed: u16,
    pub(super) same_damage: bool,
    pub(super) spread: bool,
    pub(super) contact_reaction: bool,
    pub(super) formula: bool,
    pub(super) crit_rolled: bool,
    pub(super) planned: u16,
}
